// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! MiniChess endgame tablebases, built by retrograde
//! analysis.
//!
//! A tablebase holds one table for each collection of
//! pieces ("material") it knows about. A table records the
//! value of every position with exactly that material and
//! White on move: a forced win or loss for White, or a
//! draw.
//!
//! A position with Black on move has the same value as its
//! flipped board, with the colors swapped and the board
//! turned over, with White on move. So it is looked up that
//! way, in the table for the flipped material: `KQk` with
//! Black on move is found in the `Kkq` table. Storing only
//! one side on move halves the size of the tables. The
//! solver still works on both sides on move at once, so
//! the tables for a material and its flip are built
//! together.
//!
//! Values count plies to the end of the game, exactly as
//! the search does: `Win(n)` means the side on move
//! captures the opposing king on the `n`th ply from now
//! with best play, `Loss(n)` means the opponent does, and
//! `Loss(0)` means the side on move has no legal move.
//!
//! A game lasts at most `MAX_PLIES` plies, so a result
//! that takes longer can never happen in play: tables
//! record it as a draw. Every result they record is exact.
//!
//! Tables do not otherwise apply the move-40 draw rule. A
//! table value `Win(n)` or `Loss(n)` holds in a game only
//! if at least `n` plies remain; otherwise the position is
//! a draw.
//!
//! Each table is an array of one-byte value codes (see
//! `encode_value()`), one per board, in the order given by
//! the dense index of the `index` module. A table file
//! is the same array after a one-line text header.
//! `Tablebase` builds tables and holds them in memory;
//! `DiskTablebase` looks values up in table files without
//! loading them.
//!
//! See `doc/endgame/plan.md` for the design and for how
//! the solver works.

mod index;
mod parallel;
mod probe;

pub use index::TableIndex;
pub use parallel::{BuildError, BuildError::*};
pub use probe::{DiskTablebase, in_game, plies_left};

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::board::*;
use crate::eval::*;
use crate::moves::*;
use crate::player::*;
use crate::posn::*;

/// The collection of pieces on a board: how many pieces
/// there are of each color and rank.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Material([[u8; NRANKS]; NCOLORS]);

/// Material description error.
#[derive(Debug, Error)]
pub enum MaterialError {
    #[error("bad piece in material: {0}")]
    ErrBadPiece(#[from] DescriptionError),
    #[error("more than one {0} king in material")]
    ErrExtraKing(Color),
}
pub use MaterialError::*;

impl Material {
    /// The material with no pieces at all.
    fn empty() -> Material {
        Material([[0; NRANKS]; NCOLORS])
    }

    /// The material on the given board.
    pub fn of(board: &Board) -> Material {
        let mut material = Material::empty();
        for row in &board.squares {
            for square in row {
                if let Full(piece) = *square {
                    material.add(piece);
                }
            }
        }
        material
    }

    /// Number of copies of the given piece.
    pub fn count(&self, piece: Piece) -> u8 {
        self.0[piece.color as usize][piece.rank as usize]
    }

    /// Total number of pieces.
    pub fn total(&self) -> usize {
        self.0.iter().flatten().map(|&n| n as usize).sum()
    }

    /// Add one copy of the given piece.
    fn add(&mut self, piece: Piece) {
        self.0[piece.color as usize][piece.rank as usize] += 1;
    }

    /// Remove one copy of the given piece, which must be
    /// present.
    fn remove(&mut self, piece: Piece) {
        assert!(self.count(piece) > 0);
        self.0[piece.color as usize][piece.rank as usize] -= 1;
    }

    /// The material with the colors swapped.
    pub fn flip(&self) -> Material {
        let [white, black] = self.0;
        Material([black, white])
    }

    /// This material and its flip, whose tables are built
    /// together, or just this material if it is its own
    /// flip.
    pub fn pair(&self) -> Vec<Material> {
        let flipped = self.flip();
        if flipped == *self {
            vec![*self]
        } else {
            vec![*self, flipped]
        }
    }

    /// The material that stands for this material's pair:
    /// the lesser of it and its flip.
    pub fn canonical(&self) -> Material {
        (*self).min(self.flip())
    }

    /// Every material with both kings and `extra` other
    /// pieces, in a fixed order.
    pub fn all(extra: usize) -> Vec<Material> {
        /// Add `extra` more pieces drawn from `choices` to
        /// `material` in every way, without regard to
        /// order, saving the results in `all`.
        fn choose(choices: &[Piece], extra: usize, material: Material, all: &mut Vec<Material>) {
            if extra == 0 {
                all.push(material);
                return;
            }
            for (i, &piece) in choices.iter().enumerate() {
                let mut more = material;
                more.add(piece);
                choose(&choices[i..], extra - 1, more, all);
            }
        }

        let mut choices = Vec::new();
        let mut kings = Material::empty();
        for color in [White, Black] {
            for &rank in RANKS.iter().rev() {
                let piece = Piece { color, rank };
                if rank == King {
                    kings.add(piece);
                } else {
                    choices.push(piece);
                }
            }
        }
        let mut all = Vec::new();
        choose(&choices, extra, kings, &mut all);
        all
    }

