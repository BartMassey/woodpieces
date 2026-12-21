// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! A set of MiniChess squares fits in the low 30 bits of a
//! u32. As in the tablebase index, a1 is bit 0, b1 bit 1,
//! and e6 bit 29. A piece belongs to one rank set (its
//! kind, regardless of color) and one color set.

use crate::board::*;
use crate::moves::{GameEnd, Loc};
use crate::posn::Posn;

const SIZE: usize = NROWS * NCOLS;
const LAST: u32 = 1 << (SIZE - 1);

fn loc(s: usize) -> Loc {
    Loc {
        r: s / NCOLS,
        c: s % NCOLS,
    }
}

fn bit(at: Loc) -> u32 {
    assert!(at.r < NROWS && at.c < NCOLS);
    1 << (at.r * NCOLS + at.c)
}

/// Visit squares from low to high, clearing the lowest bit
/// each time.
fn squares(mut mask: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let s = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        Some(s)
    })
}

/// Geometry on an empty board, excluding the starting square.
/// Only sliders need to check for intervening pieces.
struct Geometry {
    horizontal: u32,
    vertical: u32,
    rising: u32,
    falling: u32,
    king: u32,
    knight: u32,
    bishop_step: u32,
    push: [u32; NCOLORS],
    capture: [u32; NCOLORS],
}

impl Geometry {
    const fn new(from: usize) -> Self {
        let mut g = Geometry {
            horizontal: 0,
            vertical: 0,
            rising: 0,
            falling: 0,
            king: 0,
            knight: 0,
            bishop_step: 0,
            push: [0; NCOLORS],
            capture: [0; NCOLORS],
        };
        let mut to = 0;
        while to < SIZE {
            let dr = (to / NCOLS) as i32 - (from / NCOLS) as i32;
            let dc = (to % NCOLS) as i32 - (from % NCOLS) as i32;
            let target = 1 << to;
            to += 1;
            if dr == 0 && dc == 0 {
                continue;
            }
            if dr == 0 {
                g.horizontal |= target;
            }
            if dc == 0 {
                g.vertical |= target;
            }
            if dr == dc {
                g.rising |= target;
            }
            if dr == -dc {
                g.falling |= target;
            }
            if dr.abs() <= 1 && dc.abs() <= 1 {
                g.king |= target;
                if dr == 0 || dc == 0 {
                    g.bishop_step |= target;
                }
                if dr != 0 {
                    let side = if dr > 0 { White } else { Black };
                    if dc == 0 {
                        g.push[side as usize] |= target;
                    } else {
                        g.capture[side as usize] |= target;
                    }
                }
            }
            if matches!((dr.abs(), dc.abs()), (1, 2) | (2, 1)) {
                g.knight |= target;
            }
        }
        g
    }
}

static GEOMETRY: [Geometry; SIZE] = {
    let mut table = [const { Geometry::new(0) }; SIZE];
    let mut s = 1;
    while s < SIZE {
        table[s] = Geometry::new(s);
        s += 1;
    }
    table
};

/// Along any axis, square numbers increase in one direction
/// and decrease in the other. The highest blocker below the
/// source and the lowest above it are therefore the nearest.
/// Include both blockers here. We remove friendly targets
/// after combining axes, leaving enemy blockers capturable.
fn clip(axis: u32, occupied: u32, below: u32) -> u32 {
    let blockers = axis & occupied;
    // Sentinels at the two extremes of the board keep both
    // scans defined even with no blocker on that side.
    let lo = ((blockers & below) | 1).ilog2();
    let hi = ((blockers & !below) | LAST).trailing_zeros();
    // Subtracting the two powers of two sets bits lo..=hi.
    // Even at e6, hi + 1 fits in the shift count.
    let span = (1u32 << (hi + 1)) - (1u32 << lo);
    axis & span
}

/// Six piece types and two sides. The two color sets are
/// disjoint and their union is the set of occupied squares.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Board {
    ranks: [u32; NRANKS],
    colors: [u32; NCOLORS],
}

/// A move belongs to the position in which it was generated.
/// Retain both ranks so undo needs no saved board contents.
/// The mover's color comes from the position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    from: u8,
    to: u8,
    moving: Rank,
    captured: Option<Rank>,
}

const _: () = {
    assert!(size_of::<Board>() == 32);
    assert!(size_of::<Move>() == 4);
    assert!(size_of::<Undo>() == 0);
};

