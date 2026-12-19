// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! MiniChess transposition tables.
//!
//! This ttable implementation uses Zobrist keying and
//! random replacement. Entries are compared only by 64-bit Zobrist key,
//! so aliasing is theoretically possible.
//!
//! Alpha-beta search finds a position's exact value only
//! when that value falls inside the search window. Above
//! the window it finds a lower bound, below it an upper
//! bound, so each entry records which of these it holds,
//! and a lookup uses an entry only when it settles the
//! question the search is asking.
//!
//! Final positions are always saved. Otherwise: searches of
//! depth 2 or less are not stored in the table. An entry is
//! replaced by another for the same position unless it came
//! from a deeper search, or from a search of the same depth
//! and holds an exact value where the new one holds a
//! bound.

use crate::eval::*;

/// Base-2 logarithm of the number of ttable entries, or 0
/// for no ttable. An entry takes 40 bytes, so the default
/// of 22 gives each searching player a 160 MiB table.
/// XXX Cannot be bigger than 2**31 (2 billion entries)
/// because Rust doesn't allow indexing a `Vector` with
/// `u64` and 2**32 does not fit in a `u32`.
pub static mut TTABLE_LG_SIZE: u32 = 22;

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

/// A ttable entry. XXX This could be compacted a lot.
#[derive(Clone, Copy)]
#[allow(clippy::upper_case_acronyms)]
pub struct TTEntry {
    /// Zobrist hash of the position represented.
    pub hash: u64,
    /// Value of the position.
    pub value: PosnValue,
    /// What the value says about the true value.
    pub bound: Bound,
    /// Depth of the search in plies from the current node.
    pub depth: usize,
}

/// A ttable.
pub struct TTable {
    /// Actual TTable entries, if hit.
    contents: Vec<Option<TTEntry>>,
}

impl TTable {
    /// Create a new ttable with `2**TTABLE_LG_SIZE` entries.
    pub fn empty() -> TTable {
        let size = 1 << unsafe { TTABLE_LG_SIZE };
        let mut contents = Vec::with_capacity(size);
        contents.resize(size, None);
        TTable { contents }
    }

    /// Create a new ttable as by `empty()`, unless
    /// `TTABLE_LG_SIZE` is 0.
    pub fn boxed() -> Option<Box<TTable>> {
        if unsafe { TTABLE_LG_SIZE } > 0 {
            Some(Box::new(TTable::empty()))
        } else {
            None
        }
    }

    fn compute_index(&self, hash: u64) -> usize {
        let mask = self.contents.len() - 1;
        hash as usize & mask
    }

    /// Store the value and bound found for this position
    /// at the given search depth.
    pub fn insert(&mut self, hash: u64, value: PosnValue, bound: Bound, depth: usize) {
        // Always save final positions.
        if !value.terminal() && depth <= 2 {
            return;
        }
        let i = self.compute_index(hash);
        if let Some(ttentry) = self.contents[i]
            && ttentry.hash == hash
        {
            // Keep what we have if it reaches further, or
            // as far but exactly.
            if ttentry.depth > depth
                || (ttentry.depth == depth && ttentry.bound == Exact && bound != Exact)
            {
                return;
            }
        }
        self.contents[i] = Some(TTEntry {
            hash,
            value,
            bound,
            depth,
        });
    }

    /// If this position was searched at least to `depth`
    /// and the result settles its value for a search with window
    /// `(alpha, beta)`, return the result. That is, return
    /// an exact value, a lower bound at or above `beta`
    /// (the search would cut off), or an upper bound at or
    /// below `alpha` (no move here could reach `alpha`).
    pub fn lookup(
        &self,
        hash: u64,
        (alpha, beta): (PosnValue, PosnValue),
        depth: usize,
    ) -> Option<PosnValue> {
        let ttentry = self.entry(hash)?;
        if ttentry.depth < depth {
            return None;
        }
        match ttentry.bound {
            Exact => Some(ttentry.value),
            Lower if ttentry.value >= beta => Some(ttentry.value),
            Upper if ttentry.value <= alpha => Some(ttentry.value),
            _ => None,
        }
    }

    /// The stored value for `hash`, if any, whatever its
    /// depth and bound: a guess, good for ordering moves.
    pub fn guess(&self, hash: u64) -> Option<PosnValue> {
        self.entry(hash).map(|ttentry| ttentry.value)
    }

    /// The entry for `hash`, if there is one.
    fn entry(&self, hash: u64) -> Option<&TTEntry> {
        let i = self.compute_index(hash);
        self.contents[i]
            .as_ref()
            .filter(|ttentry| ttentry.hash == hash)
    }
}

#[test]
fn check_ttable_ops() {
    let hash = 17;
    let mut ttable = TTable {
        contents: vec![None; 16],
    };
    let value = Playing(0.0);
    let below = Playing(-1.0);
    let above = Playing(1.0);
    let open = (Loss(0), Win(0));

    // An exact value settles any window, but only for
    // searches no deeper than it.
    ttable.insert(hash, value, Exact, 9);
    assert!(ttable.lookup(hash, open, 9) == Some(value));
    assert!(ttable.lookup(hash, (above, Win(0)), 8) == Some(value));
    assert!(ttable.lookup(hash, open, 10).is_none());
    assert!(ttable.guess(hash) == Some(value));
    // A shallower search does not replace it.
    ttable.insert(hash, above, Exact, 8);
    assert!(ttable.lookup(hash, open, 9) == Some(value));
    // Nor does a bound from a search of the same depth.
    ttable.insert(hash, above, Lower, 9);
    assert!(ttable.lookup(hash, open, 9) == Some(value));

    // A lower bound settles only windows it cuts off.
    ttable.insert(hash, value, Lower, 10);
    assert!(ttable.lookup(hash, (Loss(0), value), 10) == Some(value));
    assert!(ttable.lookup(hash, (Loss(0), below), 10) == Some(value));
    assert!(ttable.lookup(hash, (Loss(0), above), 10).is_none());

    // An upper bound settles only windows it fails below.
    ttable.insert(hash, value, Upper, 11);
    assert!(ttable.lookup(hash, (value, Win(0)), 11) == Some(value));
    assert!(ttable.lookup(hash, (above, Win(0)), 11) == Some(value));
    assert!(ttable.lookup(hash, (below, Win(0)), 11).is_none());

    // Shallow searches are not saved, except final values.
    let other = hash + 16;
    // A different hash in the same slot is a miss.
    assert!(ttable.guess(other).is_none());
    ttable.insert(other, value, Exact, 2);
    assert!(ttable.guess(other).is_none());
    assert!(ttable.guess(hash) == Some(value));
    ttable.insert(other, Win(3), Exact, 2);
    assert!(ttable.guess(other) == Some(Win(3)));
    assert!(ttable.guess(hash).is_none());
}
