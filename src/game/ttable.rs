// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! MiniChess transposition tables.
//!
//! Each Zobrist key indexes one slot. A different key
//! mapping to that slot replaces its occupant. A collision
//! of two 64-bit keys could cause a false hit.
//!
//! Alpha-beta search finds a position's exact value only
//! when that value falls inside the search window. Above
//! the window it finds a lower bound, below it an upper
//! bound. Keep both bounds so successive searches at the
//! same depth can narrow the interval from either side.
//! When the bounds meet, the score is exact.
//!
//! Save searches at every positive depth. Even a one-ply
//! search can supply a cutoff or help order the next
//! iteration. Prefer a deeper search of the same position.

use crate::eval::*;
use crate::posn::{MAX_PLIES, Posn};
use crate::tablebase::plies_left;

use std::sync::atomic::{AtomicU32, Ordering};

/// Each player gets 2^22 slots, 96 MiB at 24 bytes per slot.
pub const DEFAULT_TTABLE_LG_SIZE: u32 = 22;

/// Set once by the CLI before creating players. Zero disables
/// transposition tables, including when hashing is off.
static TTABLE_LG_SIZE: AtomicU32 = AtomicU32::new(DEFAULT_TTABLE_LG_SIZE);

/// What a stored value says about the true value of its
/// position, searched to the stored depth.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bound {
    /// The value is exact.
    Exact,
    /// The true value is at least the stored value: the
    /// search cut off at or above beta.
    Lower,
    /// The true value is at most the stored value: no move
    /// reached alpha.
    Upper,
}
pub use Bound::*;

/// A probe either settles the search or supplies the
/// window still worth searching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Cutoff(PosnValue),
    Window(PosnValue, PosnValue),
}

/// A cached score also depends on inputs absent from the
/// board hash. Compare this whole context before using a
/// score or combining bounds. Move ordering needs only the
/// hash, so keep the context separate from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchContext {
    depth: u8,
    plies_left: u8,
    parent_moves: Option<u16>,
}

impl SearchContext {
    /// The game always ends within MAX_PLIES, even if the
    /// caller requested a longer search.
    pub fn new(posn: &Posn, depth: usize, eval: &Eval, parent_moves: Option<usize>) -> Self {
        // One ply above a leaf, estimated mobility still
        // uses the parent's move count. At greater depths
        // both counts come from within this search.
        let parent_moves = if depth == 1 && eval.estimates_mobility() {
            parent_moves.map(|n| u16::try_from(n).expect("too many legal moves"))
        } else {
            None
        };
        Self {
            depth: depth.min(usize::from(MAX_PLIES)) as u8,
            plies_left: plies_left(posn),
            parent_moves,
        }
    }
}

/// Bounds from one position at one depth. An absent bound
/// is different from a proven extreme such as Loss(0).
#[derive(Clone, Copy)]
#[allow(clippy::upper_case_acronyms)]
pub struct TTEntry {
    /// Zobrist hash of the position represented.
    pub hash: u64,
    /// Greatest lower bound found so far.
    pub lower: Option<PosnValue>,
    /// Least upper bound found so far.
    pub upper: Option<PosnValue>,
    /// Conditions under which these bounds were determined.
    pub context: SearchContext,
}

impl TTEntry {
    /// A new bound conflicts if the old and new intervals
    /// have no value in common.
    fn conflicts(&self, value: PosnValue, bound: Bound) -> bool {
        (bound != Lower && self.lower.is_some_and(|lo| value < lo))
            || (bound != Upper && self.upper.is_some_and(|hi| value > hi))
    }

    /// Refine one side of the interval. Selective search
    /// can change its mind on a retry. If bounds cross,
    /// discard the conflicting old bound instead of treating
    /// the empty interval as an exact score.
    fn record(&mut self, value: PosnValue, bound: Bound) {
        match bound {
            Exact => {
                self.lower = Some(value);
                self.upper = Some(value);
            }
            Lower => {
                if self.upper.is_some_and(|hi| value > hi) {
                    self.upper = None;
                }
                self.lower = Some(self.lower.map_or(value, |lo| lo.max(value)));
            }
            Upper => {
                if self.lower.is_some_and(|lo| value < lo) {
                    self.lower = None;
                }
                self.upper = Some(self.upper.map_or(value, |hi| hi.min(value)));
            }
        }
        // Draw and Playing(0) compare equal. If one bound is
        // an estimate, the score is zero but the search has
        // not proved a draw. ID must keep deepening.
        if matches!(
            (self.lower, self.upper),
            (Some(Draw), Some(Playing(0))) | (Some(Playing(0)), Some(Draw))
        ) {
            self.lower = Some(Playing(0));
            self.upper = Some(Playing(0));
        }
    }
}

