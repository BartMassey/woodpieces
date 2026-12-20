// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Wood Pieces is a Rustic Minichess program
//! designed both for reasonable efficiency and
//! tutorial value.

#[macro_use]
pub mod game;
pub use crate::game::*;

use anyhow::{Context, anyhow};
use getopts::{Matches, Options};

use std::cell::RefCell;
use std::env;
use std::fs::File;
use std::process::exit;
use std::rc::Rc;

/// Number of endgame table values to cache.
const TABLEBASE_CACHE_ENTRIES: usize = 1 << 20;

/// Play a game, displaying progress. Return the game
/// result.
fn play_game(
    posn: &mut Posn,
    white: &mut Box<dyn Player>,
    black: &mut Box<dyn Player>,
) -> anyhow::Result<Option<Color>> {
    // XXX Apparently since result is provably only assigned
    // once, the compiler does not need it to be
    // mutable. Which is weird.
    let result;
    let mut on_move;
    // Make and display moves until the game is over.
    loop {
        // Display the current position.
        display!("{}", posn);
        // Obtain and display the chosen move.
        on_move = posn.on_move;
        let selection = match on_move {
            White => white.select_move(posn),
            Black => black.select_move(posn),
        };
        match selection {
            NextMove(chosen_move, opt_value) => {
                if let Some(move_value) = opt_value {
                    displayln!("{} ({})", chosen_move, move_value)
                } else {
                    displayln!("{}", chosen_move)
                }
                displayln!();
                // Report the move to the other side.
                // Usually it will be ignored.
                match on_move {
                    White => black.report_move(posn, &chosen_move),
                    Black => white.report_move(posn, &chosen_move),
                };
                // Make the move and return the win or draw if
                // the game is over.
                let (move_result, _) = posn.make_move(&chosen_move);
                if let Some(end) = move_result {
                    result = end.value();
                    break;
                }
            }
            GameOver(value) => {
                result = value;
                displayln!();
                break;
            }
        };
    }
    displayln!("{}", posn);
    match result {
        Win(_) => Ok(Some(on_move)),
        Loss(_) => Ok(Some(on_move.opponent())),
        Draw => Ok(None),
        Playing(_) => Err(anyhow!("game stopped early")),
    }
}

