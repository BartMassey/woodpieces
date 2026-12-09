// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Building many tables at once, on several threads.
//!
//! A table can be built once the tables for all its exits
//! are built, and tables that do not depend on each other
//! can be built at the same time. The scheduler here keeps
//! a list of tables that are ready to build, hands them to
//! worker threads, and adds to the list as results come
//! back. Solving one table is not itself parallel: with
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

/// What a worker thread sends back: the material it
/// worked on, and either the table and the result of
/// checking it, or what went wrong.
type WorkerResult<R> = (Material, Result<(Arc<Table>, Option<R>), BuildError>);

/// The tables to build, and how they depend on each other.
struct Plan {
    /// For each material, how many of its exits are not
    /// yet built.
    waiting: HashMap<Material, usize>,
    /// For each material, the materials that have it as an
    /// exit and are not yet built.
    users: HashMap<Material, Vec<Material>>,
    /// Number of positions in each table, to start big
    /// tables first.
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
        let mut todo = requested.to_vec();
        while let Some(material) = todo.pop() {
            if plan.waiting.contains_key(&material) {
                continue;
            }
            let exits = material.exits();
            plan.waiting.insert(material, exits.len());
            plan.users.entry(material).or_default();
            plan.sizes
                .insert(material, TableIndex::new(material).npositions());
            for exit in exits {
                plan.users.entry(exit).or_default().push(material);
                todo.push(exit);
            }
        }
        plan
    }

    /// The materials whose tables can be built now.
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
    /// threads. Tables are loaded from table files in `dir`
    /// when they exist there, and otherwise solved and then
    /// saved there, as by `build()`. Without `dir` they are
    /// only solved.
    ///
    /// Once a requested table is ready, its worker calls
    /// `check` with a tablebase holding the table and its
    /// exits, so that the table can be verified in parallel
    /// too. As each table is finished, `done` is called on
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
                // Start as many tables as allowed, biggest
                // first: big tables take longest, so they
                // should not be left until the end.
                ready.sort_by_key(|m| plan.sizes[m]);
                while running < jobs && error.is_none() {
                    let Some(material) = ready.pop() else { break };
                    let mut tablebase = finished.subset(&material.exits());
                    let wanted = requested.contains(&material);
                    let results = results.clone();
                    scope.spawn(move || {
                        let work = || {
                            let table = tablebase
                                .obtain(material)
                                .map_err(|e| ErrBuildFile(material, e))?;
                            let table = Arc::new(table);
                            let checked = if wanted {
                                tablebase.tables.insert(material, Arc::clone(&table));
                                let checked = check(&tablebase, material)
                                    .map_err(|e| ErrBuildCheck(material, e))?;
                                Some(checked)
                            } else {
                                None
                            };
                            Ok((table, checked))
                        };
                        // Turn a panic into an error, so that
                        // a result always comes back.
                        let result = panic::catch_unwind(AssertUnwindSafe(work))
                            .unwrap_or_else(|_| Err(ErrBuildPanic(material)));
                        // The receiver outlives every worker.
                        results.send((material, result)).unwrap();
                    });
                    running += 1;
                }
                if running == 0 {
                    break;
                }

                // Wait for a table to finish.
                let (material, result) = receiver.recv().unwrap();
                running -= 1;
                let (table, checked) = match result {
                    Ok(r) => r,
                    Err(e) => {
                        error.get_or_insert(e);
                        continue;
                    }
                };
                done(material, &table, checked);

                // Drop the tables nothing else needs, and
                // see which tables are now ready.
                for exit in material.exits() {
                    let users = plan.users.get_mut(&exit).unwrap();
                    users.retain(|&u| u != material);
                    if users.is_empty() {
                        finished.tables.remove(&exit);
                    }
                }
                let users = &plan.users[&material];
                if !users.is_empty() {
                    finished.tables.insert(material, table);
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
        let requested: Vec<Material> = ["KPk", "KRk", "Kkp"]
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
