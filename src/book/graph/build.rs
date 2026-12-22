// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Small, serial pilot. Use a fresh 96 MiB table for each
//! comparison, and keep the search graph private to this run.

use super::*;
use crate::book::{Book, Value, book_eval, report};
use std::io::{Result, Write};
use std::path::Path;

const SLOTS: usize = 1 << 22;

pub(crate) fn run(out: &Path, eval: Eval, depth: usize, rounds: usize) -> Result<()> {
    let eval = book_eval(eval);
    let mut g = Graph::default();
    let root = g.intern(&Posn::initial());
    let (control, base) = search::<false>(&mut g, root, eval, depth, SLOTS);
    let (seed, elapsed) = search::<true>(&mut g, root, eval, depth, SLOTS);
    assert_eq!(control, seed);
    for step in &seed {
        println!(
            "D{} {} {} {} nodes",
            step.depth,
            step.mv.as_ref().unwrap(),
            step.score,
            step.nodes
        );
    }
    println!(
        "Search only {base:?}, with recording {elapsed:?}, {} positions",
        g.nodes.len()
    );
    let searched = seed.last().unwrap().nodes;
    g.check(searched);
    g.report(&out.join("seed.tsv"))?;
    if rounds > 0 {
        grow(&mut g, out, eval, depth, rounds, searched)?;
    }
    Ok(())
}

/// A whole ply of priority for a recent change of best move.
/// Even tied moves can change order, so this is only a hint.
/// Require two exact horizons. A cutoff move alone says little.
impl Record {
    fn exact_move(&self, depth: usize) -> Option<u16> {
        self.history
            .iter()
            .find(|e| e.depth == depth && e.bounds.exact().is_some())?
            .witness
    }

    fn changed(&self, horizon: usize) -> bool {
        matches!((self.exact_move(horizon-1), self.exact_move(horizon)),
            (Some(a), Some(b)) if a != b)
    }
}

// Measured at D8. This is a scheduling cost, never a score
// adjustment. Without a charge per ply, following the current
// best line always costs zero and sidelines can starve.
const PLY_COST: usize = 8;

/// Cheapest route through the published graph. Loss is relative
/// to the best move at that decision, for either color. A tie
/// favors the earlier position, then the earlier insertion.
fn select(book: &Book, graph: &Graph, horizon: usize) -> Option<(usize, Id)> {
    if book.expanded.is_empty() {
        return Some((0, 0));
    }
    let mut cost = vec![usize::MAX; book.nodes.len()];
    cost[0] = 0;
    for &id in book.expanded.iter().rev() {
        let n = &book.nodes[id];
        for edge in &n.moves {
            let loss = n.value.cp.abs_diff(book.nodes[edge.child].value.cp) as usize;
            let candidate = cost[id] + loss + PLY_COST;
            cost[edge.child] = cost[edge.child].min(candidate);
        }
    }
    // Give each opening a complete set of replies before
    // letting the policy choose among the continuations.
    if let Some(edge) = book.nodes[0]
        .moves
        .iter()
        .find(|e| book.nodes[e.child].moves.is_empty() && !book.nodes[e.child].value.settled)
    {
        return Some((cost[edge.child], edge.child));
    }
    book.nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.moves.is_empty() && !n.value.settled && n.pos.ply() < 16)
        .map(|(id, n)| {
            // Apply the bonus once at the frontier. Applying it
            // on every edge would subsidize entire lines.
            let key = (n.pos.board.clone(), n.pos.ply());
            let node = &graph.nodes[graph.index[&key]];
            let bonus = if node.changed(horizon) { PLY_COST } else { 0 };
            (cost[id] - bonus, n.pos.ply(), id)
        })
        .min()
        .map(|(cost, _, id)| (cost, id))
}

fn value(v: PosnValue) -> Value {
    match v {
        Win(_) => Value::win(White),
        Loss(_) => Value::win(Black),
        Playing(cp) => Value::estimate(cp.into()),
        Draw => Value::estimate(0),
    }
}

