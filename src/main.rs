// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Wooden Pieces is a Rustic Minichess program
//! designed both for reasonable efficiency and
//! tutorial value.

mod posn;
mod moves;
mod player;
mod randomplayer;
mod eval;

use posn::*;
use player::*;
use eval::*;
use randomplayer::*;

/// Have the program play "against itself" via random moves,
/// displaying the progress of the game. Return the game
/// result.
fn random_game(display: bool, players: &mut [&mut Player;2])
  -> Option<Color> {
    let mut posn = Posn::initial();
    // XXX Apparently since result is provably only assigned
    // once, the compiler does not need it to be
    // mutable. Which is weird.
    let result;
    // Make and display moves until the game is over.
    loop {
        // Display the current position.
        if display {
            print!("{}", posn);
        };
        // Obtain and display the chosen move.
        let ref mut player = players[posn.on_move as usize];
        let selection = player.select_move(&mut posn);
        let chosen_move = match selection {
            None => {
                result = Loss;
                break;
            },
            Some(choice) => choice
        };
        if display {
            println!("{}", chosen_move);
            println!();
        }
        // Make the move and return the win or draw if
        // the game is over.
        match posn.make_move(chosen_move) {
            (Playing(_), _) => (),
            (move_result, _) => {
                result = move_result;
                break;
            }
        };
    };
    if display {
        println!("{}", posn)
    };
    match result {
        Win => Some(posn.on_move.opponent()),
        Loss => Some(posn.on_move),
        Draw => None,
        Playing(_) => panic!("game stopped early")
    }
}

/// Run a self game and display the game result.
fn main() {
    let mut white = RandomPlayer::new();
    let mut black = RandomPlayer::new();
    let mut players: [&mut Player;2] = [&mut white, &mut black];
    let result = random_game(true, &mut players);
    match result {
        Some(color) => println!("{} wins", color),
        None => println!("draw")
    }
}
