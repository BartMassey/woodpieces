// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Move generation and execution.

pub use super::pieceboard::{Move, Undo};
use crate::board::*;
use crate::eval::*;
use crate::posn::*;
use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

/// When true, verify that incremental eval gives the same
/// answer as full eval (slow).
pub static mut CHECK_INCREMENTAL_EVAL: bool = false;

/// Move parsing error.
#[derive(Debug)]
pub struct ParseMoveError(pub String);

/// Location coordinates on the board.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Loc {
    /// Row.
    pub r: usize,
    /// Column.
    pub c: usize,
}

impl Loc {
    pub fn coords(&self) -> (usize, usize) {
        (self.r, self.c)
    }
}

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        assert!(self.r < NROWS && self.c < NCOLS);
        let col = (self.c + 'a' as usize) as u8 as char;
        write!(f, "{}{}", col, self.r + 1)
    }
}

impl FromStr for Loc {
    type Err = ParseMoveError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Grab the row and column numbers.
        let schars = s.as_bytes();
        if schars.len() != 2 {
            return Err(ParseMoveError(format!("location not 2 chars '{}'", s)));
        };
        let col = schars[0] as isize - 'a' as isize;
        let row = schars[1] as isize - '1' as isize;
        // Check that everything is valid.
        if col < 0 || col >= NCOLS as isize || row < 0 || row >= NROWS as isize {
            return Err(ParseMoveError(format!("invalid location '{}'", s)));
        };
        // Return the new location.
        Ok(Loc {
            r: row as usize,
            c: col as usize,
        })
    }
}

/// We want to order locations algebraically, which is
/// backward from the derived order.
impl Ord for Loc {
    fn cmp(&self, other: &Self) -> Ordering {
        let Loc { r: rs, c: cs } = *self;
        let Loc { r: ro, c: co } = *other;
        (cs, rs).cmp(&(co, ro))
    }
}

impl PartialOrd for Loc {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}-{}", self.start(), self.end())
    }
}

impl FromStr for Move {
    type Err = ParseMoveError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (start, end) = s
            .split_once('-')
            .ok_or_else(|| ParseMoveError("move end missing".to_string()))?;
        let start: Loc = start.parse()?;
        let end: Loc = end.parse()?;
        Ok(Move::new(start.r, start.c, end.r, end.c))
    }
}

impl Move {
    /// Order by source and then destination, each file first.
    /// This key is independent of the move's storage layout.
    pub fn algebraic_key(&self) -> (Loc, Loc) {
        (self.start(), self.end())
    }

    /// Contents of the destination after any promotion.
    pub(super) fn destination(&self, source: Square) -> Square {
        if let Full(Piece { rank: Pawn, color }) = source {
            let last = if color == White { NROWS - 1 } else { 0 };
            if self.end().r == last {
                return Full(Piece { rank: Queen, color });
            }
        }
        source
    }

    /// The two locations as row-column pairs.
    pub fn coords(&self) -> ((usize, usize), (usize, usize)) {
        (self.start().coords(), self.end().coords())
    }
}

/// How a move ended the game.
///
/// A game can also end with the side on move having no
/// legal move, which loses. That is a property of the
/// position rather than of the move that led to it, and
/// finding it takes a full move generation, so `make_move()`
/// does not report it: whoever goes on to generate moves for
/// the position finds none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameEnd {
    /// The move captured the king: the side that moved wins.
    KingCapture,
    /// The move was Black's at the move limit: the game is
    /// drawn.
    MoveLimit,
}
pub use GameEnd::*;

impl GameEnd {
    /// The value of the game for the side that made the
    /// ending move.
    pub fn value(self) -> PosnValue {
        match self {
            KingCapture => Win(0),
            MoveLimit => Draw,
        }
    }
}

impl Posn {
    /// Find the moves on the board for this position.
    pub fn movegen(&self) -> Vec<Move> {
        self.board.movegen(self.on_move)
    }

    /// Parse a legal move in the current position.
    pub fn parse_move(&self, text: &str) -> Option<Move> {
        let m = text.parse().ok()?;
        self.movegen().contains(&m).then_some(m)
    }

