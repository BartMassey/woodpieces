// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Position evaluation, both full and incremental.

use crate::board::*;
use crate::moves::*;
#[cfg(test)]
use crate::posn::*;

use serde::Deserialize;
use thiserror::Error;

use std::cmp::Ordering;
use std::cmp::Ordering::*;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::str::FromStr;

/// Value of current position.
#[derive(Clone, Copy, Debug)]
pub enum PosnValue {
    /// Given side can win in n moves.
    Win(usize),
    /// Given side will lose in n moves.
    Loss(usize),
    /// Game is a definite draw.
    Draw,
    /// Game is still in progress, with given estimated
    /// value.
    Playing(f32),
}
pub use self::PosnValue::*;

impl fmt::Display for PosnValue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match *self {
            Win(n) => write!(f, "+ [{}]", n),
            Loss(n) => write!(f, "- [{}]", n),
            Draw => write!(f, "="),
            Playing(val) => write!(f, "{:+.2}", val),
        }
    }
}

impl Ord for PosnValue {
    fn cmp(&self, other: &Self) -> Ordering {
        match *self {
            Win(n) => match *other {
                Win(m) => m.cmp(&n),
                _ => Greater,
            },
            Loss(n) => match *other {
                Loss(m) => n.cmp(&m),
                _ => Less,
            },
            Draw => match *other {
                Win(_) => Less,
                Loss(_) => Greater,
                Draw => Equal,
                Playing(ov) => {
                    if ov == 0.0 {
                        Equal
                    } else if ov < 0.0 {
                        Greater
                    } else {
                        Less
                    }
                }
            },
            Playing(sv) => match *other {
                Win(_) => Less,
                Loss(_) => Greater,
                Draw => {
                    if sv == 0.0 {
                        Equal
                    } else if sv < 0.0 {
                        Less
                    } else {
                        Greater
                    }
                }
                Playing(ov) => {
                    if sv < ov {
                        Less
                    } else if sv > ov {
                        Greater
                    } else {
                        Equal
                    }
                }
            },
        }
    }
}

impl PartialOrd for PosnValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[test]
fn posnvalue_ord_tests() {
    let values = [
        Loss(1),
        Loss(2),
        Playing(-1.0),
        Playing(-0.5),
        Draw,
        Playing(0.5),
        Playing(1.0),
        Win(3),
        Win(2),
    ];
    for i in 0..values.len() {
        for j in 0..values.len() {
            if i < j {
                assert!(values[i] < values[j]);
            } else if i > j {
                assert!(values[i] > values[j]);
            } else {
                assert!(values[i] == values[j]);
            }
        }
    }
    for &value in &values {
        if value < Draw {
            assert!(value < Playing(0.0));
        } else if value > Draw {
            assert!(value > Playing(0.0));
        } else {
            assert!(value == Playing(0.0));
        }
    }
}

impl PartialEq for PosnValue {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Equal
    }
}

impl Eq for PosnValue {}

/// Position evaluation weights. Each searching player owns
/// an `Eval`, and its search keeps the evaluation of the
/// position it is at up to date, move by move, with
/// `move_delta()`.
///
/// Weights files are TOML, and name each piece, so that a
/// hand-edited file cannot get the pieces mixed up. Every
/// piece must be given, and nothing else may be. This is
/// `evals/original.toml`, the hand-picked values the
/// engine has always used:
///
/// ```toml
/// # Material values of the pieces, in pawns.
/// [pieces]
/// pawn = 1.0
/// knight = 1.5
/// bishop = 3.0
/// rook = 4.0
/// queen = 6.0
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eval {
    /// Material values of the pieces other than the king,
    /// indexed by rank.
    piece_values: [f32; NRANKS - 1],
}

/// The layout of an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvalFile {
    pieces: PieceValues,
}

/// The piece values in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PieceValues {
    pawn: f32,
    knight: f32,
    bishop: f32,
    rook: f32,
    queen: f32,
}

