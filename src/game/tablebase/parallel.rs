// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Building many tables at once, on several threads.
//!
//! The tables for a material and its flip are built
//! together, as a pair (see `Material::pair()`), named here
//! by the pair's canonical material. A pair can be built
//! once the pairs of all its exits are built, and pairs
//! that do not depend on each other can be built at the
//! same time. The scheduler here keeps a list of pairs that
//! are ready to build, hands them to worker threads, and
//! adds to the list as results come back. Solving one table is not itself parallel: with
//! hundreds of tables to build there is plenty of work to
//! go around.
//!
//! The finished tables are shared with workers through
//! `Arc`s, so no table is ever copied, and each is dropped
//! as soon as no table still to be built depends on it.

use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;

use thiserror::Error;

use super::*;

/// Error building tables in parallel.
#[derive(Debug, Error)]
pub enum BuildError {
    #[error("table {0}: {1}")]
    ErrBuildFile(Material, TableFileError),
    #[error("check failed for {0}: {1}")]
    ErrBuildCheck(Material, String),
    #[error("building {0} panicked")]
    ErrBuildPanic(Material),
}
use BuildError::*;

/// The tables of one built pair, each with the result of
/// checking it if it was requested.
type Built<R> = Vec<(Material, Arc<Table>, Option<R>)>;

/// What a worker thread sends back: the pair it worked on,
/// and either the pair's tables or what went wrong.
type WorkerResult<R> = (Material, Result<Built<R>, BuildError>);

/// The pairs that the given pair depends on: the pairs of
/// its exits.
fn exit_pairs(pair: Material) -> Vec<Material> {
    let mut exits: Vec<Material> = pair.exits().iter().map(|m| m.canonical()).collect();
    exits.sort();
    exits.dedup();
    exits
}

/// The pairs to build, and how they depend on each other.
/// Pairs are named by their canonical materials.
struct Plan {
    /// For each pair, how many of the pairs it depends on
    /// are not yet built.
    waiting: HashMap<Material, usize>,
    /// For each pair, the pairs that depend on it and are
    /// not yet built.
    users: HashMap<Material, Vec<Material>>,
    /// Number of positions the solver works on for each
    /// pair, to start big pairs first.
    sizes: HashMap<Material, usize>,
}

impl Plan {
    /// Plan to build the tables for the given materials and
    /// every table they depend on.
    fn new(requested: &[Material]) -> Plan {
        let mut plan = Plan {
            waiting: HashMap::new(),
            users: HashMap::new(),
            sizes: HashMap::new(),
        };
        let mut todo: Vec<Material> = requested.iter().map(|m| m.canonical()).collect();
        while let Some(pair) = todo.pop() {
            if plan.waiting.contains_key(&pair) {
                continue;
            }
            let exits = exit_pairs(pair);
            plan.waiting.insert(pair, exits.len());
            plan.users.entry(pair).or_default();
            plan.sizes.insert(pair, SolverIndex::new(pair).npositions());
            for exit in exits {
                plan.users.entry(exit).or_default().push(pair);
                todo.push(exit);
            }
        }
        plan
    }

    /// The pairs that can be built now.
    fn initially_ready(&self) -> Vec<Material> {
        self.waiting
            .iter()
            .filter(|&(_, &n)| n == 0)
            .map(|(&m, _)| m)
            .collect()
    }
}