/// Include the empty slot indicator in the size shown by the CLI.
pub const TTABLE_ENTRY_BYTES: usize = size_of::<Option<TTEntry>>();

/// A ttable.
pub struct TTable {
    /// Actual TTable entries, if hit.
    contents: Vec<Option<TTEntry>>,
    conflicts: usize,
}

impl TTable {
    /// Make a table with a power-of-two number of slots.
    pub fn with_capacity(size: usize) -> Self {
        assert!(size.is_power_of_two());
        Self {
            contents: vec![None; size],
            conflicts: 0,
        }
    }

    /// Count contradictory results for matching contexts.
    /// Without selective pruning this should stay zero.
    pub fn conflicts(&self) -> usize {
        self.conflicts
    }

    /// Set the log size before creating any players. Reject
    /// sizes that overflow a vector's addressable byte count.
    pub fn configure(lg: u32) -> anyhow::Result<()> {
        anyhow::ensure!(
            lg < usize::BITS && (1usize << lg) <= isize::MAX as usize / TTABLE_ENTRY_BYTES,
            "transposition table size is too large"
        );
        TTABLE_LG_SIZE.store(lg, Ordering::Relaxed);
        Ok(())
    }

    /// Allocate the configured table for one searching player.
    pub fn boxed() -> Option<Box<TTable>> {
        let lg = TTABLE_LG_SIZE.load(Ordering::Relaxed);
        (lg != 0).then(|| Box::new(Self::with_capacity(1 << lg)))
    }

    fn compute_index(&self, hash: u64) -> usize {
        let mask = self.contents.len() - 1;
        hash as usize & mask
    }

    /// Store the value and bound found for this position
    /// at the given search depth.
    pub fn insert(&mut self, hash: u64, value: PosnValue, bound: Bound, context: SearchContext) {
        // Skip static evaluations, but always save final positions.
        if context.depth == 0 && !value.terminal() {
            return;
        }
        let i = self.compute_index(hash);
        let slot = &mut self.contents[i];
        if let Some(entry) = slot
            && entry.hash == hash
        {
            if entry.context.depth > context.depth {
                return;
            }
            // Only combine bounds on the same evaluation.
            // A new horizon, clock or estimate starts over.
            if entry.context == context {
                if entry.conflicts(value, bound) {
                    self.conflicts += 1;
                }
                if entry.lower != entry.upper || bound == Exact {
                    entry.record(value, bound);
                }
                return;
            }
        }
        let mut entry = TTEntry {
            hash,
            lower: None,
            upper: None,
            context,
        };
        entry.record(value, bound);
        *slot = Some(entry);
    }

    /// Only scores from the requested depth can cut off a
    /// search or tighten its window. Even a deeper search
    /// may have crossed a different horizon. Its result is
    /// still useful for ordering moves via `guess()`.
    pub fn lookup(
        &self,
        hash: u64,
        (mut alpha, mut beta): (PosnValue, PosnValue),
        context: SearchContext,
    ) -> Probe {
        use Probe::*;
        let Some(entry) = self.entry(hash) else {
            return Window(alpha, beta);
        };
        if entry.context != context {
            return Window(alpha, beta);
        }
        if let Some(lo) = entry.lower {
            if entry.upper == Some(lo) || lo >= beta {
                return Cutoff(lo);
            }
            alpha = alpha.max(lo);
        }
        if let Some(hi) = entry.upper {
            if hi <= alpha {
                return Cutoff(hi);
            }
            beta = beta.min(hi);
        }
        Window(alpha, beta)
    }

    /// A guess for ordering moves, whatever the depth. The
    /// child is scored for our opponent, so an upper bound
    /// on its score tells us what we can count on gaining.
    pub fn guess(&self, hash: u64) -> Option<PosnValue> {
        let entry = self.entry(hash)?;
        entry.upper.or(entry.lower)
    }

    /// The entry for `hash`, if there is one.
    fn entry(&self, hash: u64) -> Option<&TTEntry> {
        let i = self.compute_index(hash);
        self.contents[i]
            .as_ref()
            .filter(|ttentry| ttentry.hash == hash)
    }
}

#[cfg(test)]
mod tests {
    use super::Probe::*;
    use super::*;

    const OPEN: (PosnValue, PosnValue) = (Loss(0), Win(0));

    fn small_table() -> TTable {
        TTable::with_capacity(4)
    }

    fn context(depth: usize) -> SearchContext {
        SearchContext {
            depth: depth.try_into().unwrap(),
            plies_left: MAX_PLIES,
            parent_moves: None,
        }
    }

