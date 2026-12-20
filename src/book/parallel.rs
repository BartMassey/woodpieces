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

impl Pending {
    fn ready(&self, book: &Book) -> bool {
        self.edges
            .iter()
            .all(|e| book.nodes[e.child].initial.is_some())
    }
}

struct Opening {
    root: Id,
    completed: usize,
    pending: Option<Pending>,
}

pub(super) struct Build {
    book: Book,
    openings: Vec<Opening>,
    extension: Option<Vec<Pending>>,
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
            extension: None,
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
        if self.extension.is_some() || opening.pending.is_some() {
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

    /// Freeze the sample before any further scores arrive. For
    /// each position with only leaf children, expand every tied
    /// best move once. Shared continuations need just one job.
    fn extend_best(&mut self) -> Result<()> {
        ensure!(self.extension.is_none(), "extension already started");
        ensure!(
            self.openings.iter().all(|o| o.completed > 0),
            "need complete coverage of the opening replies"
        );
        let book = &mut self.book;
        let mut targets = std::collections::BTreeSet::new();
        for &id in &book.expanded {
            let node = &book.nodes[id];
            if node.value.settled
                || node
                    .moves
                    .iter()
                    .any(|e| !book.nodes[e.child].moves.is_empty())
            {
                continue;
            }
            for e in &node.moves {
                let v = book.nodes[e.child].value;
                if !v.settled && v.cp == node.value.cp {
                    targets.insert(e.child);
                }
            }
        }
        // An interrupted round may already be scoring one of
        // these targets. Finish its original expansion once.
        for p in self.openings.iter().filter_map(|o| o.pending.as_ref()) {
            targets.remove(&p.parent);
        }
        self.extension = Some(
            targets
                .into_iter()
                .map(|parent| Pending {
                    parent,
                    edges: book.children(parent, None),
                })
                .collect(),
        );
        Ok(())
    }

    /// Replaying the same starts and scores reconstructs the
    /// same graph, including expansions still in progress.
    pub(super) fn apply(&mut self, event: Event) -> Result<()> {
        match event {
            Event::ExtendBest => self.extend_best()?,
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
                && p.ready(&self.book)
            {
                let p = opening.pending.take().unwrap();
                self.book.publish(p.parent, p.edges);
                opening.completed += 1;
            }
        }
        if let Some(pending) = &mut self.extension {
            pending.retain_mut(|p| {
                if !p.ready(&self.book) {
                    return true;
                }
                self.book.publish(p.parent, std::mem::take(&mut p.edges));
                false
            });
        }
        Ok(())
    }

    fn completed(&self) -> usize {
        self.book.expanded.len() - 1
    }

    fn coordinate(
        &mut self,
        rounds: usize,
        log: &mut Checkpoint,
        jobs: mpsc::Sender<(Id, Posn)>,
        results: mpsc::Receiver<Result<Event>>,
    ) -> Result<()> {
        ensure!(
            self.extension.is_some()
                || self
                    .openings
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
            self.openings.iter().all(|o| o.pending.is_none())
                && self.extension.as_ref().is_none_or(Vec::is_empty),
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
    extend_best: bool,
) -> Result<()> {
    let eval = book_eval(eval);
    let (mut log, mut build) = Checkpoint::open(out, depth, eval, resume)?;
    ensure!(
        extend_best || build.extension.is_none(),
        "this checkpoint is a fixed extension, use --resume --extend-best"
    );
    if extend_best && build.extension.is_none() {
        build.apply(Event::ExtendBest)?;
        log.record(Event::ExtendBest)?;
    }
    eprintln!(
        "Depth {depth}, {threads} workers, {} saved searches",
        build.searches
    );
    if let Some(pending) = &build.extension {
        eprintln!(
            "{} pending best continuations, {} outstanding searches",
            pending.len(),
            build
                .book
                .nodes
                .iter()
                .filter(|n| n.pos.ply() >= 2 && n.initial.is_none())
                .count()
        );
    } else {
        eprintln!("{rounds} rounds per opening");
    }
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
    report::single(out, &build.book, depth)?;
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

        build(&dir, eval, 2, 1, 2, true, false)?;
        let (log, state) = Checkpoint::open(&dir, 2, eval, true)?;
        assert_eq!(state.searches, 49);
        assert_eq!(state.completed(), 7);
        assert_eq!(state.book.nodes[8].initial, Some(Value::estimate(1234)));
        drop(log);

        let path = dir.join("checkpoint.tsv");
        let saved = fs::read(&path)?;
        build(&dir, eval, 2, 1, 1, true, false)?;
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
    fn extension_freezes_ties_and_finishes_an_interrupted_round_once() {
        let mut b = Build::new();
        assert!(b.apply(Event::ExtendBest).is_err());
        for i in 0..7 {
            let replies = expand(&mut b, i);
            for (k, id) in replies.into_iter().enumerate() {
                let cp = if k < 2 { 0 } else { 1 };
                b.apply(Event::Score(id, Value::estimate(cp), 1)).unwrap();
            }
        }
        // Black has two tied best replies to each White move.
        // One of those fourteen positions is already pending.
        let _ = expand(&mut b, 0);
        b.apply(Event::ExtendBest).unwrap();
        assert_eq!(b.extension.as_ref().unwrap().len(), 13);
        assert!(b.apply(Event::ExtendBest).is_err());
        for id in 57..b.book.nodes.len() {
            if b.book.nodes[id].initial.is_none() {
                score(&mut b, id);
            }
        }
        assert_eq!(b.completed(), 7 + 14);
        for (i, o) in b.openings.iter().enumerate() {
            assert!(b.choice(i).is_none());
            for (k, reply) in b.book.nodes[o.root].moves.iter().enumerate() {
                assert_eq!(b.book.nodes[reply.child].moves.is_empty(), k >= 2);
            }
        }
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
