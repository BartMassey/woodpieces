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
//! value of every position with exactly that material, with
//! either side on move, that is a forced win or loss for
//! the side on move. Positions not recorded are draws.
//!
//! Values count plies to the end of the game, exactly as
//! the search does: `Win(n)` means the side on move
//! captures the opposing king on the `n`th ply from now
//! with best play, `Loss(n)` means the opponent does, and
//! `Loss(0)` means the side on move has no legal move.
//!
//! Tables ignore the move-40 draw rule. A table value
//! `Win(n)` or `Loss(n)` holds in a game only if at least
//! `n` plies remain; otherwise the position is a draw.
//!
//! See `doc/endgame/plan.md` for the design and for how
//! the solver works.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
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

/// A position as stored in a table: the board and the side
/// on move.
type Key = (Board, Color);

/// Every position with the given material, with each side
/// on move, in a fixed order. Table files store values in
/// this order, so changing it invalidates them.
fn keys(material: Material) -> Vec<Key> {
    place_all(material)
        .into_iter()
        .flat_map(|board| [(board.clone(), White), (board, Black)])
        .collect()
}

/// Version of the table file format.
const TABLE_FILE_VERSION: u32 = 1;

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
    #[error("value {0} too long to store in table file")]
    ErrTableValueTooLong(PosnValue),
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

/// Encode a stored value as one byte for a table file: 0
/// for a draw, `2n+1` for `Win(n)` and `2n+2` for
/// `Loss(n)`.
fn encode_value(value: Option<PosnValue>) -> Result<u8, TableFileError> {
    let code = match value {
        None => 0,
        Some(Win(n)) => 2 * n + 1,
        Some(Loss(n)) => 2 * n + 2,
        Some(v) => panic!("table holds non-result {}", v),
    };
    u8::try_from(code).map_err(|_| ErrTableValueTooLong(value.unwrap()))
}

/// Decode a value byte from a table file. See
/// `encode_value()`.
fn decode_value(code: u8) -> Result<Option<PosnValue>, TableFileError> {
    let n = (code as usize - 1) / 2;
    match code {
        0 => Ok(None),
        // Nothing is a win in zero plies.
        1 => Err(ErrTableValue(code)),
        _ if code % 2 == 1 => Ok(Some(Win(n))),
        _ => Ok(Some(Loss(n))),
    }
}

/// The solved table for one material.
pub struct Table {
    /// Values of the positions that are forced wins or
    /// losses for the side on move. Every other position is
    /// a draw.
    values: HashMap<Key, PosnValue>,
    /// Number of positions considered, drawn ones included.
    pub npositions: usize,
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
    /// Count the wins, losses and draws for the side on
    /// move, over positions with the given side on move.
    pub fn counts(&self, on_move: Color) -> Counts {
        let mut counts = Counts::default();
        for ((_, side), value) in &self.values {
            if *side != on_move {
                continue;
            }
            match value {
                Win(_) => counts.wins += 1,
                Loss(_) => counts.losses += 1,
                _ => panic!("table holds a non-result"),
            }
        }
        // Each side is on move in exactly half the
        // positions.
        counts.draws = self.npositions / 2 - counts.wins - counts.losses;
        counts
    }

    /// A won position with the longest shortest win, and
    /// its value, if there are any won positions. Ties are
    /// broken by the text of the position, so the choice is
    /// repeatable.
    pub fn deepest_win(&self) -> Option<(&Board, Color, PosnValue)> {
        let text = |(board, on_move): &Key| format!("{}\n{}", on_move, board);
        self.values
            .iter()
            .filter(|(_, v)| matches!(v, Win(_)))
            .min_by(|(ka, va), (kb, vb)| va.cmp(vb).then_with(|| text(ka).cmp(&text(kb))))
            .map(|((board, on_move), value)| (board, *on_move, *value))
    }

