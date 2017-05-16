// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Move generation and execution.

use std::fmt;
use std::str::FromStr;
use std::cmp::Ordering;

use posn::*;
use eval::*;

/// When true, verify that incremental eval gives the same
/// answer as full eval (slow).
pub static mut CHECK_INCREMENTAL_EVAL: bool = false;

/// Move parsing error.
#[derive(Debug)]
pub struct ParseMoveError(String);

/// Location coordinates on the board.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Loc {
    /// Row.
    pub r: usize,
    /// Column.
    pub c: usize
}

impl Loc {
    pub fn coords(&self) -> (usize, usize) {
        (self.r, self.c)
    }
}

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        assert!(self.r < NROWS && self.c < NCOLS);
        let col = (self.c + 'a' as usize) as u8 as char;
        write!(f, "{}{}", col, self.r + 1)
    }
}

impl FromStr for Loc {
    type Err = ParseMoveError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Grab the row and column numbers.
        let schars = s.as_bytes();
        if schars.len() != 2 {
            return Err(ParseMoveError(
              format!("location not 2 chars '{}'", s)))
        };
        let col = schars[0] as isize - 'a' as isize;
        let row = schars[1] as isize - '1' as isize;
        // Check that everything is valid.
        if col < 0 || col >= NCOLS as isize ||
           row < 0 || row >= NROWS as isize {
            return Err(ParseMoveError(
              format!("invalid location '{}'", s)))
        };
        // Return the new location.
        Ok(Loc {
            r: row as usize,
            c: col as usize
        })
    }
}

/// We want to order locations algebraically, which is
/// backward from the derived order.
impl Ord for Loc {
    fn cmp(&self, other: &Self) -> Ordering {
        let Loc{r: rs, c: cs} = *self;
        let Loc{r: ro, c: co} = *other;
        (cs, rs).cmp(&(co, ro))
    }
}


impl PartialOrd for Loc {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Move {
    /// Start location of move.
    pub start: Loc,
    /// End location of move.
    pub end: Loc
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}-{}", self.start, self.end)
    }
}

impl FromStr for Move {
    type Err = ParseMoveError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Split the move string into two location strings.
        let mut locs = s.split("-");
        let start = match locs.next() {
            Some(l) => try!(l.parse()),
            None => return Err(ParseMoveError(format!("move start missing")))
        };
        let end = match locs.next() {
            Some(l) => try!(l.parse()),
            None => return Err(ParseMoveError(format!("move end missing")))
        };
        if locs.count() != 0 {
            return Err(ParseMoveError(format!("garbage at end of move")))
        };
        // Return the resulting move.
        Ok(Move {
            start: start,
            end: end
        })
    }
}

impl Move {

    /// Convenience function: Make a new move directly
    /// from starting and ending coordinates.
    pub fn new(r_start: usize, c_start: usize,
               r_end: usize, c_end: usize) -> Move {
        Move {
            start: Loc { r: r_start, c: c_start },
            end: Loc { r: r_end, c: c_end }
        }
    }

    pub fn coords(&self) -> ((usize, usize), (usize, usize)) {
        (self.start.coords(), self.end.coords())
    }
}

/// Capture flag values for scanner.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// Capture is allowed but not required.
    Yes,
    /// Capture is not allowed.
    No,
    /// Non-capture is not allowed.
    Only
}

/// Move undo information for `unmake_move()`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Undo(Square, Square, PosnValue, u64);

pub struct IterScan<'a>  {
    board: &'a Board,
    on_move: Color,
    one_step: bool,
    capture_mode: Capture,
    r0: usize,
    c0: usize,
    dr: isize,
    dc: isize,
    r: isize,
    c: isize,
    done: bool
}

impl <'a> IterScan<'a> {
    /// Create a new iterator over the moves of a scan.
    fn new(board: &Board, on_move: Color,
           r0: usize, c0: usize, dr: isize, dc: isize,
           one_step: bool, capture_mode: Capture)
           -> IterScan {
        
        // Ensure moving one of the right color pieces.
        assert!(board.squares[r0][c0].color() == Some(on_move));
        IterScan {
            board: board,
            on_move: on_move,
            one_step: one_step,
            capture_mode: capture_mode,
            r0: r0,
            c0: c0,
            dr: dr,
            dc: dc,
            r: r0 as isize,
            c: c0 as isize,
            done: false
        }
    }
}

impl <'a> Iterator for IterScan<'a> {
    type Item = Move;

