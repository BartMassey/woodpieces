// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Dense position indexing for tablebases.
//!
//! Every position with a given material gets a distinct
//! index from zero up to the number of positions, with no
//! gaps. A table can then be a plain array of values, and a
//! table file a plain array of bytes, with no keys stored
//! anywhere.
//!
//! # How the Index Works
//!
//! Number the squares 0 to 29, row by row from White's back
//! rank. The pieces are placed in a fixed order of
//! *groups*, where a group is all the copies of one piece:
//! white pawns, then black pawns, then the other pieces
//! other than kings, then the two kings.
//!
//! Each group takes a set of squares from those it may use
//! that are still free. Pawns may use only the 20 squares
//! of rows 1 through 4: a pawn can never stand on its own
//! back rank, and promotes on reaching the far one. Other
//! pieces may use any square. Because the pawns come first,
//! the number of squares free for each group is the same in
//! every position: 20 for the white pawns, 20 less the
//! white pawns for the black pawns, and 30 less every piece
//! placed so far for each later group.
//!
//! So group `g`, with `k` copies choosing among `n` free
//! squares, can be placed in exactly `C(n, k)` ways.
//! Number those ways with the combinatorial number system:
//! if the group's squares are the `a_1 < a_2 < ... < a_k`th
//! free squares, counting from 0, its number is
//! `C(a_1, 1) + C(a_2, 2) + ... + C(a_k, k)`. This counts
//! each set of `k` squares exactly once, so identical
//! pieces need no special handling.
//!
//! The group numbers are combined as the digits of a
//! mixed-radix number, the first group most significant.
//! Finally the side on move is the lowest bit: White on
//! move is even, Black on move is odd.

use crate::board::*;
use crate::tablebase::Material;

/// Number of squares on the board.
const NSQUARES: usize = NROWS * NCOLS;

/// Binomial coefficients `C(n, k)` for every `n` and `k` up
/// to the number of squares. `C(n, k)` is zero when
/// `k > n`.
const BINOMIALS: [[usize; NSQUARES + 1]; NSQUARES + 1] = {
    let mut table = [[0; NSQUARES + 1]; NSQUARES + 1];
    let mut n = 0;
    while n <= NSQUARES {
        table[n][0] = 1;
        let mut k = 1;
        while k <= n {
            table[n][k] = table[n - 1][k - 1] + table[n - 1][k];
            k += 1;
        }
        n += 1;
    }
    table
};

/// The binomial coefficient `C(n, k)`.
fn binomial(n: usize, k: usize) -> usize {
    BINOMIALS[n][k]
}

/// Bit mask of every square.
const ALL_SQUARES: u32 = (1 << NSQUARES) - 1;

/// Bit mask of the squares a pawn may stand on: every
/// square except those of the first and last rows.
const PAWN_SQUARES: u32 =
    ALL_SQUARES & !((1 << NCOLS) - 1) & !(((1 << NCOLS) - 1) << (NSQUARES - NCOLS));

/// The square number of a board coordinate.
fn square(r: usize, c: usize) -> usize {
    r * NCOLS + c
}

/// The `n`th lowest set bit of `mask`, counting from 0.
fn nth_bit(mut mask: u32, n: usize) -> usize {
    for _ in 0..n {
        mask &= mask - 1;
    }
    mask.trailing_zeros() as usize
}

/// All the copies of one piece, placed together.
#[derive(Clone, Copy)]
struct Group {
    piece: Piece,
    /// Number of copies.
    count: usize,
    /// The squares this group may ever use.
    zone: u32,
    /// Number of squares of the zone still free when this
    /// group is placed.
    free: usize,
    /// Number of ways to place the group: `C(free, count)`.
    ways: usize,
}

/// The dense index for positions with one material.
#[derive(Clone)]
pub struct TableIndex {
    /// Groups in placement order.
    groups: Vec<Group>,
    /// Number of distinct boards.
    nboards: usize,
}

impl TableIndex {
    /// Make the index for the given material.
    pub fn new(material: Material) -> TableIndex {
        // Placement order: pawns first, then everything
        // else, kings last.
        let mut order = Vec::new();
        for color in [White, Black] {
            order.push(Piece { color, rank: Pawn });
        }
        for color in [White, Black] {
            for rank in [Queen, Rook, Bishop, Knight] {
                order.push(Piece { color, rank });
            }
        }
        for color in [White, Black] {
            order.push(Piece { color, rank: King });
        }

        let mut groups = Vec::new();
        let mut nboards = 1;
        let mut pawns_placed = 0;
        let mut placed = 0;
        for piece in order {
            let count = material.count(piece) as usize;
            if count == 0 {
                continue;
            }
            let (zone, free) = if piece.rank == Pawn {
                (
                    PAWN_SQUARES,
                    PAWN_SQUARES.count_ones() as usize - pawns_placed,
                )
            } else {
                (ALL_SQUARES, NSQUARES - placed)
            };
            let ways = binomial(free, count);
            groups.push(Group {
                piece,
                count,
                zone,
                free,
                ways,
            });
            nboards *= ways;
            placed += count;
            if piece.rank == Pawn {
                pawns_placed += count;
            }
        }
        TableIndex { groups, nboards }
    }

