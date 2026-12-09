// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Fit evaluator weights to game outcomes.
//!
//! For now this fits piece values, either to the endgame
//! tables (`tune --tablebase DIR`) or to positions from
//! self-play games (`tune --traces FILE`). See
//! `doc/eval/plan.md`.
//!
//! # The Model
//!
//! The expected score of a position for the side on move,
//! counting a win as 1, a draw as ½ and a loss as 0, is
//! modeled as `σ(c + Σ w_r d_r)`, where `σ` is the logistic
//! function, `d_r` is how many more pieces of rank `r` the
//! side on move has than its opponent, `w_r` is the value
//! of rank `r`, and `c` is the value of having the move.
//! The weights are chosen to maximize the likelihood of the
//! observed scores: logistic regression, with draws counted
//! as half a win and half a loss. The fitted values are in
//! logits; dividing by the pawn's value puts them in pawns.
//!
//! Every position in a table has the same material, so a
//! table contributes just three observations, its wins,
//! draws and losses, each weighted by its count. Tables
//! hold only positions with White on move, so White is
//! always the side on move.
//!
//! Positions in which the side on move can capture the king
//! at once, `Win(1)`, are left out. They arise only when the
//! opponent has just blundered, and would make having the
//! move look valuable for reasons that have nothing to do
//! with material.
//!
//! # Fitting to Self-Play Games
//!
//! With `--traces FILE`, the observations are positions from
//! the games in a `self-play` trace: from each game that
//! gets there, the first position with exactly `--pieces`
//! pieces on the board, kings included, labeled with the
//! game's result for the side on move. Replaying the games
//! also checks that every move is legal and that each game
//! ends as recorded. If `--tablebase DIR` is given as well,
//! the same positions are fitted a second time, labeled with
//! their table values, which ignore the move-40 rule.

#[allow(unused_macros)]
#[macro_use]
pub mod game;
pub use crate::game::*;

use anyhow::{Context, bail};
use getopts::Options;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Mutex;
use std::thread;

/// The ranks that have values: all but the king.
const VALUED: [Rank; 5] = [Pawn, Knight, Bishop, Rook, Queen];

/// Number of weights: the value of having the move, then
/// one for each valued rank.
const NWEIGHTS: usize = VALUED.len() + 1;

/// Piece values used by the evaluator now, for comparison.
const CURRENT: [f64; 5] = [1.0, 1.5, 3.0, 4.0, 6.0];

/// The results for White on move over every position of one
/// table.
#[derive(Clone, Copy)]
struct TableResults {
    material: Material,
    wins: u64,
    draws: u64,
    losses: u64,
    /// Positions in which White can capture the king at
    /// once, which are left out of the counts above.
    king_captures: u64,
}

impl TableResults {
    /// Count the results in the table for the given material
    /// in table directory `dir`.
    fn read(dir: &Path, material: Material) -> anyhow::Result<TableResults> {
        let path = dir.join(format!("{}.tb", material));
        let table = Tablebase::load(material, &path)
            .with_context(|| format!("could not load {}", path.display()))?;
        let mut results = TableResults {
            material,
            wins: 0,
            draws: 0,
            losses: 0,
            king_captures: 0,
        };
        for (_, value) in table.values() {
            match value {
                Win(1) => results.king_captures += 1,
                Win(_) => results.wins += 1,
                Draw => results.draws += 1,
                Loss(_) => results.losses += 1,
                Playing(_) => panic!("table holds a non-result"),
            }
        }
        Ok(results)
    }

    /// Number of positions counted.
    fn total(&self) -> u64 {
        self.wins + self.draws + self.losses
    }

    /// Mean score for White, on move.
    fn score(&self) -> f64 {
        (self.wins as f64 + 0.5 * self.draws as f64) / self.total() as f64
    }

    /// The features of this table's positions: 1 for having
    /// the move, then White's surplus of each valued rank.
    fn features(&self) -> [f64; NWEIGHTS] {
        let mut x = [0.0; NWEIGHTS];
        x[0] = 1.0;
        for (i, &rank) in VALUED.iter().enumerate() {
            let count = |color| self.material.count(Piece { color, rank }) as f64;
            x[i + 1] = count(White) - count(Black);
        }
        x
    }
}

