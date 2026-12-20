// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Only the coordinator edits the graph. Each first move can
//! have one expansion underway. Its old score remains visible
//! until every child of the expansion has a score.

use super::checkpoint::{Checkpoint, Event};
use super::{Book, Edge, Id, Policy, Search, book_eval, conspiracy, report};
use crate::game::{Eval, Posn};
use anyhow::{Result, ensure};
use std::path::Path;
use std::sync::{Mutex, mpsc};
use std::time::Instant;

struct Pending {
    parent: Id,
    edges: Vec<Edge>,
}

struct Opening {
    root: Id,
    completed: usize,
    pending: Option<Pending>,
}

pub(super) struct Build {
    book: Book,
    openings: Vec<Opening>,
    searches: usize,
    nodes: usize,
}

impl Build {
    pub(super) fn new() -> Self {
        let mut book = Book::default();
        let root = book.insert(Posn::initial(), None, None);
        let first = book.children(root, None);
        let openings = first
            .iter()
            .map(|e| Opening {
                root: e.child,
                completed: 0,
                pending: None,
            })
            .collect();
        book.publish(root, first);
        Self {
            book,
            openings,
            searches: 0,
            nodes: 0,
        }
    }

    /// Expand the first move immediately. Subsequently the
    /// relative conspiracy costs choose a descendant. If two
    /// openings ask for the same leaf, the second waits for
    /// the first to publish and then chooses again.
    fn choice(&self, index: usize) -> Option<Id> {
        let opening = self.openings.get(index)?;
        if opening.pending.is_some() {
            return None;
        }
        let id = if opening.completed == 0 {
            opening.root
        } else {
            conspiracy::select(&self.book, opening.root, Policy::Relative)?
        };
        self.openings
            .iter()
            .all(|o| o.pending.as_ref().is_none_or(|p| p.parent != id))
            .then_some(id)
    }

    /// Replaying the same starts and scores reconstructs the
    /// same graph, including expansions still in progress.
    pub(super) fn apply(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Expand(index, parent) => {
                ensure!(
                    self.choice(index) == Some(parent),
                    "unexpected expansion {index} {parent}"
                );
                let edges = self.book.children(parent, None);
                self.openings[index].pending = Some(Pending { parent, edges });
            }
            Event::Score(id, value, nodes) => {
                let node = self
                    .book
                    .nodes
                    .get_mut(id)
                    .ok_or_else(|| anyhow::anyhow!("unknown position {id}"))?;
                ensure!(
                    node.pos.ply() >= 2 && node.initial.is_none(),
                    "unexpected score for {id}"
                );
                node.initial = Some(value);
                node.value = value;
                self.searches += 1;
                self.nodes += nodes;
            }
        }
        // A single shared child can complete several openings.
        // A new expansion can also consist entirely of known
        // children and need no worker at all.
        for opening in &mut self.openings {
            if let Some(p) = &opening.pending
                && p.edges
                    .iter()
                    .all(|e| self.book.nodes[e.child].initial.is_some())
            {
                let p = opening.pending.take().unwrap();
                self.book.publish(p.parent, p.edges);
                opening.completed += 1;
            }
        }
        Ok(())
    }

    fn completed(&self) -> usize {
        self.openings.iter().map(|o| o.completed).sum()
    }

    fn coordinate(
        &mut self,
        rounds: usize,
        log: &mut Checkpoint,
        jobs: mpsc::Sender<(Id, Posn)>,
        results: mpsc::Receiver<Result<Event>>,
    ) -> Result<()> {
        ensure!(
            self.openings
                .iter()
                .all(|o| o.completed + usize::from(o.pending.is_some()) <= rounds),
            "requested fewer rounds than the checkpoint already started"
        );
        let start = Instant::now();
        let mut sent = 0;
        let mut outstanding = 0;
        let mut reported = self.completed();
        loop {
            // Start work on every free opening before waiting.
            // Revisit any expansion that finished immediately.
            loop {
                let mut started = false;
                for index in 0..self.openings.len() {
                    if self.openings[index].completed < rounds
                        && let Some(parent) = self.choice(index)
                    {
                        let event = Event::Expand(index, parent);
                        self.apply(event)?;
                        log.record(event)?;
                        started = true;
                    }
                }
                if !started {
                    break;
                }
            }
            // IDs are allocated once, even for transpositions.
            // On resume this also enqueues any unfinished jobs.
            for id in sent..self.book.nodes.len() {
                let node = &self.book.nodes[id];
                if node.pos.ply() < 2 || node.initial.is_some() {
                    continue;
                }
                let pos = &node.pos;
                jobs.send((id, Posn::new(pos.on_move, pos.move_num, &pos.board)))
                    .map_err(|_| anyhow::anyhow!("search workers stopped"))?;
                outstanding += 1;
            }
            sent = self.book.nodes.len();
            if reported != self.completed() {
                reported = self.completed();
                eprintln!(
                    "{reported} expansions, {} searches, {outstanding} queued or running, {:.1}s elapsed",
                    self.searches,
                    start.elapsed().as_secs_f64()
                );
            }
            if outstanding == 0 {
                break;
            }
            let event = results.recv()??;
            outstanding -= 1;
            self.apply(event)?;
            log.record(event)?;
        }
        ensure!(
            self.openings.iter().all(|o| o.pending.is_none()),
            "incomplete expansion"
        );
        Ok(())
    }
}

