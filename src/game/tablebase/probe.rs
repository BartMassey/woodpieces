// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Looking up positions directly in table files on disk.
//!
//! A game reaches only a tiny part of any table, so tables
//! are not loaded. Each lookup reads the one byte holding
//! its position's value from the table file, and recent
//! results are kept in a least-recently-used cache.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::num::NonZeroUsize;
use std::path::Path;

use lru::LruCache;

use super::index::TableIndex;
use super::*;

/// An open table file.
struct TableFile {
    file: File,
    index: TableIndex,
    /// Byte offset of the first value: the header length.
    offset: u64,
}

impl TableFile {
    /// Open the table file for the given material at
    /// `path`, checking its header and length.
    fn open(material: Material, path: &Path) -> Result<TableFile, TableFileError> {
        let mut file = File::open(path)?;
        let index = TableIndex::new(material);
        let npositions = index.npositions();
        let header = table_header(material, npositions);
        let mut found = vec![0; header.len()];
        let length = file.metadata()?.len();
        if length < header.len() as u64 {
            return Err(ErrTableLength(length as usize, npositions));
        }
        file.read_exact(&mut found)?;
        if found != header.as_bytes() {
            let found = String::from_utf8_lossy(&found);
            let found = found.split('\n').next().unwrap_or("");
            return Err(ErrTableHeader(
                found.to_string(),
                header.trim_end().to_string(),
            ));
        }
        let nvalues = (length - header.len() as u64) as usize;
        if nvalues != npositions {
            return Err(ErrTableLength(nvalues, npositions));
        }
        Ok(TableFile {
            file,
            index,
            offset: header.len() as u64,
        })
    }

    /// Read the value stored at the given index.
    fn read(&mut self, index: usize) -> Result<PosnValue, TableFileError> {
        let mut code = [0];
        self.file
            .seek(SeekFrom::Start(self.offset + index as u64))?;
        self.file.read_exact(&mut code)?;
        Ok(decode_value(code[0])?.unwrap_or(Draw))
    }
}

/// The tables in a directory of table files, read as
/// needed.
pub struct DiskTablebase {
    /// The open table files.
    files: HashMap<Material, TableFile>,
    /// The most pieces in any table.
    max_pieces: usize,
    /// Recently looked-up values, keyed by material and
    /// position index.
    cache: LruCache<(Material, usize), PosnValue>,
}

impl DiskTablebase {
    /// Open every table file in `dir`, checking each one's
    /// header and length, and cache up to `cache_entries`
    /// recently looked-up values. Files are named for their
    /// material, such as `KQk.tb`.
    pub fn open(dir: impl AsRef<Path>, cache_entries: usize) -> Result<Self, TableFileError> {
        let mut files = HashMap::new();
        let mut max_pieces = 0;
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("tb") {
                continue;
            }
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let material: Material = name
                .parse()
                .map_err(|_| ErrTableName(path.display().to_string()))?;
            if table_file_name(material) != path.file_name().unwrap().to_string_lossy() {
                return Err(ErrTableName(path.display().to_string()));
            }
            files.insert(material, TableFile::open(material, &path)?);
            max_pieces = max_pieces.max(material.total());
        }
        let capacity = NonZeroUsize::new(cache_entries).expect("tablebase cache must be nonempty");
        Ok(DiskTablebase {
            files,
            max_pieces,
            cache: LruCache::new(capacity),
        })
    }

    /// Number of tables.
    pub fn ntables(&self) -> usize {
        self.files.len()
    }

    /// The most pieces in any table.
    pub fn max_pieces(&self) -> usize {
        self.max_pieces
    }

    /// Value of the given position for the side on move,
    /// ignoring the move-40 rule. Returns `None` if there
    /// is no table for the position's material.
    pub fn value(
        &mut self,
        board: &Board,
        on_move: Color,
    ) -> Result<Option<PosnValue>, TableFileError> {
        if !has_at_most(board, self.max_pieces) {
            return Ok(None);
        }
        let board = stored_board(board, on_move);
        let material = Material::of(&board);
        let Some(table) = self.files.get_mut(&material) else {
            return Ok(None);
        };
        let index = table.index.index(&board);
        if let Some(&value) = self.cache.get(&(material, index)) {
            return Ok(Some(value));
        }
        let value = table.read(index)?;
        self.cache.put((material, index), value);
        Ok(Some(value))
    }

    /// Value of the given position in a game, for the side
    /// on move, with the move-40 rule applied: a win or
    /// loss counts only if the game lasts long enough for
    /// it, and is otherwise a draw. Returns `None` if there
    /// is no table for the position's material.
    pub fn game_value(&mut self, posn: &Posn) -> Result<Option<PosnValue>, TableFileError> {
        if posn.npieces > self.max_pieces {
            return Ok(None);
        }
        let value = self.value(&posn.board, posn.on_move)?;
        Ok(value.map(|v| in_game(v, plies_left(posn))))
    }
}

/// Whether the board has no more than `max` pieces. This
/// stops counting as soon as the answer is known, so it is
/// quick for the crowded boards of most of a game.
fn has_at_most(board: &Board, max: usize) -> bool {
    let mut count = 0;
    for row in &board.squares {
        for square in row {
            if *square != Empty {
                count += 1;
                if count > max {
                    return false;
                }
            }
        }
    }
    true
}

/// Number of plies left in the game, counting the one about
/// to be played in the given position. The last ply is
/// Black's move `GAME_LENGTH`.
pub fn plies_left(posn: &Posn) -> usize {
    (2 * GAME_LENGTH).saturating_sub(posn.ply())
}

/// The value of a table result in a game with `plies_left`
/// plies left: a win or loss only if it comes within that
/// many plies, and otherwise a draw.
///
/// This is exact. A side with a shortest forced win in `n`
/// plies cannot force a win sooner, and can always avoid
/// losing before then, so if the game ends first it is a
/// draw.
pub fn in_game(value: PosnValue, plies_left: usize) -> PosnValue {
    match value {
        Win(n) | Loss(n) if n > plies_left => Draw,
        v => v,
    }
}