    /// The longest loss in the table, if there are any lost
    /// positions.
    pub fn longest_loss(&self) -> Option<PosnValue> {
        self.values
            .values()
            .filter(|v| matches!(v, Loss(_)))
            .max()
            .copied()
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

/// Solver bookkeeping for one position.
#[derive(Clone, Default)]
struct Node {
    /// Number of children inside the table whose values
    /// are not yet known.
    unresolved: usize,
    /// Shortest win found so far, if any.
    best_win: Option<usize>,
    /// Longest loss among the children known so far.
    longest_loss: usize,
    /// Some move leads outside the table to a draw, so this
    /// position can never be lost.
    can_draw: bool,
    /// Solved value, once known.
    value: Option<PosnValue>,
}

impl Node {
    /// Record a child whose value (for the opponent) is
    /// known.
    fn note_child(&mut self, child_value: PosnValue) {
        match child_value {
            Loss(n) => {
                let win = n + 1;
                if self.best_win.is_none_or(|w| win < w) {
                    self.best_win = Some(win);
                }
            }
            Win(n) => self.longest_loss = self.longest_loss.max(n + 1),
            Draw => self.can_draw = true,
            Playing(_) => panic!("child value still playing"),
        }
    }

    /// If every child is now known to be a win for the
    /// opponent, return the length of this position's loss.
    fn completed_loss(&self) -> Option<usize> {
        if self.unresolved == 0 && self.best_win.is_none() && !self.can_draw {
            Some(self.longest_loss)
        } else {
            None
        }
    }
}

/// Positions waiting to be solved, bucketed by the distance
/// at which they will be solved.
#[derive(Default)]
struct Buckets(Vec<Vec<usize>>);

impl Buckets {
    /// Schedule position `i` to be looked at in round
    /// `distance`.
    fn schedule(&mut self, distance: usize, i: usize) {
        if self.0.len() <= distance {
            self.0.resize_with(distance + 1, Vec::new);
        }
        self.0[distance].push(i);
    }
}

/// A collection of tables, keyed by material.
#[derive(Default)]
pub struct Tablebase {
    tables: HashMap<Material, Table>,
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
            .map(|dir| dir.join(format!("{}.tb", material)))
    }

    /// The table for the given material, if built.
    pub fn table(&self, material: Material) -> Option<&Table> {
        self.tables.get(&material)
    }

    /// Value of the given position for the side on move,
    /// ignoring the move-40 rule. Returns `None` if there
    /// is no table for the position's material.
    pub fn value(&self, board: &Board, on_move: Color) -> Option<PosnValue> {
        let table = self.tables.get(&Material::of(board))?;
        let value = table.values.get(&(board.clone(), on_move));
        Some(value.copied().unwrap_or(Draw))
    }

    /// Get the table for the given material into memory,
    /// first doing the same for every table it depends on.
    /// Each table is loaded from its table file if there is
    /// one, and otherwise solved and then saved, if this
    /// tablebase keeps files. Returns the materials newly
    /// added, in the order added.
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
        let path = self.table_path(material);
        let table = match path {
            Some(ref path) if path.exists() => Self::load(material, path)?,
            _ => self.solve(material),
        };
        self.tables.insert(material, table);
        if let Some(ref path) = path
            && !self.tables[&material].loaded
        {
            self.save(material, path)?;
        }
        added.push(material);
        Ok(())
    }

    /// Save the table for the given material to a table
    /// file at `path`. The file is written under a
    /// temporary name and then renamed, so an interrupted
    /// save never leaves a partial table file behind.
    fn save(&self, material: Material, path: &Path) -> Result<(), TableFileError> {
        let table = &self.tables[&material];
        let mut contents = table_header(material, table.npositions).into_bytes();
        for key in keys(material) {
            contents.push(encode_value(table.values.get(&key).copied())?);
        }
        let temp = path.with_extension("tb.tmp");
        let mut file = fs::File::create(&temp)?;
        file.write_all(&contents)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    }

