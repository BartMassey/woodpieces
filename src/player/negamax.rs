// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Negamax player.

use posn::*;
use player::*;
use moves::*;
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

/// Negamax returns a move at top-level and a position value
/// everywhere else.
#[derive(Clone, Copy)]
enum NegamaxResult {
    /// Value of the position.
    NegamaxValue(PosnValue),
    /// Some best move in position, or None if
    /// there are no moves.
    NegamaxMove(Option<Move>, PosnValue)
}
use self::NegamaxResult::*;

impl NegamaxResult {

    /// Extract the value or panic.
    fn expect_value(self) -> PosnValue {
        match self {
            NegamaxValue(v) => v,
            NegamaxMove(_, _) => panic!("move where value expected")
        }
    }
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
               ab0: Option<(PosnValue, PosnValue)>)
               -> NegamaxResult {
        // The top level is "special".
        let top_level = self.search_depth == depth;
        let wrap_mv = |m, v| {
            if top_level {
                return NegamaxMove(Some(m), v)
            } else {
                return NegamaxValue(v);
            }
        };
        // Depth prune.
        if depth == 0 {
            assert!(!top_level);
            return NegamaxValue(posn.posn_value)
        };
        // Generate the moves, losing if there aren't any.
        let mut moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            if top_level {
                return NegamaxMove(None, Loss)
            } else {
                return NegamaxValue(Loss)
            }
        };
        // Find a best move and value.
        let mut best_value = Loss;
        let mut best_move = None;
        if unsafe{SHUFFLE_MOVES} {
            if let Some(_) = ab0 {
                shuffle(&mut moves)
            }
        };
        // Store a mutable alpha just to match
        // existing pseudocode. XXX If not
        // doing ab, this just sits here.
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
                        .expect_value()
                        .negate(),
                    final_value => final_value
                };
                alpha = max(alpha, v);
                if v >= beta0 {
                    posn.unmake_move(m, undo);
                    return wrap_mv(m, v);
                };
                v
            } else {
                match posn_value {
                    Win => {
                        posn.unmake_move(m, undo);
                        return wrap_mv(m, Win);
                    },
                    Playing(_) =>
                        self.negamax(posn, depth - 1, None)
                        .expect_value()
                        .negate(),
                    final_value => final_value
                }
            };
            if eval > best_value {
                best_value = eval;
                if top_level {
                    best_move = Some(m);
                };
            };
            posn.unmake_move(m, undo);
        };
        // Report.
        if top_level {
            NegamaxMove(best_move, best_value)
        } else {
            NegamaxValue(best_value)
        }
    }
}
        
impl Player for NegamaxPlayer {

    // Select a move based on negamax value at target depth.
    // Expects to be called in an ongoing position.
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult {
//        // Reservoir sampling. Not used right now.
//        let mut nbest = 1;
//        let save_move =
//            if best_move == None || eval > best_value {
//                nbest = 1;
//                true
//            } else if eval == best_value {
//                nbest += 1;
//                randint(nbest) == 0
//            } else {
//                false
//            };
//        best_value = max(best_value, eval);
//        if save_move {
//            best_move = Some(m);
//        };
//        posn.unmake_move(m, undo);
        let ab =
            if self.ab {
                Some((Loss, Win))
            } else {
                None
            };
        match self.negamax(posn, self.search_depth, ab) {
            NegamaxMove(None, v) => GameOver(v),
            NegamaxMove(Some(m), v) => NextMove(m, Some(v)),
            NegamaxValue(_) => panic!("failed to choose a move")
        }
    }

}
