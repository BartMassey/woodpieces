// Copyright © 2017 Bart Massey

//! MiniChess transposition tables.
//!
//! This ttable implementation uses Zobrist keying and
//! random replacement. Entries are compared only by 64-bit Zobrist key,
//! so aliasing is theoretically possible.
//!
//! XXX Planned features not yet implemented: Searches of
//! depth 2 or less are not stored in the table. Shallower
//! entries (reach earlier global depth) will never replace
//! deeper ones in the table.

use posn::*;
use eval::*;

/// Default ttable size: see `TTable::new()` for details.
/// XXX Cannot be bigger than 2**31 (2 billion entries)
/// because Rust doesn't allow indexing a `Vector` with
/// `u64`.
pub static mut TTABLE_LG_SIZE: u32 = 0;

/// A ttable entry. XXX This could be compacted a lot.
#[derive(Clone, Copy)]
pub struct TTEntry {
    /// Zobrist hash of the position represented.
    pub hash: u64,
    /// Value of the position.
    pub value: PosnValue,
    /// Beta cutoff at which the position was searched.
    pub beta: PosnValue,
    /// Depth of the search in plies from the current node.
    pub depth: usize,
    /// Ply at which the current node was saved, that is, "1 W" == ply 0,
    /// "1 B" == ply 1, etc.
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
    
    pub fn default() -> Option<Box<TTable>> {
        if unsafe{TTABLE_LG_SIZE} > 0 {
            Some(Box::new(TTable::new()))
        } else {
            None
        }
    }

    /// Insert a state in the ttable, with all the trimmings.
    pub fn insert(&mut self, posn: &Posn, value: PosnValue,
              beta: PosnValue, depth: usize) {
        // XXX For now, just don't store beta cutoff entries
        // in the ttable.
        if value >= beta {
            return
        };
        let start_depth = 2 * posn.move_num + posn.on_move as usize;
        let hash = posn.hash;
        let ttentry = TTEntry {
            hash: hash,
            value: value,
            beta: beta,
            depth: depth,
            start_depth: start_depth
        };
        let mask = ((1<<self.contents.len()) - 1) as usize;
        let i = hash as usize & mask;
        self.contents[i] = Some(ttentry);
    }

    /// If posn is in the ttable, return its info.
    pub fn lookup(&self, posn: &Posn,
              beta: PosnValue, depth: usize)
              -> Option<PosnValue> {
        let hash = posn.hash;
        let mask = ((1<<self.contents.len()) - 1) as usize;
        let i = hash as usize & mask;
        match self.contents[i] {
            Some(ttentry) => {
                if ttentry.hash != hash {
                    return None
                };
                if ttentry.depth < depth {
                    return None
                };
                // Handle beta cutoffs. XXX Is this code right?
                if ttentry.value >= ttentry.beta && ttentry.beta < beta {
                    return None
                };
                Some(ttentry.value)
            },
            _ => None
        }
    }
}