    #[test]
    fn check_ttable_ops() {
        let mut table = small_table();
        let hash = 17;
        let value = Playing(0);
        table.insert(hash, value, Exact, context(9));
        // An exact value settles any window at this depth.
        // Neither a shallower search nor a single bound
        // at the same depth replaces it.
        table.insert(hash, Playing(50), Exact, context(8));
        table.insert(hash, Playing(100), Lower, context(9));
        assert_eq!(table.lookup(hash, OPEN, context(9)), Cutoff(value));
        assert_eq!(
            table.lookup(hash, (Playing(5), Win(0)), context(9)),
            Cutoff(value)
        );
        assert_eq!(
            table.lookup(hash, OPEN, context(10)),
            Window(Loss(0), Win(0))
        );
        assert_eq!(table.guess(hash), Some(value));

        // A different hash in the same slot is a miss.
        let other = hash + 4;
        assert!(table.guess(other).is_none());
        table.insert(other, value, Exact, context(0));
        assert_eq!(table.guess(hash), Some(value));
        table.insert(other, Win(1), Exact, context(0));
        assert_eq!(table.guess(other), Some(Win(1)));
        assert!(table.guess(hash).is_none());
    }

    #[test]
    fn other_depths_only_supply_guesses() {
        for value in [Playing(25), Draw, Win(3), Loss(2)] {
            for bound in [Exact, Lower, Upper] {
                let mut table = small_table();
                table.insert(0, value, bound, context(4));
                let window = match bound {
                    Exact => OPEN,
                    Lower => (Loss(0), value),
                    Upper => (value, Win(0)),
                };
                assert_eq!(table.lookup(0, window, context(4)), Cutoff(value));
                for depth in [0, 3, 5] {
                    assert_eq!(
                        table.lookup(0, window, context(depth)),
                        Window(window.0, window.1)
                    );
                    assert_eq!(
                        table.lookup(0, OPEN, context(depth)),
                        Window(Loss(0), Win(0))
                    );
                }
                assert_eq!(table.guess(0), Some(value));
            }
        }
    }

    #[test]
    fn bounds_tighten_from_both_sides() {
        let mut table = small_table();
        let (lo, hi) = (Playing(-25), Playing(50));
        for depth in [1, 2] {
            table.insert(0, lo, Lower, context(depth));
            assert_eq!(table.guess(0), Some(lo));
            assert_eq!(table.lookup(0, OPEN, context(depth)), Window(lo, Win(0)));
            table.insert(0, hi, Upper, context(depth));
            // Neither weaker bound should displace a stronger one.
            table.insert(0, Playing(-50), Lower, context(depth));
            table.insert(0, Playing(75), Upper, context(depth));
            assert_eq!(table.guess(0), Some(hi));
            assert_eq!(table.lookup(0, OPEN, context(depth)), Window(lo, hi));
            assert_eq!(table.lookup(0, (Loss(0), lo), context(depth)), Cutoff(lo));
            assert_eq!(table.lookup(0, (hi, Win(0)), context(depth)), Cutoff(hi));
            assert_eq!(
                table.lookup(0, (Draw, Playing(20)), context(depth)),
                Window(Draw, Playing(20))
            );
            assert_eq!(
                table.lookup(0, OPEN, context(depth + 1)),
                Window(Loss(0), Win(0))
            );
            assert_eq!(
                table.lookup(0, OPEN, context(depth - 1)),
                Window(Loss(0), Win(0))
            );
            table.insert(0, hi, Lower, context(depth));
            assert_eq!(table.lookup(0, OPEN, context(depth)), Cutoff(hi));
        }
    }

    #[test]
    fn complementary_searches_recover_the_full_score() {
        use crate::player::{NegamaxMove, NegamaxPlayer};

        let mut posn = Posn::initial();
        let depth = 3;
        let mut player = NegamaxPlayer::new(depth, true, posn.on_move, None);
        player.eval.deterministic = true;
        let NegamaxMove(_, score) = player.negamax(&mut posn, depth, OPEN) else {
            panic!("expected a completed search");
        };
        player.ttable = Some(Box::new(TTable::with_capacity(1 << 14)));

        // First prove we can reach this score. Then prove we
        // cannot beat it. Neither window admits an exact result
        // on its own. Both searches must return the same bound.
        let below = (score.predecessor().unwrap(), score);
        let above = (score, score.successor().unwrap());
        for window in [below, above] {
            let NegamaxMove(_, bound) = player.negamax(&mut posn, depth, window) else {
                panic!("expected a completed search");
            };
            assert_eq!(bound, score);
        }
        let table = player.ttable.unwrap();
        assert_eq!(table.lookup(posn.hash, OPEN, context(depth)), Cutoff(score));
    }