/// Read the results of every table in `dir`, several tables
/// at a time.
fn read_all(dir: &Path) -> anyhow::Result<Vec<TableResults>> {
    let mut materials = Vec::new();
    for extra in 0..=4 {
        for material in Material::all(extra) {
            if dir.join(format!("{}.tb", material)).exists() {
                materials.push(material);
            }
        }
    }
    let todo = Mutex::new(materials.clone());
    let results = Mutex::new(Vec::new());
    let jobs = thread::available_parallelism().map_or(1, |n| n.get());
    thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let Some(material) = todo.lock().unwrap().pop() else {
                        break;
                    };
                    let result = TableResults::read(dir, material);
                    results.lock().unwrap().push(result);
                }
            });
        }
    });
    let mut results: Vec<TableResults> = results
        .into_inner()
        .unwrap()
        .into_iter()
        .collect::<anyhow::Result<_>>()?;
    results.sort_by_key(|r| r.material);
    Ok(results)
}

/// One observation for the fit: features, observed score,
/// and how many positions it stands for.
struct Observation {
    x: [f64; NWEIGHTS],
    score: f64,
    count: f64,
}

/// The observations from the given tables: each table's
/// wins, draws and losses.
fn observations(tables: &[&TableResults]) -> Vec<Observation> {
    let mut obs = Vec::new();
    for t in tables {
        let x = t.features();
        for (score, count) in [(1.0, t.wins), (0.5, t.draws), (0.0, t.losses)] {
            if count > 0 {
                obs.push(Observation {
                    x,
                    score,
                    count: count as f64,
                });
            }
        }
    }
    obs
}

/// The logistic function.
fn sigmoid(s: f64) -> f64 {
    1.0 / (1.0 + (-s).exp())
}

/// Solve `a x = b` by Gaussian elimination with partial
/// pivoting. `a` must not be singular.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for col in 0..N {
        let pivot = (col..N)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap();
        a.swap(col, pivot);
        b.swap(col, pivot);
        let (upper, lower) = a.split_at_mut(col + 1);
        let pivot_row = &upper[col];
        for (i, row) in lower.iter_mut().enumerate() {
            let f = row[col] / pivot_row[col];
            for (x, &p) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                *x -= f * p;
            }
            b[col + 1 + i] -= f * b[col];
        }
    }
    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let rest: f64 = (row + 1..N).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - rest) / a[row][row];
    }
    x
}

/// Fit weights for the features of `obs` by logistic
/// regression, using Newton's method. Features in `fixed`
/// are held at zero, so that a feature that never varies
/// does not make the problem singular. A tiny ridge penalty
/// keeps the weights finite when the data are nearly
/// separable. Returns the weights and the mean
/// cross-entropy per position.
fn fit(obs: &[Observation], fixed: &[usize]) -> ([f64; NWEIGHTS], f64) {
    const RIDGE: f64 = 1e-6;
    let mut w = [0.0; NWEIGHTS];
    for _ in 0..100 {
        let mut grad = [0.0; NWEIGHTS];
        let mut hess = [[0.0; NWEIGHTS]; NWEIGHTS];
        for o in obs {
            let s: f64 = (0..NWEIGHTS).map(|i| w[i] * o.x[i]).sum();
            let p = sigmoid(s);
            for (i, row) in hess.iter_mut().enumerate() {
                grad[i] += o.count * (p - o.score) * o.x[i];
                for (h, &xj) in row.iter_mut().zip(&o.x) {
                    *h += o.count * p * (1.0 - p) * o.x[i] * xj;
                }
            }
        }
        let total: f64 = obs.iter().map(|o| o.count).sum();
        for i in 0..NWEIGHTS {
            grad[i] += RIDGE * total * w[i];
            hess[i][i] += RIDGE * total;
        }
        for &i in fixed {
            grad[i] = 0.0;
            hess[i] = [0.0; NWEIGHTS];
            for row in hess.iter_mut() {
                row[i] = 0.0;
            }
            hess[i][i] = 1.0;
        }
        let step = solve(hess, grad);
        for i in 0..NWEIGHTS {
            w[i] -= step[i];
        }
        if step.iter().all(|s| s.abs() < 1e-12) {
            break;
        }
    }
    (
        w,
        cross_entropy(obs, |x| (0..NWEIGHTS).map(|i| w[i] * x[i]).sum()),
    )
}

