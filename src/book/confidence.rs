// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Measure how much a book move can lose when frontier
//! estimates change. This is a sensitivity in centipawns,
//! not a probability or a bound on the true search error.

use super::{Book, Id, White};

/// In the first depth-14 run, the 90th percentile of
/// absolute revisions was 20 cp. The extra ply hurt the
/// side to move by about 9 cp on average. Test both isolated
/// mistakes and a common odd-even shift across the graph.
const LEAF_SHIFT: i32 = 20;
const TURN_SHIFT: i32 = 10;

#[derive(Clone, Copy, Default)]
pub(super) struct Estimate {
    /// Shortest path to an unsettled leaf plus its search
    /// depth. Solved positions need no further search.
    pub depth: Option<usize>,
    /// Index into the node's moves. Leaves have no choice.
    pub choice: Option<usize>,
    /// Greatest loss of the chosen move in the trials.
    pub uncertainty: Option<i32>,
}

/// Keep all original best moves eligible until we have seen
/// every trial. Choosing again *within* each trial would
/// assume the player already knew which scores would change.
struct Candidate {
    index: usize,
    child: Id,
    worst: i32,
}

fn sign(book: &Book, id: Id) -> i32 {
    if book.nodes[id].pos.on_move == White {
        1
    } else {
        -1
    }
}

fn trial(book: &Book, values: &mut [i32], choices: &mut [Vec<Candidate>]) {
    // Each position has a single value, even when several
    // continuations reach it through different move orders.
    for &id in &book.expanded {
        let node = &book.nodes[id];
        let side = sign(book, id);
        let best = node
            .moves
            .iter()
            .map(|e| side * values[e.child])
            .max()
            .unwrap();
        values[id] = side * best;
        for c in &mut choices[id] {
            c.worst = c.worst.max(best - side * values[c.child]);
        }
    }
}

pub(super) fn estimate(book: &Book, depth: usize) -> Vec<Estimate> {
    let mut estimates = vec![Estimate::default(); book.nodes.len()];
    let mut choices: Vec<Vec<Candidate>> = book
        .nodes
        .iter()
        .map(|node| {
            node.moves
                .iter()
                .enumerate()
                .filter(|(_, e)| book.nodes[e.child].value.cp == node.value.cp)
                .map(|(index, e)| Candidate {
                    index,
                    child: e.child,
                    worst: 0,
                })
                .collect()
        })
        .collect();
    let mut values: Vec<_> = book.nodes.iter().map(|n| n.value.cp).collect();
    for (id, node) in book.nodes.iter().enumerate() {
        if node.moves.is_empty() && !node.value.settled {
            estimates[id].depth = Some(depth);
            for delta in [-LEAF_SHIFT, LEAF_SHIFT] {
                values[id] = node.value.cp + delta;
                trial(book, &mut values, &mut choices);
            }
            values[id] = node.value.cp;
        }
    }
    for (id, node) in book.nodes.iter().enumerate() {
        if node.moves.is_empty() && !node.value.settled {
            values[id] -= sign(book, id) * TURN_SHIFT;
        }
    }
    trial(book, &mut values, &mut choices);

    for &id in &book.expanded {
        let node = &book.nodes[id];
        if !node.value.settled {
            estimates[id].depth = node
                .moves
                .iter()
                .filter_map(|e| estimates[e.child].depth)
                .min()
                .map(|d| d + 1);
        }
        // Remaining ties retain the book's algebraic order.
        let c = choices[id].iter().min_by_key(|c| c.worst).unwrap();
        estimates[id].choice = Some(c.index);
        estimates[id].uncertainty = Some(c.worst);
    }
    estimates
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{Search, Value};
    use crate::game::Eval;

    #[test]
    fn sensitivity_respects_minimax_and_fixed_choices() {
        let mut book = Book::openings(&mut Search::new(Eval::default(), 2));
        let child = book.nodes[0].moves[0].child;
        let reply = book.nodes[child].moves[0].child;
        for node in &mut book.nodes {
            node.value = Value::estimate(0);
        }
        // Black minimizes. Only a 12 cp improvement on the
        // other replies is needed to catch the leader.
        book.nodes[reply].value = Value::estimate(-12);
        book.back_up();
        let e = estimate(&book, 14);
        assert_eq!(e[0].depth, Some(16));
        assert_eq!(e[child].depth, Some(15));
        assert_eq!(e[reply].depth, Some(14));
        assert_eq!(e[reply].uncertainty, None);
        assert_eq!(e[child].choice, Some(0));
        assert_eq!(e[child].uncertainty, Some(8));
        // A solved reply cannot be overturned by a leaf shift.
        book.nodes[reply].value = Value::win(crate::game::Black);
        book.back_up();
        let e = estimate(&book, 14);
        assert_eq!(e[child].depth, None);
        assert_eq!(e[child].uncertainty, Some(0));
        assert_eq!(e[0].depth, Some(16));
    }
}
