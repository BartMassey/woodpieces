// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.


//! Manage MiniChess boards. A board is represented as a
//! two-dimensional array of squares in row-column order.
//!
//! For efficiency and convenience reasons, a MiniChess
//! player `Posn` represents the board as a raw array rather
//! than a `Board` structure. Conversions are offered here
//! to avoid duplicate code.

use std::fmt;
use std::str::FromStr;
use std::num::ParseIntError;
use std::error::Error;

#[derive(Debug)]
pub struct DescriptionError(String);

pub fn description_error<R, S>(s: S) -> Result<R, DescriptionError>
  where S: Into<String> {
    Err(DescriptionError(s.into()))
}

impl Error for DescriptionError {
    fn description<'a> (&self) -> &str {
        "description error"
    }

    fn cause(&self) -> Option<&Error> {
        None
    }
}

impl fmt::Display for DescriptionError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let &DescriptionError(ref msg) = self;
        write!(f, "{}", msg)
    }
}

impl From<ParseIntError> for DescriptionError {
    fn from(err: ParseIntError) -> DescriptionError {
        DescriptionError(format!("{}", err.description()))
    }
}

/// Squares.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Square {
    Empty,
    Full(Piece)
}
pub use self::Square::*;

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match *self {
            Empty => write!(f, "."),
            Full(piece) => write!(f, "{}", piece)
        }
    }
}

impl FromStr for Square {
    type Err = DescriptionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let schars = s.as_bytes();
        if schars.len() != 1 {
            return description_error(format!("piece not 1 char '{}'", s));
        };
        let c = schars[0] as char;
        match c {
            '.' => Ok(Empty),
            _ => Ok(Full(try!(s.parse())))
        }
    }
}

impl Square {

    /// Return the color of the piece in the square, if any.
    pub fn color(self) -> Option<Color> {
        match self {
            Empty => None,
            Full(p) => Some(p.color)
        }
    }

    /// Return the rank of the piece in the square, if any.
    pub fn rank(self) -> Option<Rank> {
        match self {
            Empty => None,
            Full(p) => Some(p.rank)
        }
    }
}

/// Sides / colors. It is important that `White` is first,
/// since White moves first and this is exploited for array
/// indexing.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color { White, Black }
pub use self::Color::*;

// XXX Rust has no way to let us derive this.

/// Number of colors.
pub const NCOLORS: usize = 2;

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let color = match *self {
            White => 'W',
            Black => 'B'
        };
        try!(write!(f, "{}", color));
        Ok(())
    }
}

impl FromStr for Color {
    type Err = DescriptionError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "W" => Ok(White),
            "B" => Ok(Black),
            _ => description_error(format!("bad color '{}'", s))
        }
    }
}

impl Color {

    /// Return the "opposite" of the given color.
    pub fn opponent(self) -> Color {
        match self {
            White => Black,
            Black => White
        }
    }
}

/// Return the uppercase version of a lowercase ASCII character,
/// leaving other characters alone. XXX Rust hates ASCII.
fn uppercase(c: char) -> char {
    if c >= 'a' && c <= 'z' {
        return ((c as isize) - ('a' as isize) + ('A' as isize)) as u8 as char
    };
    c
}

/// Return the lowercase version of an uppercase ASCII character,
/// leaving other characters alone. XXX Rust hates ASCII.
fn lowercase(c: char) -> char {
    if c >= 'A' && c <= 'Z' {
        return ((c as isize) - ('A' as isize) + ('a' as isize)) as u8 as char
    };
    c
}

/// Ranks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Rank { Pawn, Knight, Bishop, Rook, Queen, King }
pub use self::Rank::*;

// XXX This bletchery is because Rust does not allow
// directly iterating over the elements of a simple enum,
// or computing the number of them, etc.
//
// This is *bad*, but there's nothing obvious to be done.

/// Number of ranks.
pub const NRANKS: usize = 6;

/// List of all the ranks.
const RANKS: [Rank; NRANKS] = [Pawn, Knight, Bishop, Rook, Queen, King];

/// The names of the ranks.
const RANK_CHARS: [char; NRANKS] = ['p', 'n', 'b', 'r', 'q', 'k'];

impl Rank {

    // See http://stackoverflow.com/a/21376984/364875 for 
    // how to build an iterator over Ranks.

    /// Get the rank described by the given character.
    fn from_char(c0: char) -> Result<Rank, DescriptionError> {
        let c = lowercase(c0);
        // Get and return the piece.
        for i in 0..RANK_CHARS.len() {
            if RANK_CHARS[i] == c {
                return Ok(RANKS[i])
            }
        }
        description_error(format!("bad rank '{}'", c0))
    }
}

/// Pieces.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    pub color: Color,
    pub rank: Rank
}

/// Produce a piece string
impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let rank_char = RANK_CHARS[self.rank as usize];
        let colored_piece = match self.color {
            White => uppercase(rank_char),
            Black => rank_char
        };
        write!(f, "{}", colored_piece)
    }
}

impl FromStr for Piece {
    type Err = DescriptionError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Get the piece character.
        let schars = s.as_bytes();
        if schars.len() != 1 {
            return description_error(format!("piece not 1 char '{}'", s));
        };
        let c = schars[0] as char;
        // Get the rank of the piece.
        let rank = try!(Rank::from_char(c));
        // Lowercase is Black, uppercase is White.
        if c >= 'a' && c <= 'z' {
            return Ok(Piece{color: Black, rank: rank})
        } else if c >= 'A' && c <= 'Z' {
            return Ok(Piece{color: White, rank: rank})
        };
        description_error(format!("not a piece '{}'", s))
    }
}

/// Dimensions. We hold these constant.
pub const NROWS: usize = 6;
pub const NCOLS: usize = 5;

/// Board array.
pub type BoardArray = [[Square; NCOLS]; NROWS];

/// Board structure.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Board {
    pub squares: BoardArray
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for rs in self.squares.iter().rev() {
            for s in rs.iter() {
                try!(write!(f, "{}", s));
            };
            try!(write!(f, "\n"));
        };
        Ok(())
    }
}

impl FromStr for Board {
    type Err = DescriptionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Get a blank board array.
        let mut board = Board {
            squares: [[Empty; NCOLS]; NROWS]
        };
        // Split the board into rows.
        let mut rows = s.split("\n");
        // Process the board rows.
        let mut r = 0;
        let mut c;
        while r < NROWS {
            let row = match rows.next() {
                Some(s) => s,
                None => break
            };
            c = 0;
            for s in row.chars() {
                board.squares[NROWS - r - 1][c] = try!(s.to_string().parse());
                c += 1;
            }
            if c != NCOLS {
                return description_error(
                   format!("bad row {} in board", row));
            };
            r += 1;
        };
        // Check the row count.  XXX There's a blank row at
        // the end because `split()`.
        if r != NROWS || rows.next() != Some("") || rows.next() != None {
            return description_error(
              format!("bad row count {} for board", r));
        };
        // Return the board.
        Ok(board)
    }
}

impl Board {

    /// Return the initial board for an official game.
    pub fn initial() -> Board {
        let board_str =
          "kqbnr\n\
           ppppp\n\
           .....\n\
           .....\n\
           PPPPP\n\
           RNBQK\n";
        board_str.parse().expect("invalid initial board")
    }

    /// Return an empty board.
    pub fn empty() -> Board {
        Board{squares: [[Empty; NCOLS]; NROWS]}
    }
}
