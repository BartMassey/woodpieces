// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Independent checks on recorded positions and bounds.

use super::*;
use std::io::{Result, Write};
use std::path::Path;

fn lift(v: PosnValue) -> PosnValue {
    match v {
        Win(n) => Win(n + 1),
        Loss(n) => Loss(n + 1),
        v => v,
    }
}

impl Graph {
    /// Reconstruct one horizon from child observations. A missing
    /// alternative can raise White's maximum without limit (or
    /// lower Black's minimum), but cannot weaken a known move.
    pub(super) fn backup(&self, node: &Record, depth: usize) -> Interval {
        assert!(depth > 1);
        let maximize = node.pos.on_move == White;
        let mut complete = node.legal == Some(node.links.len());
        let mut result = Interval::default();
        for link in &node.links {
            let bounds = match link.target {
                Target::Child(id) => self.nodes[id].at(depth - 1),
                Target::End(end) => {
                    let value = Some(white(node.pos.on_move, end.value(), Exact).0);
                    Interval {
                        lo: value,
                        hi: value,
                    }
                }
            };
            let choose = |a: PosnValue, b: PosnValue| if maximize { a.max(b) } else { a.min(b) };
            complete &= if maximize {
                bounds.hi.is_some()
            } else {
                bounds.lo.is_some()
            };
            for (out, v) in [(&mut result.lo, bounds.lo), (&mut result.hi, bounds.hi)] {
                if let Some(v) = v.map(lift) {
                    *out = Some(out.map_or(v, |old| choose(old, v)));
                }
            }
        }
        if !complete {
            if maximize {
                result.hi = None;
            } else {
                result.lo = None;
            }
        }
        result
    }

