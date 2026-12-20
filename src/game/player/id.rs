// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Iterative deepening with MTD(f) over windowed negamax.

use super::clock::Timer;
use crate::board::*;
use crate::display::*;
use crate::eval::*;
use crate::moves::*;
use crate::player::*;
use crate::posn::*;
use crate::ttable::*;

use std::time::Duration;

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
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult {
        self.select_with_clock(posn, None)
    }

    fn select_with_clock(&mut self, posn: &mut Posn, remaining: Option<Duration>) -> MoveResult {
        let player = &mut self.negamax_player;
        let timer = match (self.search_duration, remaining) {
            (Some(limit), _) => Timer::fixed(limit),
            (None, Some(left)) => Timer::managed(left, posn, player.nodes_searched),
            // An IMCS game can be untimed.
            (None, None) => Timer::fixed(Duration::from_millis(1500)),
        };
        player.search_timer = Some(timer);
        let result = player.deepen(posn, usize::from(MAX_PLIES));
        player.search_timer = None;
        result
    }
}

const OPEN: (PosnValue, PosnValue) = (Loss(0), Win(0));

impl NegamaxPlayer {
    /// Search from one ply to `max_depth` (at least one).
    /// Keep the last completed iteration if the timer runs
    /// out. Without a timer this is a depth-limited search.
    pub fn deepen(&mut self, posn: &mut Posn, max_depth: usize) -> MoveResult {
        assert_eq!(posn.on_move, self.color);
        assert!(max_depth > 0);
        let mut last: Option<(Move, PosnValue)> = None;
        let mut older = None;
        let mut killers = Vec::new();
        for depth in 1..=max_depth {
            self.search_depth = depth;
            let result = match &last {
                Some((first, score)) if self.ab => {
                    let guess = if self.eval.mtdf_two_plies {
                        older.unwrap_or(*score)
                    } else {
                        *score
                    };
                    mtdf(first, guess, |window, previous| {
                        self.iteration(posn, depth, window, &mut killers, previous)
                    })
                }
                _ => self.iteration(
                    posn,
                    depth,
                    OPEN,
                    &mut killers,
                    last.as_ref().map(|(m, _)| m),
                ),
            };
            match result {
                NegamaxMove(Some(m), v) => {
                    displayln!("depth {}: {} ({})", depth, m, v);
                    if v.terminal() || depth == max_depth {
                        return NextMove(m, Some(v));
                    }
                    if let Some(timer) = &mut self.search_timer
                        && !timer.next_depth(depth, self.nodes_searched)
                    {
                        return NextMove(m, Some(v));
                    }
                    older = last.map(|(_, v)| v);
                    last = Some((m, v));
                }
                NegamaxMove(None, v) => return GameOver(v),
                NegamaxValue(_) => panic!("id failed to choose a move"),
                NegamaxTimeout => {
                    if let Some((m, v)) = last {
                        return NextMove(m, Some(v));
                    }
                    // At flag fall do not launch an untimed
                    // search, which could include disk I/O.
                    if self.search_timer.as_ref().is_some_and(Timer::managed_game) {
                        return match posn.movegen().into_iter().next() {
                            Some(m) => NextMove(m, None),
                            None => GameOver(Loss(0)),
                        };
                    }
                    // Even the first iteration can time out.
                    // Finish one ply without a timer.
                    let timer = self.search_timer.take();
                    let fallback = self.select_move(posn);
                    self.search_timer = timer;
                    return fallback;
                }
            }
        }
        unreachable!()
    }
}