    /// List the pieces, with identical pieces next to each
    /// other, in display order.
    pub fn pieces(&self) -> Vec<Piece> {
        let mut pieces = Vec::with_capacity(self.total());
        for color in [White, Black] {
            for &rank in RANKS.iter().rev() {
                let piece = Piece { color, rank };
                for _ in 0..self.count(piece) {
                    pieces.push(piece);
                }
            }
        }
        pieces
    }

    /// The materials that a single move can lead to from
    /// this one by capturing a piece other than a king,
    /// promoting a pawn, or both. Tables for these must be
    /// built before the table for this material.
    pub fn exits(&self) -> Vec<Material> {
        let mut exits = Vec::new();
        for mover in [White, Black] {
            let pawn = Piece {
                color: mover,
                rank: Pawn,
            };
            let queen = Piece {
                color: mover,
                rank: Queen,
            };
            let promotes = self.count(pawn) > 0;
            // Moves that do not capture: only a promotion
            // changes the material.
            if promotes {
                let mut promoted = *self;
                promoted.remove(pawn);
                promoted.add(queen);
                exits.push(promoted);
            }
            // Moves that capture, with or without
            // promotion.
            for &rank in &RANKS {
                let victim = Piece {
                    color: mover.opponent(),
                    rank,
                };
                if rank == King || self.count(victim) == 0 {
                    continue;
                }
                let mut captured = *self;
                captured.remove(victim);
                exits.push(captured);
                if promotes {
                    captured.remove(pawn);
                    captured.add(queen);
                    exits.push(captured);
                }
            }
        }
        exits.sort();
        exits.dedup();
        exits
    }
}

impl fmt::Display for Material {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for piece in self.pieces() {
            write!(f, "{}", piece)?;
        }
        Ok(())
    }
}

impl FromStr for Material {
    type Err = MaterialError;

    /// Parse a piece list such as `KQkn`. Kings that are
    /// not mentioned are added, so `Q` means `KQk`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut material = Material::empty();
        for c in s.chars() {
            let piece: Piece = c.to_string().parse()?;
            material.add(piece);
        }
        for color in [White, Black] {
            let king = Piece { color, rank: King };
            match material.count(king) {
                0 => material.add(king),
                1 => (),
                _ => return Err(ErrExtraKing(color)),
            }
        }
        Ok(material)
    }
}

/// Return every legal placement of the given material on
/// an otherwise-empty board. Pawns are placed only on ranks
/// 2 through 5: a pawn can never stand on its own back
/// rank, and it promotes on reaching the far one.
///
/// Identical pieces are interchangeable, so each placement
/// is produced exactly once.
///
/// Tables enumerate positions with `TableIndex` instead.
/// This simpler enumeration serves to check it.
pub fn place_all(material: Material) -> Vec<Board> {
    /// Place the first of `pieces`, then recursively the
    /// rest, saving each completed board in `boards`. The
    /// first piece goes only on squares numbered
    /// `min_square` or more, so that a run of identical
    /// pieces is placed in increasing square order.
    fn place(board: &mut Board, pieces: &[Piece], min_square: usize, boards: &mut Vec<Board>) {
        let Some((&piece, rest)) = pieces.split_first() else {
            boards.push(board.clone());
            return;
        };
        for square in min_square..NROWS * NCOLS {
            let (r, c) = (square / NCOLS, square % NCOLS);
            if board.squares[r][c] != Empty || (piece.rank == Pawn && (r == 0 || r == NROWS - 1)) {
                continue;
            }
            board.squares[r][c] = Full(piece);
            let next_min = if rest.first() == Some(&piece) {
                square + 1
            } else {
                0
            };
            place(board, rest, next_min, boards);
            board.squares[r][c] = Empty;
        }
    }

    let mut boards = Vec::new();
    place(&mut Board::empty(), &material.pieces(), 0, &mut boards);
    boards
}

/// Version of the table file format. Version 2 stored
/// values in `TableIndex` order. Version 5 records results
/// longer than `MAX_PLIES` as draws, and uses the value
/// codes of `encode_value()`. Version 6 stores only
/// positions with White on move.
const TABLE_FILE_VERSION: u32 = 6;

/// The longest result, in plies, that tables record: a
/// whole game of 40 moves. Any longer result is a draw by
/// the move-40 rule.
pub const MAX_PLIES: usize = 2 * GAME_LENGTH;

/// The value of a position for the side on move, given
/// the value `child` of the position after its move, for
/// the opponent then on move: the negation of `child`,
/// one ply longer. A result longer than `MAX_PLIES` is a
/// draw.
pub fn parent_value(child: PosnValue) -> PosnValue {
    match child {
        Win(n) if n < MAX_PLIES => Loss(n + 1),
        Loss(n) if n < MAX_PLIES => Win(n + 1),
        Win(_) | Loss(_) | Draw => Draw,
        Playing(_) => panic!("child value still playing"),
    }
}

/// The board a position is stored as, in the table for that
/// board's material, with White on move: the board itself
/// with White on move, or flipped with Black on move.
pub fn stored_board(board: &Board, on_move: Color) -> Board {
    match on_move {
        White => board.clone(),
        Black => board.flip(),
    }
}

