// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Tournament analysis for `tune`: Bradley-Terry fits of game
//! results, by player (`--players`) and as a function of the
//! piece values (`--clop`). See `doc/eval/plan.md`.
//!
//! # The Model
//!
//! White's expected score in a game, counting a draw as half
//! a win, is modeled as `σ(h + s_W - s_B)`, where `σ` is the
//! logistic function, `h` is the advantage of playing White,
//! and `s_W` and `s_B` are the strengths of White's and
//! Black's players. As in the position fits, draws count as
//! half a win and half a loss. Strengths are in logits;
//! multiplying by 400 / ln 10 puts them in Elo.
//!
//! With `--players`, each weights file has its own strength,
//! measured from the original weights.
//!
//! With `--clop`, strength is a quadratic function of the
//! piece values, which lets every game inform the estimate
//! for every set of values, in the spirit of Coulom's CLOP.
//! Each step fits the model to every game so far, chooses a
//! new center, and writes the next batch of players, sampled
//! around the center, with a schedule in which each plays a
//! pair of games, one with each color, against the center.
//! The new center maximizes the predicted gain over the
//! starting center less one standard error of that gain, so
//! it moves only as far as the games justify, and lies
//! within one spread of the last center.

// Index loops are clearer than iterators for the small
// linear algebra here.
#![allow(clippy::needless_range_loop)]

use crate::*;

use anyhow::{Context, anyhow};

use std::collections::HashMap;
use std::f64::consts::LN_10;
use std::fs;
use std::path::{Path, PathBuf};

/// Elo per logit.
const ELO: f64 = 400.0 / LN_10;

/// One observation for a logistic fit: its features, the
/// score to predict, and its weight.
#[derive(Clone)]
pub struct GameObs {
    pub x: Vec<f64>,
    pub score: f64,
    pub count: f64,
}

/// White's score in a game.
fn white_score(game: &TraceGame) -> f64 {
    match game.winner {
        Some(White) => 1.0,
        Some(Black) => 0.0,
        None => 0.5,
    }
}

/// Read and combine the games of the given traces.
fn read_traces(paths: &[PathBuf]) -> anyhow::Result<Vec<TraceGame>> {
    let mut games = Vec::new();
    for path in paths {
        games.extend(read_trace(path)?);
    }
    Ok(games)
}

/// Solve `a x = b` by Gaussian elimination with partial
/// pivoting. `a` must not be singular.
fn solve_dyn(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap();
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..n {
            let f = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let rest: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - rest) / a[row][row];
    }
    x
}

/// The inverse of the nonsingular matrix `a`.
fn invert(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = a.len();
    let columns: Vec<Vec<f64>> = (0..n)
        .map(|j| {
            let e: Vec<f64> = (0..n).map(|i| if i == j { 1.0 } else { 0.0 }).collect();
            solve_dyn(a.to_vec(), e)
        })
        .collect();
    (0..n)
        .map(|i| (0..n).map(|j| columns[j][i]).collect())
        .collect()
}

/// Fit `P(White scores) = σ(w · x)` by weighted maximum
/// likelihood, with a penalty of `ridge[i] w[i]² / 2` on each weight,
/// using Newton's method. The penalty is a Gaussian prior
/// with variance `1 / ridge[i]`. Returns the weights and
/// their covariance, the inverse of the Hessian at the
/// optimum.
pub fn fit_logistic(obs: &[GameObs], ridge: &[f64]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = ridge.len();
    let mut w = vec![0.0; n];
    let mut hess = vec![vec![0.0; n]; n];
    for _ in 0..100 {
        let mut grad = vec![0.0; n];
        hess = vec![vec![0.0; n]; n];
        for o in obs {
            let s: f64 = (0..n).map(|i| w[i] * o.x[i]).sum();
            let p = sigmoid(s);
            for i in 0..n {
                grad[i] += o.count * (p - o.score) * o.x[i];
                for j in 0..n {
                    hess[i][j] += o.count * p * (1.0 - p) * o.x[i] * o.x[j];
                }
            }
        }
        for i in 0..n {
            grad[i] += ridge[i] * w[i];
            hess[i][i] += ridge[i];
        }
        let step = solve_dyn(hess.clone(), grad);
        for i in 0..n {
            w[i] -= step[i];
        }
        if step.iter().all(|s| s.abs() < 1e-10) {
            break;
        }
    }
    (w, invert(&hess))
}

/// The name of the player behind a recorded weights file.
fn player_name(eval: &Option<String>) -> String {
    eval.clone().unwrap_or_else(|| "original".to_string())
}