/// A quiet bitboard move already includes the moving rank
/// as well as both squares. The ply fixes the side.
pub(super) struct Killer(Move);

impl Killer {
    pub(super) fn new(_: &Board, m: &Move) -> Self {
        Self(*m)
    }

    pub(super) fn matches(&self, _: &Board, m: &Move) -> bool {
        self.0 == *m
    }
}

impl Move {
    /// Where the moving piece starts.
    pub fn start(&self) -> Loc {
        loc(self.from as usize)
    }

    /// Where the moving piece lands.
    pub fn end(&self) -> Loc {
        loc(self.to as usize)
    }

    fn squares(&self, side: Color) -> (Square, Square) {
        let source = Full(Piece {
            color: side,
            rank: self.moving,
        });
        let dest = match self.captured {
            None => Empty,
            Some(rank) => Full(Piece {
                color: side.opponent(),
                rank,
            }),
        };
        (source, dest)
    }
}

/// The move itself supplies everything needed to undo it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Undo;

impl Undo {
    pub(super) fn squares(&self, m: &Move, side: Color) -> (Square, Square) {
        m.squares(side)
    }

    pub(super) fn prior_hash(&self, posn: &Posn, m: &Move) -> u64 {
        // The side to move is restored, but the hash is still
        // the child's. XOR the same move delta a second time.
        posn.hash ^ posn.move_hash_delta(m)
    }
}

/// Which destinations to keep when scanning a piece.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scan {
    Moves,
    Origins,
    /// Occupied squares of either color in capture range.
    Attacks,
}

impl Board {
    /// Return an empty board.
    pub fn empty() -> Board {
        Board {
            ranks: [0; NRANKS],
            colors: [0; NCOLORS],
        }
    }

    fn occupied(&self) -> u32 {
        self.colors[White as usize] | self.colors[Black as usize]
    }

    fn rank_at(&self, target: u32) -> Rank {
        RANKS
            .into_iter()
            .find(|&rank| self.ranks[rank as usize] & target != 0)
            .expect("occupied square without a piece")
    }

    /// Color of a single occupied square.
    fn color_at(&self, target: u32) -> Color {
        debug_assert!(self.occupied() & target != 0);
        if self.colors[White as usize] & target != 0 {
            White
        } else {
            Black
        }
    }

    fn piece_at(&self, target: u32) -> Piece {
        Piece {
            color: self.color_at(target),
            rank: self.rank_at(target),
        }
    }

    /// Contents of one square.
    pub fn square(&self, at: Loc) -> Square {
        let target = bit(at);
        if self.occupied() & target == 0 {
            Empty
        } else {
            Full(self.piece_at(target))
        }
    }

    /// Replace a square while constructing a board. Search
    /// updates the affected sets directly with toggle().
    pub fn set_square(&mut self, at: Loc, square: Square) {
        let target = bit(at);
        if self.occupied() & target != 0 {
            let old = self.piece_at(target);
            self.ranks[old.rank as usize] &= !target;
            self.colors[old.color as usize] &= !target;
        }
        if let Full(piece) = square {
            self.ranks[piece.rank as usize] |= target;
            self.colors[piece.color as usize] |= target;
        }
    }