/// Table file error.
#[derive(Debug, Error)]
pub enum TableFileError {
    #[error("table file I/O: {0}")]
    ErrTableIo(#[from] io::Error),
    #[error("table file header is {0:?}, expected {1:?}")]
    ErrTableHeader(String, String),
    #[error("table file has {0} values, expected {1}")]
    ErrTableLength(usize, usize),
    #[error("bad value byte {0} in table file")]
    ErrTableValue(u8),
    #[error("table file name {0} does not name a material")]
    ErrTableName(String),
}
pub use TableFileError::*;

/// The header line of the table file for the given
/// material with the given number of positions.
fn table_header(material: Material, npositions: usize) -> String {
    format!(
        "woodpieces tablebase {} {} {}\n",
        TABLE_FILE_VERSION, material, npositions
    )
}

/// The name of the table file for the given material.
fn table_file_name(material: Material) -> String {
    format!("{}.tb", material)
}

/// The bit of a value byte that marks a loss.
const LOSS_BIT: usize = 0x80;

/// Encode a stored value as one byte: 0 for a draw, `n` for
/// `Win(n)` and `LOSS_BIT + n` for `Loss(n)`. Lengths must
/// be no more than `MAX_PLIES`.
fn encode_value(value: Option<PosnValue>) -> u8 {
    let code = match value {
        None => 0,
        Some(Win(n)) => {
            assert!((1..=MAX_PLIES).contains(&n), "bad win length {}", n);
            n
        }
        Some(Loss(n)) => {
            assert!(n <= MAX_PLIES, "bad loss length {}", n);
            LOSS_BIT + n
        }
        Some(v) => panic!("table holds non-result {}", v),
    };
    code as u8
}

/// Decode a value byte. See `encode_value()`.
fn decode_value(code: u8) -> Result<Option<PosnValue>, TableFileError> {
    let n = code as usize & !LOSS_BIT;
    let is_loss = code as usize & LOSS_BIT != 0;
    match (is_loss, n) {
        (false, 0) => Ok(None),
        (false, 1..=MAX_PLIES) => Ok(Some(Win(n))),
        (true, 0..=MAX_PLIES) => Ok(Some(Loss(n))),
        _ => Err(ErrTableValue(code)),
    }
}

/// The solved table for one material.
pub struct Table {
    /// The index giving each position's place in `codes`.
    index: TableIndex,
    /// The value code of every position, as given by
    /// `encode_value()`.
    codes: Vec<u8>,
    /// Time taken to solve or load the table.
    pub build_time: Duration,
    /// The table was loaded from a file rather than solved.
    pub loaded: bool,
}

/// Counts of results for one side on move.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Counts {
    pub wins: usize,
    pub losses: usize,
    pub draws: usize,
}

impl Table {
    /// Number of positions, drawn ones included. Every
    /// position has White on move.
    pub fn npositions(&self) -> usize {
        self.codes.len()
    }

    /// Value of the position with the given index.
    fn value_at(&self, index: usize) -> PosnValue {
        decode_value(self.codes[index])
            .expect("bad value code in table")
            .unwrap_or(Draw)
    }

    /// Every position's index and value.
    pub fn values(&self) -> impl Iterator<Item = (usize, PosnValue)> + '_ {
        (0..self.codes.len()).map(|i| (i, self.value_at(i)))
    }

    /// Count the wins, losses and draws for White, on move.
    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for (_, value) in self.values() {
            match value {
                Win(_) => counts.wins += 1,
                Loss(_) => counts.losses += 1,
                Draw => counts.draws += 1,
                Playing(_) => panic!("table holds a non-result"),
            }
        }
        counts
    }

    /// A won position with the longest shortest win, and
    /// its value, if there are any won positions. Ties go
    /// to the lowest index, so the choice is repeatable.
    pub fn deepest_win(&self) -> Option<(Board, PosnValue)> {
        let (i, value) = self
            .values()
            .filter(|(_, v)| matches!(v, Win(_)))
            .min_by(|(ia, va), (ib, vb)| va.cmp(vb).then(ia.cmp(ib)))?;
        Some((self.index.position(i), value))
    }

    /// The longest loss in the table, if there are any lost
    /// positions.
    pub fn longest_loss(&self) -> Option<PosnValue> {
        self.values()
            .map(|(_, v)| v)
            .filter(|v| matches!(v, Loss(_)))
            .max()
    }
}

/// The positions the solver works on: every position of one
/// material, with either side on move. Those with White on
/// move come first, in the order of the material's table.
/// Those with Black on move follow, in the order of the
/// flipped material's table, where they are stored. So the
/// solved values split into the two tables as they are.
struct SolverIndex {
    /// Index for White on move.
    white: TableIndex,
    /// Index for Black on move, of the flipped material.
    black: TableIndex,
}

impl SolverIndex {
    /// The solver index for the given material.
    fn new(material: Material) -> SolverIndex {
        SolverIndex {
            white: TableIndex::new(material),
            black: TableIndex::new(material.flip()),
        }
    }

    /// Number of positions.
    fn npositions(&self) -> usize {
        self.white.npositions() + self.black.npositions()
    }

    /// Index of the given position.
    fn index(&self, board: &Board, on_move: Color) -> usize {
        match on_move {
            White => self.white.index(board),
            Black => self.white.npositions() + self.black.index(&board.flip()),
        }
    }

    /// The position with the given index: the inverse of
    /// `index()`.
    fn position(&self, index: usize) -> (Board, Color) {
        let nwhite = self.white.npositions();
        if index < nwhite {
            (self.white.position(index), White)
        } else {
            (self.black.position(index - nwhite).flip(), Black)
        }
    }
}

