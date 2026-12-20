// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Array representation of boards, moves and undo records.
//! Only this module depends on their layouts.

use crate::board::*;
use crate::moves::{GameEnd, Loc};
use crate::posn::Posn;

/// A board stored in row-column order, with White at row zero.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Board {
    squares: [[Square; NCOLS]; NROWS],
}

impl Board {
    /// Return an empty board.
    pub fn empty() -> Board {
        Board {
            squares: [[Empty; NCOLS]; NROWS],
        }
    }

    /// Contents of one square.
    pub fn square(&self, loc: Loc) -> Square {
        self.squares[loc.r][loc.c]
    }

    /// Set one square while constructing a board.
    pub fn set_square(&mut self, loc: Loc, square: Square) {
        self.squares[loc.r][loc.c] = square;
    }

    /// Occupied squares in row-column order.
    pub fn pieces(&self) -> impl Iterator<Item = (Loc, Piece)> + '_ {
        self.squares.iter().enumerate().flat_map(|(r, row)| {
            row.iter()
                .enumerate()
                .filter_map(move |(c, &square)| match square {
                    Empty => None,
                    Full(piece) => Some((Loc { r, c }, piece)),
                })
        })
    }

    /// Number of pieces of both colors, including kings.
    pub fn piece_count(&self) -> usize {
        self.pieces().count()
    }

    /// Pawns belonging to one side, for the opening taper.
    pub(super) fn pawn_count(&self, side: Color) -> i32 {
        self.pieces()
            .filter(|(_, p)| p.rank == Pawn && p.color == side)
            .count() as i32
    }
}

/// A move between two squares.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Move {
    start: Loc,
    end: Loc,
}

/// The same coordinates in another position might move a
/// different piece. Save the rank while the source is still
/// occupied. The ply fixes the side.
pub(super) struct Killer(Move, Rank);

impl Killer {
    pub(super) fn new(board: &Board, m: &Move) -> Self {
        Self(m.clone(), board.square(m.start).rank().unwrap())
    }

    pub(super) fn matches(&self, board: &Board, m: &Move) -> bool {
        self.0 == *m && board.square(m.start).rank() == Some(self.1)
    }
}

impl Move {
    /// Make a move from its starting and ending coordinates.
    pub fn new(r: usize, c: usize, end_r: usize, end_c: usize) -> Move {
        Move {
            start: Loc { r, c },
            end: Loc { r: end_r, c: end_c },
        }
    }

    /// Where the moving piece starts.
    pub fn start(&self) -> Loc {
        self.start
    }

    /// Where the moving piece lands.
    pub fn end(&self) -> Loc {
        self.end
    }
}

/// Information needed to reverse a move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Undo {
    source: Square,
    dest: Square,
    hash: u64,
}

impl Undo {
    /// The two squares before the move, saved by make_move.
    pub(super) fn squares(&self, _: &Move, _: Color) -> (Square, Square) {
        (self.source, self.dest)
    }

    /// The pieceboard saves the original hash as well.
    pub(super) fn prior_hash(&self, _: &Posn, _: &Move) -> u64 {
        self.hash
    }
}

/// Capture flag values for scanner.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// Capture is allowed but not required.
    Yes,
    /// Capture is not allowed.
    No,
    /// Non-capture is not allowed.
    Only,
}

impl Board {
    /// Move the piece sitting at `r0`,`c0` along the vector
    /// given by `dr`, `dc`, marking each possible move thus
    /// obtained. Stop when walking off the board, after one
    /// step if `one_step` is true, or after dealing with
    /// possible captures depending on `capture_mode`.
    /// Found moves are added to the `moves` list.
    #[allow(clippy::too_many_arguments)]
    fn scan(
        &self,
        on_move: Color,
        moves: &mut Vec<Move>,
        r0: usize,
        c0: usize,
        dr: isize,
        dc: isize,
        one_step: bool,
        capture_mode: Capture,
    ) {
        // Ensure moving one of the right color pieces.
        assert!(self.squares[r0][c0].color() == Some(on_move));
        // Set up the destination location markers.
        let mut r = r0 as isize;
        let mut c = c0 as isize;
        loop {
            // Move destination as specified.
            r += dr;
            c += dc;
            // Stop if walked off the board.
            if r < 0 || r >= NROWS as isize || c < 0 || c >= NCOLS as isize {
                break;
            };
            // Get the target square.
            let t = self.squares[r as usize][c as usize];
            // Check whether the move is legal.
            let do_move = match t {
                Empty => capture_mode != Capture::Only,
                Full(p) => p.color == on_move.opponent() && capture_mode != Capture::No,
            };
            // If the move is legal, save it. Otherwise stop.
            if do_move {
                moves.push(Move::new(r0, c0, r as usize, c as usize))
            }
            // If we have made our one move or run into something, break.
            if one_step || t != Empty {
                break;
            };
        }
    }

