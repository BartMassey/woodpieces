// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Position evaluation, both full and incremental.

use posn::*;

use std::fmt;
use std::cmp::Ordering;
use std::cmp::Ordering::*;

/// Value of current position.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum PosnValue {
    /// Given side has won.
    Win,
    /// Given side has lost.
    Loss,
    /// Game is a definite draw.
    Draw,
    /// Game is still in progress, with given estimated
    /// value.
    Playing(f32)
}
pub use self::PosnValue::*;

impl fmt::Display for PosnValue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match *self {
            Win => write!(f, "+"),
            Loss => write!(f, "-"),
            Draw => write!(f, "="),
            Playing(val) => write!(f, "{:+.2}", val)
        }
    }
}

impl Ord for PosnValue {
    fn cmp(&self, other: &Self) -> Ordering {
        match *self {
            Win =>
                match *other {
                    Win => Equal,
                    _ => Less
                },
            Loss =>
                match *other {
                    Loss => Equal,
                    _ => Less
                },
            Draw =>
                match *other {
                    Win => Less,
                    Loss => Greater,
                    Draw => Equal,
                    Playing(ov) =>
                        if ov == 0.0 {
                            Equal
                        } else if ov < 0.0 {
                            Greater
                        } else {
                            Less
                        },
                },
            Playing(sv) =>
                match *other {
                    Win => Less,
                    Loss => Greater,
                    Draw =>
                        if sv == 0.0 {
                            Equal
                        } else if sv < 0.0 {
                            Less
                        } else {
                            Greater
                        },
                    Playing(ov) =>
                        if sv == ov {
                            Equal
                        } else if sv < ov {
                            Less
                        } else {
                            Greater
                        }
                }
        }
    }
}

/// XXX Rust doesn't like to decide `f32` equality because NaN.
/// We won't have any NaNs.
impl Eq for PosnValue {}

impl Piece {
    /// Generic material value of a piece. Should not
    /// be called with a King.
    pub fn value(self) -> f32 {
        match self {
            King(_) => panic!("king has no defined value"),
            Queen(_) => 6.0,
            Rook(_) => 4.0,
            Bishop(_) => 3.0,
            Knight(_) => 1.5,
            Pawn(_) => 1.0
        }
    }
}

impl Posn {

    /// Fully evaluate position for side on move.
    pub fn value(&self) -> PosnValue {
        let mut cur_value = 0.0;
        let mut found_kings = [false, false];
        for r in 0..NROWS {
            for c in 0..NCOLS {
                match self.board[r][c] {
                    Empty => (),
                    Full(King(color)) => {
                        let i = color as usize;
                        assert!(!found_kings[i]);
                        found_kings[i] = true;
                    },
                    Full(piece) => {
                        let pv = piece.value();
                        if piece.color() == self.on_move {
                            cur_value += pv
                        } else {
                            cur_value -= pv
                        }
                    }
                }
            }
        }
        assert!(found_kings[0] || found_kings[1]);
        for kc in [White, Black].iter() {
            if !found_kings[*kc as usize] {
                if self.on_move == *kc {
                    return Loss
                } else {
                    return Win
                }
            }
        }
        if self.move_num > GAME_LENGTH {
            return Draw
        };
        Playing(cur_value)
    }

}

impl PosnValue {

    /// This hard-to-name and hard-to-describe routine
    /// returns the position value as adjusted by a move.
    pub fn adjust(self, finally: Square, undo_source: Square,
                  undo_dest: Square) -> Self {

        fn delta_value(finally: Square, undo_source: Square,
                       undo_dest:Square) -> f32 {

            fn square_value(s: Square) -> f32 {
                match s {
                    Empty => 0.0,
                    Full(King(_)) => 0.0,
                    Full(piece) => piece.value()
                }
            }

            let usv = square_value(undo_source);
            let udv = square_value(undo_dest);
            let fv = square_value(finally);
            fv - usv + udv
        };

        match self {
            Playing(s) =>
              Playing(s + delta_value(finally, undo_source, undo_dest)),
            _ => panic!("cannot adjust final position")
        }
    }

    /// This routine negates a position value in all the cases.
    pub fn negate(self) -> Self {
        match self {
            Playing(s) => Playing(-s),
            Win => Loss,
            Loss => Win,
            Draw => Draw
        }
    }
}