    /// Occupied squares in row-column order.
    pub fn pieces(&self) -> impl Iterator<Item = (Loc, Piece)> + '_ {
        squares(self.occupied()).map(|s| (loc(s), self.piece_at(1 << s)))
    }

    /// Number of pieces of both colors, including kings.
    pub fn piece_count(&self) -> usize {
        self.occupied().count_ones() as usize
    }

    /// Pawns belonging to one side, for the opening taper.
    pub(super) fn pawn_count(&self, side: Color) -> i32 {
        (self.ranks[Pawn as usize] & self.colors[side as usize]).count_ones() as i32
    }

    /// Visit each moving piece with its set of destinations.
    /// Keep the sets separate: two pieces reaching the same
    /// square count as two moves, including for mobility.
    fn destinations(&self, side: Color, scan: Scan, mut visit: impl FnMut(Rank, usize, u32)) {
        let ours = self.colors[side as usize];
        let theirs = self.colors[side.opponent() as usize];
        let occupied = ours | theirs;
        let excluded = match scan {
            Scan::Moves => ours,
            // Retrograde moves stay in the same material table.
            Scan::Origins => occupied,
            // Keep friendly blockers too. They are defended.
            // Discarding empty squares also drops the
            // bishop's extra non-capturing step.
            Scan::Attacks => !occupied,
        };
        for rank in RANKS {
            for from in squares(ours & self.ranks[rank as usize]) {
                let g = &GEOMETRY[from];
                // All squares numbered below this one.
                let below = (1u32 << from) - 1;
                let straight =
                    || clip(g.horizontal, occupied, below) | clip(g.vertical, occupied, below);
                let diagonal =
                    || clip(g.rising, occupied, below) | clip(g.falling, occupied, below);
                let targets = match rank {
                    King => g.king,
                    Knight => g.knight,
                    Rook => straight(),
                    Queen => straight() | diagonal(),
                    // The extra orthogonal step cannot capture.
                    Bishop => diagonal() | (g.bishop_step & !occupied),
                    Pawn if scan == Scan::Attacks => g.capture[side as usize],
                    Pawn if scan == Scan::Origins => {
                        // A pawn could only have pushed from an
                        // empty square off the two back rows.
                        let home = if side == White { 1 } else { NROWS - 2 };
                        if from / NCOLS == home {
                            0
                        } else {
                            g.push[side.opponent() as usize]
                        }
                    }
                    Pawn => {
                        (g.push[side as usize] & !occupied) | (g.capture[side as usize] & theirs)
                    }
                };
                visit(rank, from, targets & !excluded);
            }
        }
    }

    /// Count all legal moves, optionally visiting only captures
    /// and promotions. Count each piece's destinations before
    /// filtering so SEE can also supply the mover's mobility.
    fn visit_moves(&self, side: Color, tactical_only: bool, mut visit: impl FnMut(Move)) -> usize {
        let mut count = 0;
        let theirs = self.colors[side.opponent() as usize];
        self.destinations(side, Scan::Moves, |moving, from, mut targets| {
            count += targets.count_ones() as usize;
            if tactical_only {
                // Keep non-capturing promotions as well as captures.
                let penultimate = if side == White { NROWS - 2 } else { 1 };
                if moving != Pawn || from / NCOLS != penultimate {
                    targets &= theirs;
                }
            }
            for to in squares(targets) {
                let target = 1 << to;
                let captured = (theirs & target != 0).then(|| self.rank_at(target));
                visit(Move {
                    from: from as u8,
                    to: to as u8,
                    moving,
                    captured,
                });
            }
        });
        count
    }

    /// Generate all legal moves.
    pub fn movegen(&self, side: Color) -> Vec<Move> {
        let mut moves = Vec::with_capacity(16);
        self.visit_moves(side, false, |m| moves.push(m));
        moves
    }

    /// Visit captures and promotions without building a list.
    /// Return the total number of legal moves, including quiet ones.
    pub(super) fn visit_tactical(&self, side: Color, visit: impl FnMut(Move)) -> usize {
        self.visit_moves(side, true, visit)
    }

    /// Exact mobility needs no move list or capture lookups.
    pub fn move_count(&self, side: Color) -> usize {
        let mut count = 0;
        self.destinations(side, Scan::Moves, |_, _, targets| {
            count += targets.count_ones() as usize
        });
        count
    }

    /// Occupied squares attacked or defended by this side.
    fn attacks(&self, side: Color) -> u32 {
        let mut attacked = 0;
        self.destinations(side, Scan::Attacks, |_, _, targets| attacked |= targets);
        attacked
    }

    /// Recaptures on an occupied enemy square. Looking out
    /// from the target finds newly uncovered sliders on
    /// each step of a static exchange. Reverse the pawn
    /// direction too. The bishop's extra step cannot capture.
    pub(super) fn recaptures(&self, side: Color, at: Loc) -> impl Iterator<Item = Move> + '_ {
        let target = bit(at);
        let to = target.trailing_zeros() as usize;
        let g = &GEOMETRY[to];
        let ray = |axis| clip(axis, self.occupied(), target - 1);
        let ranks = |r: Rank| self.ranks[r as usize];
        let attackers = (g.king & ranks(King))
            | (g.knight & ranks(Knight))
            | (g.capture[side.opponent() as usize] & ranks(Pawn))
            | ((ray(g.horizontal) | ray(g.vertical)) & (ranks(Rook) | ranks(Queen)))
            | ((ray(g.rising) | ray(g.falling)) & (ranks(Bishop) | ranks(Queen)));
        squares(attackers & self.colors[side as usize]).map(move |from| Move {
            from: from as u8,
            to: to as u8,
            moving: self.rank_at(1 << from),
            captured: Some(self.rank_at(target)),
        })
    }

    /// Opposing non-kings we can capture that have no defender.
    pub(super) fn hanging(&self, side: Color) -> impl Iterator<Item = Piece> + '_ {
        let enemy = side.opponent();
        let targets = self.colors[enemy as usize] & !self.ranks[King as usize];
        let mut victims = targets & self.attacks(side);
        if victims != 0 {
            victims &= !self.attacks(enemy);
        }
        squares(victims).map(|s| self.piece_at(1 << s))
    }

    /// Whether the move captures or promotes.
    pub fn changes_material(&self, m: &Move) -> bool {
        m.captured.is_some() || m.moving.promotes_on(m.end().r)
    }

    pub(super) fn move_squares(&self, m: &Move, side: Color) -> (Square, Square) {
        m.squares(side)
    }

    /// Toggle exactly the bits that differ between the two
    /// positions. This works in either direction, including
    /// when mover and victim have the same rank.
    fn toggle(&mut self, side: Color, m: &Move) {
        let from = 1u32 << m.from;
        let to = 1u32 << m.to;
        self.colors[side as usize] ^= from | to;
        if m.moving.promotes_on(m.end().r) {
            self.ranks[Pawn as usize] ^= from;
            self.ranks[Queen as usize] ^= to;
        } else {
            self.ranks[m.moving as usize] ^= from | to;
        }
        if let Some(victim) = m.captured {
            self.colors[side.opponent() as usize] ^= to;
            self.ranks[victim as usize] ^= to;
        }
    }

    /// Play a move generated for this board.
    pub fn make_move(
        &mut self,
        side: Color,
        move_num: usize,
        m: &Move,
        _: u64,
    ) -> (Option<GameEnd>, Undo) {
        debug_assert!(self.move_squares(m, side) == (self.square(m.start()), self.square(m.end())));
        self.toggle(side, m);
        (GameEnd::after_move(side, move_num, m.captured), Undo)
    }

    /// Restore the position before the given move.
    pub fn unmake_move(&mut self, side: Color, m: &Move, _: &Undo) {
        self.toggle(side, m);
    }

    /// Tablebase predecessors exclude captures and promotions.
    /// Return moves in forward orientation for the predecessor.
    pub fn unmovegen(&self, side: Color) -> Vec<Move> {
        let mut moves = Vec::new();
        self.destinations(side, Scan::Origins, |moving, to, origins| {
            for from in squares(origins) {
                moves.push(Move {
                    from: from as u8,
                    to: to as u8,
                    moving,
                    captured: None,
                });
            }
        });
        moves
    }

    /// Move the piece back to its empty origin.
    pub fn make_unmove(&mut self, m: &Move) {
        let side = self.color_at(1 << m.to);
        self.toggle(side, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compare clipping with a walk in both directions, for
    /// every subset of blockers on every axis. Occupy all
    /// off-axis squares too: none may affect the answer.
    #[test]
    fn clip_matches_scanning() {
        for (from, g) in GEOMETRY.iter().enumerate() {
            let below = (1u32 << from) - 1;
            for (axis, dr, dc) in [
                (g.horizontal, 0, 1),
                (g.vertical, 1, 0),
                (g.rising, 1, 1),
                (g.falling, 1, -1),
            ] {
                let mut blockers = axis;
                loop {
                    let occupied = blockers | !axis;
                    let mut expected = 0;
                    for direction in [-1, 1] {
                        let mut r = loc(from).r as i32 + direction * dr;
                        let mut c = loc(from).c as i32 + direction * dc;
                        while (0..NROWS as i32).contains(&r) && (0..NCOLS as i32).contains(&c) {
                            let target = 1 << (r as usize * NCOLS + c as usize);
                            expected |= target;
                            if occupied & target != 0 {
                                break;
                            }
                            r += direction * dr;
                            c += direction * dc;
                        }
                    }
                    assert_eq!(
                        clip(axis, occupied, below),
                        expected,
                        "from {from}, axis {axis:#x}"
                    );
                    if blockers == 0 {
                        break;
                    }
                    // Next smaller subset of this axis.
                    blockers = (blockers - 1) & axis;
                }
            }
        }
    }
}