/// Mean cross-entropy per position, in bits, of the scores
/// predicted by `σ(eval(x))`.
fn cross_entropy(obs: &[Observation], eval: impl Fn(&[f64; NWEIGHTS]) -> f64) -> f64 {
    let mut sum = 0.0;
    let mut total = 0.0;
    for o in obs {
        let p = sigmoid(eval(&o.x)).clamp(1e-15, 1.0 - 1e-15);
        sum -= o.count * (o.score * p.log2() + (1.0 - o.score) * (1.0 - p).log2());
        total += o.count;
    }
    sum / total
}

/// Fit the current piece values, scaled, with a value for
/// the move: how well the evaluator's values explain the
/// data at their best. Returns the mean cross-entropy.
fn fit_current(obs: &[Observation]) -> f64 {
    // Collapse the material features into one, the current
    // material score, and fit its scale and the intercept.
    let collapsed: Vec<Observation> = obs
        .iter()
        .map(|o| {
            let mut x = [0.0; NWEIGHTS];
            x[0] = 1.0;
            x[1] = (0..CURRENT.len()).map(|i| CURRENT[i] * o.x[i + 1]).sum();
            Observation {
                x,
                score: o.score,
                count: o.count,
            }
        })
        .collect();
    let (_, xent) = fit(&collapsed, &[2, 3, 4, 5]);
    xent
}

/// Print a fit of the given observations under the given
/// label.
fn report_fit(label: &str, obs: &[Observation]) {
    let npositions: f64 = obs.iter().map(|o| o.count).sum();
    // Hold out the ranks that never differ between the sides.
    let fixed: Vec<usize> = (1..NWEIGHTS)
        .filter(|&i| obs.iter().all(|o| o.x[i] == 0.0))
        .collect();
    let (w, xent) = fit(obs, &fixed);
    let pawn = w[1];
    print!("{:>11}  {:>13.0} ", label, npositions);
    for (i, &rank) in VALUED.iter().enumerate() {
        let letter = Piece { color: Black, rank };
        if fixed.contains(&(i + 1)) {
            print!(" {}   -  ", letter);
        } else {
            print!(" {} {:5.2}", letter, w[i + 1] / pawn);
        }
    }
    println!(
        "  move {:5.2}  pawn {:5.2} logits  fit {:.4} bits (current {:.4})",
        w[0] / pawn,
        pawn,
        xent,
        fit_current(obs),
    );
}

/// Print the score of each piece against each other piece,
/// from the tables with exactly one piece on each side,
/// averaged over which side has the move.
fn report_head_to_head(tables: &[TableResults]) {
    let find = |m: Material| tables.iter().find(|t| t.material == m);
    println!();
    println!("One piece each: score for the row piece against the");
    println!("column piece, averaged over who has the move.");
    print!("{:>7}", "");
    for &rank in &VALUED {
        print!("{:>7}", format!("{:?}", rank));
    }
    println!();
    for &mine in &VALUED {
        print!("{:>7}", format!("{:?}", mine));
        for &theirs in &VALUED {
            let white = |rank| Piece { color: White, rank };
            let black = |rank| Piece { color: Black, rank };
            let name = |w: Rank, b: Rank| format!("K{}k{}", white(w), black(b)).parse::<Material>();
            let (Ok(on_move), Ok(off_move)) = (name(mine, theirs), name(theirs, mine)) else {
                print!("{:>7}", "?");
                continue;
            };
            match (find(on_move), find(off_move)) {
                (Some(a), Some(b)) => {
                    // In `b` the column piece is White's, and
                    // White is on move.
                    let score = (a.score() + (1.0 - b.score())) / 2.0;
                    print!("{:>7.3}", score);
                }
                _ => print!("{:>7}", "-"),
            }
        }
        println!();
    }
}

/// One game from a `self-play` trace.
struct TraceGame {
    /// The winner, or `None` for a draw.
    winner: Option<Color>,
    /// The moves, as written.
    moves: Vec<String>,
}

/// Read the games of a `self-play` trace.
fn read_trace(path: &Path) -> anyhow::Result<Vec<TraceGame>> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("could not read trace {}", path.display()))?;
    let mut games = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let winner = match words.first() {
            Some(&"W") => Some(White),
            Some(&"B") => Some(Black),
            Some(&"D") => None,
            _ => bail!("{}: line {}: bad result", path.display(), i + 1),
        };
        if words.len() < 3 {
            bail!("{}: line {}: missing times", path.display(), i + 1);
        }
        let moves = words[3..].iter().map(|m| m.to_string()).collect();
        games.push(TraceGame { winner, moves });
    }
    Ok(games)
}

