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
}

pub fn main() {
    let mut board = Board::initial();
    board.flip();
    println!("{}", board);
}
