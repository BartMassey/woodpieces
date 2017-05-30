// Copyright © 2017 Bart Massey

//! MiniChess transposition tables.
//!
//! This ttable implementation uses Zobrist keying and
//! random replacement. Entries are compared only by 64-bit Zobrist key,
//! so aliasing is theoretically possible.
//!
//! Final positions are always saved. Otherwise: searches of
//! depth 2 or less are not stored in the table;
//! shallower-searched entries will never replace
//! deeper-searched ones in the table; beta cutoff entries
//! of same global depth with narrower beta window will
//! never replace ones with wider window.
//!
//! The current implementation is based pretty closely on the
//! one at <http://en.wikipedia.org/Negamax_Search>.

use posn::*;
use eval::*;
#[cfg(test)]
use zobrist;
#[cfg(test)]
use moves::*;

/// Default ttable size: see `TTable::new()` for details.
/// XXX Cannot be bigger than 2**31 (2 billion entries)
/// because Rust doesn't allow indexing a `Vector` with
/// `u64` and 2**32 does not fit in a `u32`.
pub static mut TTABLE_LG_SIZE: u32 = 0;

/// Flag for value accuracy.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ValueApprox {
    /// Value is potentially an underestimate (was >= beta).
    ValueUnder,
    /// Value is exact (was > alpha, < beta).
    ValueExact,
    /// Value is potentially an overestimate (was <= alpha).
    ValueOver
}
pub use self::ValueApprox::*;

/// A ttable entry. XXX This could be compacted a lot.
#[derive(Clone, Copy)]
pub struct TTEntry {
    /// Zobrist hash of the position represented.
    pub hash: u64,
    /// Value of the position.
    pub value: PosnValue,
    /// Accuracy of the position.
    pub value_approx: ValueApprox,
    /// Depth of the search in moves from the current node.
    pub depth: usize,
    /// Move at which the current node was saved, that is,
    /// "1 W" == move 0, "1 B" == move 1, etc.
    pub start_depth: usize
}

/// A ttable.
pub struct TTable {
    /// Actual TTable entries, if hit.
    contents: Vec<Option<TTEntry>>
}

impl TTable {
    
    /// Create a new ttable of default size.
    pub fn new() -> TTable {
        let size = 1<<unsafe{TTABLE_LG_SIZE};
        let mut contents = Vec::with_capacity(size);
        contents.resize(size, None);
        TTable{ contents: contents }
    }
    
    /// Create a ttable of default size (or not).
    pub fn default() -> Option<Box<TTable>> {
        if unsafe{TTABLE_LG_SIZE} > 0 {
            Some(Box::new(TTable::new()))
        } else {
            None
        }
    }

    /// Find the index of the given position in the ttable.
    fn compute_index(&self, posn: &Posn) -> usize {
        let mask = (self.contents.len() - 1) as usize;
        posn.hash as usize & mask
    }

    /// Insert a state in the ttable, with all the trimmings.
    pub fn insert(&mut self, posn: &Posn, value: PosnValue,
                  alpha: PosnValue, beta: PosnValue,
                  depth: usize) {
        // Set up some necessary state.
        let i = self.compute_index(posn);
        let start_depth = posn.ply();
        let value_approx =
            if value <= alpha {
                ValueOver
            } else if value >= beta {
                ValueUnder
            } else {
                ValueExact
            };
        // Always save final positions.
        if !value.terminal() {
            // Don't save really short positions.
            if depth <= 1 {
                return
            };
            if let Some(ttentry) = self.contents[i] {
                // Never overwrite final positions. Always
                // overwrite hash mismatches.
                if !ttentry.value.terminal() && ttentry.hash == posn.hash {
                    // Don't save values that reach less far than
                    // what we already have.
                    if ttentry.depth > depth {
                        return
                    };
                    if ttentry.depth == depth {
                        // Don't overwrite same-depth exact
                        // values with inexact ones.
                        if ttentry.value_approx == ValueExact {
                            return
                        };
                        // Don't overwrite a worse
                        // approximation with a better one.
                        if value_approx == ttentry.value_approx {
                            match value_approx {
                                ValueUnder if value < ttentry.value => {
                                    return
                                },
                                ValueOver if value >= ttentry.value => {
                                    return
                                },
                                _ => ()
                            }
                        };
                        // XXX What to do with overwriting
                        // opposite approximations? Yuck.
                    };
                }
            };
        };
        let ttentry = TTEntry {
            hash: posn.hash,
            value: value,
            value_approx: value_approx,
            depth: depth,
            start_depth: start_depth
        };
        self.contents[i] = Some(ttentry);
    }

    /// If posn is in the ttable and appropriate to the
    /// situation, return the entry.  The ab window is
    /// optional: if not given, return any value
    /// found. (Used for move ordering.)
    pub fn lookup(&self, posn: &Posn,
                  ab: Option<(PosnValue, PosnValue)>,
                  depth: usize) -> Option<PosnValue>
    {
        self.lookup_entry(posn, ab, depth).map(|ttentry| {ttentry.value})
    }

