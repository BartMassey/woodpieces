// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Position (state) information.

use std::fmt;
use std::str::{FromStr, from_utf8};
use std::io::Read;

use board::*;
use eval::*;

/// Number of moves in a complete game.
pub const GAME_LENGTH: usize = 40;

/// Control the maintenance of Zobrist hashes for positions.
pub static mut USE_HASH: bool = true;

/// Position.
#[derive(PartialEq, Eq)]
pub struct Posn {
    pub board: Board,
    /// Move (not ply) counting from 1.
    pub move_num: usize,
    /// Side on move.
    pub on_move: Color,
    /// Value of position for side on move.
    pub posn_value: PosnValue,
    /// Zobrist hash of position.
    pub hash: u64
}

impl fmt::Display for Posn {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        try!(write!(f, "{} {}\n", self.move_num, self.on_move));
        try!(write!(f, "{}", self.board));
        Ok(())
    }
}

impl FromStr for Posn {
    type Err = DescriptionError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Break up the position and deal with the info row.
        let mut rows = s.split("\n");
        let row0 = rows.next();
        let mut info = match row0 {
            Some(r) => r.split(" "),
            None => return description_error(
                format!("bad info line for position:\n{}", s))
        };
        // Get the move number.
        let move_num = match info.next() {
            Some(n) => try!(n.parse()),
            None => return description_error("missing move number for position")
        };
        // Get the side on move.
        let on_move = match info.next() {
            Some(om) => try!(om.parse()),
            None => return description_error("missing move player for position")
        };
        // Turn the board back into a string and
        // make a `Board` out of it.
        let rows_strs: Vec<&str> = rows.collect();
        let board_str = rows_strs.join("\n");
        let board: Board = try!(board_str.parse());
        Ok(Posn::new(on_move, move_num, &board))
    }
}

impl Posn {

    /// Fill out the "extra" fields of a position record.
    pub fn new(on_move: Color, move_num: usize, board: &Board) -> Posn {
        // Build the position.
        let mut posn = Posn {
            move_num: move_num,
            on_move: on_move,
            board: (*board).clone(),
            posn_value: Draw,
            hash: 0
        };
        posn.posn_value = posn.value();
        posn.hash =
            if unsafe{USE_HASH} {
                posn.zobrist_hash()
            } else {
                0
            };
        // Return the completed position.
        posn
    }

    /// Return the initial position for an official game.
    pub fn initial() -> Posn {
        let board = Board::initial();
        Posn::new(White, 1, &board)
    }

    /// Return a position read from the specified file, or
    /// an error.
    pub fn read(f: &mut Read) -> Result<Posn, DescriptionError> {
        let mut contents: Vec<u8> = Vec::new();
        match f.read_to_end(&mut contents) {
            Ok(_) => (),
            Err(f) => return description_error(
                        format!("could not read file: {}", f))
        };
        let posn_str = match from_utf8(&contents) {
            Ok(s) => s,
            Err(f) => return description_error(
                        format!("file was not valid utf-8: {}", f))
        };
        posn_str.parse()
    }

    /// Return the absolute ply this position sits at in
    /// the overall game, counting from 0.
    pub fn ply(&self) -> usize {
        2 * (self.move_num - 1) + self.on_move as usize
    }
}