    /// Load the table for the given material from the
    /// table file at `path`.
    fn load(material: Material, path: &Path) -> Result<Table, TableFileError> {
        let start_time = Instant::now();
        let contents = fs::read(path)?;
        let keys = keys(material);
        let npositions = keys.len();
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
        let mut values = HashMap::new();
        for (key, &code) in keys.into_iter().zip(body) {
            if let Some(value) = decode_value(code)? {
                values.insert(key, value);
            }
        }
        Ok(Table {
            values,
            npositions,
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

    /// Solve the table for the given material by retrograde
    /// analysis. Tables for all its exits must already be
    /// built.
    fn solve(&self, material: Material) -> Table {
        let start_time = Instant::now();

        // Every position, with an index for finding
        // predecessors.
        let keys = keys(material);
        let index: HashMap<&Key, usize> = keys.iter().enumerate().map(|(i, k)| (k, i)).collect();
        let mut nodes = vec![Node::default(); keys.len()];
        let mut buckets = Buckets::default();

        // Look at every move from every position once. A
        // position whose result is already settled by moves
        // leaving the table is scheduled now. A position
        // with no moves at all is scheduled as `Loss(0)`.
        for (i, (board, on_move)) in keys.iter().enumerate() {
            let node = &mut nodes[i];
            for m in board.movegen(*on_move) {
                match self.classify(board, *on_move, &m) {
                    Child::Inside => node.unresolved += 1,
                    Child::Outside(value) => node.note_child(value),
                }
            }
            if let Some(win) = node.best_win {
                buckets.schedule(win, i);
            } else if let Some(loss) = node.completed_loss() {
                buckets.schedule(loss, i);
            }
        }

        // Solve positions in order of increasing distance.
        // Everything scheduled while handling round `n` is
        // for a later round.
        let mut round = 0;
        while round < buckets.0.len() {
            let scheduled = std::mem::take(&mut buckets.0[round]);
            for i in scheduled {
                let node = &mut nodes[i];
                if node.value.is_some() {
                    // Already solved by a shorter win.
                    continue;
                }
                let value = if node.best_win == Some(round) {
                    Win(round)
                } else {
                    assert!(node.completed_loss() == Some(round));
                    Loss(round)
                };
                node.value = Some(value);

                // Tell the predecessors: the positions from
                // which the opponent's move led here.
                let (board, on_move) = &keys[i];
                let mover = on_move.opponent();
                for u in board.unmovegen(mover) {
                    let mut pred_board = board.clone();
                    pred_board.make_unmove(&u);
                    let j = index[&(pred_board, mover)];
                    let pred = &mut nodes[j];
                    if pred.value.is_some() {
                        continue;
                    }
                    match value {
                        Loss(n) => {
                            if pred.best_win.is_none_or(|w| n + 1 < w) {
                                pred.best_win = Some(n + 1);
                                buckets.schedule(n + 1, j);
                            }
                        }
                        Win(n) => {
                            pred.unresolved -= 1;
                            pred.longest_loss = pred.longest_loss.max(n + 1);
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

        let npositions = keys.len();
        let values = keys
            .into_iter()
            .zip(nodes)
            .filter_map(|(key, node)| node.value.map(|v| (key, v)))
            .collect();
        Table {
            values,
            npositions,
            build_time: start_time.elapsed(),
            loaded: false,
        }
    }

    /// Check that every position of the given material has
    /// the value its children say it should: the best, for
    /// the side on move, of the negated child values one
    /// ply further on. A position with no moves must be
    /// `Loss(0)`.
    ///
    /// This check is independent of the order in which the
    /// solver found the values. With exact distances, it
    /// can only pass if every value is correct.
    pub fn verify(&self, material: Material) -> Result<(), String> {
        let table = self
            .table(material)
            .ok_or_else(|| format!("no table for {}", material))?;
        for board in place_all(material) {
            for on_move in [White, Black] {
                let mut expected = None;
                for m in board.movegen(on_move) {
                    let value = if board.squares[m.end.r][m.end.c].rank() == Some(King) {
                        Win(1)
                    } else {
                        let mut child = board.clone();
                        let _ = child.make_move(on_move, 1, &m, 0);
                        match self.value(&child, on_move.opponent()) {
                            Some(Win(n)) => Loss(n + 1),
                            Some(Loss(n)) => Win(n + 1),
                            Some(Draw) => Draw,
                            _ => return Err(format!("missing child of\n{}", board)),
                        }
                    };
                    if expected.is_none_or(|e| value > e) {
                        expected = Some(value);
                    }
                }
                let expected = expected.unwrap_or(Loss(0));
                let stored = table
                    .values
                    .get(&(board.clone(), on_move))
                    .copied()
                    .unwrap_or(Draw);
                if stored != expected {
                    return Err(format!(
                        "{} on move: stored {} expected {}\n{}",
                        on_move, stored, expected, board,
                    ));
                }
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
        let keys = keys(material);
        let samples = samples.min(keys.len());
        for k in 0..samples {
            // Multiplicative hashing spreads the sample
            // across the table.
            let i = ((k as u128 + 1) * 0x9e37_79b9_7f4a_7c15 % keys.len() as u128) as usize;
            let (board, on_move) = &keys[i];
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
            Some(Loss(126)),
            Some(Win(127)),
        ] {
            let code = encode_value(value).unwrap();
            assert!(decode_value(code).unwrap() == value);
        }
        assert!(encode_value(Some(Loss(127))).is_err());
        assert!(decode_value(1).is_err());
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
            assert!(s.npositions == l.npositions && s.values == l.values);
        }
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
    /// symmetry.
    #[test]
    fn tables_consistent_and_symmetric() {
        let mut tb = Tablebase::new();
        let mut built = tb.build(material("KPk")).unwrap();
        let names: Vec<String> = built.iter().map(|m| m.to_string()).collect();
        assert_eq!(names, vec!["Kk", "KQk", "KPk"]);
        // Flipping changes the colors, so the color-swapped
        // tables are needed to check flip symmetry.
        built.extend(tb.build(material("Kkp")).unwrap());
        assert_eq!(built.len(), 5);
        for m in built {
            tb.verify(m).unwrap_or_else(|e| panic!("{}: {}", m, e));
            for board in place_all(m) {
                for on_move in [White, Black] {
                    let value = tb.value(&board, on_move);
                    assert!(value == tb.value(&board.mirror(), on_move));
                    let flipped = tb.value(&board.flip(), on_move.opponent());
                    assert!(value.is_some() && flipped.is_some());
                    assert!(value == flipped, "flip mismatch\n{}", board);
                }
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
