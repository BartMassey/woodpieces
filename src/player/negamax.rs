// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Negamax player.

use posn::*;
use moves::*;
use player::*;
use eval::*;

/// The negamax player remembers its target search depth.
pub struct NegamaxPlayer {
    remaining_depth: usize
}

impl NegamaxPlayer {
    
    /// Create a new negamax player.
    pub fn new(remaining_depth: usize) -> Self {
        NegamaxPlayer {remaining_depth: remaining_depth}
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
        // Find a best move.
        for m in moves {
            let (mut move_value, undo) = posn.make_move(m);
            match move_value {
                Win => {
                    best_move = Some(m);
                    best_value = Win;
                },
                Playing(_) => {
                    move_value = posn.negamax(self.remaining_depth).negate();
                },
                _ => ()
            };
            if best_move == None || move_value > best_value {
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
