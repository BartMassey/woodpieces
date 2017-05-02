// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Heuristic player.

use posn::*;
use moves::*;
use player::*;
use eval::*;

/// The heuristic player has no state.
pub struct HeuristicPlayer {}

impl HeuristicPlayer {
    
    /// Create a new heuristic player.
    pub fn new() -> Self {
        HeuristicPlayer {}
    }
}
        
impl Player for HeuristicPlayer {

    /// Select a move based on best immediate heuristic value.
    fn select_move(&mut self, posn: &mut Posn) -> Option<(Move, PosnValue)> {
        // Generate the moves, losing if there aren't any.
        let moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return None
        };
        // Select a move based on heuristic value.
        let mut best_move = None;
        let mut best_value = Loss;
        // Find a best move.
        for m in moves {
            let (move_value, undo) = posn.make_move(m);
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