/// A position taken from a game, with the game's score for
/// the side on move.
struct GamePosition {
    board: Board,
    on_move: Color,
    score: f64,
}

impl GamePosition {
    /// The position's features: 1 for having the move, then
    /// the side on move's surplus of each valued rank.
    fn features(&self) -> [f64; NWEIGHTS] {
        let material = Material::of(&self.board);
        let mut x = [0.0; NWEIGHTS];
        x[0] = 1.0;
        for (i, &rank) in VALUED.iter().enumerate() {
            let count = |color| material.count(Piece { color, rank }) as f64;
            x[i + 1] = count(self.on_move) - count(self.on_move.opponent());
        }
        x
    }
}

/// Replay `game`, checking that its moves are legal and that
/// it ends as recorded, and return its first position with
/// exactly `npieces` pieces before a move, if any.
fn replay(game: &TraceGame, npieces: usize) -> anyhow::Result<Option<GamePosition>> {
    let mut posn = Posn::initial();
    let mut found = None;
    // Once a move has ended the game, its result: the
    // winner, or `None` for a draw.
    let mut ended: Option<Option<Color>> = None;
    for (ply, text) in game.moves.iter().enumerate() {
        if ended.is_some() {
            bail!("moves after the end of the game");
        }
        if found.is_none() && posn.npieces == npieces {
            let score = match game.winner {
                None => 0.5,
                Some(color) if color == posn.on_move => 1.0,
                Some(_) => 0.0,
            };
            found = Some(GamePosition {
                board: posn.board.clone(),
                on_move: posn.on_move,
                score,
            });
        }
        let side = posn.on_move;
        let Some(m) = posn.movegen().into_iter().find(|m| m.to_string() == *text) else {
            bail!("illegal move {} at ply {}", text, ply + 1);
        };
        match posn.make_move(&m).0 {
            None => (),
            Some(KingCapture) => ended = Some(Some(side)),
            Some(MoveLimit) => ended = Some(None),
        }
    }
    // A game no move ended must have ended with the side on
    // move having no legal move, which loses.
    let winner = match ended {
        Some(winner) => winner,
        None if posn.movegen().is_empty() => Some(posn.on_move.opponent()),
        None => bail!("game stops before its end"),
    };
    if winner != game.winner {
        bail!("recorded result does not match the moves");
    }
    Ok(found)
}

/// Fit piece values to the positions with `npieces` pieces
/// in the games of a trace, and again to their table values
/// if `tablebase` is given.
fn run_traces(path: &Path, npieces: usize, tablebase: Option<&Path>) -> anyhow::Result<()> {
    let games = read_trace(path)?;
    let mut positions = Vec::new();
    for (i, game) in games.iter().enumerate() {
        let position =
            replay(game, npieces).with_context(|| format!("{}: game {}", path.display(), i + 1))?;
        positions.extend(position);
    }
    let count = |winner| games.iter().filter(|g| g.winner == winner).count();
    println!(
        "{} games (W {}, B {}, D {}); {} reach {} pieces",
        games.len(),
        count(Some(White)),
        count(Some(Black)),
        count(None),
        positions.len(),
        npieces,
    );
    if positions.is_empty() {
        return Ok(());
    }
    let observe = |score: &dyn Fn(&GamePosition) -> f64| -> Vec<Observation> {
        positions
            .iter()
            .map(|p| Observation {
                x: p.features(),
                score: score(p),
                count: 1.0,
            })
            .collect()
    };
    let mean = |obs: &[Observation]| obs.iter().map(|o| o.score).sum::<f64>() / obs.len() as f64;
    println!();
    println!("Piece values in pawns, from the first {npieces}-piece position of each game:");
    let by_game = observe(&|p| p.score);
    report_fit("game result", &by_game);
    if let Some(dir) = tablebase {
        let mut tables = DiskTablebase::open(dir, 1 << 16)
            .with_context(|| format!("could not open endgame tables in {}", dir.display()))?;
        let mut table_scores = Vec::new();
        for p in &positions {
            let score = match tables.value(&p.board, p.on_move)? {
                Some(Win(_)) => 1.0,
                Some(Draw) => 0.5,
                Some(Loss(_)) => 0.0,
                Some(v) => bail!("table gave {}", v),
                None => bail!("no table for {}", Material::of(&p.board)),
            };
            table_scores.push(score);
        }
        let by_table: Vec<Observation> = by_game
            .iter()
            .zip(&table_scores)
            .map(|(o, &score)| Observation { score, ..*o })
            .collect();
        report_fit("table value", &by_table);
        let agree = by_game
            .iter()
            .zip(&by_table)
            .filter(|(g, t)| g.score == t.score)
            .count();
        // Count the disagreements by kind: the move-40 rule can
        // only turn a table win or loss into a drawn game.
        let mut kinds = [[0usize; 3]; 3];
        for (g, t) in by_game.iter().zip(&by_table) {
            kinds[(t.score * 2.0) as usize][(g.score * 2.0) as usize] += 1;
        }
        println!(
            "{:>11}  mean score {:.3} by game, {:.3} by table; \
             game result matches table value in {} of {}",
            "",
            mean(&by_game),
            mean(&by_table),
            agree,
            positions.len(),
        );
        println!(
            "{:>11}  table win, game draw {}; table loss, game draw {}; \
             table draw, game decided {}; win and loss swapped {}",
            "",
            kinds[2][1],
            kinds[0][1],
            kinds[1][0] + kinds[1][2],
            kinds[2][0] + kinds[0][2],
        );
    } else {
        println!("{:>11}  mean score {:.3}", "", mean(&by_game));
    }
    report_current();
    Ok(())
}