/// Fit a strength to each player in the given traces, and
/// report the strengths and the advantage of playing White.
pub fn run_players(paths: &[PathBuf]) -> anyhow::Result<()> {
    let games = read_traces(paths)?;
    let mut names: Vec<String> = games
        .iter()
        .flat_map(|g| g.evals.iter().map(player_name))
        .collect();
    names.sort();
    names.dedup();
    let reference = if names.iter().any(|n| n == "original") {
        "original".to_string()
    } else {
        names[0].clone()
    };
    let others: Vec<&String> = names.iter().filter(|n| **n != reference).collect();
    let index = |name: &String| others.iter().position(|n| *n == name);
    let obs: Vec<GameObs> = games
        .iter()
        .map(|g| {
            let mut x = vec![0.0; others.len() + 1];
            x[0] = 1.0;
            for (eval, sign) in g.evals.iter().zip([1.0, -1.0]) {
                if let Some(i) = index(&player_name(eval)) {
                    x[i + 1] += sign;
                }
            }
            GameObs {
                x,
                score: white_score(g),
                count: 1.0,
            }
        })
        .collect();
    let mut ridge = vec![1e-6; others.len() + 1];
    ridge[0] = 0.0;
    let (w, cov) = fit_logistic(&obs, &ridge);
    println!("{} games, {} players", games.len(), names.len());
    println!(
        "playing White: {:+.0} ± {:.0} Elo",
        w[0] * ELO,
        cov[0][0].sqrt() * ELO
    );
    println!();
    println!(
        "{:>32} {:>6} {:>5} {:>5} {:>5} {:>6}  {:>13}",
        "player", "games", "won", "drawn", "lost", "score", "Elo"
    );
    for name in &names {
        let (mut won, mut drawn, mut lost) = (0, 0, 0);
        for g in &games {
            for (side, eval) in [White, Black].iter().zip(&g.evals) {
                if player_name(eval) != *name {
                    continue;
                }
                match g.winner {
                    None => drawn += 1,
                    Some(c) if c == *side => won += 1,
                    Some(_) => lost += 1,
                }
            }
        }
        let n = won + drawn + lost;
        let score = (won as f64 + 0.5 * drawn as f64) / n as f64;
        let elo = match index(name) {
            Some(i) => format!(
                "{:+.0} ± {:.0}",
                w[i + 1] * ELO,
                cov[i + 1][i + 1].sqrt() * ELO
            ),
            None => "0 (reference)".to_string(),
        };
        println!(
            "{:>32} {:>6} {:>5} {:>5} {:>5} {:>6.3}  {:>13}",
            name, n, won, drawn, lost, score, elo
        );
    }
    Ok(())
}

/// The pieces whose values are tuned. The pawn is the unit.
const TUNED: [Rank; 4] = [Knight, Bishop, Rook, Queen];

/// Number of quadratic-model terms: one for each tuned piece
/// and one for each pair of tuned pieces, a piece with itself
/// included.
const NQUAD: usize = 4 + 10;

/// Settings for one step of the CLOP-like search.
pub struct Clop {
    /// Directory of players, schedules and traces.
    pub dir: PathBuf,
    /// More traces to fit, such as earlier matches.
    pub traces: Vec<PathBuf>,
    /// Piece values, in pawns, at the starting center.
    pub center: [f64; 4],
    /// Spread of the sampled values, in pawns: one standard
    /// deviation. Model coordinates are measured in spreads
    /// from the starting center.
    pub spread: [f64; 4],
    /// Number of players to propose.
    pub propose: usize,
}

/// Tuned piece values, in pawns, of the weights in a file, or
/// of the original weights, which games played without a
/// weights file used before the default weights had more
/// than piece values.
fn tuned_values(eval: &Option<String>) -> anyhow::Result<[f64; 4]> {
    let weights = match eval {
        Some(path) => Eval::load(path).map_err(|e| anyhow!("{}: {}", path, e))?,
        None => Eval::ORIGINAL,
    };
    let value = |rank| weights.piece_value(Piece { color: White, rank }) as f64;
    let pawn = value(Pawn);
    Ok(TUNED.map(|rank| value(rank) / pawn))
}

/// The quadratic-model terms at model coordinates `z`.
fn quad_terms(z: &[f64; 4]) -> [f64; NQUAD] {
    let mut t = [0.0; NQUAD];
    t[..4].copy_from_slice(z);
    let mut k = 4;
    for i in 0..4 {
        for j in i..4 {
            t[k] = z[i] * z[j];
            k += 1;
        }
    }
    t
}

