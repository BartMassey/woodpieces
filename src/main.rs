// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Wooden Pieces is a Rustic Minichess program
//! designed both for reasonable efficiency and
//! tutorial value.

mod posn;
mod moves;

use posn::*;
use moves::*;

extern crate rand;
use rand::distributions::{IndependentSample, Range};

fn random_game() -> PosnValue {
    let mut posn = Posn::initial();
    let mut rng = rand::thread_rng();
    loop {
        print!("{}", posn);
        let moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return PosnValue::Win(posn.on_move.opponent())
        };
        let between = Range::new(0, nmoves);
        let move_number = between.ind_sample(&mut rng);
        let chosen_move = moves[move_number];
        println!("{}", chosen_move);
        let (result, _) = posn.make_move(chosen_move);
        if result != PosnValue::Playing {
            return result
        };
        println!();
    }
}

fn main() {
    let result = random_game();
    println!();
    match result {
        PosnValue::Win(color) => println!("{} wins", color),
        PosnValue::Draw => println!("draw"),
        PosnValue::Playing => panic!("game stopped early")
    }
}