    /// Move the piece sitting at `r0`,`c0` along the vector
    /// given by `dr`, `dc`, returning the next possible
    /// move thus obtained. Stop when walking off the board,
    /// after one step if `one_step` is true, or after
    /// dealing with possible captures depending on
    /// `capture_mode`.
    fn next(&mut self) -> Option<Self::Item> {
        // If we made our last move last time, we are done.
        if self.done {
            return None
        };
        // Move destination as specified.
        self.r += self.dr;
        self.c += self.dc;
        // Stop if walked off the board.
        if self.r < 0 || self.r >= NROWS as isize ||
            self.c < 0 || self.c >= NCOLS as isize {
            return None
        };
        // Get the target square.
        let t = self.board.squares[self.r as usize][self.c as usize];
        // Check whether the move is legal.
        let make_move =
            match t {
                Empty => self.capture_mode != Capture::Only,
                Full(p) =>
                    p.color == self.on_move.opponent() &&
                    self.capture_mode != Capture::No
            };
        // If the move is return it. Otherwise we are done.
        if make_move {
            // If we have made our one move or run into something,
            // return `None` next time.
            if self.one_step || t != Empty {
                self.done = true
            };
            Some(Move::new(self.r0, self.c0, self.r as usize, self.c as usize))
        } else {
            None
        }
    }
}

struct IterSymscan<'a> {
    count: usize,
    scan: IterScan<'a>
}

impl <'a> IterSymscan<'a> {
    /// Create a new iterator over the moves of a symscan.
    fn new(board: &Board, on_move: Color,
           r0: usize, c0: usize, dr: isize, dc: isize,
           one_step: bool, capture_mode: Capture)
           -> IterSymscan {
        IterSymscan {
            count: 0,
            scan: IterScan::new(board, on_move,
                                r0, c0, dr, dc,
                                one_step, capture_mode)
        }
    }
}
        
impl <'a> Iterator for IterSymscan<'a> {
    type Item = Move;

    // Scan in each of the four directions obtained
    // by rotating the starting direction by 90 degrees.
    // See `scan()`.
    fn next(&mut self) -> Option<Self::Item> {
        self.scan.next().or_else(|| {
            self.count += 1;
            if self.count >= 4 {
                assert!(self.count == 4);
                return None;
            };
            self.scan = IterScan::new(
                self.scan.board, self.scan.on_move,
                self.scan.r0, self.scan.c0,
                -self.scan.dc, self.scan.dr,
                self.scan.one_step, self.scan.capture_mode);
            self.next()
        })
    }
}

impl Board {

    /// Stub scanner for iter conversion.
    fn scan(&self, on_move: Color, moves: &mut Vec<Move>,
            r0: usize, c0: usize, dr: isize, dc: isize,
            one_step: bool, capture_mode: Capture) {
        let scanner =
            IterScan::new(&self, on_move, r0, c0, dr, dc,
                          one_step, capture_mode);
        let mut scan_moves = scanner.collect();
        moves.append(&mut scan_moves);
    }

    /// Stub symscanner for iter conversion.
    fn symscan(&self, on_move: Color, moves: &mut Vec<Move>,
               r0: usize, c0: usize, dr: isize, dc: isize,
               one_step: bool, capture_mode: Capture) {
        let scanner =
            IterSymscan::new(&self, on_move, r0, c0, dr, dc,
                             one_step, capture_mode);
        let mut scan_moves = scanner.collect();
        moves.append(&mut scan_moves);
    }

