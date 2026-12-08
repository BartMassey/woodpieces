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
use std::collections::hash_map::Entry;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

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
    /// `path`, checking its header and length. Returns
    /// `None` if there is no such file.
    fn open(material: Material, path: &Path) -> Result<Option<TableFile>, TableFileError> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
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
        Ok(Some(TableFile {
            file,
            index,
            offset: header.len() as u64,
        }))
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

/// Tables in a directory of table files, read as needed.
pub struct DiskTablebase {
    dir: PathBuf,
    /// Table files opened so far, or `None` for materials
    /// that have no table file.
    files: HashMap<Material, Option<TableFile>>,
    /// Recently looked-up values, keyed by material and
    /// position index.
    cache: LruCache<(Material, usize), PosnValue>,
}

impl DiskTablebase {
    /// Use the table files in `dir`, caching up to
    /// `cache_entries` recently looked-up values.
    pub fn new(dir: impl Into<PathBuf>, cache_entries: usize) -> Self {
        let capacity = NonZeroUsize::new(cache_entries).expect("tablebase cache must be nonempty");
        DiskTablebase {
            dir: dir.into(),
            files: HashMap::new(),
            cache: LruCache::new(capacity),
        }
    }

    /// Value of the given position for the side on move,
    /// ignoring the move-40 rule. Returns `None` if there
    /// is no table file for the position's material.
    pub fn value(
        &mut self,
        board: &Board,
        on_move: Color,
    ) -> Result<Option<PosnValue>, TableFileError> {
        let material = Material::of(board);
        let table = match self.files.entry(material) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let path = self.dir.join(table_file_name(material));
                entry.insert(TableFile::open(material, &path)?)
            }
        };
        let Some(table) = table else {
            return Ok(None);
        };
        let index = table.index.index(board, on_move);
        if let Some(&value) = self.cache.get(&(material, index)) {
            return Ok(Some(value));
        }
        let value = table.read(index)?;
        self.cache.put((material, index), value);
        Ok(Some(value))
    }
}
