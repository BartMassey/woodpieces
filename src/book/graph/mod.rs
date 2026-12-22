// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Experimental search recorder. The transposition table is
//! free to evict entries. The graph remembers how we reached
//! them and what we learned at each horizon.

mod build;
mod check;

use super::Id;
use crate::game::*;
pub(crate) use build::run;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Scores and bounds in the graph always favor White.
/// A missing endpoint means the search has no such bound.
#[derive(Clone, Copy, Debug, Default)]
struct Interval {
    lo: Option<PosnValue>,
    hi: Option<PosnValue>,
}

impl Interval {
    fn add(&mut self, score: PosnValue, bound: Bound) {
        if bound != Upper {
            self.lo = Some(self.lo.map_or(score, |old| old.max(score)));
        }
        if bound != Lower {
            self.hi = Some(self.hi.map_or(score, |old| old.min(score)));
        }
        if let (Some(lo), Some(hi)) = (self.lo, self.hi) {
            assert!(lo <= hi, "inconsistent bounds {lo} and {hi}");
            if matches!((lo, hi), (Draw, Playing(0)) | (Playing(0), Draw)) {
                self.lo = Some(Playing(0));
                self.hi = self.lo;
            }
        }
    }

    fn exact(self) -> Option<PosnValue> {
        self.lo.filter(|_| self.lo == self.hi)
    }
}

fn white(side: Color, v: PosnValue, bound: Bound) -> (PosnValue, Bound) {
    if side == White {
        (v, bound)
    } else {
        (
            v.negate(),
            match bound {
                Upper => Lower,
                Lower => Upper,
                Exact => Exact,
            },
        )
    }
}

struct Evidence {
    depth: usize,
    bounds: Interval,
    // A cutoff move can witness just one side of an interval.
    // It is never by itself a book recommendation.
    witness: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Child(Id),
    End(GameEnd),
}

struct Link {
    mv: Move,
    target: Target,
}

struct Record {
    pos: Posn,
    parents: Vec<Id>,
    links: Vec<Link>,
    history: Vec<Evidence>,
    first: Option<(usize, PosnValue, Bound)>,
    legal: Option<usize>,
    visits: usize,
    tried: usize,
    leaves: usize,
    cuts: usize,
    narrowed: usize,
}

impl Record {
    fn at(&self, depth: usize) -> Interval {
        self.history
            .iter()
            .find(|e| e.depth == depth)
            .map(|e| e.bounds)
            .unwrap_or_default()
    }
}

#[derive(Default)]
struct Graph {
    // Absolute ply includes the side to move. HashMap compares
    // the entire key even if two hashes collide.
    index: HashMap<(Board, usize), Id>,
    nodes: Vec<Record>,
    stack: Vec<Id>,
    best: Vec<Option<u16>>,
}

impl Graph {
    fn intern(&mut self, pos: &Posn) -> Id {
        let key = (pos.board.clone(), pos.ply());
        *self.index.entry(key).or_insert_with(|| {
            let id = self.nodes.len();
            self.nodes.push(Record {
                pos: Posn::new(pos.on_move, pos.move_num, &pos.board),
                parents: Vec::new(),
                links: Vec::new(),
                history: Vec::new(),
                first: None,
                legal: None,
                visits: 0,
                tried: 0,
                leaves: 0,
                cuts: 0,
                narrowed: 0,
            });
            id
        })
    }

    fn link(&mut self, parent: Id, mv: &Move, pos: &Posn, end: Option<GameEnd>) -> Target {
        let target = match end {
            Some(result) => Target::End(result),
            None => Target::Child(self.intern(pos)),
        };
        let links = &mut self.nodes[parent].links;
        if let Some(prev) = links.iter().find(|l| l.mv == *mv) {
            assert_eq!(prev.target, target);
        } else {
            links.push(Link {
                mv: mv.to_owned(),
                target,
            });
            if let Target::Child(id) = target {
                self.nodes[id].parents.push(parent);
            }
        }
        target
    }

