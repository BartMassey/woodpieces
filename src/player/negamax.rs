// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Negamax player.

use posn::*;
use player::*;
use eval::*;
use myrng::*;

use std::cmp::*;

// If true, ensure that ab-pruned result is same as unpruned
// at each search step.
pub static mut CHECK_AB: bool = false;

// If true, shuffle the move list in negamax;
pub static mut SHUFFLE_MOVES: bool = false;

/// Negamax player state.
pub struct NegamaxPlayer {
    /// Search depth.
    search_depth: usize,
    /// Use alpha-beta pruning.
    ab: bool
}

impl NegamaxPlayer {
    
    /// Create a new negamax player.
    pub fn new(search_depth: usize, ab: bool) -> Self {
        NegamaxPlayer {
            search_depth: search_depth,
            ab: ab
        }
    }

    /// Return the negamax value of the given position,
    /// pruned at the given depth.
    fn negamax(&self, posn: &mut Posn, depth: usize,
               ab0: Option<(PosnValue, PosnValue)>) -> PosnValue {
        // Depth prune.
        if depth == 0 {
            return posn.posn_value
        };
        // Find a best move. XXX Duplicate code copy-pasted
        // from above. Should fix.
        // Generate the moves, losing if there aren't any.
        let mut moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return Loss
        };
        // Find a best value.
        let mut best_value = Loss;
        if unsafe{SHUFFLE_MOVES} {
            if let Some(_) = ab0 {
                shuffle(&mut moves)
            }
        };
        // Total cheese for alpha.
        let mut alpha = match ab0 {
            Some((alpha0, _)) => alpha0,
            None => Loss
        };
        // The actual search.
        for m in moves {
            let (posn_value, undo) = posn.make_move(m);
            let eval = if let Some((_, beta0)) = ab0 {
                let v = match posn_value {
                    Playing(_) => 
                        self.negamax(posn, depth - 1,
                                     Some((beta0.negate(), alpha.negate())))
                        .negate(),
                    final_value => final_value
                };
                alpha = max(alpha, v);
                if v >= beta0 {
                    posn.unmake_move(m, undo);
                    return v;
                };
                v
            } else {
                match posn_value {
                    Win => {
                        posn.unmake_move(m, undo);
                        return Win;
                    },
                    Playing(_) => self.negamax(posn, depth - 1, None).negate(),
                    final_value => final_value
                }
            };
            if eval > best_value {
                best_value = eval;
            };
            posn.unmake_move(m, undo);
        };
        // Report.
        best_value
    }
}
        
impl Player for NegamaxPlayer {

    // Select a move based on negamax value at target depth.
    // Expects to be called in an ongoing position.
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult {
        // Generate the moves, losing if there aren't any.
        let moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return GameOver(Loss)
        };
        // Select a move based on negamax value.
        let mut best_move = None;
        let mut best_value = Loss;
        // Count for reservoir sampling.
        let mut nbest = 1;
        // As alpha increases, pruning improves.
        let mut alpha = Loss;
        // Find a best move.
        for m in moves {
            let (posn_value, undo) = posn.make_move(m);
            let eval = if self.ab {
                let v = match posn_value {
                    Playing(_) => {
                        let ab = Some((alpha, Win));
                        self.negamax(posn, self.search_depth, ab).negate()
                    },
                    final_value => final_value
                };
                if unsafe{CHECK_AB} {
                    if let Playing(_) = posn_value {
                        let true_result =
                            self.negamax(posn, self.search_depth, None)
                            .negate();
                        let ab = Some((Loss, Win));
                        let vab = self.negamax(posn, self.search_depth, ab)
                            .negate();
                        if true_result != vab {
                            panic!("check-ab: vab {} != true {}",
                                   vab, true_result);
                        }
                    }
                };
                alpha = max(alpha, v);
                v
            } else {
                match posn_value {
                    Playing(_) =>
                        self.negamax(posn, self.search_depth, None).negate(),
                    final_value => final_value
                }
            };
            let save_move =
                if best_move == None || eval > best_value {
                    nbest = 1;
                    true
                } else if eval == best_value {
                    nbest += 1;
                    randint(nbest) == 0
                } else {
                    false
                };
            best_value = max(best_value, eval);
            if save_move {
                best_move = Some(m);
            };
            posn.unmake_move(m, undo);
        };
        // Report.
        match best_move {
            Some(chosen_move) => NextMove(chosen_move, Some(best_value)),
            None => panic!("failed to choose a move")
        }
    }

}
