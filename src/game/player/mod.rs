// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Player interface.

mod clock;
mod human;
mod id;
mod imcs;
mod negamax;
mod random;

pub use self::human::*;
pub use self::id::*;
pub use self::imcs::*;
pub use self::negamax::NegamaxResult::*;
pub use self::negamax::*;
pub use self::random::*;

use crate::eval::*;
use crate::moves::*;
use crate::posn::*;
use std::time::Duration;

/// Parse a game clock in seconds, with a minimum of one
/// millisecond (the resolution of an IMCS request).
pub fn game_clock(seconds: &str) -> anyhow::Result<Duration> {
    let time = Duration::try_from_secs_f64(seconds.parse()?)?;
    anyhow::ensure!(
        time >= Duration::from_millis(1),
        "clock must be at least 0.001 seconds"
    );
    Ok(time)
}

/// Things a player can say.
pub enum MoveResult {
    /// A move has been selected. If it has
    /// an evaluation, indicate it.
    NextMove(Move, Option<PosnValue>),
    /// The game is over.
    GameOver(PosnValue),
}
pub use self::MoveResult::*;

/// A game player selects moves and maybe ships them
/// externally.
pub trait Player {
    /// Before the other player searches, receive the server's
    /// move request and return the time left for that player.
    fn request_move(&mut self, _: &Posn) -> Option<Duration> {
        None
    }

    /// Given a position, pick a move according to a
    /// criterion.  Leave the position how it was found.
    /// Return GameOver when no move is available.
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult;

    /// Only the managed search needs a game clock.
    fn select_with_clock(&mut self, posn: &mut Posn, _: Option<Duration>) -> MoveResult {
        self.select_move(posn)
    }

    /// Send a move to an external player. By default, this
    /// does nothing.
    fn report_move(&mut self, _: &Posn, _: &Move) {}
}