/// Construct a player for the given color with the given
/// description. Searching players consult the endgame
/// tables, if given.
/// XXX If the analyzer, adjust the depth.
fn get_player(
    name: &str,
    color: Color,
    analyze: bool,
    tablebase: Option<&SharedTablebase>,
    eval: Eval,
) -> Option<Box<dyn Player>> {
    let tablebase = tablebase.cloned();
    let desc: Vec<&str> = name.split(':').collect();
    let get_depth = || {
        if desc.len() != 2 {
            return None;
        };
        let depth = match desc[1].parse::<usize>() {
            Ok(n) => {
                if analyze {
                    n - 1
                } else {
                    n
                }
            }
            Err(_) => return None,
        };
        if depth == 0 {
            eprintln!("depth must be positive");
            return None;
        };
        Some(depth)
    };
    fn parse_remote<'a>(desc: &'a [&'a str]) -> Option<(&'a str, &'a str, &'a str, &'a str)> {
        if desc.is_empty() {
            return None;
        };
        let mut result = Vec::new();
        let defaults = ["", "woodpieces", "imcs.svcs.cs.pdx.edu", "3589"];
        for i in 0..4 {
            if desc.len() > i {
                result.push(desc[i])
            } else {
                result.push(defaults[i])
            }
        }
        Some((result[0], result[1], result[2], result[3]))
    }
    match desc[0] {
        "human" => Some(Box::new(HumanPlayer::new())),
        "random" => Some(Box::new(RandomPlayer::new())),
        "heuristic" => {
            let player = NegamaxPlayer::new(1, false, color, None);
            Some(Box::new(player.with_tablebase(tablebase).with_eval(eval)))
        }
        "negamax" | "ab" => {
            if let Some(depth) = get_depth() {
                let ab = desc[0] == "ab";
                let tt = TTable::boxed();
                let player = NegamaxPlayer::new(depth, ab, color, tt);
                Some(Box::new(player.with_tablebase(tablebase).with_eval(eval)))
            } else {
                None
            }
        }
        "id" => {
            if desc.len() != 2 {
                return None;
            };
            let time = match desc[1].parse::<f32>() {
                Ok(t) => t,
                Err(_) => return None,
            };
            let tt = TTable::boxed();
            let player = IDPlayer::new(Some(time), true, color, tt);
            Some(Box::new(player.with_tablebase(tablebase).with_eval(eval)))
        }
        "offer" => {
            if desc.len() < 2 {
                return None;
            };
            if let Some((pass, name, host, port)) = parse_remote(&desc[1..]) {
                Some(Box::new(IMCSPlayer::offer(
                    name,
                    pass,
                    host,
                    port,
                    color.opponent(),
                )))
            } else {
                None
            }
        }
        "accept" => {
            if desc.len() < 3 {
                return None;
            };
            let game_id = desc[1];
            if let Some((pass, name, host, port)) = parse_remote(&desc[2..]) {
                Some(Box::new(IMCSPlayer::accept(
                    name,
                    pass,
                    host,
                    port,
                    color.opponent(),
                    game_id,
                )))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Read the evaluation weights for searching players: from
/// the file given with `--eval`, or else the original
/// weights.
fn load_eval(args: &Matches) -> anyhow::Result<Eval> {
    let mut eval = match args.opt_str("eval") {
        Some(path) => Eval::load(&path).map_err(|e| anyhow!("{}: {}", path, e))?,
        None => Eval::default(),
    };
    eval.deterministic |= args.opt_present("deterministic");
    Ok(eval)
}

/// Dig the given color's player type out of the arguments
/// and construct the player.
fn select_player(
    opts: &Options,
    args: &Matches,
    color_arg: &str,
    tablebase: Option<&SharedTablebase>,
    eval: Eval,
) -> Box<dyn Player> {
    let color = match color_arg {
        "white" => White,
        "black" => Black,
        _ => panic!("bad color {}", color_arg),
    };
    let name = match args.opt_str(color_arg) {
        Some(s) => s,
        None => usage(opts),
    };
    match get_player(&name, color, false, tablebase, eval) {
        Some(p) => p,
        None => usage(opts),
    }
}

/// Run a game and display the game result.
fn run_game(
    posn: &mut Posn,
    opts: &Options,
    args: &Matches,
    tablebase: Option<&SharedTablebase>,
) -> anyhow::Result<()> {
    let eval = load_eval(args)?;
    let mut white = select_player(opts, args, "white", tablebase, eval);
    let mut black = select_player(opts, args, "black", tablebase, eval);
    let result = play_game(posn, &mut white, &mut black)?;
    match result {
        Some(color) => displayln!("{} wins", color),
        None => displayln!("draw"),
    }
    Ok(())
}

/// Display the moves for the current position.
fn run_genmoves(posn: &mut Posn) {
    let mut moves = posn.movegen();
    moves.sort_unstable_by_key(Move::algebraic_key);
    for m in moves {
        println!("{}", m);
    }
}

fn run_analyze(
    posn: &mut Posn,
    opts: &Options,
    player_str: &str,
    tablebase: Option<&SharedTablebase>,
    eval: Eval,
) {
    let mut player = match get_player(player_str, posn.on_move.opponent(), true, tablebase, eval) {
        Some(p) => p,
        None => usage(opts),
    };
    let mut results = Vec::new();
    // The searches share a transposition table. Earlier moves
    // can supply entries for later ones, so sorting the output
    // alone would leave node counts dependent on the order in
    // which the board generates moves.
    let mut moves = posn.movegen();
    if eval.deterministic {
        moves.sort_unstable_by_key(Move::algebraic_key);
    }
    for m in moves {
        let (result, undo) = posn.make_move(&m);
        let value = match result {
            None => match player.select_move(posn) {
                NextMove(_, Some(v)) => v,
                GameOver(v) => v,
                _ => panic!("player did not evaluate move"),
            },
            Some(end) => end.value().negate(),
        };
        posn.unmake_move(&m, &undo);
        results.push((value, m));
    }
    // A stable sort keeps the search order for equal scores.
    results.sort_by_key(|(value, _)| *value);
    print!("{}", posn);
    for (v, m) in results {
        println!("{} ({})", m, v.negate());
    }
}

fn usage(opts: &Options) -> ! {
    let brief = "woodpieces: usage: woodpieces [options]";
    eprint!("{}", opts.usage(brief));
    eprint!(
        "\nAvailable Players:\n    \
                      human\n    \
                      random\n    \
                      heuristic\n    \
                      negamax:<depth>\n    \
                      ab:<depth>\n    \
                      id:<seconds> (MTD(f))\n    \
                      offer:<password>[:username[:host[:port]]]\n    \
                      accept:<game-id>:<password>\
                      [:username[:host[:port]]]\n"
    );
    exit(1);
}

/// Process command-line arguments and proceed as instructed.
fn run() -> anyhow::Result<()> {
    // Parse arguments.
    let args: Vec<String> = env::args().collect();
    let mut opts = Options::new();
    opts.optopt("", "white", "white player", "PLAYER");
    opts.optopt("", "black", "black player", "PLAYER");
    opts.optopt(
        "",
        "analyze",
        "generate moves and analysis for position and exit",
        "PLAYER",
    );
    opts.optopt(
        "",
        "eval",
        "evaluation weights for searching players \
         (default: the original weights)",
        "FILE",
    );
    opts.optopt("", "posn", "read initial position", "FILE");
    opts.optflag("", "quiet", "do not display game progress");
    opts.optopt(
        "",
        "ttable",
        &format!(
            "use a transposition table of 2**SIZE entries, {TTABLE_ENTRY_BYTES} bytes each \
             (default 22; 0 for none)"
        ),
        "SIZE",
    );
    opts.optflag("", "genmoves", "generate moves for position and exit");
    opts.optflag("", "check-eval", "check incremental eval against full");
    opts.optflag("", "check-ab", "check ab-pruned search against full");
    opts.optflag(
        "",
        "deterministic",
        "disable shuffling and break search ties algebraically",
    );
    opts.optflag("", "shuffle", "shuffle moves in ab");
    opts.optflag(
        "",
        "no-shuffle-top",
        "do not shuffle moves to be returned in negamax",
    );
    opts.optflag("", "no-hash", "do not maintain hash (turns off ttable)");
    opts.optopt(
        "",
        "tablebase",
        "consult the endgame table files in DIR",
        "DIR",
    );
    let matches = match opts.parse(&args[1..]) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("{}", f);
            usage(&opts);
        }
    };

    // Shut the program up when called for.
    if matches.opt_present("quiet") {
        unsafe { DISPLAY_GAME = false };
    };

    // Turn on checking of incremental eval when asked for.
    if matches.opt_present("check-eval") {
        unsafe { CHECK_INCREMENTAL_EVAL = true };
    };

    // Turn on checking of ab when asked for.
    if matches.opt_present("check-ab") {
        unsafe { CHECK_AB = true };
    };

    // Turn off move shuffling in ab when asked for.
    if matches.opt_present("shuffle") {
        unsafe { SHUFFLE_MOVES = true };
    };

    // Turn off top-level move shuffling in negamax when asked for.
    if matches.opt_present("no-shuffle-top") {
        unsafe { SHUFFLE_TOP = false };
    };

    // Turn off ttables if desired.
    if let Some(lg_size_str) = matches.opt_str("ttable") {
        let lg_size = match lg_size_str.parse() {
            Ok(s) => s,
            Err(_) => usage(&opts),
        };
        unsafe { TTABLE_LG_SIZE = lg_size };
    };

    // Turn off hashing if desired. This also turns off
    // ttables, by necessity.
    if matches.opt_present("no-hash") {
        unsafe { TTABLE_LG_SIZE = 0 };
        USE_HASH.store(false, std::sync::atomic::Ordering::Relaxed);
    };

    // Open the endgame tables if asked for.
    let tablebase = match matches.opt_str("tablebase") {
        Some(dir) => {
            let tablebase = DiskTablebase::open(&dir, TABLEBASE_CACHE_ENTRIES)
                .with_context(|| format!("could not open endgame tables in {}", dir))?;
            Some(Rc::new(RefCell::new(tablebase)))
        }
        None => None,
    };

    // Get initial position.
    let mut posn = if let Some(posn_file) = matches.opt_str("posn") {
        let mut f = File::open(posn_file).context("could not open position file")?;
        Posn::read(&mut f).context("could not read position")?
    } else {
        Posn::initial()
    };

    // Analyze a position.
    if let Some(player_str) = matches.opt_str("analyze") {
        unsafe { DISPLAY_GAME = false };
        let eval = load_eval(&matches)?;
        run_analyze(&mut posn, &opts, &player_str, tablebase.as_ref(), eval);
        return Ok(());
    }

    // Test the move generator.
    if matches.opt_present("genmoves") {
        run_genmoves(&mut posn);
        return Ok(());
    };

    // Play a game.
    run_game(&mut posn, &opts, &matches, tablebase.as_ref())
}

fn main() {
    if let Err(e) = run() {
        println!("woodpieces: {}", e);
        std::process::exit(1);
    }
}
