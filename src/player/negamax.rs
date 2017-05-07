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
}
        
impl Player for NegamaxPlayer {

    // Select a move based on negamax value at target depth.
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
        // Find a best move.
        for m in moves {
            let (posn_value, undo) = posn.make_move(m);
            let move_value = match posn_value {
                Playing(_) => {
                    if self.ab {
                        let beta = best_value.negate();
                        let ab = Some((Loss, beta));
                        let result =
                            posn.negamax(self.search_depth, ab).negate();
                        if result >= beta {
                            posn.unmake_move(m, undo);
                            continue;
                        };
                        if unsafe { CHECK_AB } {
                            let true_result =
                                posn.negamax(self.search_depth, None).negate();
                            if true_result != result {
                                panic!("check-ab: window (-, {}) \
                                        ab {} != true {}",
                                       beta, result, true_result);
                            }
                        };
                        result
                    } else {
                        posn.negamax(self.search_depth, None).negate()
                    }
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
                save_move = randint(nbest) == 0;
            };
            if save_move {
                best_move = Some(m);
                best_value = move_value;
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

impl Posn {

    /// Return the negamax value of the given position,
    /// pruned at the given depth.
    fn negamax(&mut self, depth: usize,
               ab0: Option<(PosnValue, PosnValue)>) -> PosnValue {
        // Depth prune.
        if depth == 0 {
            return self.posn_value
        };
        // Find a best move. XXX Duplicate code copy-pasted
        // from above. Should fix.
        // Generate the moves, losing if there aren't any.
        let mut moves = self.movegen();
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
        for m in moves {
            let (mut move_value, undo) = self.make_move(m);
            match move_value {
                Win => {
                    best_value = Win;
                    self.unmake_move(m, undo);
                    break;
                },
                Playing(_) => {
                    if let Some((alpha0, beta0)) = ab0 {
                        let alpha = max(beta0, best_value).negate();
                        let beta = alpha0.negate();
                        move_value =
                            self.negamax(depth - 1,
                                         Some((alpha, beta)))
                            .negate();
                        best_value = max(best_value, move_value);
                        if best_value >= beta {
                            self.unmake_move(m, undo);
                            break;
                        }
                    } else {
                        move_value = self.negamax(depth - 1, None).negate();
                    }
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