    fn enter(&mut self, id: Id) {
        let ply = self.nodes[id].pos.ply();
        self.stack.resize(ply + 1, 0);
        self.stack[ply] = id;
        self.best.resize(ply + 1, None);
        self.best[ply] = None;
        self.nodes[id].visits += 1;
    }

    fn observe(&mut self, pos: &Posn, depth: usize, event: SearchEvent) {
        use SearchEvent::*;
        let ply = pos.ply();
        if let Played(mv, end) = event {
            let parent = self.stack[ply - 1];
            self.nodes[parent].tried += 1;
            if depth == 1 && end.is_none() {
                self.nodes[parent].leaves += 1;
            } else if let Target::Child(child) = self.link(parent, mv, pos, end) {
                self.enter(child);
            }
            return;
        }
        let node = &mut self.nodes[self.stack[ply]];
        match event {
            Played(..) => unreachable!(),
            Generated(n) => {
                assert_eq!(*node.legal.get_or_insert(n), n);
            }
            // Each job starts with an empty table. Its earlier
            // observation is already here, even after eviction.
            Probe(hit) => {
                assert!(node.history.iter().any(|e| e.depth == depth));
                match hit {
                    crate::ttable::Probe::Cutoff(_) => node.cuts += 1,
                    crate::ttable::Probe::Window(..) => node.narrowed += 1,
                }
            }
            Improved(mv) => self.best[ply] = Some(mv.algebraic_key()),
            Scored(v, b) => {
                let (value, bound) = white(pos.on_move, v, b);
                node.first.get_or_insert((depth, value, bound));
                let history = &mut node.history;
                let i = history
                    .iter()
                    .position(|e| e.depth == depth)
                    .unwrap_or_else(|| {
                        history.push(Evidence {
                            depth,
                            bounds: Interval::default(),
                            witness: None,
                        });
                        history.len() - 1
                    });
                let e = &mut history[i];
                e.bounds.add(value, bound);
                let endpoint = if pos.on_move == White {
                    e.bounds.lo
                } else {
                    e.bounds.hi
                };
                if b != Upper && endpoint == Some(value) {
                    e.witness = self.best[ply];
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
struct Step {
    depth: usize,
    mv: Option<Move>,
    score: PosnValue,
    nodes: usize,
    conflicts: usize,
}

/// Use the engine's full-window iteration with a cold table
/// per job. Preserve the previous move and killers across
/// depths. Instantiate the control with a no-op observer.
fn search<const RECORD: bool>(
    graph: &mut Graph,
    id: Id,
    eval: Eval,
    limit: usize,
    slots: usize,
) -> (Vec<Step>, Duration) {
    let root = &graph.nodes[id].pos;
    let mut pos = Posn::new(root.on_move, root.move_num, &root.board);
    let mut player = NegamaxPlayer::new(
        1,
        true,
        pos.on_move,
        Some(Box::new(TTable::with_capacity(slots))),
    )
    .with_eval(eval);
    let mut killers = Vec::new();
    let mut steps: Vec<Step> = Vec::new();
    let start = Instant::now();
    for depth in 1..=limit {
        player.search_depth = depth;
        if RECORD {
            graph.enter(id);
        }
        let prev = steps.last().and_then(|s| s.mv.as_ref());
        let result = player.observe_iteration(
            &mut pos,
            depth,
            (Loss(0), Win(0)),
            &mut killers,
            prev,
            &mut |p, d, event| {
                if RECORD {
                    graph.observe(p, d, event)
                }
            },
        );
        let NegamaxMove(mv, v) = result else {
            unreachable!()
        };
        let conflicts = player.ttable.as_ref().unwrap().conflicts();
        assert_eq!(conflicts, 0);
        steps.push(Step {
            depth,
            mv,
            score: white(pos.on_move, v, Exact).0,
            nodes: player.nodes_searched,
            conflicts,
        });
        if RECORD && depth > 1 && graph.nodes[id].legal != Some(0) {
            assert_eq!(
                graph.backup(&graph.nodes[id], depth).exact(),
                Some(steps.last().unwrap().score)
            );
        }
        if v.terminal() {
            break;
        }
    }
    let elapsed = start.elapsed();
    assert!(pos == graph.nodes[id].pos);
    (steps, elapsed)
}
