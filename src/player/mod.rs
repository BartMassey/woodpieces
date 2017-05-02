// Wooden Pieces
// Copyright © 2017 Bart Massey

//! The players.
mod random;
mod negamax;
mod imcs;

pub use self::random::*;
pub use self::negamax::*;
pub use self::imcs::*;

/// Player interface.

use posn::*;
use moves::*;
use eval::*;

pub trait Player {
    /// Given a position, pick a move according to a
    /// criterion.  Leave the position how it was found.
    /// Return the selected move, or `None` if no move is
    /// available. The position should be in progress.
    fn select_move(&mut self, posn: &mut Posn)
      -> Option<(Move, PosnValue)>;
}