/// What a move from a position leads to, for the solver.
enum Child {
    /// A position in the same table.
    Inside,
    /// A position with different material, or the end of
    /// the game. Its value is for the opponent, who is on
    /// move there.
    Outside(PosnValue),
}

/// Solver bookkeeping for one position. Every field is a
/// byte, to keep the solver's memory small: a 5-piece table
/// has tens of millions of positions. Distances fit in a
/// byte because they never exceed `MAX_PLIES`.
#[derive(Clone, Copy, Default)]
struct Node {
    /// Number of children inside the table whose values
    /// are not yet known.
    unresolved: u8,
    /// Shortest win found so far, or 0 if none: nothing is
    /// a win in 0 plies.
    best_win: u8,
    /// Longest loss among the children known so far.
    longest_loss: u8,
    /// Some move leads outside the table to a draw, so this
    /// position can never be lost.
    can_draw: bool,
}

/// Convert a distance in plies, at most `MAX_PLIES`, to a
/// byte for a `Node`.
fn distance(n: usize) -> u8 {
    assert!(n <= MAX_PLIES, "distance too long for solver");
    n as u8
}

impl Node {
    /// Note a win in `n` plies, returning true if it is the
    /// shortest yet.
    fn note_win(&mut self, n: usize) -> bool {
        let n = distance(n);
        let shorter = self.best_win == 0 || n < self.best_win;
        if shorter {
            self.best_win = n;
        }
        shorter
    }

    /// Note a child that is a win for the opponent, so that
    /// moving there loses in `n` plies.
    fn note_loss(&mut self, n: usize) {
        self.longest_loss = self.longest_loss.max(distance(n));
    }

    /// Record a child whose value (for the opponent) is
    /// known.
    fn note_child(&mut self, child_value: PosnValue) {
        match parent_value(child_value) {
            Win(n) => {
                self.note_win(n);
            }
            Loss(n) => self.note_loss(n),
            Draw => self.can_draw = true,
            Playing(_) => unreachable!(),
        }
    }

    /// The shortest win found so far, if any.
    fn best_win(&self) -> Option<usize> {
        (self.best_win > 0).then_some(self.best_win as usize)
    }

    /// If every child is now known to be a win for the
    /// opponent, return the length of this position's loss.
    fn completed_loss(&self) -> Option<usize> {
        if self.unresolved == 0 && self.best_win == 0 && !self.can_draw {
            Some(self.longest_loss as usize)
        } else {
            None
        }
    }
}

/// Positions waiting to be solved, bucketed by the distance
/// at which they will be solved. Positions are stored as
/// 32-bit indices to save memory.
#[derive(Default)]
struct Buckets(Vec<Vec<u32>>);

impl Buckets {
    /// Schedule position `i` to be looked at in round
    /// `distance`.
    fn schedule(&mut self, distance: usize, i: usize) {
        if self.0.len() <= distance {
            self.0.resize_with(distance + 1, Vec::new);
        }
        self.0[distance].push(u32::try_from(i).expect("table too big for solver"));
    }
}

/// A collection of tables, keyed by material. Tables are
/// shared, so that threads building tables in parallel can
/// all read the tables they depend on.
#[derive(Default)]
pub struct Tablebase {
    tables: HashMap<Material, Arc<Table>>,
    /// Directory where table files are kept, if any.
    dir: Option<PathBuf>,
}

impl Tablebase {
    /// Make an empty tablebase that keeps its tables only
    /// in memory.
    pub fn new() -> Self {
        Self::default()
    }