    /// Number of positions, counting each board once with
    /// each side on move.
    pub fn npositions(&self) -> usize {
        2 * self.nboards
    }

    /// Index of the given position. The board must have
    /// exactly the material this index was made for.
    pub fn index(&self, board: &Board, on_move: Color) -> usize {
        // Where each piece stands, as square bit masks.
        let mut squares = [[0u32; NRANKS]; NCOLORS];
        for r in 0..NROWS {
            for c in 0..NCOLS {
                if let Full(piece) = board.squares[r][c] {
                    squares[piece.color as usize][piece.rank as usize] |= 1 << square(r, c);
                }
            }
        }

        let mut occupied = 0;
        let mut index = 0;
        for group in &self.groups {
            let mine = squares[group.piece.color as usize][group.piece.rank as usize];
            let free = group.zone & !occupied;
            debug_assert_eq!(mine.count_ones() as usize, group.count);
            debug_assert_eq!(mine & !free, 0);
            debug_assert_eq!(free.count_ones() as usize, group.free);

            // Number this group's placement: the `i`th of
            // its squares (from 1) is the `a`th free square.
            let mut number = 0;
            let mut rest = mine;
            for i in 1..=group.count {
                let s = rest.trailing_zeros();
                rest &= rest - 1;
                let a = (free & ((1 << s) - 1)).count_ones() as usize;
                number += binomial(a, i);
            }

            index = index * group.ways + number;
            occupied |= mine;
        }
        2 * index + on_move as usize
    }

    /// The position with the given index: the inverse of
    /// `index()`.
    pub fn position(&self, index: usize) -> (Board, Color) {
        assert!(index < self.npositions());
        let on_move = if index.is_multiple_of(2) {
            White
        } else {
            Black
        };

        // Split the board index into one number per group,
        // the last group least significant.
        let mut numbers = vec![0; self.groups.len()];
        let mut rest = index / 2;
        for (group, number) in self.groups.iter().zip(numbers.iter_mut()).rev() {
            *number = rest % group.ways;
            rest /= group.ways;
        }

        let mut board = Board::empty();
        let mut occupied = 0;
        for (group, &number) in self.groups.iter().zip(&numbers) {
            let free = group.zone & !occupied;
            // Find the group's squares from the highest
            // down: the `i`th is the largest `a` with
            // `C(a, i)` no more than what is left.
            let mut left = number;
            let mut a = group.free;
            for i in (1..=group.count).rev() {
                a -= 1;
                while binomial(a, i) > left {
                    a -= 1;
                }
                left -= binomial(a, i);
                let s = nth_bit(free, a);
                board.squares[s / NCOLS][s % NCOLS] = Full(group.piece);
                occupied |= 1 << s;
            }
        }
        (board, on_move)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablebase::place_all;

    use std::collections::HashSet;

    #[test]
    fn binomials() {
        assert_eq!(binomial(30, 0), 1);
        assert_eq!(binomial(30, 2), 435);
        assert_eq!(binomial(20, 3), 1140);
        assert_eq!(binomial(2, 3), 0);
        assert_eq!(PAWN_SQUARES.count_ones(), 20);
    }

    /// The index must be a bijection between the positions
    /// that `place_all()` finds and the numbers below
    /// `npositions()`.
    #[test]
    fn index_is_dense_and_exact() {
        for desc in ["Kk", "KPk", "KPPk", "KPkp", "KNkr", "KBBk", "Kkpp", "KQPk"] {
            let material: Material = desc.parse().unwrap();
            let index = TableIndex::new(material);
            let boards: HashSet<Board> = place_all(material).into_iter().collect();
            assert_eq!(2 * boards.len(), index.npositions(), "{}", desc);
            for i in 0..index.npositions() {
                let (board, on_move) = index.position(i);
                assert!(boards.contains(&board), "{}: bad board\n{}", desc, board);
                assert_eq!(index.index(&board, on_move), i, "{}", desc);
            }
        }
    }
}
