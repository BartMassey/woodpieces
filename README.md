# Wood Pieces.
Copyright (c) 2017 Bart Massey

Wood Pieces is a Rustic
[Minichess](http://wiki.cs.pdx.edu/minichess) AI player.  It
is being actively implemented as part of Bart's Portland
State University CS 442/542 course on Adversary Search.

## Current Status

This is a work in progress.

* Performs fixed-depth negamax alpha-beta pruned search.
* Plays on the Internet Minichess Server.
* Can do fixed-timer iterative deepening.
* Has Transposition Tables with move ordering.
* Chooses shortest-win longest-loss moves.
* Uses endgame tables covering every position with up to
  five pieces (`--tablebase DIR`).

Still to do:

* Opening Book

## Board Representations

All four programs use bitboards by default. Eight 32-bit
words describe the board, one per piece type and one per
side. The optional `pieceboard` feature uses an array that
stores a piece or an empty square at each location.

    cargo build --release --features pieceboard
    cargo test --release --features pieceboard

Omit `--features pieceboard` to build or test the default.
Both builds use the same position, weights and table files.
To compare fixed-depth searches, use `--deterministic`.
It disables shuffling even with `--shuffle` and breaks ties
in algebraic order on both boards. The same option is
available per player as `deterministic = true` under
`[search]` in a weights file. It is off by default.
`--no-shuffle-top` alone leaves ties in generation order
unless `--shuffle` is set.

    cargo run --release --features pieceboard --bin woodpieces \
        -- --analyze ab:6 --deterministic --ttable 18

## Positional Evaluation

The optional weights under `[position]` default to zero.

* `center` adds a flat bonus in pawns for each non-king
  piece on b3, c3, d3, b4, c4 or d4. The engine updates
  this bonus along with material on every move.
* `hanging` credits the side to move with a fraction of the
  material value of the most valuable enemy non-king piece
  it attacks that has no defender. The engine checks this
  at search leaves. A loose piece (undefended and
  unattacked) earns no bonus.
* `see` weights the difference between the two sides' best
  gains from static exchange evaluation (SEE). For each
  capture or promotion, follow recaptures on that square
  with the least valuable attacker first. Each side can
  decline a losing exchange.

The files `evals/center.toml`, `evals/hanging.toml` and
`evals/center-hanging.toml` add these bonuses separately
and together to `evals/mob-1.toml`. To try both, run

    cargo run --release --bin woodpieces -- \
        --analyze ab:6 --eval evals/center-hanging.toml

## Experimental Search Extensions

Under `[search]`, `see_plies` allows up to that many extra
plies when either side has a profitable exchange (default
zero). Each extension searches all moves, including quiet
defenses. Search checks the endgame tables before SEE.

`evals/see.toml` uses `mob-1` with `see = 0.5` and
`see_plies = 2`. Set `see_plies = 0` to try SEE alone.
Large limits can exhaust the clock on the first iteration.

    cargo run --release --bin woodpieces -- \
        --analyze ab:4 --eval evals/see.toml

## Endgame Tables

The `endgame` program builds endgame tables by retrograde
analysis; see `doc/endgame/plan.md`. Give `woodpieces` the
option `--tablebase tablebases` to have its searching
players use them: they play won and lost endgames straight
from the tables, and use exact table values inside search.

The tables for up to five pieces take 2.3 GB, too much for
the repository. They are available on request: ask Bart.
Plans for publishing them are in
`doc/endgame/distribution.md`.

You can also build them yourself. This builds and verifies
every table with up to five pieces, one table per CPU at a
time; it takes about 12 minutes on 24 CPUs:

    cargo run --release --bin endgame -- \
        --dir tablebases --all 5 --verify

Use `--all 4` for a quick start: the tables with up to
four pieces take seconds and 29 MB.

Will possibly be done:

* Improved heuristic
* Heuristic time management
* Think on opponent's time
* Search Extensions
* Zero-window search

---

This program is licensed under the "MIT License".
Please see the file COPYING in the source
distribution of this software for license terms.