    /// Apply the given move to the position. Return how the
    /// move ended the game, if it did, and the undo
    /// information.
    pub fn make_move(&mut self, m: &Move) -> (Option<GameEnd>, Undo) {
        let new_hash = if unsafe { USE_HASH } {
            self.hash_after(m)
        } else {
            0
        };
        let (result, undo) = self
            .board
            .make_move(self.on_move, self.move_num, m, self.hash);
        self.hash = new_hash;
        if undo.dest() != Empty {
            self.npieces -= 1;
        }
        // Flip the color and update the move number.
        match self.on_move {
            White => {
                self.on_move = Black;
            }
            Black => {
                self.on_move = White;
                self.move_num += 1;
            }
        };
        if unsafe { CHECK_INCREMENTAL_EVAL } {
            let npieces = Posn::new(self.on_move, self.move_num, &self.board).npieces;
            if self.npieces != npieces {
                panic!("pieces {} counted {}\n{}", self.npieces, npieces, self);
            };
        };
        (result, undo)
    }

    /// Undo the given move using its coordinates and
    /// supplied undo information.
    pub fn unmake_move(&mut self, m: &Move, putback: &Undo) {
        // Undo the board.
        self.board.unmake_move(m, putback);
        self.hash = putback.hash();
        if putback.dest() != Empty {
            self.npieces += 1;
        }
        // Flip the side back and undo the move number
        // update.
        match self.on_move {
            White => {
                self.on_move = Black;
                self.move_num -= 1;
                assert!(self.move_num > 0);
            }
            Black => {
                self.on_move = White;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A position in which White, on move, has no legal
    /// move: the king is boxed in by its own pieces, each
    /// pawn is blocked by a piece it cannot capture, and the
    /// bishop's one-square orthogonal step does not capture.
    const NO_MOVES: &str = "1 W\n\
                                .....\n\
                                .....\n\
                                .p...\n\
                                pPp..\n\
                                PRP..\n\
                                KBk..\n";

    #[test]
    fn no_legal_moves() {
        let posn: Posn = NO_MOVES.parse().unwrap();
        assert!(posn.movegen().is_empty());
    }

    #[test]
    fn resolve_legal_moves_only() {
        let mut posn = Posn::initial();
        let reply: Move = "a5-a4".parse().unwrap();
        assert!(posn.parse_move("a5-a4").is_none());
        assert!(posn.parse_move("a1-a3").is_none());
        assert!(posn.parse_move("a2-f3").is_none());
        let m = posn.parse_move("a2-a3").unwrap();
        posn.make_move(&m);
        assert_eq!(posn.parse_move("a5-a4"), Some(reply));
    }

    /// Check the shared interface for quiet moves, captures,
    /// promotions and capturing promotions of both colors.
    #[test]
    fn moves_round_trip() {
        let board: Board = "k...n\n...P.\n.....\n..r..\n..R..\nK....\n"
            .parse()
            .unwrap();
        for (board, side) in [(&board, White), (&board.flip(), Black)] {
            let original = Posn::new(side, 7, board);
            let mut posn = Posn::new(side, 7, board);
            let moves = posn.movegen();
            assert_eq!(moves.len(), board.move_count(side));
            for m in moves {
                assert_eq!(posn.parse_move(&m.to_string()), Some(m));
                let expected = posn.hash_after(&m);
                let (_, undo) = posn.make_move(&m);
                assert_eq!(expected, posn.zobrist_hash());
                assert_eq!(posn.hash, expected);
                assert_eq!(posn.npieces, posn.board.piece_count());
                assert!(undo.source() == board.square(m.start()));
                assert!(undo.dest() == board.square(m.end()));
                posn.unmake_move(&m, &undo);
                assert!(posn == original, "undo failed for {m}");
            }
        }
    }

    #[test]
    fn game_endings() {
        // A king capture.
        let mut posn: Posn = "1 W\n\
                              ....k\n\
                              .....\n\
                              .....\n\
                              .....\n\
                              ....Q\n\
                              K....\n"
            .parse()
            .unwrap();
        let m = posn.parse_move("e2-e6").unwrap();
        assert_eq!(posn.make_move(&m).0, Some(KingCapture));
        // Black's move at the move limit, and the move before.
        let mut posn = Posn::initial();
        posn.move_num = GAME_LENGTH;
        let m = posn.parse_move("a2-a3").unwrap();
        assert_eq!(posn.make_move(&m).0, None);
        let m = posn.parse_move("a5-a4").unwrap();
        assert_eq!(posn.make_move(&m).0, Some(MoveLimit));
    }
}
