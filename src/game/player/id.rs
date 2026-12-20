// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Iterative deepening over windowed negamax.

use crate::board::*;
use crate::display::*;
use crate::eval::*;
use crate::player::*;
use crate::posn::*;
use crate::ttable::*;

use std::time::*;

/// ID player state.
#[allow(clippy::upper_case_acronyms)]
pub struct IDPlayer {
    /// Time for each move. If this is not specified,
    /// a heuristic will be used at each move.
    search_duration: Option<Duration>,
    /// The player under the hood plays negamax.
    negamax_player: NegamaxPlayer,
}

impl IDPlayer {
    /// Create a timed iterative deepening player.
    pub fn new(
        search_time: Option<f32>,
        ab: bool,
        color: Color,
        ttable: Option<Box<TTable>>,
    ) -> Self {
        let player = NegamaxPlayer::new(1, ab, color, ttable);
        let search_duration = search_time.map(|secs| {
            let ms = (secs * 1000.0).ceil() as u64;
            Duration::from_millis(ms)
        });
        IDPlayer {
            search_duration,
            negamax_player: player,
        }
    }

    /// Evaluate positions with the given weights.
    pub fn with_eval(mut self, eval: Eval) -> Self {
        self.negamax_player = self.negamax_player.with_eval(eval);
        self
    }

    /// Consult the given endgame tables during search.
    pub fn with_tablebase(mut self, tablebase: Option<SharedTablebase>) -> Self {
        self.negamax_player = self.negamax_player.with_tablebase(tablebase);
        self
    }
}

impl Player for IDPlayer {
    /// Deepen until the timer expires or the game is decided.
    /// Expects to be called in an ongoing position.
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult {
        let search_duration = self
            .search_duration
            .unwrap_or_else(|| panic!("no search time heuristic yet"));
        self.negamax_player.search_timer = Some((Instant::now(), search_duration));
        self.negamax_player.deepen(posn, usize::from(MAX_PLIES))
    }
}

impl NegamaxPlayer {
    /// Search successively deeper until a terminal score,
    /// the requested positive depth, or the current timer
    /// ends the search. Keep only completed iterations.
    pub fn deepen(&mut self, posn: &mut Posn, max_depth: usize) -> MoveResult {
        assert!(max_depth > 0);
        assert_eq!(self.color, posn.on_move);
        let open = (Loss(0), Win(0));
        let mut last = None;
        let mut killers = Vec::new();
        for depth in 1..=max_depth {
            self.search_depth = depth;
            // Borrow the previous best move so a timeout can
            // still return the entire last completed result.
            let first = match &last {
                Some(NextMove(m, _)) => Some(m),
                _ => None,
            };
            let result = self.iteration(posn, depth, open, &mut killers, first);
            let (m, v) = match result {
                NegamaxMove(None, v) => return GameOver(v),
                NegamaxMove(Some(m), v) => (m, v),
                NegamaxValue(_) => panic!("id failed to choose a move"),
                NegamaxTimeout => {
                    if let Some(result) = last {
                        return result;
                    }
                    // Even the first iteration can time out.
                    // Finish one ply without a timer.
                    let timer = self.search_timer.take();
                    let fallback = self.select_move(posn);
                    self.search_timer = timer;
                    return fallback;
                }
            };
            displayln!("depth {}: {} ({})", depth, m, v);
            let result = NextMove(m, Some(v));
            if v.terminal() || depth == max_depth {
                return result;
            }
            last = Some(result);
        }
        unreachable!()
    }
}
