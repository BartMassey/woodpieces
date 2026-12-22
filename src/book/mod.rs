// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! A book is a graph of positions. Every edge advances one
//! ply, so even reversible moves cannot introduce cycles.
//! The engine only evaluates positions. The book decides
//! which ones deserve more work.

mod checkpoint;
mod confidence;
mod conspiracy;
pub(super) mod graph;
mod parallel;
mod report;

pub(super) use parallel::build;

use crate::game::*;
use conspiracy::Policy;
use std::collections::HashMap;
use std::path::Path;

type Id = usize;

/// Book values are always from White's point of view.
/// Wins and losses outrank any heuristic centipawn score.
/// Distance to a win is deliberately ignored in this book.
const WIN: i32 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Value {
    cp: i32,
    settled: bool,
}

impl Value {
    fn estimate(cp: i32) -> Self {
        Self { cp, settled: false }
    }

    fn win(side: Color) -> Self {
        Self {
            cp: if side == White { WIN } else { -WIN },
            settled: true,
        }
    }

    const DRAW: Self = Self {
        cp: 0,
        settled: true,
    };
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.cp {
            WIN => write!(f, "W"),
            x if x == -WIN => write!(f, "B"),
            _ if self.settled => write!(f, "D"),
            x => write!(f, "{x:+}"),
        }
    }
}

/// A worker owns the player for its entire lifetime. Both
/// colors can use the same table because the key includes
/// the side to move. Scores in the table are relative to it.
struct Search {
    player: NegamaxPlayer,
    depth: usize,
}

fn book_eval(mut eval: Eval) -> Eval {
    eval.deterministic = true;
    eval.without_pruning()
}

impl Search {
    fn new(eval: Eval, depth: usize) -> Self {
        let player = NegamaxPlayer::new(1, true, White, TTable::boxed()).with_eval(book_eval(eval));
        Self { player, depth }
    }

    fn nodes(&self) -> usize {
        self.player.nodes_searched
    }

    fn evaluate(&mut self, pos: &mut Posn) -> Value {
        let side = pos.on_move;
        self.player.color = side;
        let score = match self.player.deepen(pos, self.depth) {
            NextMove(_, Some(v)) | GameOver(v) => v,
            NextMove(_, None) => unreachable!("fixed-depth search always scores its move"),
        };
        match score {
            Win(_) => Value::win(side),
            Loss(_) => Value::win(side.opponent()),
            // Search can tie a draw with a heuristic zero.
            // Conservatively leave that position expandable.
            Draw => Value::estimate(0),
            Playing(v) => Value::estimate(if side == White {
                i32::from(v)
            } else {
                -i32::from(v)
            }),
        }
    }
}

struct Edge {
    mv: Move,
    child: Id,
}

struct Node {
    pos: Posn,
    // Absent until scored, or permanently for the start and
    // first moves whose values come entirely from replies.
    initial: Option<Value>,
    value: Value,
    moves: Vec<Edge>,
}

#[derive(Default)]
struct Book {
    nodes: Vec<Node>,
    // The move limit makes the same board at different
    // plies distinct. Equality also checks the full board.
    ids: HashMap<(Board, Color, usize), Id>,
    // Only internal nodes need updating after expansion.
    expanded: Vec<Id>,
}

impl Book {
    fn insert(&mut self, mut pos: Posn, end: Option<GameEnd>, search: Option<&mut Search>) -> Id {
        let key = (pos.board.clone(), pos.on_move, pos.move_num);
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let initial = match end {
            Some(GameEnd::KingCapture) => Some(Value::win(pos.on_move.opponent())),
            Some(GameEnd::MoveLimit) => Some(Value::DRAW),
            None => search.map(|s| s.evaluate(&mut pos)),
        };
        let id = self.nodes.len();
        self.ids.insert(key, id);
        self.nodes.push(Node {
            pos,
            initial,
            // Unscored children remain disconnected until the
            // entire expansion can be backed up.
            value: initial.unwrap_or(Value::estimate(0)),
            moves: Vec::new(),
        });
        id
    }

