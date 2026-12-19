// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

#[macro_use]
pub mod display;
#[cfg(not(feature = "pieceboard"))]
mod bitboard;
pub mod board;
pub mod eval;
pub mod moves;
#[cfg(feature = "pieceboard")]
mod pieceboard;
pub mod player;
pub mod posn;
pub mod tablebase;
pub mod ttable;
pub mod zobrist;

// Both implementations supply Board, Move and Undo together.
#[cfg(not(feature = "pieceboard"))]
use bitboard as representation;
#[cfg(feature = "pieceboard")]
use pieceboard as representation;

pub use crate::board::*;
pub use crate::display::*;
pub use crate::eval::*;
pub use crate::moves::*;
pub use crate::player::*;
pub use crate::posn::*;
pub use crate::tablebase::*;
pub use crate::ttable::*;
