// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! The graph and the two-ply report can be read without a
//! running engine. Node numbers are local to each book.

use super::confidence::{self, Estimate};
use super::{Book, Id, Value};
use std::fs::File;
use std::io::{BufWriter, Result, Write};
use std::path::Path;

fn line(book: &Book, mut id: Id, estimates: Option<&[Estimate]>) -> String {
    let mut moves = Vec::new();
    while !book.nodes[id].moves.is_empty() {
        let edge = match estimates {
            Some(all) => &book.nodes[id].moves[all[id].choice.unwrap()],
            None => book.best(id),
        };
        moves.push(edge.mv.to_string());
        id = edge.child;
    }
    moves.join(" ")
}

pub(super) fn write(
    out: &Path,
    name: &str,
    book: &Book,
    before: &[Value],
    reference: &Book,
) -> Result<()> {
    let file = |what| File::create(out.join(format!("{name}-{what}.tsv"))).map(BufWriter::new);
    graph(file("book")?, book, Columns::Comparison(before))?;
    let mut replies = file("replies")?;
    writeln!(replies, "opening\treply\tdiscovery\tverified\treference")?;
    let mut changes = 0;
    let mut samples = 0;
    let mut errors = [0_u64; 2];
    println!("{name} (centipawns for White)");
    println!("move   discovery  verified  reference  verified book line");
    for (first, other) in book.nodes[0].moves.iter().zip(&reference.nodes[0].moves) {
        let node = &book.nodes[first.child];
        let check = &reference.nodes[other.child];
        assert_eq!(first.mv, other.mv);
        assert_eq!(node.moves.len(), check.moves.len());
        // Several replies may tie. Only count a change when
        // none of the old best replies is still best.
        if !node.moves.iter().any(|e| {
            before[e.child].cp == before[first.child].cp
                && book.nodes[e.child].value.cp == node.value.cp
        }) {
            changes += 1;
        }
        println!(
            "{}  {:>9}  {:>8}  {:>9}  {}",
            first.mv,
            before[first.child].to_string(),
            node.value.to_string(),
            check.value.to_string(),
            line(book, first.child, None)
        );
        for (reply, baseline) in node.moves.iter().zip(&check.moves) {
            assert_eq!(reply.mv, baseline.mv);
            let a = before[reply.child];
            let b = book.nodes[reply.child].value;
            let r = reference.nodes[baseline.child].value;
            // A forced win has no numeric centipawn error.
            if !a.settled && !b.settled && !r.settled {
                samples += 1;
                errors[0] += u64::from(a.cp.abs_diff(r.cp));
                errors[1] += u64::from(b.cp.abs_diff(r.cp));
            }
            writeln!(replies, "{}\t{}\t{}\t{}\t{}", first.mv, reply.mv, a, b, r)?;
        }
    }
    replies.flush()?;
    println!("{changes} openings changed best reply after verification");
    if samples > 0 {
        let [a, b] = errors.map(|e| e as f64 / f64::from(samples));
        println!(
            "Mean absolute difference from reference over {samples} replies: {a:.2} cp discovery, {b:.2} cp verified"
        );
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Columns<'a> {
    Comparison(&'a [Value]),
    Book(&'a [Estimate]),
}

fn graph(mut out: BufWriter<File>, book: &Book, columns: Columns<'_>) -> Result<()> {
    let header = match columns {
        Columns::Comparison(_) => "id\tposition\tinitial\tdiscovery\tverified\tmoves",
        Columns::Book(_) => {
            "id\tposition\tinitial\tvalue\tmoves\tdepth\tbest\tbest_depth\tuncertainty_cp"
        }
    };
    writeln!(out, "{header}")?;
    for (id, node) in book.nodes.iter().enumerate() {
        let position = node.pos.to_string().trim_end().replace('\n', "/");
        let initial = node.initial.map(|v| v.to_string()).unwrap_or_default();
        write!(out, "{id}\t{position}\t{initial}\t")?;
        if let Columns::Comparison(values) = columns {
            write!(out, "{}\t", values[id])?;
        }
        write!(out, "{}\t", node.value)?;
        for (i, edge) in node.moves.iter().enumerate() {
            if i > 0 {
                write!(out, " ")?;
            }
            write!(out, "{}={}", edge.mv, edge.child)?;
        }
        if let Columns::Book(all) = columns {
            let estimate = all[id];
            let depth = estimate.depth.map(|d| d.to_string()).unwrap_or_default();
            let best = estimate
                .choice
                .map(|k| node.moves[k].mv.to_string())
                .unwrap_or_default();
            let best_depth = estimate
                .choice
                .and_then(|k| all[node.moves[k].child].depth)
                .map(|d| (d + 1).to_string())
                .unwrap_or_default();
            let uncertainty = estimate
                .uncertainty
                .map(|v| v.to_string())
                .unwrap_or_default();
            write!(out, "\t{depth}\t{best}\t{best_depth}\t{uncertainty}")?;
        }
        writeln!(out)?;
    }
    out.flush()
}

/// Publish complete reports. An interrupted extension leaves
/// the previous graph available until its replacement is ready.
pub(super) fn single(out: &Path, book: &Book, depth: usize) -> Result<()> {
    let estimates = confidence::estimate(book, depth);
    let tmp = out.join("relative-book.tmp");
    graph(
        BufWriter::new(File::create(&tmp)?),
        book,
        Columns::Book(&estimates),
    )?;
    std::fs::rename(tmp, out.join("relative-book.tsv"))?;
    let tmp = out.join("relative-replies.tmp");
    let mut replies = BufWriter::new(File::create(&tmp)?);
    writeln!(replies, "opening\treply\tinitial\tvalue")?;
    println!("move   score for White   book line");
    for first in &book.nodes[0].moves {
        let node = &book.nodes[first.child];
        println!(
            "{}  {:>6}           {}",
            first.mv,
            node.value.to_string(),
            line(book, first.child, Some(&estimates))
        );
        for reply in &node.moves {
            let child = &book.nodes[reply.child];
            writeln!(
                replies,
                "{}\t{}\t{}\t{}",
                first.mv,
                reply.mv,
                child.initial.unwrap(),
                child.value
            )?;
        }
    }
    replies.flush()?;
    std::fs::rename(tmp, out.join("relative-replies.tsv"))
}
