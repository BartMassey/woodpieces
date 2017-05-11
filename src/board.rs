// Copyright © 2017 Bart Massey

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
#[derive(Clone, Copy, PartialEq, Eq)]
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

    // If the square has a colored piece in it, return its
    // color.
    pub fn color(self) -> Color {
        match self {
            Empty => panic!("color of empty square"),
            Full(p) => p.color()
        }
    }
}

/// Sides / colors. It is important that `White` is first,
/// since White moves first and this is exploited for array
/// indexing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Color { White, Black }
pub use self::Color::*;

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

/// Pieces.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Piece { King(Color), Queen(Color), Rook(Color),
                 Bishop(Color), Knight(Color), Pawn(Color) }
pub use self::Piece::*;

impl Piece {

    /// Return the color of the given piece.
    pub fn color(self) -> Color {
        match self {
            King(color) => color,
            Queen(color) => color,
            Rook(color) => color,
            Knight(color) => color,
            Bishop(color) => color,
            Pawn(color) => color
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

/// Produce a piece string
impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let piece = match *self {
            King(_) => 'k',
            Queen(_) => 'q',
            Rook(_) => 'r',
            Knight(_) => 'n',
            Bishop(_) => 'b',
            Pawn(_) => 'p'
        };
        let colored_piece = match self.color() {
            White => uppercase(piece),
            Black => piece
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
        // Lowercase is Black, uppercase is White.
        let color = if c >= 'a' && c <= 'z' {
            Black
        } else if c >= 'A' && c <= 'Z' {
            White
        } else {
            return description_error(format!("not a piece '{}'", s));
        };
        // Get and return the piece.
        let piece = match uppercase(c) {
            'K' => King(color),
            'Q' => Queen(color),
            'B' => Bishop(color),
            'N' => Knight(color),
            'R' => Rook(color),
            'P' => Pawn(color),
            _ => return description_error(format!("bad piece '{}'", s))
        };
        Ok(piece)
    }
}

/// Dimensions. We hold these constant.
pub const NROWS: usize = 6;
pub const NCOLS: usize = 5;

/// Board array.
pub type BoardArray = [[Square; NCOLS]; NROWS];

/// Board structure.
#[derive(PartialEq, Eq)]
pub struct Board {
    pub board: BoardArray
}

impl Board {
    pub fn from_array(board: &BoardArray) -> Board {
        Board { board: *board }
    }
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for rs in self.board.iter().rev() {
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
            board: [[Empty; NCOLS]; NROWS]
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
                board.board[NROWS - r - 1][c] = try!(s.to_string().parse());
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