    // Scan in the given direction, then rotate three times
    // by 90 degrees and scan again. See `scan()`.
    #[allow(clippy::too_many_arguments)]
    fn symscan(
        &self,
        on_move: Color,
        moves: &mut Vec<Move>,
        r0: usize,
        c0: usize,
        dr: isize,
        dc: isize,
        one_step: bool,
        capture_mode: Capture,
    ) {
        let mut next_dr = dr;
        let mut next_dc = dc;
        for _ in 0..4 {
            self.scan(
                on_move,
                moves,
                r0,
                c0,
                next_dr,
                next_dc,
                one_step,
                capture_mode,
            );
            // This does the 90 degree turn.
            let tmp = next_dr;
            next_dr = next_dc;
            next_dc = -tmp;
        }
    }

    /// Generate and return all the legal moves from the
    /// given position. XXX This should be an iterator, but
    /// that's really hard.
    pub fn movegen(&self, on_move: Color) -> Vec<Move> {
        let mut moves = Vec::new();
        // Scan the board for correct-colored pieces to move.
        // When one is found, add its legal moves to the list.
        for r in 0..NROWS {
            for c in 0..NCOLS {
                let s = self.squares[r][c];
                match s {
                    Empty => continue,
                    Full(piece) => {
                        if piece.color == on_move {
                            match piece.rank {
                                King => {
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        0,
                                        true,
                                        Capture::Yes,
                                    );
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        1,
                                        true,
                                        Capture::Yes,
                                    );
                                }
                                Queen => {
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        0,
                                        false,
                                        Capture::Yes,
                                    );
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        1,
                                        false,
                                        Capture::Yes,
                                    );
                                }
                                Rook => {
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        0,
                                        false,
                                        Capture::Yes,
                                    );
                                }
                                Bishop => {
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        1,
                                        false,
                                        Capture::Yes,
                                    );
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        1,
                                        0,
                                        true,
                                        Capture::No,
                                    );
                                }
                                Knight => {
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        2,
                                        -1,
                                        true,
                                        Capture::Yes,
                                    );
                                    self.symscan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        2,
                                        1,
                                        true,
                                        Capture::Yes,
                                    );
                                }
                                Pawn => {
                                    let dirn = match on_move {
                                        White => 1,
                                        Black => -1,
                                    };
                                    self.scan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        dirn,
                                        0,
                                        true,
                                        Capture::No,
                                    );
                                    self.scan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        dirn,
                                        -1,
                                        true,
                                        Capture::Only,
                                    );
                                    self.scan(
                                        on_move,
                                        &mut moves,
                                        r,
                                        c,
                                        dirn,
                                        1,
                                        true,
                                        Capture::Only,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        moves
    }

    /// Number of legal moves available to the given side.
    pub fn move_count(&self, on_move: Color) -> usize {
        self.movegen(on_move).len()
    }

    /// Visit captures and promotions, returning whether
    /// there are any legal moves, quiet or otherwise.
    pub(super) fn visit_tactical(&self, side: Color, visit: impl FnMut(Move)) -> bool {
        let moves = self.movegen(side);
        let any = !moves.is_empty();
        moves
            .into_iter()
            .filter(|m| self.changes_material(m))
            .for_each(visit);
        any
    }

    /// Recaptures on an occupied enemy square.
    pub(super) fn recaptures(&self, side: Color, at: Loc) -> impl Iterator<Item = Move> {
        self.movegen(side).into_iter().filter(move |m| m.end == at)
    }

    /// Opposing non-kings we can capture that have no defender.
    pub(super) fn hanging(&self, side: Color) -> impl Iterator<Item = Piece> + '_ {
        let mut reached = [[false; NCOLS]; NROWS];
        for m in self.movegen(side) {
            reached[m.end.r][m.end.c] = true;
        }
        self.pieces().filter_map(move |(at, piece)| {
            if piece.color == side || piece.rank == King || !reached[at.r][at.c] {
                return None;
            }
            // Change just the target's color. A defender is
            // exactly a piece that could now capture there.
            let mut board = self.clone();
            board.set_square(
                at,
                Full(Piece {
                    color: side,
                    ..piece
                }),
            );
            let defended = board.movegen(piece.color).iter().any(|m| m.end == at);
            (!defended).then_some(piece)
        })
    }

    /// Original squares for computing a move's hash delta.
    pub(super) fn move_squares(&self, m: &Move, _: Color) -> (Square, Square) {
        (self.square(m.start()), self.square(m.end()))
    }

    /// Whether the given move, about to be made on this
    /// board, changes the material: whether it captures or
    /// promotes.
    pub fn changes_material(&self, m: &Move) -> bool {
        let source = self.square(m.start());
        self.square(m.end()) != Empty || m.destination(source) != source
    }

    /// Make the given move on the given board. Return how
    /// the move ended the game, if it did, and the undo
    /// information. Save the position's prior hash for undo.
    /// Board-only callers can pass zero.
    pub fn make_move(
        &mut self,
        on_move: Color,
        move_num: usize,
        m: &Move,
        hash: u64,
    ) -> (Option<GameEnd>, Undo) {
        let ((rs, cs), (re, ce)) = m.coords();
        // Save information for update and result.
        let old_source = self.squares[rs][cs];
        let old_dest = self.squares[re][ce];
        assert!(old_source.color() == Some(on_move));
        let dest = m.destination(old_source);
        let result = GameEnd::after_move(on_move, move_num, old_dest.rank());
        self.squares[rs][cs] = Empty;
        self.squares[re][ce] = dest;
        let undo = Undo {
            source: old_source,
            dest: old_dest,
            hash,
        };
        (result, undo)
    }

    /// Restore the two squares changed by `make_move()`.
    pub fn unmake_move(&mut self, _: Color, m: &Move, putback: &Undo) {
        // Destructure the move and undo information.
        let ((rs, cs), (re, ce)) = m.coords();
        // Put the source and destination squares back.
        self.squares[rs][cs] = putback.source;
        self.squares[re][ce] = putback.dest;
    }

    /// Generate the "unmoves" for the given side: the moves
    /// that side could have just made to reach this board,
    /// for retrograde analysis.
    ///
    /// Only moves that neither capture nor promote are
    /// considered. An unmove never puts a captured piece
    /// back and never turns a queen back into a pawn, so the
    /// predecessor has exactly the same pieces as this
    /// board.
    ///
    /// Each unmove is returned in forward orientation: its
    /// `start` is the empty square the piece came from and
    /// its `end` is the square the piece occupies now.
    /// Applying it with `make_move()` to the predecessor
    /// produced by `make_unmove()` gives back this board.
    pub fn unmovegen(&self, on_move: Color) -> Vec<Move> {
        // Every piece but the pawn moves symmetrically, so
        // the squares it could have come from without
        // capturing are exactly the squares it could go to
        // now without capturing. Scanning with
        // `Capture::No` finds them.
        let mut retreats = Vec::new();
        for r in 0..NROWS {
            for c in 0..NCOLS {
                let piece = match self.squares[r][c] {
                    Full(piece) if piece.color == on_move => piece,
                    _ => continue,
                };
                match piece.rank {
                    King => {
                        self.symscan(on_move, &mut retreats, r, c, 1, 0, true, Capture::No);
                        self.symscan(on_move, &mut retreats, r, c, 1, 1, true, Capture::No);
                    }
                    Queen => {
                        self.symscan(on_move, &mut retreats, r, c, 1, 0, false, Capture::No);
                        self.symscan(on_move, &mut retreats, r, c, 1, 1, false, Capture::No);
                    }
                    Rook => {
                        self.symscan(on_move, &mut retreats, r, c, 1, 0, false, Capture::No);
                    }
                    Bishop => {
                        self.symscan(on_move, &mut retreats, r, c, 1, 1, false, Capture::No);
                        self.symscan(on_move, &mut retreats, r, c, 1, 0, true, Capture::No);
                    }
                    Knight => {
                        self.symscan(on_move, &mut retreats, r, c, 2, -1, true, Capture::No);
                        self.symscan(on_move, &mut retreats, r, c, 2, 1, true, Capture::No);
                    }
                    Pawn => {
                        // A pawn came from one square behind
                        // it, by a non-capturing push. It
                        // cannot have come from its own back
                        // rank, where no pawn ever stands.
                        let (back, home) = match on_move {
                            White => (-1, 1),
                            Black => (1, NROWS - 2),
                        };
                        if r != home {
                            self.scan(on_move, &mut retreats, r, c, back, 0, true, Capture::No);
                        }
                    }
                }
            }
        }
        // The scans produced moves from the current square
        // to the earlier one: turn them around.
        retreats
            .into_iter()
            .map(|m| Move {
                start: m.end,
                end: m.start,
            })
            .collect()
    }

    /// Take back an unmove produced by `unmovegen()`,
    /// returning the piece to the square it came from.
    pub fn make_unmove(&mut self, m: &Move) {
        let ((rs, cs), (re, ce)) = m.coords();
        assert!(self.squares[rs][cs] == Empty);
        self.squares[rs][cs] = self.squares[re][ce];
        self.squares[re][ce] = Empty;
    }
}
