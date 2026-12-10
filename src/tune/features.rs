// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Fits of positional features for `tune --pawn-ranks` and
//! `tune --mobility`: would the evaluator gain from a
//! feature beyond the material values?
//!
//! Several models are fitted to the same positions and
//! games. The first is the flat model of the other position
//! fits: the move, then the side on move's surplus of each
//! piece. The others add to it or refine it:
//!
//! * By pawn rank: the pawn's single surplus is replaced by
//!   one surplus for each rank, counted from each side's own
//!   end of the board: rank 2 is a pawn that has not moved,
//!   and rank 5 one a step from promotion.
//! * Mobility: the number of legal moves of each side, as
//!   one feature, the side on move's less its opponent's, or
//!   as two.
//!
//! Values are reported in units of the flat model's pawn, so
//! that the models' piece values are comparable, with the
//! improvement in fit of each model over the flat one.

use crate::tournament::{GameObs, fit_logistic};
use crate::*;

use std::f64::consts::LN_2;

/// The ranks a pawn can stand on, counted from its own side
/// of the board, from 1 like chess ranks.
const PAWN_RANKS: [usize; 4] = [2, 3, 4, 5];

/// The pieces valued in every model, after the pawns.
const PIECES: [Rank; 4] = [Knight, Bishop, Rook, Queen];

/// How a model counts mobility.
#[derive(Clone, Copy, PartialEq)]
pub enum Mobility {
    /// Not at all.
    Ignored,
    /// As one feature: the side on move's legal moves less
    /// its opponent's.
    Difference,
    /// As two features: the side on move's legal moves, and
    /// its opponent's.
    Each,
}

/// The features of a model of the game result.
#[derive(Clone, Copy)]
pub struct Model {
    /// A pawn surplus for each pawn rank, not just one.
    pub pawn_ranks: bool,
    /// How mobility is counted.
    pub mobility: Mobility,
}

impl Model {
    /// The flat model.
    pub const FLAT: Model = Model {
        pawn_ranks: false,
        mobility: Mobility::Ignored,
    };