    /// Generate and return all the legal moves from the
    /// given position. This could be an iterator, but
    /// generating the moves in best to worse order is hard.
    pub fn movegen(&self, on_move: Color) -> Vec<Move> {
        let mut moves = Vec::new();
        // Scan the board for correct-colored pieces to move.
        // When one is found, add its legal moves to the list.
        for r in 0..NROWS {
            for c in 0..NCOLS {
                let s = self.squares[r][c];
                match s {
                    Empty => continue,
                    Full(piece) => if piece.color == on_move {
                        match piece.rank {
                            King => {
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 0,
                                             true, Capture::Yes);
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 1,
                                             true, Capture::Yes);
                            },
                            Queen => {
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 0,
                                             false, Capture::Yes);
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 1,
                                             false, Capture::Yes);
                            },
                            Rook => {
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 0,
                                             false, Capture::Yes);
                            },
                            Bishop => {
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 1,
                                             false, Capture::Yes);
                                self.symscan(on_move, &mut moves,
                                             r, c, 1, 0,
                                             true, Capture::No);
                            },
                            Knight => {
                                self.symscan(on_move, &mut moves,
                                             r, c, 2, -1,
                                             true, Capture::Yes);
                                self.symscan(on_move, &mut moves,
                                             r, c, 2, 1,
                                             true, Capture::Yes);
                            },
                            Pawn => {
                                let dirn = match on_move {
                                    White => 1,
                                    Black => -1
                                };
                                self.scan(on_move, &mut moves,
                                          r, c, dirn, 0,
                                          true, Capture::No);
                                self.scan(on_move, &mut moves,
                                          r, c, dirn, -1,
                                          true, Capture::Only);
                                self.scan(on_move, &mut moves,
                                          r, c, dirn, 1,
                                          true, Capture::Only);
                            },
                        }
                    }
                }
            }
        };
        moves
    }

    /// Make the given move on the given board. Return the
    /// resulting state: a `PosnValue` of `Playing`(d)
    /// indicates a delta of d should be applied to the
    /// current value of the position.
    pub fn make_move(&mut self, on_move: Color, move_num: usize,
                     m: &Move, hash: u64)
                     -> Undo {
        let ((rs, cs), (re, ce)) = m.coords();
        // Save information for update and result.
        let old_source = self.squares[rs][cs];
        let old_dest = self.squares[re][ce];
        let mut dest = old_source;
        assert!(old_source.color() == Some(on_move));
        // Handle pawn promotion.
        if let Full(Piece{rank: Pawn, color: source_color}) = old_source {
            if (source_color == White && re == NROWS - 1) ||
               (source_color == Black && re == 0) {
                   dest = Full(Piece{rank: Queen, color: source_color});
            };
        };
        // Handle win by king capture, draw by number of
        // moves, and update of the position value.
        let result =
            if let Full(Piece{rank: King, color: dest_color}) = old_dest {
                assert!(dest_color == on_move.opponent());
                Win
            } else if on_move == Black && move_num >= GAME_LENGTH {
                Draw
            } else {
                Playing(PosnValue::adjustment(dest, old_source, old_dest))
            };
        // Update the board and return the necessary
        // information.
        let new_hash =
            if unsafe{USE_HASH} {
                self.zobrist_move_hash(hash, &m.start, &m.end, dest)
            } else {
                0
            };
        self.squares[rs][cs] = Empty;
        self.squares[re][ce] = dest;
        Undo(old_source, old_dest, result, new_hash)
    }
        
    pub fn unmake_move(&mut self, m: &Move, putback: &Undo) {
        // Destructure the move and undo information.
        let ((rs, cs), (re, ce)) = m.coords();
        let &Undo(source, dest, _, _) = putback;
        // Put the source and destination squares back.
        self.squares[rs][cs] = source;
        self.squares[re][ce] = dest;
    }

}

impl Posn {

    /// Find the moves on the board for this position.
    pub fn movegen(&self) -> Vec<Move> {
        self.board.movegen(self.on_move)
    }

    /// Apply the given move to the position.
    pub fn make_move(&mut self, m: &Move) -> (PosnValue, Undo) {
        let Undo(old_source, old_dest, move_value, hash) =
            self.board.make_move(self.on_move, self.move_num, m, self.hash);
        let undo = Undo(old_source, old_dest, self.posn_value, self.hash);
        self.hash =
            if unsafe{USE_HASH} {
                self.zobrist_side_change_hash(hash)
            } else {
                0
            };
        // Adjust the position value as needed.
        let adj_v = match move_value {
            Playing(v) => {
                if let Playing(ov) = self.posn_value {
                    Playing(ov + v)
                } else {
                    panic!("move played after final position")
                }
            },
            r => r
        };
        // We're changing sides, so negate.
        self.posn_value = adj_v.negate();
        // Flip the color and update the move number.
        match self.on_move {
            White => {
                self.on_move = Black;
            },
            Black => {
                self.on_move = White;
                self.move_num += 1;
            }
        };
        if unsafe {CHECK_INCREMENTAL_EVAL} {
            let val = self.value();
            if self.posn_value != val {
                panic!(format!("value {} eval {}\n{}",
                               self.posn_value, val, self));
            };
        };
        (move_value, undo)
    }

    /// Undo the given move using its coordinates and
    /// supplied undo information.
    pub fn unmake_move(&mut self, m: &Move, putback: &Undo) {
        // Undo the board.
        self.board.unmake_move(m, putback);
        // Repair the position value.
        let &Undo(_, _, posn_value, hash) = putback;
        self.posn_value = posn_value;
        self.hash = hash;
        // Flip the side back and undo the move number
        // update.
        match self.on_move {
            White => {
                self.on_move = Black;
                self.move_num -= 1;
                assert!(self.move_num > 0);
            },
            Black => {
                self.on_move = White;
            }
        }
    }

}
