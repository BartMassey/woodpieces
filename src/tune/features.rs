// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Fits of positional features for `tune --pawn-ranks`: is a
//! pawn's value worth splitting by how far it has advanced?
//!
//! Two models are fitted to the same positions and games:
//! the flat model of the other position fits (the move, then
//! the side on move's surplus of each piece), and a model in
//! which the pawn's single surplus is replaced by one surplus
//! for each pawn rank, counted from each side's own end of
//! the board: rank 2 is a pawn that has not moved, and rank 5
//! one a step from promotion. Values are reported in units
//! of the flat model's pawn, so the piece values of the two
//! models are comparable.

use crate::tournament::{GameObs, fit_logistic};
use crate::*;

use std::f64::consts::LN_2;

/// The ranks a pawn can stand on, counted from its own side
/// of the board, from 1 like chess ranks.
const PAWN_RANKS: [usize; 4] = [2, 3, 4, 5];

/// The pieces valued in both models, after the pawns.
const PIECES: [Rank; 4] = [Knight, Bishop, Rook, Queen];

/// Number of flat-model features: the move, the pawn, then
/// the other pieces.
const NFLAT: usize = 2 + PIECES.len();

/// Number of ranked-model features: the move, a pawn on each
/// rank, then the other pieces.
const NRANKED: usize = 1 + PAWN_RANKS.len() + PIECES.len();

/// The features of a position: the move, then the side on
/// move's surplus of pawns, by rank if `ranked`, then of
/// each other piece.
fn features(p: &GamePosition, ranked: bool) -> Vec<f64> {
    let npawn = if ranked { PAWN_RANKS.len() } else { 1 };
    let mut x = vec![0.0; 1 + npawn + PIECES.len()];
    x[0] = 1.0;
    for (row, squares) in p.board.squares.iter().enumerate() {
        for square in squares {
            let Full(piece) = *square else {
                continue;
            };
            let sign = if piece.color == p.on_move { 1.0 } else { -1.0 };
            let k = match piece.rank {
                King => continue,
                Pawn if ranked => {
                    let rank = match piece.color {
                        White => row + 1,
                        Black => NROWS - row,
                    };
                    let i = PAWN_RANKS.iter().position(|&r| r == rank);
                    1 + i.expect("pawn on its first or last rank")
                }
                Pawn => 1,
                rank => 1 + npawn + PIECES.iter().position(|&r| r == rank).unwrap(),
            };
            x[k] += sign;
        }
    }
    x
}

/// Weighted mean cross-entropy of the fitted model on the
/// observations, in bits.
fn bits(obs: &[GameObs], w: &[f64]) -> f64 {
    let (mut total, mut weight) = (0.0, 0.0);
    for o in obs {
        let s: f64 = w.iter().zip(&o.x).map(|(w, x)| w * x).sum();
        let p = sigmoid(s).clamp(1e-12, 1.0 - 1e-12);
        total -= o.count * (o.score * p.ln() + (1.0 - o.score) * (1.0 - p).ln());
        weight += o.count;
    }
    total / weight / LN_2
}

/// The results of fitting both models to some games.
struct Fits {
    /// The flat model's values, in flat pawns.
    flat: Vec<f64>,
    /// The ranked model's values, in flat pawns.
    ranked: Vec<f64>,
    /// The ranked model's improvement in fit, in bits. Each
    /// game has total weight one, so this is in bits of
    /// game-sized evidence.
    gain: f64,
}

/// Fit both models to the observations of some games.
fn fit_both(flat: &[GameObs], ranked: &[GameObs]) -> Fits {
    let (wf, _) = fit_logistic(flat, &[1e-6; NFLAT]);
    let (wr, _) = fit_logistic(ranked, &[1e-6; NRANKED]);
    let pawn = wf[1];
    let weight: f64 = flat.iter().map(|o| o.count).sum();
    Fits {
        flat: wf.iter().map(|w| w / pawn).collect(),
        ranked: wr.iter().map(|w| w / pawn).collect(),
        gain: (bits(flat, &wf) - bits(ranked, &wr)) * weight,
    }
}