/// Write a weights file with the given tuned piece values.
fn write_weights(path: &Path, comment: &str, values: &[f64; 4]) -> anyhow::Result<()> {
    let text = format!(
        "# {}\n# Material values of the pieces, in pawns.\n\
         [pieces]\npawn = 1.0\nknight = {:.3}\nbishop = {:.3}\n\
         rook = {:.3}\nqueen = {:.3}\n",
        comment, values[0], values[1], values[2], values[3],
    );
    fs::write(path, text).with_context(|| format!("could not write {}", path.display()))
}

/// A sample from the standard normal distribution, by the
/// Box-Muller method.
fn normal(rng: &mut fastrand::Rng) -> f64 {
    let u = 1.0 - rng.f64();
    let v = rng.f64();
    (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
}

/// Take one step of the CLOP-like search: fit the quadratic
/// model to every game so far, report it, choose a new
/// center, and write the next batch of players and its
/// schedule. Prints the schedule's path on standard output,
/// and the report on standard error.
pub fn run_clop(clop: &Clop) -> anyhow::Result<()> {
    fs::create_dir_all(&clop.dir)?;
    let mut traces = clop.traces.clone();
    let mut schedules = 0;
    let mut last_center = None;
    let mut entries: Vec<PathBuf> = fs::read_dir(&clop.dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.ends_with("-trace.txt") {
            traces.push(path);
        } else if name.ends_with("-schedule.txt") {
            schedules += 1;
        } else if name.ends_with("-center.toml") {
            last_center = Some(path.to_string_lossy().to_string());
        }
    }
    let games = read_traces(&traces)?;

    // Model coordinates of each player.
    let mut coords: HashMap<String, [f64; 4]> = HashMap::new();
    let mut coord = |eval: &Option<String>| -> anyhow::Result<[f64; 4]> {
        let name = player_name(eval);
        if let Some(z) = coords.get(&name) {
            return Ok(*z);
        }
        let v = tuned_values(eval)?;
        let z: [f64; 4] = std::array::from_fn(|i| (v[i] - clop.center[i]) / clop.spread[i]);
        coords.insert(name, z);
        Ok(z)
    };
    let mut obs = Vec::new();
    for g in &games {
        let tw = quad_terms(&coord(&g.evals[0])?);
        let tb = quad_terms(&coord(&g.evals[1])?);
        let mut x = vec![1.0];
        x.extend((0..NQUAD).map(|k| tw[k] - tb[k]));
        obs.push(GameObs {
            x,
            score: white_score(g),
            count: 1.0,
        });
    }
    let original = coord(&None)?;
    let mut ridge = vec![1.0; NQUAD + 1];
    ridge[0] = 0.0;
    let (w, cov) = if obs.is_empty() {
        let cov = (0..=NQUAD)
            .map(|i| {
                (0..=NQUAD)
                    .map(|j| if i == j { 1.0 } else { 0.0 })
                    .collect()
            })
            .collect();
        (vec![0.0; NQUAD + 1], cov)
    } else {
        fit_logistic(&obs, &ridge)
    };

    // Predicted strength gain from `from` to `to`, with its
    // standard error, in logits.
    let gain = |to: &[f64; 4], from: &[f64; 4]| -> (f64, f64) {
        let (tt, tf) = (quad_terms(to), quad_terms(from));
        let d: Vec<f64> = (0..NQUAD).map(|k| tt[k] - tf[k]).collect();
        let mean: f64 = (0..NQUAD).map(|k| w[k + 1] * d[k]).sum();
        let var: f64 = (0..NQUAD)
            .map(|i| {
                (0..NQUAD)
                    .map(|j| d[i] * cov[i + 1][j + 1] * d[j])
                    .sum::<f64>()
            })
            .sum();
        (mean, var.max(0.0).sqrt())
    };

    // Search the box of two spreads around the starting
    // center for the best predicted gain, and the part of
    // the box within one spread of the last center for the
    // best pessimistic gain: the trust region keeps a model
    // fitted to few games from moving the center far.
    let start = [0.0; 4];
    let last = match &last_center {
        Some(path) => coord(&Some(path.clone()))?,
        None => start,
    };
    let in_box = |z: &[f64; 4]| z.iter().all(|c| c.abs() <= 2.0);
    let mut rng = fastrand::Rng::with_seed(games.len() as u64);
    let lcb = |z: &[f64; 4]| {
        let (mean, se) = gain(z, &start);
        mean - se
    };
    let (mut best, mut best_lcb) = (last, lcb(&last));
    let (mut peak, mut peak_gain) = (start, 0.0);
    for _ in 0..50_000 {
        let z: [f64; 4] = std::array::from_fn(|_| 4.0 * rng.f64() - 2.0);
        let (mean, _) = gain(&z, &start);
        if mean > peak_gain {
            (peak, peak_gain) = (z, mean);
        }
        let near: [f64; 4] = std::array::from_fn(|i| last[i] + 2.0 * rng.f64() - 1.0);
        let dist2: f64 = (0..4).map(|i| (near[i] - last[i]).powi(2)).sum();
        if dist2 <= 1.0 && in_box(&near) && lcb(&near) > best_lcb {
            (best, best_lcb) = (near, lcb(&near));
        }
    }
    let values = |z: &[f64; 4]| -> [f64; 4] {
        std::array::from_fn(|i| (clop.center[i] + z[i] * clop.spread[i]).max(0.25))
    };
    let show = |z: &[f64; 4]| {
        let v = values(z);
        format!("n {:.2} b {:.2} r {:.2} q {:.2}", v[0], v[1], v[2], v[3])
    };
    let elo = |(mean, se): (f64, f64)| format!("{:+.0} ± {:.0} Elo", mean * ELO, se * ELO);
    eprintln!(
        "step {}: {} games from {} traces; playing White {:+.0} ± {:.0} Elo",
        schedules,
        games.len(),
        traces.len(),
        w[0] * ELO,
        cov[0][0].sqrt() * ELO,
    );
    eprintln!(
        "  model peak  {}: {} over start",
        show(&peak),
        elo(gain(&peak, &start))
    );
    eprintln!(
        "  new center  {}: {} over start, {} over original",
        show(&best),
        elo(gain(&best, &start)),
        elo(gain(&best, &original)),
    );
    eprintln!(
        "  start       {}: {} over original",
        show(&start),
        elo(gain(&start, &original)),
    );

    // Write the next batch.
    let step = format!("g{:03}", schedules);
    let file = |name: &str| clop.dir.join(format!("{}-{}.toml", step, name));
    let center_path = file("center");
    write_weights(
        &center_path,
        &format!("CLOP step {} center.", schedules),
        &values(&best),
    )?;
    let center_name = center_path.to_string_lossy().to_string();
    let mut schedule = String::new();
    for k in 0..clop.propose {
        let z: [f64; 4] = std::array::from_fn(|i| (best[i] + normal(&mut rng)).clamp(-2.5, 2.5));
        let path = file(&format!("p{:02}", k));
        write_weights(
            &path,
            &format!("CLOP step {} player {}.", schedules, k),
            &values(&z),
        )?;
        let name = path.to_string_lossy().to_string();
        schedule.push_str(&format!(
            "{} {}\n{} {}\n",
            name, center_name, center_name, name
        ));
    }
    let schedule_path = clop.dir.join(format!("{}-schedule.txt", step));
    fs::write(&schedule_path, schedule)
        .with_context(|| format!("could not write {}", schedule_path.display()))?;
    println!("{}", schedule_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fit recovers a White advantage and a strength
    /// difference from simulated games, and its standard
    /// errors match their scatter.
    #[test]
    fn logistic_fit_recovers_strengths() {
        let truth = [0.3, -0.5];
        let mut rng = fastrand::Rng::with_seed(1);
        let obs: Vec<GameObs> = (0..20_000)
            .map(|i| {
                let x = vec![1.0, if i % 2 == 0 { 1.0 } else { -1.0 }];
                let p = sigmoid(truth[0] * x[0] + truth[1] * x[1]);
                let score = if rng.f64() < p { 1.0 } else { 0.0 };
                GameObs {
                    x,
                    score,
                    count: 1.0,
                }
            })
            .collect();
        let (w, cov) = fit_logistic(&obs, &[0.0, 1e-6]);
        for i in 0..2 {
            let se = cov[i][i].sqrt();
            assert!(se > 0.01 && se < 0.02, "standard error {}", se);
            assert!((w[i] - truth[i]).abs() < 4.0 * se, "{:?}", w);
        }
    }

    #[test]
    fn inverse_is_inverse() {
        let a = vec![
            vec![4.0, 1.0, 0.5],
            vec![1.0, 3.0, 0.2],
            vec![0.5, 0.2, 2.0],
        ];
        let inv = invert(&a);
        for i in 0..3 {
            for j in 0..3 {
                let p: f64 = (0..3).map(|k| a[i][k] * inv[k][j]).sum();
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((p - want).abs() < 1e-12);
            }
        }
    }
}