    /// Could we use this node directly, without scoring each
    /// inferior alternative exactly? Require a matching direct
    /// score, an independently sufficient set of child bounds
    /// and a move attaining that score, all at one horizon.
    fn choice<'a>(&self, node: &'a Record, minimum: usize) -> Option<(usize, PosnValue, &'a Link)> {
        if node.legal != Some(node.links.len()) {
            return None;
        }
        node.history
            .iter()
            .filter(|e| e.depth >= minimum)
            .filter_map(|e| {
                let v = e.bounds.exact()?;
                if self.backup(node, e.depth).exact() != Some(v) {
                    return None;
                }
                let link = node
                    .links
                    .iter()
                    .filter(|l| {
                        let child = match l.target {
                            Target::Child(id) => self.nodes[id].at(e.depth - 1).exact(),
                            Target::End(end) => Some(white(node.pos.on_move, end.value(), Exact).0),
                        };
                        child.map(lift) == Some(v)
                    })
                    .min_by_key(|l| l.mv.algebraic_key())?;
                Some((e.depth, v, link))
            })
            .max_by_key(|(d, _, _)| *d)
    }

    /// A separate coverage diagnostic. These direct choices
    /// never enter the mixed-depth book or change scheduling.
    pub(super) fn choices(&self, path: &Path, minimum: usize) -> Result<()> {
        use std::collections::HashSet;
        let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
        writeln!(f, "graph_id\tdepth\twhite\tbest\tmoves")?;
        let mut pending = vec![0];
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let node = &self.nodes[id];
            let Some((depth, v, best)) = self.choice(node, minimum) else {
                continue;
            };
            write!(f, "{id}\t{depth}\t{v}\t{}\t", best.mv)?;
            for (k, l) in node.links.iter().enumerate() {
                if k > 0 {
                    write!(f, " ")?;
                }
                write!(f, "{}=", l.mv)?;
                if let Target::Child(child) = l.target {
                    write!(f, "{child}")?;
                    pending.push(child);
                }
            }
            writeln!(f)?;
        }
        f.flush()
    }

    /// Replay the graph and require direct and reconstructed
    /// intervals to overlap at every comparable depth.
    pub(super) fn check(&self, searched: usize) {
        let mut visits = 0;
        for (id, node) in self.nodes.iter().enumerate() {
            visits += node.visits + node.leaves;
            let mut p = Posn::new(node.pos.on_move, node.pos.move_num, &node.pos.board);
            let moves = p.movegen();
            assert_eq!(node.legal, Some(moves.len()));
            assert!(node.first.is_some());
            assert!(node.links.len() <= moves.len());
            for link in &node.links {
                assert!(moves.contains(&link.mv));
                let (end, u) = p.make_move(&link.mv);
                match link.target {
                    Target::End(e) => assert_eq!(end, Some(e)),
                    Target::Child(child) => {
                        assert!(end.is_none() && self.nodes[child].pos == p);
                        assert!(self.nodes[child].parents.contains(&id));
                    }
                }
                p.unmake_move(&link.mv, &u);
            }
            for e in &node.history {
                if e.depth > 1 && !moves.is_empty() {
                    let mut b = self.backup(node, e.depth);
                    if let Some(v) = e.bounds.lo {
                        b.add(v, Lower)
                    }
                    if let Some(v) = e.bounds.hi {
                        b.add(v, Upper)
                    }
                }
            }
        }
        assert_eq!(visits, searched);
    }

    pub(super) fn report(&self, path: &Path) -> Result<()> {
        let mut f = std::fs::File::create(path)?;
        writeln!(
            f,
            "ply\tpositions\tvisits\tshared\tlegal\ttried\tlinks\tcomplete\tstatic\tcuts\tnarrowed\texact\tlower\tupper\tinterval"
        )?;
        let mut rows = [[0usize; 14]; MAX_PLIES as usize + 1];
        for n in &self.nodes {
            let row = &mut rows[n.pos.ply()];
            let legal = n.legal.unwrap();
            let counts = [
                1,
                n.visits,
                usize::from(n.parents.len() > 1),
                legal,
                n.tried,
                n.links.len(),
                usize::from(n.links.len() == legal),
                n.leaves,
                n.cuts,
                n.narrowed,
            ];
            for (slot, count) in row.iter_mut().zip(counts) {
                *slot += count;
            }
            let b = n.history.iter().max_by_key(|e| e.depth).unwrap().bounds;
            row[match (b.lo, b.hi) {
                (Some(l), Some(h)) if l == h => 10,
                (Some(_), None) => 11,
                (None, Some(_)) => 12,
                (Some(_), Some(_)) => 13,
                _ => unreachable!(),
            }] += 1;
        }
        for (ply, row) in rows.iter().enumerate().filter(|(_, r)| r[0] > 0) {
            write!(f, "{ply}")?;
            for n in row {
                write!(f, "\t{n}")?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::book_eval;

    #[test]
    fn exhaustive_bounds() {
        let eval = book_eval(Eval::default());
        for slots in [1, 1 << 16] {
            let mut g = Graph::default();
            let root = g.intern(&Posn::initial());
            let (steps, _) = search::<true>(&mut g, root, eval, 4, slots);
            g.check(steps.last().unwrap().nodes);
            for n in &g.nodes {
                let mut p = Posn::new(n.pos.on_move, n.pos.move_num, &n.pos.board);
                for e in &n.history {
                    let mut player =
                        NegamaxPlayer::new(e.depth, false, p.on_move, None).with_eval(eval);
                    let NegamaxMove(_, v) = player.negamax(&mut p, e.depth, (Loss(0), Win(0)))
                    else {
                        panic!()
                    };
                    let exact = white(p.on_move, v, Exact).0;
                    let mut bounds = e.bounds;
                    bounds.add(exact, Exact);
                    if e.depth > 1 && n.legal != Some(0) {
                        g.backup(n, e.depth).add(exact, Exact);
                    }
                }
            }
            let (d, v, _) = g.choice(&g.nodes[root], 2).unwrap();
            assert_eq!((d, v), (4, steps.last().unwrap().score));
            for step in steps.iter().skip(1) {
                assert_eq!(
                    g.backup(&g.nodes[root], step.depth).exact(),
                    Some(step.score)
                );
            }
        }
    }

    #[test]
    fn game_endings_and_promotion() {
        let eval = book_eval(Eval::default());
        for (text, expected) in [
            ("1 W\n.....\n.....\n.p...\npPp..\nPRP..\nKBk..\n", Loss(0)),
            ("40 B\n...k.\n.....\n.p...\n..R..\n.....\nK....\n", Draw),
            ("40 B\n.....\n.....\n.....\n.....\n.k...\nK....\n", Loss(1)),
        ] {
            let mut g = Graph::default();
            let root = g.intern(&text.parse().unwrap());
            let (steps, _) = search::<true>(&mut g, root, eval, 2, 16);
            g.check(steps.last().unwrap().nodes);
            assert_eq!(g.nodes.len(), 1);
            assert_eq!(steps.last().unwrap().score, expected);
        }
        let mut g = Graph::default();
        let root = g.intern(
            &"1 W\nk....\n....P\n.....\n.....\n.....\nK....\n"
                .parse()
                .unwrap(),
        );
        let (steps, _) = search::<true>(&mut g, root, eval, 2, 16);
        g.check(steps.last().unwrap().nodes);
        assert!(
            g.nodes[root]
                .links
                .iter()
                .any(|l| l.mv.to_string() == "e5-e6")
        );
    }

    #[test]
    fn table_hits_keep_multiple_paths() {
        let mut g = Graph::default();
        let root = g.intern(&Posn::initial());
        let (steps, _) = search::<true>(&mut g, root, book_eval(Eval::default()), 5, 1 << 16);
        g.check(steps.last().unwrap().nodes);
        assert!(g.nodes.iter().any(|n| n.cuts > 0 && n.parents.len() > 1));
    }

    #[test]
    fn transpositions_and_repetitions() {
        let mut g = Graph::default();
        let mut follow = |moves: &str| {
            let mut p = Posn::initial();
            for text in moves.split_whitespace() {
                let m = p.parse_move(text).unwrap();
                assert!(p.make_move(&m).0.is_none());
            }
            g.intern(&p)
        };
        assert_ne!(follow(""), follow("b1-c3 d6-c4 c3-b1 c4-d6"));
        assert_eq!(follow("a2-a3 e5-e4 b2-b3"), follow("b2-b3 e5-e4 a2-a3"));
    }
}