    /// A short description of the model.
    fn describe(&self) -> &'static str {
        match (self.pawn_ranks, self.mobility) {
            (false, Mobility::Ignored) => "flat",
            (true, Mobility::Ignored) => "pawn ranks",
            (_, Mobility::Difference) => "mobility difference",
            (_, Mobility::Each) => "mobility of each side",
        }
    }

    /// The names of the model's features.
    fn names(&self) -> Vec<String> {
        let mut names = vec!["move".to_string()];
        if self.pawn_ranks {
            names.extend(PAWN_RANKS.iter().map(|r| format!("pawn {}", r)));
        } else {
            names.push("pawn".to_string());
        }
        names.extend(PIECES.iter().map(|r| format!("{:?}", r)));
        match self.mobility {
            Mobility::Ignored => (),
            Mobility::Difference => names.push("mobility".to_string()),
            Mobility::Each => {
                names.push("own moves".to_string());
                names.push("their moves".to_string());
            }
        }
        names
    }

    /// The features of a position.
    fn features(&self, p: &GamePosition) -> Vec<f64> {
        let npawn = if self.pawn_ranks { PAWN_RANKS.len() } else { 1 };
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
                    Pawn if self.pawn_ranks => {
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
        if self.mobility != Mobility::Ignored {
            let own = p.board.movegen(p.on_move).len() as f64;
            let theirs = p.board.movegen(p.on_move.opponent()).len() as f64;
            match self.mobility {
                Mobility::Difference => x.push(own - theirs),
                _ => x.extend([own, theirs]),
            }
        }
        x
    }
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

/// The results of fitting each model to some games.
struct Fits {
    /// Each model's values, in the first model's pawns.
    values: Vec<Vec<f64>>,
    /// Each model's improvement in fit over the first, in
    /// bits. Each game has total weight one, so this is in
    /// bits of game-sized evidence.
    gains: Vec<f64>,
}

/// Fit each model to its observations of some games. The
/// first model must have a single pawn surplus as its second
/// feature: its pawn is the unit of value.
fn fit_all(obs: &[Vec<GameObs>]) -> Fits {
    let weight: f64 = obs[0].iter().map(|o| o.count).sum();
    let fits: Vec<(Vec<f64>, f64)> = obs
        .iter()
        .map(|o| {
            let (w, _) = fit_logistic(o, &vec![1e-6; o[0].x.len()]);
            let b = bits(o, &w);
            (w, b)
        })
        .collect();
    let pawn = fits[0].0[1];
    Fits {
        values: fits
            .iter()
            .map(|(w, _)| w.iter().map(|v| v / pawn).collect())
            .collect(),
        gains: fits.iter().map(|(_, b)| (fits[0].1 - b) * weight).collect(),
    }
}

/// Fit the models to the chosen positions of the given
/// traces, and report them, with bootstrap standard
/// deviations over `rounds` resamplings of the games if
/// `rounds` is more than 1. The first model is the
/// reference: see `fit_all()`.
pub fn run_models(
    paths: &[PathBuf],
    selection: &Selection,
    rounds: usize,
    models: &[Model],
) -> anyhow::Result<()> {
    let (games, chosen) = choose_positions(paths, selection)?;
    // For each model, each game's observations.
    let per_game: Vec<Vec<Vec<GameObs>>> = models
        .iter()
        .map(|model| {
            chosen
                .iter()
                .map(|game| {
                    game.iter()
                        .map(|(p, weight)| GameObs {
                            x: model.features(p),
                            score: p.score,
                            count: *weight,
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let npositions: usize = chosen.iter().map(Vec::len).sum();
    println!(
        "{} games; {} positions from {} games, {}",
        games.len(),
        npositions,
        chosen.len(),
        selection.describe(),
    );
    let fits = fit_all(&per_game.iter().map(|g| g.concat()).collect::<Vec<_>>());

    let mut sds: Vec<Vec<f64>> = fits
        .values
        .iter()
        .map(|v| vec![f64::NAN; v.len()])
        .collect();
    let mut gain_sds = vec![f64::NAN; models.len()];
    if rounds > 1 {
        let mut rng = fastrand::Rng::with_seed(0);
        let mut samples = Vec::with_capacity(rounds);
        for _ in 0..rounds {
            let picks: Vec<usize> = (0..chosen.len())
                .map(|_| rng.usize(..chosen.len()))
                .collect();
            let obs: Vec<Vec<GameObs>> = per_game
                .iter()
                .map(|g| picks.iter().flat_map(|&i| g[i].iter().cloned()).collect())
                .collect();
            samples.push(fit_all(&obs));
        }
        let sd = |get: &dyn Fn(&Fits) -> f64| {
            let mean = samples.iter().map(get).sum::<f64>() / rounds as f64;
            let var =
                samples.iter().map(|s| (get(s) - mean).powi(2)).sum::<f64>() / (rounds - 1) as f64;
            var.sqrt()
        };
        for (m, model_sds) in sds.iter_mut().enumerate() {
            for (i, d) in model_sds.iter_mut().enumerate() {
                *d = sd(&|s| s.values[m][i]);
            }
        }
        for (m, d) in gain_sds.iter_mut().enumerate() {
            *d = sd(&|s| s.gains[m]);
        }
    }

    let show = |v: f64, sd: f64| {
        if sd.is_nan() {
            format!("{:>13.2}", v)
        } else {
            format!("{:>13}", format!("{:.2} ± {:.2}", v, sd))
        }
    };
    println!();
    println!("Values in pawns of the {} model:", models[0].describe());
    for (m, model) in models.iter().enumerate() {
        print!("{:>22}", "");
        for name in model.names() {
            print!(" {:>13}", name);
        }
        println!();
        print!("{:>22}", model.describe());
        for (v, sd) in fits.values[m].iter().zip(&sds[m]) {
            print!(" {}", show(*v, *sd));
        }
        println!();
    }
    println!();
    for (m, model) in models.iter().enumerate().skip(1) {
        println!(
            "{} improves the fit by {:.1} ± {:.1} bits in all, {:.4} bits a game.",
            model.describe(),
            fits.gains[m],
            gain_sds[m],
            fits.gains[m] / chosen.len() as f64,
        );
    }
    if models.iter().any(|m| m.mobility != Mobility::Ignored) {
        let (mut own, mut theirs, mut weight) = (0.0, 0.0, 0.0);
        for (p, w) in chosen.iter().flatten() {
            own += w * p.board.movegen(p.on_move).len() as f64;
            theirs += w * p.board.movegen(p.on_move.opponent()).len() as f64;
            weight += w;
        }
        println!(
            "Mean legal moves: {:.1} for the side on move, {:.1} for its opponent.",
            own / weight,
            theirs / weight,
        );
    }
    Ok(())
}
