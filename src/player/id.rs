// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Iterative Deepening player. Uses a Negamax player
//! for the actual negamax.

use posn::*;
use player::*;
use eval::*;
use ttable::*;
use moves::*;

use std::time::*;

// If we have discovered a forced draw, and we have a path
// to a longest draw, take the forced draw if the
// longest-draw value is less than this.
const WORST_ACCEPTABLE_DRAW: f32 = 2.0;

/// ID player state.
pub struct IDPlayer {
    /// Time for each move. If this is not specified,
    /// a heuristic will be used at each move.
    search_duration: Option<Duration>,
    /// The player under the hood plays negamax.
    negamax_player: NegamaxPlayer
}

impl IDPlayer {
    
    /// Create a new negamax player.
    pub fn new(search_time: Option<f32>, ab: bool,
               color: Color, ttable: Option<Box<TTable>>) -> Self {
        // XXX 1 is arbitrary here. Should be overwritten by ID.
        let player = NegamaxPlayer::new(1, ab, color, ttable);
        let search_duration = search_time.map(
            |secs| {
                let ms = (secs * 1000.0).ceil() as u64;
                Duration::from_millis(ms)
            });
        IDPlayer {
            search_duration: search_duration,
            negamax_player: player
        }
    }
}
        
impl Player for IDPlayer {

    /// Select a move based on negamax value at target depth.
    /// Expects to be called in an ongoing position.
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult {
        let search_duration = self.search_duration.unwrap_or_else(
            || {
                panic!("no search time heuristic yet")
            });
        self.negamax_player.search_timer =
            Some((Instant::now(), search_duration));
        // Iterative-deepen.
        let mut depth = 1;
        let mut last_result = NextMove(Move::new(7, 7, 7, 7), Some(Loss));
        loop {
            self.negamax_player.search_depth = depth;
            let negamax_result =
                self.negamax_player.negamax(posn, depth, (Loss, Win));
            let (m, v) =
                match negamax_result {
                    NegamaxMove(None, v) => {
                        assert!(depth == 1);
                        return GameOver(v)
                    },
                    NegamaxMove(Some(m), v) => (m, v),
                    NegamaxValue(_) => panic!("id failed to choose a move"),
                    NegamaxTimeout => {
                        assert!(depth > 1);
                        return last_result;
                    }
                };
            let result = NextMove(m, Some(v));
            println!("depth {}: {} ({})", depth, m, v);
            match v {
                // If we're still going, keep going.
                Playing(_) => {
                    last_result = result;
                    depth += 1;
                },
                // If we've found a loss, take the previous result,
                // which is a longest non-loss. Special case:
                // at depth 1 last_result is no good, so...
                Loss => if depth > 1 {
                    return last_result
                } else {
                    return result
                },
                // If we've found a win, take it.
                Win => return result,
                // If we've drawn, we will take the draw if
                // the last value was bad for us, and
                // otherwise take the last value, which is
                // the longest non-draw.
                Draw => {
                    if let NextMove(_, Some(lv)) = last_result {
                        if depth <= 1 || lv < Playing(WORST_ACCEPTABLE_DRAW) {
                            return result
                        } else {
                            return last_result
                        }
                    } else {
                        panic!("id last result failure");
                    }
                }
            };
        }
    }

}