/// Failure to read an evaluation weights file.
#[derive(Error, Debug)]
pub enum EvalFileError {
    #[error("could not read weights file: {0}")]
    ErrEvalRead(#[from] io::Error),
    #[error("bad weights file: {0}")]
    ErrEvalParse(#[from] toml::de::Error),
}
pub use EvalFileError::*;

impl Default for Eval {
    fn default() -> Self {
        Eval::ORIGINAL
    }
}

impl FromStr for Eval {
    type Err = toml::de::Error;

    /// Read weights in the weights file format.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let EvalFile { pieces: p } = toml::from_str(s)?;
        Ok(Eval {
            piece_values: [p.pawn, p.knight, p.bishop, p.rook, p.queen],
        })
    }
}

impl Eval {
    /// The hand-picked weights the engine has always used.
    pub const ORIGINAL: Eval = Eval {
        piece_values: [1.0, 1.5, 3.0, 4.0, 6.0],
    };

    /// Read weights from the weights file at `path`.
    pub fn load(path: impl AsRef<Path>) -> Result<Eval, EvalFileError> {
        Ok(fs::read_to_string(path)?.parse()?)
    }

    /// Material value of a piece. Should not be called with
    /// a King.
    pub fn piece_value(&self, piece: Piece) -> f32 {
        match piece.rank {
            King => panic!("king has no defined value"),
            r => self.piece_values[r as usize],
        }
    }

    /// Material value of the board for the given side: the
    /// value of its pieces less the value of its opponent's.
    pub fn material(&self, board: &Board, on_move: Color) -> f32 {
        let mut value = 0.0;
        for square in board.squares.iter().flatten() {
            if let Full(piece) = *square
                && piece.rank != King
            {
                let pv = self.piece_value(piece);
                if piece.color == on_move {
                    value += pv;
                } else {
                    value -= pv;
                }
            }
        }
        value
    }

    /// The change in material value, for the side that
    /// moved, from move `m`, just made on `board` with undo
    /// information `undo`. The move must not have captured a
    /// king.
    pub fn move_delta(&self, board: &Board, m: &Move, undo: &Undo) -> f32 {
        let square_value = |s: Square| match s {
            Empty => 0.0,
            Full(piece) if piece.rank == King => 0.0,
            Full(piece) => self.piece_value(piece),
        };

        if let Some(King) = undo.dest.rank() {
            panic!("move delta for a king capture")
        };
        let (_, (re, ce)) = m.coords();
        // The destination value differs from the source value
        // only for a promotion.
        square_value(board.squares[re][ce]) - square_value(undo.source) + square_value(undo.dest)
    }
}

impl PosnValue {
    /// This routine negates a position value in all the cases.
    pub fn negate(self) -> Self {
        match self {
            Playing(s) => Playing(-s),
            Win(n) => Loss(n),
            Loss(n) => Win(n),
            Draw => Draw,
        }
    }

    /// Indicate whether the given value is final or
    /// still playing.
    pub fn terminal(self) -> bool {
        !matches!(self, Playing(_))
    }
}

#[test]
fn original_weights_file() {
    let eval: Eval = include_str!("../../evals/original.toml").parse().unwrap();
    assert_eq!(eval, Eval::ORIGINAL);
}

#[test]
fn weights_file_errors() {
    let good = include_str!("../../evals/original.toml");
    assert!(good.replace("knight", "knigt").parse::<Eval>().is_err());
    let missing: Vec<&str> = good.lines().filter(|l| !l.starts_with("queen")).collect();
    assert!(missing.join("\n").parse::<Eval>().is_err());
    assert!(format!("{}king = 100.0\n", good).parse::<Eval>().is_err());
}

#[test]
fn move_delta_tracks_material() {
    // Values chosen to be exact in binary, so that
    // incremental and full sums agree exactly.
    let eval: Eval = "[pieces]\n\
         pawn = 0.75\n\
         knight = 2.25\n\
         bishop = 1.125\n\
         rook = 5.5\n\
         queen = 3.25\n"
        .parse()
        .unwrap();
    for _ in 0..50 {
        let mut posn = Posn::initial();
        let mut score = eval.material(&posn.board, posn.on_move);
        loop {
            let moves = posn.movegen();
            if moves.is_empty() {
                break;
            }
            let m = moves[fastrand::usize(..moves.len())];
            let (result, undo) = posn.make_move(&m);
            if result.is_some() {
                break;
            }
            score = -(score + eval.move_delta(&posn.board, &m, &undo));
            assert_eq!(score, eval.material(&posn.board, posn.on_move));
        }
    }
}