    /// Allocate all children in algebraic order. In a parallel
    /// build their edges stay private to the pending expansion.
    fn children(&mut self, id: Id, mut search: Option<&mut Search>) -> Vec<Edge> {
        let node = &self.nodes[id];
        assert!(node.moves.is_empty());
        let mut moves = node.pos.movegen();
        moves.sort_by_key(Move::algebraic_key);
        assert!(!moves.is_empty());
        let mut edges = Vec::with_capacity(moves.len());
        for mv in moves {
            let parent = &self.nodes[id].pos;
            let mut child = Posn::new(parent.on_move, parent.move_num, &parent.board);
            let (end, _) = child.make_move(&mv);
            let child = self.insert(child, end, search.as_deref_mut());
            edges.push(Edge { mv, child });
        }
        edges
    }

    fn expand(&mut self, id: Id, search: &mut Search) {
        let edges = self.children(id, Some(search));
        self.publish(id, edges);
    }

    fn publish(&mut self, id: Id, edges: Vec<Edge>) {
        self.nodes[id].moves = edges;
        self.expanded.push(id);
        self.expanded
            .sort_unstable_by_key(|&i| std::cmp::Reverse(self.nodes[i].pos.ply()));
        self.back_up();
    }

    /// A shared node may have several parents. Visit every
    /// parent after all of its children, regardless of the
    /// order in which they entered the book.
    fn back_up(&mut self) {
        for &id in &self.expanded {
            let node = &self.nodes[id];
            // The start has no backed-up score until every
            // first move has its complete set of replies.
            if id == 0
                && node.moves.iter().any(|edge| {
                    let child = &self.nodes[edge.child];
                    child.initial.is_none() && child.moves.is_empty()
                })
            {
                continue;
            }
            let mut value = self.nodes[self.best(id).child].value;
            // One winning move settles a win. For a draw or a
            // loss we require all alternatives to be settled.
            value.settled = value == Value::win(node.pos.on_move)
                || node.moves.iter().all(|e| self.nodes[e.child].value.settled);
            self.nodes[id].value = value;
        }
    }

    fn best(&self, id: Id) -> &Edge {
        let node = &self.nodes[id];
        let sign = if node.pos.on_move == White { -1 } else { 1 };
        node.moves
            .iter()
            .min_by_key(|e| sign * self.nodes[e.child].value.cp)
            .unwrap()
    }

    /// Give all comparisons the same complete first two
    /// plies, including replies to an inferior opening.
    fn openings(search: &mut Search) -> Self {
        let mut book = Self::default();
        let start = book.insert(Posn::initial(), None, Some(search));
        book.expand(start, search);
        for i in 0..book.nodes[start].moves.len() {
            book.expand(book.nodes[start].moves[i].child, search);
        }
        book
    }

    fn discover(policy: Policy, search: &mut Search, rounds: usize) -> Self {
        let mut book = Self::openings(search);
        let roots: Vec<_> = book.nodes[0].moves.iter().map(|e| e.child).collect();
        // Each first move gets its own turn, even if it
        // looks inferior to the current favorite.
        for _ in 1..rounds {
            for &root in &roots {
                if let Some(id) = conspiracy::select(&book, root, policy) {
                    book.expand(id, search);
                }
            }
        }
        book
    }

    /// Freeze the graph and replace only the frontier scores.
    fn verify(&mut self, search: &mut Search) {
        for node in &mut self.nodes {
            if node.moves.is_empty() && !node.value.settled {
                node.value = search.evaluate(&mut node.pos);
            }
        }
        self.back_up();
    }
}