impl Tablebase {
    /// Get the table for each of the `requested` materials,
    /// and every table they depend on, using up to `jobs`
    /// threads. The flip of a requested material is built
    /// too, as by `build()`, but is not checked unless it is
    /// requested itself. Tables are loaded from table files in `dir`
    /// when they exist there, and otherwise solved and then
    /// saved there, as by `build()`. Without `dir` they are
    /// only solved.
    ///
    /// Once a requested table is ready, its worker calls
    /// `check` with a tablebase holding the table, its flip,
    /// and the tables for its exits, so that the table can
    /// be verified in parallel too. As each table is finished, `done` is called on
    /// the calling thread with its material, the table, and
    /// the result of `check` if the table was requested.
    ///
    /// Tables are kept in memory only while a table still to
    /// be built depends on them. On error, tables already
    /// being built are finished, but no more are started.
    pub fn build_parallel<R, C, D>(
        dir: Option<PathBuf>,
        requested: &[Material],
        jobs: usize,
        check: C,
        mut done: D,
    ) -> Result<(), BuildError>
    where
        R: Send,
        C: Fn(&Tablebase, Material) -> Result<R, String> + Sync,
        D: FnMut(Material, &Table, Option<R>),
    {
        assert!(jobs > 0);
        let mut plan = Plan::new(requested);
        let mut ready = plan.initially_ready();
        // The finished tables still needed.
        let mut finished = Tablebase {
            tables: HashMap::new(),
            dir,
        };
        let mut error = None;
        let check = &check;
        thread::scope(|scope| {
            let (results, receiver) = mpsc::channel::<WorkerResult<R>>();
            let mut running = 0;
            loop {
                // Start as many pairs as allowed, biggest
                // first: big pairs take longest, so they
                // should not be left until the end.
                ready.sort_by_key(|m| plan.sizes[m]);
                while running < jobs && error.is_none() {
                    let Some(pair) = ready.pop() else { break };
                    let needed: Vec<Material> =
                        pair.exits().iter().flat_map(|m| m.pair()).collect();
                    let mut tablebase = finished.subset(&needed);
                    let results = results.clone();
                    scope.spawn(move || {
                        let work = || {
                            let tables =
                                tablebase.obtain(pair).map_err(|e| ErrBuildFile(pair, e))?;
                            let mut built = Vec::new();
                            for (m, table) in tables {
                                let table = Arc::new(table);
                                tablebase.tables.insert(m, Arc::clone(&table));
                                built.push((m, table));
                            }
                            built
                                .into_iter()
                                .map(|(m, table)| {
                                    let checked = if requested.contains(&m) {
                                        let checked = check(&tablebase, m)
                                            .map_err(|e| ErrBuildCheck(m, e))?;
                                        Some(checked)
                                    } else {
                                        None
                                    };
                                    Ok((m, table, checked))
                                })
                                .collect()
                        };
                        // Turn a panic into an error, so that
                        // a result always comes back.
                        let result = panic::catch_unwind(AssertUnwindSafe(work))
                            .unwrap_or_else(|_| Err(ErrBuildPanic(pair)));
                        // The receiver outlives every worker.
                        results.send((pair, result)).unwrap();
                    });
                    running += 1;
                }
                if running == 0 {
                    break;
                }

                // Wait for a pair to finish.
                let (pair, result) = receiver.recv().unwrap();
                running -= 1;
                let built = match result {
                    Ok(built) => built,
                    Err(e) => {
                        error.get_or_insert(e);
                        continue;
                    }
                };

                // Drop the tables nothing else needs, and
                // see which pairs are now ready.
                for exit in exit_pairs(pair) {
                    let users = plan.users.get_mut(&exit).unwrap();
                    users.retain(|&u| u != pair);
                    if users.is_empty() {
                        for m in exit.pair() {
                            finished.tables.remove(&m);
                        }
                    }
                }
                let users = &plan.users[&pair];
                for (m, table, checked) in built {
                    done(m, &table, checked);
                    if !users.is_empty() {
                        finished.tables.insert(m, table);
                    }
                }
                for user in users {
                    let waiting = plan.waiting.get_mut(user).unwrap();
                    *waiting -= 1;
                    if *waiting == 0 {
                        ready.push(*user);
                    }
                }
            }
        });
        match error {
            Some(e) => Err(e),
            None => {
                assert!(finished.tables.is_empty());
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Building in parallel must give the same tables as
    /// building one at a time, and check each requested
    /// table once.
    #[test]
    fn parallel_build_matches_serial() {
        let requested: Vec<Material> = ["KPk", "KRk", "Kkp", "Kkb"]
            .iter()
            .map(|s| s.parse().unwrap())
            .collect();
        let mut serial = Tablebase::new();
        for &m in &requested {
            serial.build(m).unwrap();
        }
        let mut seen = Vec::new();
        let mut checked = Vec::new();
        Tablebase::build_parallel(
            None,
            &requested,
            4,
            |tablebase, m| tablebase.verify(m).map(|()| m),
            |m, table, check| {
                assert!(table.codes == serial.table(m).unwrap().codes);
                seen.push(m);
                checked.extend(check);
            },
        )
        .unwrap();
        seen.sort();
        let mut all: Vec<Material> = serial.tables.keys().copied().collect();
        all.sort();
        assert_eq!(seen, all);
        checked.sort();
        let mut expected = requested.clone();
        expected.sort();
        assert_eq!(checked, expected);
    }
}
