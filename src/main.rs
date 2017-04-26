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
fn random_game(display: bool) -> PosnValue {
    let mut posn = Posn::initial();
    let mut rng = rand::thread_rng();
    // Make and display moves until the game is over.
    loop {
        // Display the current position.
        if display {
            print!("{}", posn);
        };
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
        if display {
            println!("{}", chosen_move);
            println!();
        }
        // Make the move and return the win or draw if
        // the game is over.
        let (result, _) = posn.make_move(chosen_move);
        if result != PosnValue::Playing {
            if display {
                println!("{}", posn)
            };
            return result;
        };
    }
}

/// Run a random game and display the game result.
fn main() {
    let result = random_game(true);
    println!();
    match result {
        PosnValue::Win(color) => println!("{} wins", color),
        PosnValue::Draw => println!("draw"),
        PosnValue::Playing => panic!("game stopped early")
    }
}
