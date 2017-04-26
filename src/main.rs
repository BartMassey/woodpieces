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

/// Have the program play "against itself" via random moves,
/// displaying the progress of the game. Return the game
/// result.
fn random_game() -> PosnValue {
    let mut posn = Posn::initial();
    let mut rng = rand::thread_rng();
    // Make and display moves until the game is over.
    loop {
        // Display the current position.
        print!("{}", posn);
        // Generate the moves, losing if there aren't any.
        let moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            return PosnValue::Win(posn.on_move.opponent())
        };
        // Select and display a random move. XXX Gosh this
        // is ugly.
        let between = Range::new(0, nmoves);
        let move_number = between.ind_sample(&mut rng);
        let chosen_move = moves[move_number];
        println!("{}", chosen_move);
        // Make the move and return the win or draw if
        // the game is over.
        let (result, _) = posn.make_move(chosen_move);
        if result != PosnValue::Playing {
            return result
        };
        // Display a blank line before the next round.
        println!();
    }
}

/// Run a random game and display the game result.
fn main() {
    let result = random_game();
    println!();
    match result {
        PosnValue::Win(color) => println!("{} wins", color),
        PosnValue::Draw => println!("draw"),
        PosnValue::Playing => panic!("game stopped early")
    }
}
