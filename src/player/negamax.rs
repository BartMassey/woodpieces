// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Negamax player.

use posn::*;
use moves::*;
use player::*;
use eval::*;
use randint::*;

/// Negamax player state.
pub struct NegamaxPlayer {
    /// RNG for picking a random best move.
    rng: Box<Rng>,
    /// Search depth.
    search_depth: usize
}

impl NegamaxPlayer {
    
    /// Create a new negamax player.
    pub fn new(search_depth: usize) -> Self {
        NegamaxPlayer {
            rng: Box::new(thread_rng()),
            search_depth: search_depth
        }
    }
}
        
impl Player for NegamaxPlayer {

    // Select a move based on negamax value at target depth.
    fn select_move(&mut self, posn: &mut Posn) -> Option<(Move, PosnValue)> {
        // Generate the moves, losing if there aren't any.
        let moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return None
        };
        // Select a move based on negamax value.
        let mut best_move = None;
        let mut best_value = Loss;
        // Count for reservoir sampling.
        let mut nbest = 1;
        // Find a best move.
        for m in moves {
            let (posn_value, undo) = posn.make_move(m);
            let move_value = match posn_value {
                Playing(_) => {
                    posn.negamax(self.search_depth).negate()
                },
                v => v
            };
            let mut save_move = best_move == None;
            if !save_move && move_value > best_value {
                nbest = 1;
                save_move = true;
            };
            if !save_move && move_value == best_value {
                nbest += 1;
                save_move = self.rng.randint(nbest) == 0;
            };
            if save_move {
                best_move = Some(m);
                best_value = move_value;
            };
            posn.unmake_move(m, undo);
        };
        // Report.
        match best_move {
            Some(chosen_move) => Some((chosen_move, best_value)),
            None => panic!("failed to choose a move")
        }
    }
}

impl Posn {

    /// Return the negamax value of the given position,
    /// pruned at the given depth.
    fn negamax(&mut self, depth: usize) -> PosnValue {
        // Depth prune.
        if depth == 0 {
            return self.posn_value
        };
        // Find a best move. XXX Duplicate code copy-pasted
        // from above. Should fix.
        // Generate the moves, losing if there aren't any.
        let moves = self.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return Loss
        };
        // Select a move based on negamax value.
        let mut best_value = Loss;
        // Find a best move.
        for m in moves {
            let (mut move_value, undo) = self.make_move(m);
            match move_value {
                Win => {
                    best_value = Win;
                    self.unmake_move(m, undo);
                    break;
                },
                Playing(_) => {
                    move_value = self.negamax(depth - 1).negate();
                },
                _ => ()
            };
            if move_value > best_value {
                best_value = move_value;
            };
            self.unmake_move(m, undo);
        };
        // Report.
        best_value
    }
}