    /// Make an empty tablebase that loads tables from table
    /// files in the given directory when they exist there,
    /// and saves tables it solves there.
    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Tablebase {
            tables: HashMap::new(),
            dir: Some(dir.into()),
        }
    }

    /// Path of the table file for the given material, if
    /// this tablebase keeps files.
    fn table_path(&self, material: Material) -> Option<PathBuf> {
        self.dir
            .as_ref()
            .map(|dir| dir.join(table_file_name(material)))
    }

    /// The table for the given material, if built.
    pub fn table(&self, material: Material) -> Option<&Table> {
        self.tables.get(&material).map(|table| &**table)
    }

    /// Value of the given position for the side on move,
    /// ignoring the move-40 rule. Returns `None` if there
    /// is no table for the position's material.
    pub fn value(&self, board: &Board, on_move: Color) -> Option<PosnValue> {
        let board = stored_board(board, on_move);
        let table = self.tables.get(&Material::of(&board))?;
        Some(table.value_at(table.index.index(&board)))
    }

    /// Get the tables for the given material and its flip
    /// into memory, first doing the same for every table
    /// they depend on. Tables are loaded from their table
    /// files if there are any, and otherwise solved and
    /// then saved, if this tablebase keeps files. Returns
    /// the materials newly added, in the order added.
    pub fn build(&mut self, material: Material) -> Result<Vec<Material>, TableFileError> {
        let mut added = Vec::new();
        self.build_into(material, &mut added)?;
        Ok(added)
    }

    /// Recursive worker for `build()`.
    fn build_into(
        &mut self,
        material: Material,
        added: &mut Vec<Material>,
    ) -> Result<(), TableFileError> {
        if self.tables.contains_key(&material) {
            return Ok(());
        }
        // Loaded tables do not need their exits, but
        // verifying them does.
        for exit in material.exits() {
            self.build_into(exit, added)?;
        }
        for (m, table) in self.obtain(material)? {
            self.tables.insert(m, Arc::new(table));
            added.push(m);
        }
        Ok(())
    }

    /// Get the tables for the given material's pair (see
    /// `Material::pair()`), in the same order: load them
    /// from their table files if this tablebase keeps files
    /// and they all exist, and otherwise solve them, saving
    /// them if this tablebase keeps files. Solving needs the
    /// tables for all the material's exits and their flips.
    fn obtain(&self, material: Material) -> Result<Vec<(Material, Table)>, TableFileError> {
        let pair = material.pair();
        let paths: Option<Vec<PathBuf>> = pair.iter().map(|&m| self.table_path(m)).collect();
        if let Some(ref paths) = paths
            && paths.iter().all(|path| path.exists())
        {
            return pair
                .iter()
                .zip(paths)
                .map(|(&m, path)| Ok((m, Self::load(m, path)?)))
                .collect();
        }
        let tables = self.solve(material);
        if let Some(paths) = paths {
            for ((m, table), path) in tables.iter().zip(&paths) {
                Self::save(*m, table, path)?;
            }
        }
        Ok(tables)
    }

    /// A tablebase sharing this one's tables for the given
    /// materials, which must be present, and keeping files
    /// in the same place. Repeated materials are fine.
    fn subset(&self, materials: &[Material]) -> Tablebase {
        let tables = materials
            .iter()
            .map(|&m| (m, Arc::clone(&self.tables[&m])))
            .collect();
        Tablebase {
            tables,
            dir: self.dir.clone(),
        }
    }

    /// Save the given table for the given material to a
    /// table file at `path`. The file is written under a
    /// temporary name and then renamed, so an interrupted
    /// save never leaves a partial table file behind.
    fn save(material: Material, table: &Table, path: &Path) -> Result<(), TableFileError> {
        let header = table_header(material, table.npositions());
        let temp = path.with_extension("tb.tmp");
        let mut file = fs::File::create(&temp)?;
        file.write_all(header.as_bytes())?;
        file.write_all(&table.codes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    }

    /// Load the table for the given material from the
    /// table file at `path`.
    pub fn load(material: Material, path: &Path) -> Result<Table, TableFileError> {
        let start_time = Instant::now();
        let contents = fs::read(path)?;
        let index = TableIndex::new(material);
        let npositions = index.npositions();
        let header = table_header(material, npositions);
        let Some(body) = contents.strip_prefix(header.as_bytes()) else {
            let found = contents.split(|&b| b == b'\n').next().unwrap_or(&[]);
            return Err(ErrTableHeader(
                String::from_utf8_lossy(found).into_owned(),
                header.trim_end().to_string(),
            ));
        };
        if body.len() != npositions {
            return Err(ErrTableLength(body.len(), npositions));
        }
        // Check every code now, so that lookups need not.
        for &code in body {
            decode_value(code)?;
        }
        Ok(Table {
            index,
            codes: body.to_vec(),
            build_time: start_time.elapsed(),
            loaded: true,
        })
    }

    /// Classify the move `m` by `on_move` on `board`.
    fn classify(&self, board: &Board, on_move: Color, m: &Move) -> Child {
        let ((rs, cs), (re, ce)) = m.coords();
        let target = board.squares[re][ce];
        if target.rank() == Some(King) {
            return Child::Outside(Loss(0));
        }
        let promotes = board.squares[rs][cs].rank() == Some(Pawn) && (re == 0 || re == NROWS - 1);
        if target == Empty && !promotes {
            return Child::Inside;
        }
        let mut child = board.clone();
        let _ = child.make_move(on_move, 1, m, 0);
        let value = self
            .value(&child, on_move.opponent())
            .unwrap_or_else(|| panic!("no table for {}", Material::of(&child)));
        Child::Outside(value)
    }

    /// Solve the tables for the given material's pair (see
    /// `Material::pair()`) by retrograde analysis, solving
    /// every position of the material with either side on
    /// move. Returns the tables in the same order as the
    /// pair. Tables for all the material's exits and their
    /// flips must already be built.
    fn solve(&self, material: Material) -> Vec<(Material, Table)> {
        let start_time = Instant::now();

        let index = SolverIndex::new(material);
        let npositions = index.npositions();
        let mut nodes = vec![Node::default(); npositions];
        // The solved value codes. Every solved value has a
        // nonzero code, so a zero code means unsolved.
        let mut codes = vec![0u8; npositions];
        let mut buckets = Buckets::default();

        // Look at every move from every position once. A
        // position whose result is already settled by moves
        // leaving the table is scheduled now. A position
        // with no moves at all is scheduled as `Loss(0)`.
        for (i, node) in nodes.iter_mut().enumerate() {
            let (board, on_move) = index.position(i);
            for m in board.movegen(on_move) {
                match self.classify(&board, on_move, &m) {
                    Child::Inside => {
                        node.unresolved = node
                            .unresolved
                            .checked_add(1)
                            .expect("too many moves for solver");
                    }
                    Child::Outside(value) => node.note_child(value),
                }
            }
            if let Some(win) = node.best_win() {
                buckets.schedule(win, i);
            } else if let Some(loss) = node.completed_loss() {
                buckets.schedule(loss, i);
            }
        }

        // Solve positions in order of increasing distance.
        // Everything scheduled while handling round `n` is
        // for a later round. Nothing is scheduled past
        // `MAX_PLIES`: a predecessor of a position solved in
        // the last round could only be decided by a result
        // too long to record. Such a predecessor is left
        // unsolved, so it is a draw. Its unsolved child
        // stays unresolved, so it can never be counted as a
        // loss, but it can still be solved as a shorter win
        // by another move.
        let mut round = 0;
        while round < buckets.0.len() {
            while let Some(i) = buckets.0[round].pop() {
                let i = i as usize;
                if codes[i] != 0 {
                    // Already solved by a shorter win.
                    continue;
                }
                let node = &nodes[i];
                let value = if node.best_win() == Some(round) {
                    Win(round)
                } else {
                    assert!(node.completed_loss() == Some(round));
                    Loss(round)
                };
                codes[i] = encode_value(Some(value));
                if round == MAX_PLIES {
                    continue;
                }

                // Tell the predecessors: the positions from
                // which the opponent's move led here.
                let (board, on_move) = index.position(i);
                let mover = on_move.opponent();
                for u in board.unmovegen(mover) {
                    let mut pred_board = board.clone();
                    pred_board.make_unmove(&u);
                    let j = index.index(&pred_board, mover);
                    if codes[j] != 0 {
                        continue;
                    }
                    let pred = &mut nodes[j];
                    match parent_value(value) {
                        Win(n) => {
                            if pred.note_win(n) {
                                buckets.schedule(n, j);
                            }
                        }
                        Loss(n) => {
                            pred.unresolved -= 1;
                            pred.note_loss(n);
                            if let Some(loss) = pred.completed_loss() {
                                buckets.schedule(loss, j);
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
            round += 1;
        }

        // Split the values into the two tables.
        let build_time = start_time.elapsed();
        let black_codes = codes.split_off(index.white.npositions());
        let white = Table {
            index: index.white,
            codes,
            build_time,
            loaded: false,
        };
        let flipped = material.flip();
        if flipped == material {
            // Both halves hold the same positions, solved
            // separately: a free check of the solver.
            assert!(
                black_codes == white.codes,
                "{} solved differently with each side on move",
                material
            );
            return vec![(material, white)];
        }
        let black = Table {
            index: index.black,
            codes: black_codes,
            build_time,
            loaded: false,
        };
        vec![(material, white), (flipped, black)]
    }

    /// Check that every position in the table for the given
    /// material has the value its children say it should: the best, for
    /// the side on move, of the negated child values one
    /// ply further on. A position with no moves must be
    /// `Loss(0)`.
    ///
    /// This check is independent of the order in which the
    /// solver found the values, and it can only pass if
    /// every value is correct. A win or loss must rest on a
    /// chain of strictly shorter ones, down to the end of
    /// the game, so by induction on length every recorded
    /// win or loss is correct, and every position that is
    /// really a win or loss within `MAX_PLIES` is recorded
    /// as one. Everything else must then be a draw.
    pub fn verify(&self, material: Material) -> Result<(), String> {
        let table = self
            .table(material)
            .ok_or_else(|| format!("no table for {}", material))?;
        let on_move = White;
        for i in 0..table.npositions() {
            let board = table.index.position(i);
            let mut expected = None;
            for m in board.movegen(on_move) {
                let value = if board.squares[m.end.r][m.end.c].rank() == Some(King) {
                    Win(1)
                } else {
                    let mut child = board.clone();
                    let _ = child.make_move(on_move, 1, &m, 0);
                    match self.value(&child, on_move.opponent()) {
                        Some(value) => parent_value(value),
                        None => return Err(format!("missing child of\n{}", board)),
                    }
                };
                if expected.is_none_or(|e| value > e) {
                    expected = Some(value);
                }
            }
            let expected = expected.unwrap_or(Loss(0));
            let stored = table.value_at(i);
            if stored != expected {
                return Err(format!(
                    "{} on move: stored {} expected {}\n{}",
                    on_move, stored, expected, board,
                ));
            }
        }
        Ok(())
    }

    /// Spot-check the table for the given material against
    /// a fixed-depth negamax search of `samples` positions,
    /// chosen pseudo-randomly but repeatably. The search
    /// uses alpha-beta pruning if `ab` is true, and never a
    /// transposition table. Returns the number of positions
    /// checked.
    ///
    /// Within its horizon the search must find exactly the
    /// table's value. A position that is a draw by the
    /// table, or is decided only beyond the horizon, must
    /// come out undecided.
    pub fn check_search(
        &self,
        material: Material,
        depth: usize,
        ab: bool,
        samples: usize,
    ) -> Result<usize, String> {
        assert!(depth > 0);
        let index = &self
            .table(material)
            .ok_or_else(|| format!("no table for {}", material))?
            .index;
        let npositions = index.npositions();
        let samples = samples.min(npositions);
        for k in 0..samples {
            // Multiplicative hashing spreads the sample
            // across the table.
            let i = ((k as u128 + 1) * 0x9e37_79b9_7f4a_7c15 % npositions as u128) as usize;
            let board = &index.position(i);
            let on_move = &White;
            let mut posn = Posn::new(*on_move, 1, board);
            // Searching below the player's nominal top level
            // returns a bare value, and avoids the top-level
            // move shuffle, which would disturb the global
            // random number generator.
            let mut player = NegamaxPlayer::new(depth + 1, ab, *on_move, None);
            let searched = match player.negamax(&mut posn, depth, (Loss(0), Win(0))) {
                NegamaxValue(v) => v,
                _ => return Err("search did not return a value".to_string()),
            };
            let stored = self
                .value(board, *on_move)
                .ok_or_else(|| format!("no table for {}", material))?;
            let agrees = match stored {
                Win(n) | Loss(n) if n <= depth => searched == stored,
                _ => !searched.terminal(),
            };
            if !agrees {
                return Err(format!(
                    "{} on move: search {} table {}\n{}",
                    on_move, searched, stored, board,
                ));
            }
        }
        Ok(samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(s: &str) -> Material {
        s.parse().expect("bad test material")
    }

    #[test]
    fn material_parse_and_display() {
        assert_eq!(material("Q").to_string(), "KQk");
        assert_eq!(material("pKRkN").to_string(), "KRNkp");
        assert!("KKq".parse::<Material>().is_err());
    }

    #[test]
    fn material_exits() {
        let names = |m: &str| -> Vec<String> {
            material(m).exits().iter().map(|e| e.to_string()).collect()
        };
        assert_eq!(names("Kk"), Vec::<String>::new());
        assert_eq!(names("KQk"), vec!["Kk"]);
        // Promote, or Black captures the pawn.
        let mut kpk = names("KPk");
        kpk.sort();
        assert_eq!(kpk, vec!["KQk", "Kk"]);
    }

    /// Check placement counts in some interesting cases.
    #[test]
    fn material_all() {
        assert_eq!(Material::all(0).len(), 1);
        assert_eq!(Material::all(1).len(), 10);
        // Ten kinds of piece, two of them, either the same
        // or different.
        let two = Material::all(2);
        assert_eq!(two.len(), 10 + 10 * 9 / 2);
        assert!(two.contains(&material("KPPk")));
        assert!(two.contains(&material("Kkqr")));
        assert!(two.iter().all(|m| m.total() == 4));
    }

    #[test]
    fn value_codes_round_trip() {
        for value in [
            None,
            Some(Loss(0)),
            Some(Win(1)),
            Some(Loss(MAX_PLIES)),
            Some(Win(MAX_PLIES)),
        ] {
            assert!(decode_value(encode_value(value)).unwrap() == value);
        }
        // Every valid byte decodes to a different value:
        // draw, `MAX_PLIES` wins and `MAX_PLIES + 1` losses.
        let mut valid = 0;
        for code in 0..=u8::MAX {
            if let Ok(value) = decode_value(code) {
                assert_eq!(encode_value(value), code);
                valid += 1;
            }
        }
        assert_eq!(valid, 1 + MAX_PLIES + (MAX_PLIES + 1));
        assert!(decode_value(MAX_PLIES as u8 + 1).is_err());
        assert!(parent_value(Loss(0)) == Win(1));
        assert!(parent_value(Win(MAX_PLIES - 1)) == Loss(MAX_PLIES));
        assert!(parent_value(Win(MAX_PLIES)) == Draw);
        assert!(parent_value(Loss(MAX_PLIES)) == Draw);
        assert!(parent_value(Draw) == Draw);
    }

    /// Tables saved and loaded again must be unchanged, and
    /// a loaded tablebase must not solve anything.
    #[test]
    fn tables_save_and_load() {
        let dir = std::env::temp_dir().join(format!("woodpieces-tb-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let m = material("KPk");
        let mut saved = Tablebase::with_dir(&dir);
        let built = saved.build(m).unwrap();
        assert!(built.iter().all(|b| !saved.table(*b).unwrap().loaded));
        let mut loaded = Tablebase::with_dir(&dir);
        assert!(loaded.build(m).unwrap() == built);
        for b in built {
            let (s, l) = (saved.table(b).unwrap(), loaded.table(b).unwrap());
            assert!(l.loaded);
            assert!(s.codes == l.codes);
        }
        // Looking values up on disk must agree with the
        // table in memory. The cache is small so that it
        // evicts, and every position is looked up twice so
        // that some come from the cache.
        let mut disk = DiskTablebase::open(&dir, 100).unwrap();
        assert_eq!((disk.ntables(), disk.max_pieces()), (5, 3));
        let table = saved.table(m).unwrap();
        for _ in 0..2 {
            for i in 0..table.npositions() {
                let board = table.index.position(i);
                for on_move in [White, Black] {
                    let value = disk.value(&board, on_move).unwrap();
                    assert!(value == saved.value(&board, on_move));
                }
            }
        }
        // There is no table for a material never built.
        let kqk: Board = "....k\n.....\n.....\n.....\n.....\nQ...K\n"
            .parse()
            .unwrap();
        assert!(disk.value(&kqk, White).unwrap().is_some());
        let krk: Board = "....k\n.....\n.....\n.....\n.....\nR...K\n"
            .parse()
            .unwrap();
        assert!(disk.value(&krk, White).unwrap().is_none());
        // A damaged file is refused.
        let path = dir.join("KPk.tb");
        let mut contents = fs::read(&path).unwrap();
        contents.pop();
        fs::write(&path, contents).unwrap();
        assert!(matches!(
            Tablebase::with_dir(&dir).build(m),
            Err(ErrTableLength(_, _))
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn place_all_count() {
        // Two kings anywhere.
        assert_eq!(place_all(material("Kk")).len(), 30 * 29);
        // A pawn has 20 squares, then the kings.
        assert_eq!(place_all(material("KPk")).len(), 20 * 29 * 28);
        // Identical pawns are interchangeable.
        assert_eq!(place_all(material("KPPk")).len(), 20 * 19 / 2 * 28 * 27);
    }

    /// Every unmove must lead back to a predecessor from
    /// which the forward move is legal, stays in the table,
    /// and reproduces the board. Every in-table forward move
    /// must be found as an unmove from its result. Checked
    /// exhaustively for each kind of piece of each color.
    #[test]
    fn unmoves_invert_moves() {
        let in_table = |board: &Board, m: &Move| {
            let piece = board.squares[m.start.r][m.start.c];
            let promotes = piece.rank() == Some(Pawn) && (m.end.r == 0 || m.end.r == NROWS - 1);
            board.squares[m.end.r][m.end.c] == Empty && !promotes
        };
        for extra in ["Q", "R", "B", "N", "P", "q", "r", "b", "n", "p"] {
            for board in place_all(material(extra)) {
                for mover in [White, Black] {
                    for u in board.unmovegen(mover) {
                        let mut pred = board.clone();
                        pred.make_unmove(&u);
                        assert!(
                            pred.movegen(mover).contains(&u),
                            "bad unmove {}\n{}",
                            u,
                            board
                        );
                        assert!(in_table(&pred, &u));
                        let mut forward = pred.clone();
                        let _ = forward.make_move(mover, 1, &u, 0);
                        assert!(forward == board);
                    }
                    for m in board.movegen(mover) {
                        if !in_table(&board, &m) {
                            continue;
                        }
                        let mut child = board.clone();
                        let _ = child.make_move(mover, 1, &m, 0);
                        assert!(
                            child.unmovegen(mover).contains(&m),
                            "missed unmove {}\n{}",
                            m,
                            child
                        );
                    }
                }
            }
        }
    }

    /// Kings next to each other: the side on move wins at
    /// once.
    #[test]
    fn kings_adjacent_win() {
        let mut tb = Tablebase::new();
        tb.build(material("Kk")).unwrap();
        for board in place_all(material("Kk")) {
            let mut kings = Vec::new();
            for r in 0..NROWS {
                for c in 0..NCOLS {
                    if board.squares[r][c] != Empty {
                        kings.push((r as isize, c as isize));
                    }
                }
            }
            let (dr, dc) = (kings[0].0 - kings[1].0, kings[0].1 - kings[1].1);
            if dr.abs() <= 1 && dc.abs() <= 1 {
                for on_move in [White, Black] {
                    assert!(tb.value(&board, on_move) == Some(Win(1)));
                }
            }
        }
    }

    /// Build some tables and check them for consistency and
    /// mirror symmetry.
    #[test]
    fn tables_consistent_and_symmetric() {
        let mut tb = Tablebase::new();
        let mut built = tb.build(material("KPk")).unwrap();
        let names: Vec<String> = built.iter().map(|m| m.to_string()).collect();
        assert_eq!(names, vec!["Kk", "KQk", "Kkq", "KPk", "Kkp"]);
        // `Kk` is its own flip, so its solve checks both
        // sides on move against each other.
        built.extend(tb.build(material("KRk")).unwrap());
        assert_eq!(built.len(), 7);
        for m in built {
            tb.verify(m).unwrap_or_else(|e| panic!("{}: {}", m, e));
            for board in place_all(m) {
                for on_move in [White, Black] {
                    let value = tb.value(&board, on_move);
                    assert!(value.is_some());
                    assert!(value == tb.value(&board.mirror(), on_move));
                }
            }
        }
    }

    /// Solving a pair of tables from either material of the
    /// pair must give the same tables: a check of the solver
    /// under color flip.
    #[test]
    fn pairs_solve_the_same_either_way() {
        let mut tb = Tablebase::new();
        tb.build(material("KPk")).unwrap();
        tb.build(material("KRk")).unwrap();
        for m in [material("KPk"), material("KRk")] {
            let mut one = tb.solve(m);
            let mut other = tb.solve(m.flip());
            assert_eq!(one.len(), 2);
            other.reverse();
            for ((ma, a), (mb, b)) in one.drain(..).zip(other) {
                assert_eq!(ma, mb);
                assert!(a.codes == b.codes, "{} differs", ma);
            }
        }
    }

    /// Search to a fixed depth must agree with the table
    /// about everything within its horizon.
    #[test]
    fn tables_agree_with_search() {
        let mut tb = Tablebase::new();
        let m = material("KRk");
        tb.build(m).unwrap();
        let check = |depth, ab| {
            tb.check_search(m, depth, ab, 300)
                .unwrap_or_else(|e| panic!("depth {} ab {}: {}", depth, ab, e))
        };
        assert_eq!(check(4, true), 300);
        assert_eq!(check(3, false), 300);
    }
}
