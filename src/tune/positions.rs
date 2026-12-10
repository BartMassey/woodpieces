// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Starting positions for matches, for `tune --positions`.
//!
//! Engines searching to a fixed depth play nearly the same
//! game every time from the initial position, so a match
//! between them says little. Starting each pair of games,
//! one with each color, from its own position taken from a
//! real game gives a set of games that varies and can be
//! repeated.
//!
//! Each position comes from a different game of the given
//! traces, at a depth chosen at random within a range of
//! plies. It must be quiet, as in the position fits, and
//! have equal material, so that its games have more to say
//! about the players than about the position; and it must
//! differ from every other position chosen. Positions are
//! written one a line, as the moves from the initial
//! position that reach them: the form `self-play` schedules
//! take.

use crate::*;

use std::collections::HashSet;

/// Whether both sides have the same pieces.
fn equal_material(board: &Board) -> bool {
    let material = Material::of(board);
    RANKS.iter().all(|&rank| {
        material.count(Piece { color: White, rank }) == material.count(Piece { color: Black, rank })
    })
}

/// Choose up to `n` starting positions from the games of the
/// given traces, each between `lo` and `hi` plies deep, and
/// print them. Warns if fewer than `n` were found.
pub fn run_positions(paths: &[PathBuf], n: usize, (lo, hi): (usize, usize)) -> anyhow::Result<()> {
    let mut games = Vec::new();
    for path in paths {
        games.extend(read_trace(path)?);
    }
    let mut rng = fastrand::Rng::with_seed(0);
    rng.shuffle(&mut games);
    let mut seen = HashSet::new();
    let mut chosen = 0;
    for game in &games {
        if chosen == n {
            break;
        }
        // Replay the game, keeping each position in range
        // that qualifies, with the moves reaching it.
        let mut posn = Posn::initial();
        let mut moves = Vec::new();
        let mut candidates = Vec::new();
        for text in game.moves.iter().take(hi) {
            let Some(m) = posn.movegen().into_iter().find(|m| m.to_string() == *text) else {
                break;
            };
            if posn.make_move(&m).0.is_some() {
                break;
            }
            moves.push(m);
            if moves.len() >= lo
                && !posn.movegen().is_empty()
                && is_quiet(&posn)
                && equal_material(&posn.board)
            {
                candidates.push((moves.clone(), posn.to_string()));
            }
        }
        if candidates.is_empty() {
            continue;
        }
        let (moves, key) = candidates.swap_remove(rng.usize(..candidates.len()));
        if !seen.insert(key) {
            continue;
        }
        let line: Vec<String> = moves.iter().map(|m| m.to_string()).collect();
        println!("{}", line.join(" "));
        chosen += 1;
    }
    if chosen < n {
        eprintln!("tune: found only {} starting positions", chosen);
    }
    Ok(())
}
