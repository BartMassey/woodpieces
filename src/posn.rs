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