/// Report bad usage and exit.
fn usage(opts: &Options) -> ! {
    let brief = "tune: usage: tune --tablebase DIR | --traces FILE [options]";
    eprint!("{}", opts.usage(brief));
    exit(1);
}

/// Process command-line arguments and fit as instructed.
fn run() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().collect();
    let mut opts = Options::new();
    opts.optopt(
        "",
        "tablebase",
        "fit piece values to the endgame tables in DIR, \
         or with --traces, label positions from them too",
        "DIR",
    );
    opts.optopt(
        "",
        "traces",
        "fit piece values to positions from a self-play trace",
        "FILE",
    );
    opts.optopt(
        "",
        "pieces",
        "with --traces, fit positions with N pieces (default 5)",
        "N",
    );
    let matches = match opts.parse(&args[1..]) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("{}", f);
            usage(&opts);
        }
    };
    let tablebase = matches.opt_str("tablebase").map(PathBuf::from);
    if let Some(trace) = matches.opt_str("traces").map(PathBuf::from) {
        let npieces = match matches.opt_str("pieces").map(|s| s.parse()) {
            None => 5,
            Some(Ok(n)) => n,
            Some(Err(_)) => usage(&opts),
        };
        return run_traces(&trace, npieces, tablebase.as_deref());
    }
    let Some(dir) = tablebase else {
        usage(&opts);
    };

    let tables = read_all(&dir)?;
    let king_captures: u64 = tables.iter().map(|t| t.king_captures).sum();
    let total: u64 = tables.iter().map(|t| t.total()).sum();
    println!(
        "{} tables, {} positions with White on move \
         ({} immediate king captures left out)",
        tables.len(),
        total,
        king_captures,
    );
    println!();
    println!("Piece values in pawns, by number of pieces on the board:");
    let all: Vec<&TableResults> = tables.iter().collect();
    for npieces in 3..=5 {
        let some: Vec<&TableResults> = all
            .iter()
            .copied()
            .filter(|t| t.material.total() == npieces)
            .collect();
        if !some.is_empty() {
            report_fit(&format!("{} pieces", npieces), &observations(&some));
        }
    }
    report_fit("all", &observations(&all));
    report_current();
    report_head_to_head(&tables);
    Ok(())
}

/// Print the current piece values, lined up with the fits.
fn report_current() {
    print!("{:>11}  {:>13} ", "current", "");
    for (i, &rank) in VALUED.iter().enumerate() {
        print!(" {} {:5.2}", Piece { color: Black, rank }, CURRENT[i]);
    }
    println!();
}

fn main() {
    if let Err(e) = run() {
        eprintln!("tune: {:#}", e);
        exit(1);
    }
}