/// Each thread creates its own player and table on the first
/// job. Only the short dequeue is serialized. No engine data
/// is shared and no worker waits for a whole round to finish.
pub(crate) fn build(
    out: &Path,
    eval: Eval,
    depth: usize,
    rounds: usize,
    threads: usize,
    resume: bool,
) -> Result<()> {
    let eval = book_eval(eval);
    let (mut log, mut build) = Checkpoint::open(out, depth, eval, resume)?;
    eprintln!(
        "Depth {depth}, {rounds} rounds, {threads} workers, {} saved searches",
        build.searches
    );
    let (send_job, jobs) = mpsc::channel::<(Id, Posn)>();
    let jobs = Mutex::new(jobs);
    std::thread::scope(|scope| -> Result<()> {
        let (results, receive) = mpsc::channel();
        for _ in 0..threads {
            let jobs = &jobs;
            let results = results.clone();
            scope.spawn(move || {
                // A lost job would otherwise leave the coordinator
                // waiting forever for a score that cannot arrive.
                let run = std::panic::catch_unwind(|| {
                    let mut worker = None;
                    loop {
                        let job = jobs.lock().unwrap().recv();
                        let Ok((id, mut pos)) = job else { break };
                        let search = worker.get_or_insert_with(|| Search::new(eval, depth));
                        let before = search.nodes();
                        let score = search.evaluate(&mut pos);
                        let event = Event::Score(id, score, search.nodes() - before);
                        if results.send(Ok(event)).is_err() {
                            break;
                        }
                    }
                });
                if run.is_err() {
                    let _ = results.send(Err(anyhow::anyhow!("search worker panicked")));
                }
            });
        }
        drop(results);
        build.coordinate(rounds, &mut log, send_job, receive)
    })?;
    report::single(out, &build.book)?;
    println!(
        "{} expansions, {} positions, {} searches, {} search nodes",
        build.completed(),
        build.book.nodes.len(),
        build.searches,
        build.nodes
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Value;
    use std::fs;

    fn expand(build: &mut Build, index: usize) -> Vec<Id> {
        let parent = build.choice(index).unwrap();
        build.apply(Event::Expand(index, parent)).unwrap();
        let pending = build.openings[index].pending.as_ref().unwrap();
        pending.edges.iter().map(|edge| edge.child).collect()
    }

    fn score(build: &mut Build, id: Id) {
        build
            .apply(Event::Score(id, Value::estimate(0), 1))
            .unwrap();
    }

    #[test]
    fn workers_resume_only_the_unfinished_replies() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("book-workers-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let eval = book_eval(Eval::default());
        // Simulate a stop after one reply. A distinctive score
        // lets us check that replay kept the saved result.
        let (mut log, _) = Checkpoint::open(&dir, 2, eval, false)?;
        log.record(Event::Expand(0, 1))?;
        log.record(Event::Score(8, Value::estimate(1234), 10))?;
        drop(log);

        build(&dir, eval, 2, 1, 2, true)?;
        let (log, state) = Checkpoint::open(&dir, 2, eval, true)?;
        assert_eq!(state.searches, 49);
        assert_eq!(state.completed(), 7);
        assert_eq!(state.book.nodes[8].initial, Some(Value::estimate(1234)));
        drop(log);

        let path = dir.join("checkpoint.tsv");
        let saved = fs::read(&path)?;
        build(&dir, eval, 2, 1, 1, true)?;
        assert_eq!(fs::read(path)?, saved);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn openings_progress_independently_and_only_publish_complete_scores() {
        let mut build = Build::new();
        let children: Vec<_> = (0..7).map(|i| expand(&mut build, i)).collect();
        assert_eq!(build.book.nodes.len(), 1 + 7 + 49);
        assert_eq!(build.searches, 0);
        let root = build.openings[3].root;
        for &id in children[3][1..].iter().rev() {
            score(&mut build, id);
        }
        assert!(build.book.nodes[root].moves.is_empty());
        assert!(build.choice(3).is_none());
        score(&mut build, children[3][0]);
        assert_eq!(build.book.nodes[root].moves.len(), 7);
        assert_eq!(build.completed(), 1);
        assert!(build.choice(3).is_some());
        assert!(build.choice(2).is_none());
        assert_eq!(build.searches, 7);
        assert!(build.apply(Event::Score(root, Value::DRAW, 1)).is_err());
    }

    #[test]
    fn one_result_can_finish_two_expansions() {
        let mut build = Build::new();
        // With tied scores both openings choose a5-a4. The
        // other pawn push then reaches the same position.
        for i in [0, 6] {
            for id in expand(&mut build, i) {
                score(&mut build, id);
            }
        }
        let a = expand(&mut build, 0);
        let e = expand(&mut build, 6);
        let shared: Vec<_> = a.iter().filter(|id| e.contains(id)).copied().collect();
        assert_eq!(shared.len(), 1);
        for id in a.into_iter().chain(e).filter(|id| !shared.contains(id)) {
            score(&mut build, id);
        }
        assert_eq!(build.completed(), 2);
        score(&mut build, shared[0]);
        assert_eq!(build.completed(), 4);
        assert!(
            build
                .apply(Event::Score(shared[0], Value::DRAW, 1))
                .is_err()
        );
    }
}