/// D8 at a decision means D7 after each possible move. Complete
/// that comparison before publishing. An older transposition may
/// already have a deeper book estimate, which we keep separate.
fn grow(
    g: &mut Graph,
    out: &Path,
    eval: Eval,
    depth: usize,
    rounds: usize,
    mut searched: usize,
) -> Result<()> {
    let mut book = Book::default();
    book.insert(Posn::initial(), None, None);
    let mut log = std::fs::File::create(out.join("expansions.tsv"))?;
    writeln!(
        log,
        "id\tply\tcost\tbefore\tdirect\tbacked\treused\tfilled\troot_move\troot_value\tpositions\tsearched\tprior_exact\truled_out_5cp\tdirect_nodes\tchanged\tprevious_loss_cp"
    )?;
    for _ in 0..rounds {
        let Some((cost, id)) = select(&book, g, depth - 1) else {
            break;
        };
        let node = &book.nodes[id];
        let parent = g.intern(&node.pos);
        let ply = node.pos.ply();
        // Take the snapshot before the new search can change it.
        let previous = g.nodes[parent].exact_move(depth - 1);
        let changed = g.nodes[parent].changed(depth - 1);
        let before = node.initial.map(|v| v.to_string()).unwrap_or_default();
        // How much of this comparison did earlier jobs supply?
        let prior = if id == 0 {
            0
        } else {
            g.nodes[parent]
                .links
                .iter()
                .filter(|l| match l.target {
                    Target::Child(cid) => g.nodes[cid].at(depth - 1).exact().is_some(),
                    Target::End(_) => false,
                })
                .count()
        };
        let (direct, direct_nodes) = if id == 0 {
            (g.nodes[parent].at(depth).exact().unwrap(), searched)
        } else {
            let (steps, _) = search::<true>(g, parent, eval, depth, SLOTS);
            let last = steps.last().unwrap();
            searched += last.nodes;
            (last.score, last.nodes)
        };
        let side = node.pos.on_move;
        let mut ruled_out = 0;
        let mut pos = Posn::new(node.pos.on_move, node.pos.move_num, &node.pos.board);
        let edges = book.children(id, None);
        let mut scores = Vec::new();
        let mut filled = 0;
        let mut reused = 0;
        for edge in &edges {
            let child = &mut book.nodes[edge.child];
            let (end, u) = pos.make_move(&edge.mv);
            let target = g.link(parent, &edge.mv, &pos, end);
            let v = match target {
                Target::End(e) => white(pos.on_move.opponent(), e.value(), Exact).0,
                Target::Child(cid) => {
                    let bounds = g.nodes[cid].at(depth - 1);
                    if let Some(v) = bounds.exact() {
                        reused += 1;
                        v
                    } else {
                        // Count alternatives already known to be
                        // outside a 5 cp tie. Still score them to
                        // get a baseline for a selective policy.
                        let optimistic = if side == White { bounds.hi } else { bounds.lo };
                        if let (Playing(best), Some(Playing(v))) = (direct, optimistic) {
                            let margin = i32::from(best) - i32::from(v);
                            let loss = if side == White { margin } else { -margin };
                            if loss > 5 {
                                ruled_out += 1;
                            }
                        }
                        filled += 1;
                        let (steps, _) = search::<true>(g, cid, eval, depth - 1, SLOTS);
                        let last = steps.last().unwrap();
                        searched += last.nodes;
                        last.score
                    }
                }
            };
            pos.unmake_move(&edge.mv, &u);
            scores.push(value(v).cp);
            if child.initial.is_none() {
                child.initial = Some(value(v));
                child.value = value(v);
            }
        }
        let best = if side == White {
            scores.iter().max()
        } else {
            scores.iter().min()
        };
        assert_eq!(best, Some(&value(direct).cp));
        // Compare the earlier move and its replacement at the
        // same horizon, before any mixed-depth book backup.
        let loss = edges
            .iter()
            .zip(&scores)
            .find(|(edge, _)| Some(edge.mv.algebraic_key()) == previous)
            .map(|(_, score)| score.abs_diff(value(direct).cp).to_string())
            .unwrap_or_default();
        book.publish(id, edges);
        writeln!(
            log,
            "{id}\t{ply}\t{cost}\t{before}\t{}\t{}\t{reused}\t{filled}\t{}\t{}\t{}\t{searched}\t{prior}\t{ruled_out}\t{direct_nodes}\t{changed}\t{loss}",
            value(direct),
            book.nodes[id].value,
            book.best(0).mv,
            book.nodes[0].value,
            g.nodes.len()
        )?;
    }
    println!(
        "{} decisions, {} book positions, {} recorded positions, {searched} search nodes",
        book.expanded.len(),
        book.nodes.len(),
        g.nodes.len()
    );
    g.check(searched);
    g.report(&out.join("grown.tsv"))?;
    g.choices(&out.join("choices.tsv"), depth.saturating_sub(2).max(2))?;
    report::single(out, &book, depth - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_needs_two_exact_moves() {
        let mut graph = Graph::default();
        let root = graph.intern(&Posn::initial());
        let n = &mut graph.nodes[root];
        let score = Some(Playing(5));
        let evidence = Evidence {
            depth: 6,
            bounds: Interval {
                lo: score,
                hi: score,
            },
            witness: Some(1),
        };
        n.history.push(evidence);
        assert!(!n.changed(7));
        let evidence = Evidence {
            depth: 7,
            bounds: Interval {
                lo: score,
                hi: None,
            },
            witness: Some(2),
        };
        n.history.push(evidence);
        assert!(!n.changed(7));
        n.history[1].bounds.hi = score;
        assert!(n.changed(7));
        n.history[1].witness = Some(1);
        assert!(!n.changed(7));
    }
}
