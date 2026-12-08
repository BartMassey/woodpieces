// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Build MiniChess endgame tablebases.
//!
//! Builds the table for each piece list given on the
//! command line, along with every table it depends on, and
//! reports what was found. Kings need not be listed: `KQk`,
//! `KQ` and `Q` all name the same table.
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
use std::process::exit;

/// Report bad usage and exit.
fn usage(opts: &Options) -> ! {
    let brief = "endgame: usage: endgame [options] <piece-list> ...";
    eprint!("{}", opts.usage(brief));
    exit(1);
}

/// Describe a table value, marking `LONG` results.
fn describe(value: PosnValue) -> String {
    match value {
        Win(LONG) | Loss(LONG) => format!("{} (more than {} plies)", value, MAX_EXACT_PLIES),
        _ => value.to_string(),
    }
}

/// Report the contents of one table.
fn report(tablebase: &Tablebase, material: Material, show: bool) {
    let table = tablebase.table(material).expect("table not built");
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
        println!("  longest loss: {}", describe(loss));
    }
    if let Some((board, on_move, value)) = table.deepest_win() {
        println!("  deepest win: {} for {} on move", describe(value), on_move);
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

    let dir = matches.opt_str("dir");
    if let Some(ref dir) = dir {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("could not create table directory {}", dir))?;
    }
    let fresh_tablebase = || match dir {
        Some(ref dir) => Tablebase::with_dir(dir),
        None => Tablebase::new(),
    };

    let show = matches.opt_present("show");
    let samples = numeric_opt(&matches, "samples")?.unwrap_or(20);
    let searches = [
        (numeric_opt(&matches, "check-search")?, true),
        (numeric_opt(&matches, "check-full")?, false),
    ];
    let mut tablebase = fresh_tablebase();
    for &material in &requested {
        // With table files, start each requested table with
        // an empty tablebase, so that memory holds only the
        // tables it needs. Those already on disk load
        // quickly.
        if dir.is_some() {
            tablebase = fresh_tablebase();
        }

        // Get the table and everything it depends on into
        // memory, reporting each table solved, and the
        // requested one.
        for added in tablebase.build(material)? {
            if added == material || !tablebase.table(added).unwrap().loaded {
                report(&tablebase, added, show);
            }
        }
        // Check the requested table.
        if matches.opt_present("verify") {
            tablebase
                .verify(material)
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("verification failed for {}", material))?;
            println!("{}: verified", material);
        }
        for (depth, ab) in searches {
            let Some(depth) = depth else { continue };
            let kind = if ab { "alpha-beta" } else { "full-width" };
            let checked = tablebase
                .check_search(material, depth, ab, samples)
                .map_err(anyhow::Error::msg)
                .with_context(|| format!("{} search check failed for {}", kind, material))?;
            println!(
                "{}: {} positions agree with depth-{} {} search",
                material, checked, depth, kind,
            );
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("endgame: {:#}", e);
        exit(1);
    }
}
