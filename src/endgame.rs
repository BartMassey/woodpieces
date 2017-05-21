// Copyright © 2017 Bart Massey

//! Build MiniChess endgame tablebases.
//! 
//! This fragile piece of experimental code will build an
//! endgame tablebase for the collection of white and black
//! pieces specified on the command line. The tablebase
//! will be for white always on move: the board can be flipped
//! for black.
//! 
//! This code requires that the endgame tablebases for the
//! subcollections that this one can lead into be built.
//! 
//! The code knows that capturing a king ends the game, so
//! there is no need for a single-king tablebase. Start by
//! building the two-kings tablebase.

#[macro_use]
pub mod game;
pub use game::*;

extern crate multiset;
use multiset::*;

use std::collections::*;

impl Board {
    /// Flip the board and change the piece colors to get
    /// an equivalent board with the other side on move.
    pub fn flip(&mut self) {

        fn flip_color(s: Square) -> Square {
            match s {
                Empty => Empty,
                Full(Piece{color, rank}) =>
                    Full(Piece{color: color.opponent(), rank: rank})
            }
        }

        // XXX This code only works for boards with even
        // number of rows.
        assert!(NROWS & 1 == 0);
        for r in 0..NROWS / 2 {
            // Match row 0 with row 5, etc...
            let xr = NROWS - r - 1;
            for c in 0..NCOLS {
                let p = self.squares[r][c];
                let xp = self.squares[xr][c];
                self.squares[r][c] = flip_color(xp);
                self.squares[xr][c] = flip_color(p);
            };
        };
    }

    pub fn pieces(&self) -> HashMultiSet<Piece> {
        let mut result = HashMultiSet::new();
        for r in 0..NROWS {
            for c in 0..NCOLS {
                if let Full(piece) = self.squares[r][c] {
                    result.insert(piece)
                }
            }
        };
        result
    }
}

pub fn main() {
    let mut posns = HashSet::new();
    let board = Board::initial();
    for m in &board.movegen(White) {
        let mut next_board = board.clone();
        let _ = next_board.make_move(White, 1, m, 0);
        next_board.flip();
        posns.insert(next_board);
    };
    for p in &posns {
        println!("{}", p)
    };
    let pieces = board.pieces();
    for piece in pieces.distinct_elements() {
        println!("{} ({})", piece, pieces.count_of(*piece))
    };
}
