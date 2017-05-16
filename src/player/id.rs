// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Iterative Deepening player. Uses a Negamax player
//! for the actual negamax.

use posn::*;
use player::*;
use eval::*;
use ttable::*;

use std::time::*;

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
        let mut last_result = None;
        loop {
            self.negamax_player.search_depth = depth;
            let negamax_result =
                self.negamax_player.negamax(posn, depth, (Loss(0), Win(0)));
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
                        return last_result.expect("id timeout with no move");
                    }
                };
            let result = Some(NextMove(m, Some(v)));
            println!("depth {}: {} ({})", depth, m, v);
            match v {
                // If we're still going, keep going.
                Playing(_) => {
                    last_result = result;
                    depth += 1;
                },
                // If we've found a loss, take the previous
                // result, which is a longest
                // non-loss. Special case: at depth 1
                // last_result is no good, so use what we
                // have.
                // XXX If we might have hit the ttable, we
                // kill it and start this depth over to try
                // to find a long loss. This is gross and
                // error-prone, but what can you do?
                Loss(_) => {
                    if !self.negamax_player.ttable.is_none() {
                        self.negamax_player.ttable = None;
                        println!("ttable killed: restarting depth");
                        continue;
                    };
                    if depth > 1 {
                        return last_result.expect("id loss with no last move");
                    } else {
                        return result.expect("id loss with no current move");
                    };
                },
                // If we've found a win, take it.
                // XXX If the win was from a ttable hit, it
                // might not be shortest, but we can't throw
                // the ttable away because we might not be
                // able to find the win again without it.
                // So we just have to sometimes take a
                // longer win.
                Win(_) => return result.expect("id win with no current move"),
                // In MiniChess, all draws are the same length.
                Draw => return result.expect("id draw with no current move")
            };
        }
    }

}
