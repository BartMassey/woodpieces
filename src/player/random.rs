// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Random player.

use posn::*;
use moves::*;
use player::*;
use eval::*;
use randint::*;

/// The random player caches its RNG for efficiency.
pub struct RandomPlayer {
    rng: Box<Rng>
}

impl RandomPlayer {
    
    /// Create a new random player.
    pub fn new() -> Self {
        RandomPlayer {
            rng: Box::new(thread_rng())
        }
    }
}
        
impl Player for RandomPlayer {

    /// Randomly select a move.
    fn select_move(&mut self, posn: &mut Posn) -> Option<(Move, PosnValue)> {
        // Generate the moves, losing if there aren't any.
        let moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return None
        };
        // Select a random move.
        let move_number = self.rng.randint(nmoves);
        let chosen_move = moves[move_number];
        // Find out what our move nets us, then undo it.
        let (move_value, undo) = posn.make_move(chosen_move);
        posn.unmake_move(chosen_move, undo);
        // Report.
        Some((chosen_move, move_value))
    }
}
