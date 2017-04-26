// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Wooden Pieces is a Rustic Minichess program
//! designed both for reasonable efficiency and
//! tutorial value.

mod posn;
mod moves;

use posn::*;

fn main() {
    let p0 = Posn::initial();
    println!("{}", p0);
    let moves = p0.movegen();
    for m in moves {
        println!("{}", m);
    };
}