/// Fit the flat and the ranked models to the chosen
/// positions of the given traces, and report both, with
/// bootstrap standard deviations over `rounds` resamplings
/// of the games if `rounds` is more than 1.
pub fn run_pawn_ranks(
    paths: &[PathBuf],
    selection: &Selection,
    rounds: usize,
) -> anyhow::Result<()> {
    let (games, chosen) = choose_positions(paths, selection)?;
    let observe = |ranked: bool| -> Vec<Vec<GameObs>> {
        chosen
            .iter()
            .map(|game| {
                game.iter()
                    .map(|(p, weight)| GameObs {
                        x: features(p, ranked),
                        score: p.score,
                        count: *weight,
                    })
                    .collect()
            })
            .collect()
    };
    let (flat, ranked) = (observe(false), observe(true));
    let npositions: usize = chosen.iter().map(Vec::len).sum();
    println!(
        "{} games; {} positions from {} games, {}",
        games.len(),
        npositions,
        chosen.len(),
        selection.describe(),
    );
    let Fits {
        flat: vf,
        ranked: vr,
        gain,
    } = fit_both(&flat.concat(), &ranked.concat());

    let mut sd_flat = [f64::NAN; NFLAT];
    let mut sd_ranked = [f64::NAN; NRANKED];
    let mut sd_gain = f64::NAN;
    if rounds > 1 {
        let mut rng = fastrand::Rng::with_seed(0);
        let mut samples = Vec::with_capacity(rounds);
        for _ in 0..rounds {
            let picks: Vec<usize> = (0..chosen.len())
                .map(|_| rng.usize(..chosen.len()))
                .collect();
            let resample = |per_game: &[Vec<GameObs>]| -> Vec<GameObs> {
                picks
                    .iter()
                    .flat_map(|&g| per_game[g].iter().cloned())
                    .collect()
            };
            samples.push(fit_both(&resample(&flat), &resample(&ranked)));
        }
        let sd = |get: &dyn Fn(&Fits) -> f64| {
            let mean = samples.iter().map(get).sum::<f64>() / rounds as f64;
            let var =
                samples.iter().map(|s| (get(s) - mean).powi(2)).sum::<f64>() / (rounds - 1) as f64;
            var.sqrt()
        };
        for (i, d) in sd_flat.iter_mut().enumerate() {
            *d = sd(&|s| s.flat[i]);
        }
        for (i, d) in sd_ranked.iter_mut().enumerate() {
            *d = sd(&|s| s.ranked[i]);
        }
        sd_gain = sd(&|s| s.gain);
    }

    let show = |v: f64, sd: f64| {
        if sd.is_nan() {
            format!("{:6.2}      ", v)
        } else {
            format!("{:6.2} ± {:4.2}", v, sd)
        }
    };
    let piece_names: Vec<String> = PIECES.iter().map(|r| format!("{:?}", r)).collect();
    println!();
    println!("Values in pawns of the flat model:");
    println!(
        "{:>7} {:>13} {:>13} {:>13} {:>13} {:>13} {:>13}",
        "", "move", "pawn", piece_names[0], piece_names[1], piece_names[2], piece_names[3]
    );
    print!("{:>7}", "flat");
    for i in 0..NFLAT {
        print!(" {}", show(vf[i], sd_flat[i]));
    }
    println!();
    println!(
        "{:>7} {:>13} {:>13} {:>13} {:>13} {:>13} {:>13} {:>13} {:>13} {:>13}",
        "",
        "move",
        "pawn 2",
        "pawn 3",
        "pawn 4",
        "pawn 5",
        piece_names[0],
        piece_names[1],
        piece_names[2],
        piece_names[3]
    );
    print!("{:>7}", "ranked");
    for i in 0..NRANKED {
        print!(" {}", show(vr[i], sd_ranked[i]));
    }
    println!();
    let mut counts = [0.0; 4];
    for (p, weight) in chosen.iter().flatten() {
        let x = features(p, true);
        for (c, v) in counts.iter_mut().zip(&x[1..=4]) {
            *c += weight * v.abs();
        }
    }
    let total: f64 = counts.iter().sum();
    println!(
        "{:>7} {:>13} {}",
        "share",
        "",
        counts
            .iter()
            .map(|c| format!("{:>13.2}", c / total))
            .collect::<Vec<_>>()
            .join(" "),
    );
    println!();
    println!(
        "Ranking pawns improves the fit by {:.1} ± {:.1} bits in all, \
         {:.4} bits a game.",
        gain,
        sd_gain,
        gain / chosen.len() as f64,
    );
    Ok(())
}
