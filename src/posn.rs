// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Position (state) information and manipulation.

use std::fmt;
use std::str::FromStr;

/// Position parsing error.
#[derive(Debug)]
pub struct ParsePosnError(String);

/// Sides / colors.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Color { White, Black }
use self::Color::*;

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

/// Pieces.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Piece { King(Color), Queen(Color), Rook(Color),
                 Bishop(Color), Knight(Color), Pawn(Color) }
use self::Piece::*;

impl Piece {
    fn color(self) -> Color {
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
    (c as u8 - 'a' as u8 + 'A' as u8) as char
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
use self::Square::*;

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