/// MTD(f) starts at the previous estimate. Each search
/// asks whether the score reaches beta. A miss supplies
/// an upper bound to try next. After a hit, ask if we
/// can do even better than the new lower bound.
fn mtdf(
    first: &Move,
    mut guess: PosnValue,
    mut search: impl FnMut((PosnValue, PosnValue), Option<&Move>) -> NegamaxResult,
) -> NegamaxResult {
    // A king capture wins in one ply, the best possible
    // score at a root with a move. The first guess is a
    // heuristic, then always the bound we just tightened.
    let (mut lower, mut upper) = (Loss(0), Win(1));
    let mut best = None;
    while lower < upper {
        let window = if guess == lower {
            (guess, guess.successor().unwrap())
        } else {
            (guess.predecessor().unwrap(), guess)
        };
        let previous = best.as_ref().unwrap_or(first);
        let result = search(window, Some(previous));
        let NegamaxMove(Some(m), value) = result else {
            return result;
        };
        // Selective pruning may change the answer on a
        // retry. If it contradicts a prior bound, finish
        // with one full-window search.
        if value < lower || value > upper {
            return search(OPEN, Some(previous));
        }
        if value >= window.1 {
            lower = value;
            best = Some(m);
        } else {
            upper = value;
        }
        guess = value;
    }
    // Only the lower bound proves a move can achieve
    // the score. A fail-low move may merely tie it with
    // an upper bound. Both bounds must prove a draw to
    // stop deepening at zero.
    let score = if matches!((lower, upper), (Draw, Playing(0))) {
        Playing(0)
    } else {
        lower
    };
    NegamaxMove(best, score)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ask an unpruned search to try the selected move
    /// first. If it retains the move after searching all
    /// others, the move attains the reported optimum.
    fn check(posn: &mut Posn, depth: usize, two_plies: bool) -> PosnValue {
        let original = Posn::new(posn.on_move, posn.move_num, &posn.board);
        let mut player = NegamaxPlayer::new(1, true, posn.on_move, None);
        player.eval.deterministic = true;
        player.eval.mtdf_two_plies = two_plies;
        let NextMove(m, Some(score)) = player.deepen(posn, depth) else {
            panic!("no move");
        };
        assert!(*posn == original);
        assert_eq!(player.search_depth, depth);
        assert!(player.root_searches > depth || depth == 1);
        let mut plain = NegamaxPlayer::new(depth, false, posn.on_move, None);
        let NegamaxMove(other, value) = plain.iteration(posn, depth, OPEN, &mut vec![], Some(&m))
        else {
            panic!("no reference score");
        };
        assert_eq!(score, value);
        assert_eq!(other, Some(m));
        score
    }

    #[test]
    fn both_guesses_find_optimal_moves() {
        let mut posn = Posn::initial();
        for depth in 1..=4 {
            for two_plies in [false, true] {
                assert!(matches!(check(&mut posn, depth, two_plies), Playing(_)));
            }
        }
        let mut plain = NegamaxPlayer::new(1, false, White, None);
        plain.deepen(&mut posn, 3);
        assert_eq!(plain.root_searches, 3);
    }

    #[test]
    fn terminal_scores_keep_distance() {
        let mut won = "1 B\n.r..k\n.....\n.....\n....r\n.....\nK....\n"
            .parse()
            .unwrap();
        assert_eq!(check(&mut won, 3, false), Win(3));
        let mut lost = "1 W\nrr..k\n.....\n.....\n.....\n.....\nK....\n"
            .parse()
            .unwrap();
        assert_eq!(check(&mut lost, 2, false), Loss(2));
        let mut draw = "40 W\nk....\n.....\n.....\n.....\n.....\n....K\n"
            .parse()
            .unwrap();
        assert!(matches!(check(&mut draw, 2, false), Draw));
    }

    #[test]
    fn only_a_lower_bound_proves_a_move() {
        let posn = Posn::initial();
        let first = posn.parse_move("a2-a3").unwrap();
        let best = posn.parse_move("b2-b3").unwrap();
        for (lower, upper) in [(Playing(0), Draw), (Draw, Playing(0)), (Draw, Draw)] {
            let result = mtdf(&first, Playing(0), |window, previous| {
                if window.1 == Playing(0) {
                    assert_eq!(previous, Some(&first));
                    NegamaxMove(Some(best.to_owned()), lower)
                } else {
                    assert_eq!(window, (Playing(0), Playing(1)));
                    assert_eq!(previous, Some(&best));
                    NegamaxMove(Some(first.to_owned()), upper)
                }
            });
            let NegamaxMove(Some(m), score) = result else {
                panic!("expected a completed search");
            };
            assert_eq!(m, best);
            assert_eq!(score.terminal(), lower.terminal() && upper.terminal());
        }
    }

    #[test]
    fn conflicting_bounds_trigger_one_full_search() {
        let first = Posn::initial().parse_move("a2-a3").unwrap();
        let mut probes = [
            ((Playing(-1), Playing(0)), Playing(10)),
            ((Playing(10), Playing(11)), Playing(5)),
            (OPEN, Playing(8)),
        ]
        .into_iter();
        let result = mtdf(&first, Playing(0), |window, _| {
            let (expected, score) = probes.next().unwrap();
            assert_eq!(window, expected);
            NegamaxMove(Some(first.to_owned()), score)
        });
        assert!(matches!(result, NegamaxMove(Some(_), Playing(8))));
        assert!(probes.next().is_none());
    }

    #[test]
    fn exhausted_game_clock_does_not_retry_untimed() {
        let mut posn = Posn::initial();
        let mut player = IDPlayer::new(None, true, White, None);
        let NextMove(m, None) = player.select_with_clock(&mut posn, Some(Duration::ZERO)) else {
            panic!("expected an immediate legal fallback");
        };
        assert!(posn == Posn::initial());
        assert!(posn.movegen().contains(&m));
        assert_eq!(player.negamax_player.root_searches, 1);
        assert!(player.negamax_player.search_timer.is_none());
    }

    #[test]
    fn timeout_discards_incomplete_probes() {
        let mut posn = Posn::initial();
        let first = posn.parse_move("a2-a3").unwrap();
        let mut probes = [
            NegamaxMove(Some(first.to_owned()), Playing(20)),
            NegamaxTimeout,
        ]
        .into_iter();
        let result = mtdf(&first, Playing(0), |_, _| probes.next().unwrap());
        assert!(matches!(result, NegamaxTimeout));

        let mut player = IDPlayer::new(Some(0.0), true, White, None);
        let NextMove(m, Some(_)) = player.select_move(&mut posn) else {
            panic!("no timeout fallback");
        };
        assert!(posn == Posn::initial());
        assert!(posn.movegen().contains(&m));
        assert_eq!(player.negamax_player.root_searches, 2);
    }
}