    /// Get the entry for `lookup()` et al.
    fn lookup_entry(&self, posn: &Posn,
                    ab: Option<(PosnValue, PosnValue)>,
                    depth: usize) -> Option<&TTEntry> {
        // Look for a ttable entry and maybe return it.
        let i = self.compute_index(posn);
        self.contents[i].as_ref().and_then(|ttentry| {
            // Don't return a collision.
            if ttentry.hash != posn.hash {
                return None
            };
            // Terminal values are terminal values.
            if ttentry.value.terminal() {
                return Some(ttentry)
            }
            // If everything was asked for, we have it.
            if ab == None {
               return  Some(ttentry)
            };
            // Don't return a too-shallow entry.
            if ttentry.depth < depth {
                return None
            };
            // Always return exact values.
            if ttentry.value_approx == ValueExact {
                return Some(ttentry)
            };
            if let Some((alpha, beta)) = ab {
                // Always return sufficiently large underapproximations.
                if ttentry.value_approx == ValueUnder &&
                    ttentry.value >= beta
                {
                    return Some(ttentry)
                };
                // Always return sufficiently small overapproximations.
                if ttentry.value_approx == ValueOver &&
                    ttentry.value <= alpha
                {
                    return Some(ttentry)
                };
            };
            // The reason to return a value have been exhausted.
            None
        })
    }

    pub fn check_entry(&self, posn: &Posn,
                       alpha: PosnValue, beta: PosnValue,
                       depth: usize, value: PosnValue)
    {
        let hit = self.lookup_entry(posn, Some((alpha, beta)), depth);
        let ttent = match hit {
            Some(tte) => tte,
            None => return
        };
        let ttval = ttent.value;
        // XXX We don't even try with terminal values. They
        // just are.
        if ttval.terminal() {
            return
        };
        // XXX For now, we only worry about values
        // that are exact.
        if ttent.value_approx != ValueExact {
            return
        };
        // XXX For now, we only worry about values
        // that are of the exact depth.
        if ttent.depth != depth {
            assert!(ttent.depth > depth);
            return;
        };
        // If the values agree, return.
        if ttval == value {
            return;
        };
        // Take care of cases where the actual value
        // may be clipped.
        if ttval <= alpha && value <= alpha {
            return;
        };
        if ttval >= beta && value >= beta {
            return;
        };
        // Out of excuses.
        panic!("ttable check: a {}  t {}  v {}  b {}\n{}",
               alpha, ttval, value, beta, posn);
    }

    #[cfg(test)]
    fn delete(&mut self, posn: &Posn) {
        let i = self.compute_index(posn);
        self.contents[i] = None;
    }
}

// Just a basic sanity check on a single position.
#[test]
fn check_ttable_ops() {
    zobrist::fill_table();
    let posn_str =
      "1 W\n\
       kqbnr\n\
       pppPp\n\
       .....\n\
       .....\n\
       PPP.P\n\
       RNBQK\n";
    let mut posn: Posn = posn_str.parse().expect("invalid test position");
    unsafe{ TTABLE_LG_SIZE = 20 };
    let mut ttable = TTable::new();
    // Some values.
    let alpha = Playing(-3.0);
    let bogus_value = Playing(0.0);
    let bogus_result = Some(bogus_value);
    let larger_beta = Playing(1.0);
    let window_open = Some((Loss(0), Win(0)));
    let window_low = Some((Loss(0), Loss(0)));
    let window_high = Some((Win(0), Win(0)));

    // Set up the position with a sufficiently open window.
    ttable.insert(&posn, bogus_value, alpha, larger_beta, 9);
    // If everything is in-bounds, we're good.
    let result = ttable.lookup(&posn, window_open, 8);
    assert!(result == bogus_result);
    // If lookup beta is small, we're good. (Exact value).
    let result = ttable.lookup(&posn, window_low, 8);
    assert!(result == bogus_result);
    // If lookup alpha is large, we're good. (Exact value).
    let result = ttable.lookup(&posn, window_high, 8);
    assert!(result == bogus_result);
    // If the depth is too shallow, no good.
    let result = ttable.lookup(&posn, window_open, 10);
    assert!(result == None);
    // If the depth is too shallow but we'll take anything, we're good.
    let result = ttable.lookup(&posn, None, 10);
    assert!(result == bogus_result);

    // Set up the position as overestimate.
    ttable.delete(&posn);
    ttable.insert(&posn, bogus_value, bogus_value, Win(0), 9);
    // If the lookup window is low enough, we're good.
    let result = ttable.lookup(&posn, window_high, 8);
    assert!(result == bogus_result);
    // If the lookup window is too high, no good.
    let result = ttable.lookup(&posn, window_low, 8);
    assert!(result == None);

    // Set up the position as underestimate.
    ttable.delete(&posn);
    ttable.insert(&posn, bogus_value, Loss(0), bogus_value, 9);
    // If the lookup window is high enough, we're good.
    let result = ttable.lookup(&posn, window_low, 8);
    assert!(result == bogus_result);
    // If the lookup window is too low, no good.
    let result = ttable.lookup(&posn, window_high, 8);
    assert!(result == None);

    // Add a successor position.
    let capture: Move = "d5-e6".parse().expect("invalid test move");
    let _ = posn.make_move(&capture);
    // We should always miss on this missing position.
    let result = ttable.lookup(&posn, window_open, 1);
    assert!(result == None);
}