/// Use the same independent checks on every opening and
/// reply, regardless of which lines either policy explores.
pub(super) fn compare(
    out: &Path,
    eval: Eval,
    depth: usize,
    rounds: usize,
    verify: usize,
    reference: usize,
) -> std::io::Result<()> {
    let replies = Book::openings(&mut Search::new(eval, reference));
    println!(
        "Discovery depth {depth}, {rounds} rounds, verification depth {verify}, reply reference depth {reference}"
    );
    for policy in [Policy::Absolute, Policy::Relative] {
        let name = policy.name();
        let mut shallow = Search::new(eval, depth);
        let mut book = Book::discover(policy, &mut shallow, rounds);
        let before: Vec<_> = book.nodes.iter().map(|n| n.value).collect();
        // Release the discovery table before allocating another.
        let discovery_nodes = shallow.nodes();
        drop(shallow);
        let mut deep = Search::new(eval, verify);
        book.verify(&mut deep);
        report::write(out, name, &book, &before, &replies)?;
        println!(
            "{name}: {} expansions, {} positions, {} discovery nodes, {} verification nodes",
            book.expanded.len() - 1,
            book.nodes.len(),
            discovery_nodes,
            deep.nodes()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(moves: &str) -> Posn {
        let mut pos = Posn::initial();
        for text in moves.split_whitespace() {
            let mv = pos.parse_move(text).unwrap();
            assert!(pos.make_move(&mv).0.is_none());
        }
        pos
    }

    #[test]
    fn transpositions_share_analysis_but_not_different_clocks() {
        let mut book = Book::default();
        let mut search = Search::new(Eval::default(), 2);
        let first = position("a2-a3 a5-a4 e2-e3 e5-e4");
        let second = position("e2-e3 e5-e4 a2-a3 a5-a4");
        let later = Posn::new(White, 5, &first.board);
        let id = book.insert(first, None, Some(&mut search));
        let nodes = search.nodes();
        assert_eq!(book.insert(second, None, Some(&mut search)), id);
        assert_eq!(search.nodes(), nodes);
        assert_ne!(book.insert(later, None, Some(&mut search)), id);
    }

    #[test]
    fn black_minimizes_and_white_maximizes() {
        let mut book = Book::openings(&mut Search::new(Eval::default(), 2));
        let first = book.nodes[0].moves[0].child;
        for node in &mut book.nodes {
            node.value = Value::estimate(-15);
        }
        let replies: Vec<_> = book.nodes[first].moves.iter().map(|e| e.child).collect();
        for &reply in &replies {
            book.nodes[reply].value = Value::estimate(50);
        }
        book.nodes[replies[0]].value = Value::estimate(10);
        book.back_up();
        assert_eq!(book.nodes[0].value, Value::estimate(10));
        book.nodes[replies[0]].value = Value::win(Black);
        book.back_up();
        assert_eq!(book.nodes[first].value, Value::win(Black));
        assert_eq!(book.nodes[0].value, Value::estimate(-15));
        assert_eq!(conspiracy::select(&book, first, Policy::Relative), None);
    }

    #[test]
    fn terminal_moves_and_estimated_zero_are_distinct() {
        let mut book = Book::default();
        let mut search = Search::new(Eval::default(), 2);
        let last = Posn::new(Black, 40, &Posn::initial().board);
        let id = book.insert(last, None, Some(&mut search));
        book.expand(id, &mut search);
        assert_eq!(book.nodes[id].value, Value::DRAW);
        let child = book.nodes[id].moves[0].child;
        book.nodes[child].value = Value::estimate(0);
        book.back_up();
        assert_eq!(book.nodes[id].value, Value::estimate(0));
    }

    #[test]
    fn both_policies_cover_all_replies_and_freeze_the_graph() {
        for policy in [Policy::Absolute, Policy::Relative] {
            let mut book = Book::discover(policy, &mut Search::new(Eval::default(), 2), 3);
            assert_eq!(book.expanded.len(), 1 + 7 * 3);
            assert_eq!(book.nodes[0].moves.len(), 7);
            for first in &book.nodes[0].moves {
                assert_eq!(book.nodes[first.child].moves.len(), 7);
            }
            let size = book.nodes.len();
            book.verify(&mut Search::new(Eval::default(), 3));
            assert_eq!(book.nodes.len(), size);
            for &id in &book.expanded {
                let node = &book.nodes[id];
                assert_eq!(node.moves.len(), node.pos.movegen().len());
                assert_eq!(node.value.cp, book.nodes[book.best(id).child].value.cp);
            }
        }
    }
}
