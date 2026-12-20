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

/// When to stop iterative deepening.
#[derive(Clone, Copy)]
pub enum SearchLimit {
    /// Allocate time from the remaining game clock.
    GameClock,
    /// Allow a fixed amount of time per move.
    MoveTime(Duration),
    /// Search up to this depth or until the result is proven.
    Depth(usize),
}

/// The default searching player uses MTD(f) for both timed
/// and fixed-depth play.
#[allow(clippy::upper_case_acronyms)]
pub struct IDPlayer {
    limit: SearchLimit,
    negamax_player: NegamaxPlayer,
}

impl IDPlayer {
    /// Create a player with its own transposition table.
    pub fn new(limit: SearchLimit, color: Color) -> Self {
        Self {
            limit,
            negamax_player: NegamaxPlayer::new(1, true, color, TTable::boxed()),
        }
    }

    /// Total nodes searched over all moves and iterations.
    pub fn nodes_searched(&self) -> usize {
        self.negamax_player.nodes_searched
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
        let timer = match self.limit {
            SearchLimit::Depth(depth) => return player.deepen(posn, depth),
            SearchLimit::MoveTime(limit) => Timer::fixed(limit),
            SearchLimit::GameClock => match remaining {
                Some(left) => Timer::managed(left, posn, player.nodes_searched),
                // An IMCS game can be untimed.
                None => Timer::fixed(Duration::from_millis(1500)),
            },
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
                    if self.search_timer.is_some() {
                        displayln!("depth {}: {} ({})", depth, m, v);
                    }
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
                    let (m, v) = last.expect("minimum search cannot time out");
                    return NextMove(m, Some(v));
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
    fn fixed_depth_uses_mtdf_and_keeps_its_limit() {
        let mut player = IDPlayer::new(SearchLimit::Depth(4), White);
        assert!(player.negamax_player.ttable.is_some());
        assert_eq!((1 << DEFAULT_TTABLE_LG_SIZE) * TTABLE_ENTRY_BYTES, 96 << 20);

        // A king capture ends the first search after one ply.
        // The next position must still get all four iterations.
        let mut won: Posn = "1 W\nk....\nR....\n.....\n.....\n.....\n....K\n"
            .parse()
            .unwrap();
        assert!(matches!(
            player.select_move(&mut won),
            NextMove(_, Some(Win(1)))
        ));
        assert_eq!(player.negamax_player.search_depth, 1);
        let before = player.negamax_player.root_searches;
        let mut posn = Posn::initial();
        let NextMove(_, Some(score)) = player.select_move(&mut posn) else {
            panic!("missing move");
        };
        assert_eq!(player.negamax_player.search_depth, 4);
        assert!(player.negamax_player.root_searches - before > 4);
        assert!(player.nodes_searched() > 0);
        let mut direct = NegamaxPlayer::new(4, true, White, None);
        assert!(matches!(direct.select_move(&mut posn), NextMove(_, Some(v)) if v == score));
    }

    #[test]
    fn short_clocks_finish_four_plies() {
        let mut posn = Posn::initial();
        for (limit, left) in [
            (SearchLimit::GameClock, 0),
            (SearchLimit::GameClock, 100),
            (SearchLimit::MoveTime(Duration::ZERO), 0),
        ] {
            let mut player = IDPlayer::new(limit, White);
            let NextMove(m, Some(_)) =
                player.select_with_clock(&mut posn, Some(Duration::from_millis(left)))
            else {
                panic!("expected a scored move");
            };
            assert!(posn == Posn::initial());
            assert!(posn.movegen().contains(&m));
            assert_eq!(player.negamax_player.search_depth, 4);
            assert!(player.negamax_player.search_timer.is_none());
        }
    }

    #[test]
    fn timeout_discards_incomplete_probes() {
        let posn = Posn::initial();
        let first = posn.parse_move("a2-a3").unwrap();
        let mut probes = [
            NegamaxMove(Some(first.to_owned()), Playing(20)),
            NegamaxTimeout,
        ]
        .into_iter();
        let result = mtdf(&first, Playing(0), |_, _| probes.next().unwrap());
        assert!(matches!(result, NegamaxTimeout));
    }
}
