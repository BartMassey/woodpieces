// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Build MiniChess endgame tablebases.
//!
//! Builds the table for each piece list given on the
//! command line, along with every table it depends on, and
//! reports what was found. Kings need not be listed: `KQk`,
//! `KQ` and `Q` all name the same table. Tables are built
//! in parallel, one table per thread.
//!
//! See `doc/endgame/plan.md` for the design.

// The game display macros are needed inside `game`, but
// this program never uses `display!` itself.
#[allow(unused_macros)]
#[macro_use]
pub mod game;
pub use crate::game::*;

use anyhow::Context;
use getopts::Options;

use std::env;
use std::path::PathBuf;
use std::process::exit;
use std::thread;

/// Report bad usage and exit.
fn usage(opts: &Options) -> ! {
    let brief = "endgame: usage: endgame [options] <piece-list> ...";
    eprint!("{}", opts.usage(brief));
    exit(1);
}

/// Report the contents of one table.
fn report(material: Material, table: &Table, show: bool) {
    let how = if table.loaded { "loaded" } else { "solved" };
    println!(
        "{}: {} positions ({} in {:.2}s)",
        material,
        table.npositions(),
        how,
        table.build_time.as_secs_f64(),
    );
    for on_move in [White, Black] {
        let counts = table.counts(on_move);
        println!(
            "  {} on move: {} wins, {} losses, {} draws",
            on_move, counts.wins, counts.losses, counts.draws,
        );
    }
    if let Some(loss) = table.longest_loss() {
        println!("  longest loss: {}", loss);
    }
    if let Some((board, on_move, value)) = table.deepest_win() {
        println!("  deepest win: {} for {} on move", value, on_move);
        if show {
            print!("{}", board);
        }
    }
}

/// Parse the numeric value of an option, if present.
fn numeric_opt(matches: &getopts::Matches, name: &str) -> anyhow::Result<Option<usize>> {
    matches
        .opt_str(name)
        .map(|s| {
            s.parse()
                .with_context(|| format!("bad --{} value {}", name, s))
        })
        .transpose()
}

/// Process command-line arguments, then build, check and
/// report the requested tables.
fn run() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().collect();
    let mut opts = Options::new();
    opts.optopt("", "dir", "load and save table files in DIR", "DIR");
    opts.optopt("", "all", "request every table with up to N pieces", "N");
    opts.optflag("", "verify", "check each requested table for consistency");
    opts.optopt(
        "",
        "check-search",
        "spot-check each requested table with DEPTH-ply alpha-beta",
        "DEPTH",
    );
    opts.optopt(
        "",
        "check-full",
        "spot-check each requested table with DEPTH-ply full-width negamax",
        "DEPTH",
    );
    opts.optopt(
        "",
        "samples",
        "number of positions per spot check (default 20)",
        "N",
    );
    opts.optflag("", "show", "display a deepest-win position for each table");
    opts.optopt(
        "",
        "jobs",
        "build up to N tables at once (default: one per CPU)",
        "N",
    );
    let matches = match opts.parse(&args[1..]) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("{}", f);
            usage(&opts);
        }
    };

    // Work out which tables were asked for.
    let mut requested = Vec::new();
    if let Some(npieces) = numeric_opt(&matches, "all")? {
        if npieces < 2 {
            usage(&opts);
        }
        for extra in 0..=npieces - 2 {
            requested.extend(Material::all(extra));
        }
    }
    for desc in &matches.free {
        let material: Material = desc
            .parse()
            .with_context(|| format!("bad piece list {}", desc))?;
        requested.push(material);
    }
    if requested.is_empty() {
        usage(&opts);
    }
    // Drop repeats, keeping the first of each.
    let mut seen = std::collections::HashSet::new();
    requested.retain(|m| seen.insert(*m));

    let dir = matches.opt_str("dir").map(PathBuf::from);
    if let Some(ref dir) = dir {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("could not create table directory {}", dir.display()))?;
    }

    let show = matches.opt_present("show");
    let verify = matches.opt_present("verify");
    let samples = numeric_opt(&matches, "samples")?.unwrap_or(20);
    let searches = [
        (numeric_opt(&matches, "check-search")?, true),
        (numeric_opt(&matches, "check-full")?, false),
    ];
    let jobs = match numeric_opt(&matches, "jobs")? {
        Some(0) => usage(&opts),
        Some(n) => n,
        None => thread::available_parallelism().map_or(1, |n| n.get()),
    };

    // Check a requested table, on the thread that built
    // it, returning lines of report.
    let check = |tablebase: &Tablebase, material: Material| -> Result<Vec<String>, String> {
        let mut lines = Vec::new();
        if verify {
            tablebase.verify(material)?;
            lines.push(format!("{}: verified", material));
        }
        for (depth, ab) in searches {
            let Some(depth) = depth else { continue };
            let kind = if ab { "alpha-beta" } else { "full-width" };
            let checked = tablebase
                .check_search(material, depth, ab, samples)
                .map_err(|e| format!("{} search: {}", kind, e))?;
            lines.push(format!(
                "{}: {} positions agree with depth-{} {} search",
                material, checked, depth, kind,
            ));
        }
        Ok(lines)
    };
    // Report each table solved, and each one requested,
    // as it is finished.
    let done = |material: Material, table: &Table, checked: Option<Vec<String>>| {
        if checked.is_some() || !table.loaded {
            report(material, table, show);
        }
        for line in checked.into_iter().flatten() {
            println!("{}", line);
        }
    };
    Tablebase::build_parallel(dir, &requested, jobs, check, done)?;
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("endgame: {:#}", e);
        exit(1);
    }
}