    #[test]
    fn iterative_search_with_table() {
        use crate::player::{NegamaxMove, NegamaxPlayer, NextMove};

        let mut posn = Posn::initial();
        let mut player = NegamaxPlayer::new(3, true, posn.on_move, None);
        player.eval.deterministic = true;
        let NegamaxMove(_, score) = player.negamax(&mut posn, 3, OPEN) else {
            panic!("incomplete reference search");
        };
        player.ttable = Some(Box::new(TTable::with_capacity(1 << 14)));
        let NextMove(_, Some(value)) = player.deepen(&mut posn, 3) else {
            panic!("incomplete iterative search");
        };
        assert_eq!(value, score);
        let table = player.ttable.unwrap();
        assert_eq!(table.lookup(posn.hash, OPEN, context(3)), Cutoff(score));
    }

    #[test]
    fn bounds_meet_without_inventing_a_draw() {
        let mut table = small_table();
        table.insert(0, Draw, Upper, context(3));
        table.insert(0, Playing(0), Lower, context(3));
        assert!(matches!(
            table.lookup(0, OPEN, context(3)),
            Cutoff(Playing(0))
        ));
        table.insert(0, Draw, Exact, context(3));
        assert!(matches!(table.lookup(0, OPEN, context(3)), Cutoff(Draw)));
        table.insert(0, Win(5), Lower, context(4));
        table.insert(0, Win(5), Upper, context(4));
        assert_eq!(table.lookup(0, OPEN, context(4)), Cutoff(Win(5)));
    }

    #[test]
    fn incompatible_bounds_start_over() {
        let mut table = small_table();
        table.insert(0, Loss(6), Upper, context(3));
        table.insert(0, Loss(7), Lower, context(3));
        assert_eq!(table.lookup(0, OPEN, context(3)), Window(Loss(7), Win(0)));
        table.insert(0, Loss(4), Upper, context(3));
        assert_eq!(table.lookup(0, OPEN, context(3)), Window(Loss(0), Loss(4)));
        assert_eq!(table.conflicts(), 2);
    }

    #[test]
    fn bounds_from_different_clocks_do_not_meet() {
        let mut table = small_table();
        let early = SearchContext {
            plies_left: 20,
            ..context(3)
        };
        let late = SearchContext {
            plies_left: 2,
            ..context(3)
        };
        table.insert(0, Playing(25), Lower, early);
        assert_eq!(table.lookup(0, OPEN, late), Window(Loss(0), Win(0)));
        assert_eq!(table.guess(0), Some(Playing(25)));
        table.insert(0, Playing(25), Upper, late);
        assert_eq!(table.lookup(0, OPEN, late), Window(Loss(0), Playing(25)));
    }

    #[test]
    fn the_same_position_can_run_out_of_time() {
        use crate::player::{NegamaxPlayer, NegamaxValue};
        use crate::posn::GAME_LENGTH;

        let mut posn: Posn = "1 W\nk....\n..Q..\n.Q...\n.....\n.....\n....K\n"
            .parse()
            .unwrap();
        let hash = posn.hash;
        // Search below the root so a table hit can cut off.
        let mut player = NegamaxPlayer::new(4, true, posn.on_move, Some(Box::new(small_table())));
        player.eval.deterministic = true;
        for (turn, expected) in [(1, Win(3)), (GAME_LENGTH, Draw), (1, Win(3))] {
            posn.move_num = turn;
            assert_eq!(posn.zobrist_hash(), hash);
            let NegamaxValue(value) = player.negamax(&mut posn, 3, OPEN) else {
                panic!("expected a completed non-root search");
            };
            assert!(value.terminal());
            assert_eq!(value, expected);
            assert_eq!(player.ttable.as_ref().unwrap().guess(hash), Some(expected));
        }
    }

    #[test]
    fn one_ply_mobility_depends_on_the_parent() {
        let mut table = small_table();
        let posn = Posn::initial();
        let parent = |n| SearchContext::new(&posn, 1, &Eval::default(), Some(n));
        assert_eq!(
            SearchContext::new(&posn, 2, &Eval::default(), Some(7)),
            context(2)
        );
        assert_eq!(
            SearchContext::new(&posn, 1, &Eval::ORIGINAL, Some(7)),
            context(1)
        );
        let value = Playing(10);
        table.insert(0, value, Exact, parent(7));
        assert_eq!(table.guess(0), Some(value));
        assert_eq!(table.lookup(0, OPEN, parent(7)), Cutoff(value));
        assert_eq!(table.lookup(0, OPEN, parent(8)), Window(Loss(0), Win(0)));
        assert_eq!(table.lookup(0, OPEN, context(1)), Window(Loss(0), Win(0)));
        table.insert(0, value, Upper, parent(8));
        assert_eq!(table.lookup(0, OPEN, parent(8)), Window(Loss(0), value));
        table.insert(0, value, Lower, parent(9));
        assert_eq!(table.lookup(0, OPEN, parent(9)), Window(value, Win(0)));
        table.insert(0, value, Exact, context(2));
        assert_eq!(table.lookup(0, OPEN, parent(8)), Window(Loss(0), Win(0)));
    }
}
