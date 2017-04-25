// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Wooden Pieces is a Rustic Minichess program
//! designed both for reasonable efficiency and
//! tutorial value.

mod posn;
use posn::*;

fn main() {
    let c: Color = "W".parse().unwrap();
    println!("{}", c);
}
