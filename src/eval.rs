// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Position evaluation, both full and incremental.

use posn::*;
use moves::*;

impl Piece {
    /// Generic material value of a piece. Should not
    /// be called with a King.
    pub fn value(self) -> f32 {
        match self {
            King(_) => panic!("king has no defined value"),
            Queen(_) => 6.0,
            Rook(_) => 4.0,
            Bishop(_) => 3.0,
            Knight(_) => 1.5,
            Pawn(_) => 1.0
        }
    }
}

impl Posn {

    /// Fully evaluate position for side on move.
    pub fn value(&self) -> PosnValue {
        let mut cur_value = 0.0;
        let mut found_kings = [false, false];
        for r in 0..NROWS {
            for c in 0..NCOLS {
                match self.board[r][c] {
                    Empty => (),
                    Full(King(color)) => {
                        let i = color as usize;
                        assert!(!found_kings[i]);
                        found_kings[i] = true;
                    },
                    Full(piece) => {
                        let pv = piece.value();
                        if piece.color() == self.on_move {
                            cur_value += pv
                        } else {
                            cur_value -= pv
                        }
                    }
                }
            }
        }
        assert!(found_kings[0] || found_kings[1]);
        for kc in [White, Black].iter() {
            if !found_kings[*kc as usize] {
                return Win(kc.opponent())
            }
        }
        if self.move_num > GAME_LENGTH {
            return Draw
        };
        Playing(cur_value)
    }

}

impl PosnValue {

    /// This hard-to-name and hard-to-describe routine
    /// returns the position value as adjusted by a move.
    pub fn adjust(self, finally: Square, undo_source: Square,
                  undo_dest: Square) -> Self {

        fn delta_value(finally: Square, undo_source: Square,
                       undo_dest:Square) -> f32 {

            fn square_value(s: Square) -> f32 {
                match s {
                    Empty => 0.0,
                    Full(King(_)) => 0.0,
                    Full(piece) => piece.value()
                }
            }

            let usv = square_value(undo_source);
            let udv = square_value(undo_dest);
            let fv = square_value(finally);
            fv - usv + udv
        };

        match self {
            Playing(s) =>
              Playing(s + delta_value(finally, undo_source, undo_dest)),
            _ => panic!("cannot adjust final position")
        }
    }

    /// This routine negates a position value in all the cases.
    pub fn negate(self) -> Self {
        match self {
            Playing(s) => Playing(-s),
            pv => pv
        }
    }
}
