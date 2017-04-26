// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Position (state) information.

use std::fmt;
use std::str::FromStr;

/// Position parsing error.
#[derive(Debug)]
pub struct ParsePosnError(String);

/// Sides / colors.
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
        let schars = s.as_bytes();
        if schars.len() != 1 {
            return Err(ParsePosnError(format!("piece not 1 char '{}'", s)));
        };
        let c = schars[0] as char;
        let color = if c >= 'a' && c <= 'z' {
            Black
        } else if c >= 'A' && c <= 'Z' {
            White
        } else {
            return Err(ParsePosnError(format!("not a piece '{}'", s)));
        };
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
pub const GAME_LENGTH: usize = 40;

/// Board.
pub type Board = [[Square; NCOLS]; NROWS];

/// Position.
pub struct Posn {
    pub board: Board,
    /// Move (not ply) counting from 1.
    pub move_num: usize,
    /// Side on move.
    pub on_move: Color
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
        let mut rows = s.split("\n");
        let row0 = rows.next();
        let mut info = match row0 {
            Some(r) => r.split(" "),
            None => return Err(ParsePosnError(
                format!("bad info line for position:\n{}", s)))
        };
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
        let on_move = match info.next() {
            Some(om) => try!(om.parse()),
            None => return Err(ParsePosnError(
                format!("missing move player for position")))
        };
        let mut posn = Posn {
            move_num: move_num,
            on_move: on_move,
            board: [[Empty; NCOLS]; NROWS]
        };
        // XXX Already removed info row.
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
        // XXX There's a blank row at the end because split().
        if r != NROWS || rows.next() != Some("") || rows.next() != None {
            return Err(ParsePosnError(
              format!("bad row count {} for position", r)));
        };
        Ok(posn)
    }
}

/// Position operations.
impl Posn {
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
}
