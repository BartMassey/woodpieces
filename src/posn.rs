// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Position (state) information.

use std::fmt;
use std::str::{FromStr, from_utf8};
use std::io::Read;

use eval::*;

/// Position parsing error.
#[derive(Debug)]
pub struct ParsePosnError(String);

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
    type Err = ParsePosnError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "W" => Ok(White),
            "B" => Ok(Black),
            _ => Err(ParsePosnError(format!("bad color '{}'", s)))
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
    type Err = ParsePosnError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Get the piece character.
        let schars = s.as_bytes();
        if schars.len() != 1 {
            return Err(ParsePosnError(format!("piece not 1 char '{}'", s)));
        };
        let c = schars[0] as char;
        // Lowercase is Black, uppercase is White.
        let color = if c >= 'a' && c <= 'z' {
            Black
        } else if c >= 'A' && c <= 'Z' {
            White
        } else {
            return Err(ParsePosnError(format!("not a piece '{}'", s)));
        };
        // Get and return the piece.
        let piece = match uppercase(c) {
            'K' => King(color),
            'Q' => Queen(color),
            'B' => Bishop(color),
            'N' => Knight(color),
            'R' => Rook(color),
            'P' => Pawn(color),
            _ => return Err(ParsePosnError(format!("bad piece '{}'", s)))
        };
        Ok(piece)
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
    type Err = ParsePosnError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let schars = s.as_bytes();
        if schars.len() != 1 {
            return Err(ParsePosnError(format!("piece not 1 char '{}'", s)));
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

/// Dimensions. We hold these constant.
pub const NROWS: usize = 6;
pub const NCOLS: usize = 5;

/// Number of moves in a complete game.
pub const GAME_LENGTH: usize = 40;

/// Board.
pub type Board = [[Square; NCOLS]; NROWS];

/// Position.
#[derive(PartialEq, Eq)]
pub struct Posn {
    pub board: Board,
    /// Move (not ply) counting from 1.
    pub move_num: usize,
    /// Side on move.
    pub on_move: Color,
    /// Value of position for side on move.
    pub posn_value: PosnValue
}

impl fmt::Display for Posn {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        try!(write!(f, "{} {}\n", self.move_num, self.on_move));
        for rs in self.board.iter().rev() {
            for s in rs.iter() {
                try!(write!(f, "{}", s));
            };
            try!(write!(f, "\n"));
        };
        Ok(())
    }
}

impl FromStr for Posn {
    type Err = ParsePosnError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Break up the position and deal with the info row.
        let mut rows = s.split("\n");
        let row0 = rows.next();
        let mut info = match row0 {
            Some(r) => r.split(" "),
            None => return Err(ParsePosnError(
                format!("bad info line for position:\n{}", s)))
        };
        // Get the move number.
        let move_num = match info.next() {
            Some(n) =>
                match n.parse() {
                    Ok(i) => i,
                    _ => return Err(ParsePosnError(
                           format!("bad move number {} for position", n)))
                },
            None => return Err(ParsePosnError(
                   format!("missing move number for position")))
        };
        // Get the side on move.
        let on_move = match info.next() {
            Some(om) => try!(om.parse()),
            None => return Err(ParsePosnError(
                format!("missing move player for position")))
        };
        // Set up the result position with a blank board.
        let mut posn = Posn {
            move_num: move_num,
            on_move: on_move,
            board: [[Empty; NCOLS]; NROWS],
            posn_value: Draw
        };
        // Process the board rows.  XXX Already removed the
        // info row, so this starts at the right place.
        let mut r = 0;
        let mut c;
        while r < NROWS {
            let row = match rows.next() {
                Some(s) => s,
                None => break
            };
            c = 0;
            for s in row.chars() {
                posn.board[NROWS - r - 1][c] = try!(s.to_string().parse());
                c += 1;
            }
            if c != NCOLS {
                return Err(ParsePosnError(
                   format!("bad row {} in position", row)));
            };
            r += 1;
        };
        // Check the row count.  XXX There's a blank row at
        // the end because `split()`.
        if r != NROWS || rows.next() != Some("") || rows.next() != None {
            return Err(ParsePosnError(
              format!("bad row count {} for position", r)));
        };
        posn.posn_value = posn.value();
        // Return the completed position.
        Ok(posn)
    }
}

impl Posn {

    /// Return the initial position for an official game.
    pub fn initial() -> Posn {
        let posn_str =
          "1 W\n\
           kqbnr\n\
           ppppp\n\
           .....\n\
           .....\n\
           PPPPP\n\
           RNBQK\n";
        posn_str.parse().unwrap()
    }

    /// Return a position read from the specified file, or
    /// an error.
    pub fn read(f: &mut Read) -> Result<Posn, ParsePosnError> {
        let mut contents: Vec<u8> = Vec::new();
        match f.read_to_end(&mut contents) {
            Ok(_) => (),
            Err(f) => return Err(ParsePosnError(
                        format!("could not read file: {}", f)))
        };
        let posn_str = match from_utf8(&contents) {
            Ok(s) => s,
            Err(f) => return Err(ParsePosnError(
                        format!("file was not valid utf-8: {}", f)))
        };
        posn_str.parse()
    }
}
