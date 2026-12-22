// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Build a MiniChess opening graph with parallel MTD(f) searches.
//! Only this executable depends on the book builder.

#[allow(unused_macros)]
#[macro_use]
pub mod game;
pub use crate::game::*;

mod book;

use anyhow::{Context, Result, ensure};
use getopts::Options;
use std::path::PathBuf;

/// Deep opening searches benefit from a larger table than play.
const BOOK_TTABLE_LG_SIZE: u32 = 26;

fn main() -> Result<()> {
    let mut opts = Options::new();
    opts.optopt(
        "",
        "eval",
        "evaluation file (default engine weights)",
        "FILE",
    );
    opts.optopt(
        "",
        "ttable",
        &format!("log2 slots per worker (default {BOOK_TTABLE_LG_SIZE}, 1.5 GiB each)"),
        "N",
    );
    opts.optopt("", "depth", "search plies (default 14)", "N");
    opts.optopt("", "rounds", "expansions per opening (default 16)", "N");
    opts.optopt("", "threads", "search workers (default 12)", "N");
    opts.optflag(
        "",
        "extend-best",
        "expand best continuations once from a checkpoint",
    );
    opts.optflag("", "resume", "continue a checkpoint in DIRECTORY");
    opts.optopt(
        "",
        "verify",
        "opt into the serial two-policy comparison at this verification depth",
        "N",
    );
    opts.optopt(
        "",
        "reference",
        "reply reference depth for --verify (required with it)",
        "N",
    );
    opts.optflag(
        "",
        "graph",
        "serial graph pilot (default D8, --rounds counts total decisions, default seed only)",
    );
    opts.optflag("h", "help", "show this help");
    let args = opts.parse(std::env::args().skip(1))?;
    let usage = || opts.usage("Usage: build-book [options] DIRECTORY");
    if args.opt_present("help") {
        print!("{}", usage());
        return Ok(());
    }
    ensure!(args.free.len() == 1, "{}", usage());
    let out = PathBuf::from(&args.free[0]);
    if args.opt_present("graph") {
        for option in [
            "ttable",
            "threads",
            "extend-best",
            "resume",
            "verify",
            "reference",
        ] {
            ensure!(
                !args.opt_present(option),
                "--{option} incompatible with --graph"
            );
        }
        let depth = args.opt_get_default("depth", 8)?;
        ensure!(
            (2..=usize::from(MAX_PLIES)).contains(&depth),
            "graph depth must be 2..={MAX_PLIES}"
        );
        let rounds = args.opt_get_default("rounds", 0)?;
        let eval = Eval::load(args.opt_str("eval").as_deref().unwrap_or("evals/book.toml"))?;
        std::fs::create_dir(&out).with_context(|| format!("creating {}", out.display()))?;
        return Ok(book::graph::run(&out, eval, depth, rounds)?);
    }
    let lg = args.opt_get_default("ttable", BOOK_TTABLE_LG_SIZE)?;
    TTable::configure(lg)?;
    let depth = args.opt_get_default("depth", 14)?;
    let rounds = args.opt_get_default("rounds", 16)?;
    let threads = args.opt_get_default("threads", 12)?;
    let resume = args.opt_present("resume");
    let extend_best = args.opt_present("extend-best");
    ensure!(
        !extend_best || resume && !args.opt_present("rounds"),
        "use --extend-best with --resume and without --rounds"
    );
    let verify = args.opt_get::<usize>("verify")?;
    let reference = args.opt_get::<usize>("reference")?;
    ensure!(
        (1..=usize::from(MAX_PLIES)).contains(&depth),
        "depth must be 1..={MAX_PLIES}"
    );
    ensure!(
        rounds > 0 && threads > 0,
        "rounds and threads must be positive"
    );
    ensure!(
        verify.is_some() == reference.is_some(),
        "specify --verify and --reference together"
    );
    if let (Some(verify), Some(reference)) = (verify, reference) {
        ensure!(
            !resume && !args.opt_present("threads"),
            "comparison is serial and cannot resume"
        );
        ensure!(
            depth < verify && verify <= reference && reference <= usize::from(MAX_PLIES),
            "need depth < verify <= reference <= {MAX_PLIES}"
        );
    }
    let eval = match args.opt_str("eval") {
        Some(path) => Eval::load(&path).with_context(|| format!("reading {path}"))?,
        None => Eval::default(),
    };
    if !resume {
        std::fs::create_dir(&out).with_context(|| format!("creating {}", out.display()))?;
    }
    if let (Some(verify), Some(reference)) = (verify, reference) {
        book::compare(&out, eval, depth, rounds, verify, reference)?;
    } else {
        let bytes = if lg == 0 { 0 } else { TTABLE_ENTRY_BYTES << lg };
        eprintln!(
            "Up to {:.1} MiB of transposition tables",
            bytes as f64 * threads as f64 / 1048576.0
        );
        book::build(&out, eval, depth, rounds, threads, resume, extend_best)?;
    }
    Ok(())
}
