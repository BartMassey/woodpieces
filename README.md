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

## Iterative Deepening

On this branch the timed player (`id:SECONDS`) uses MTD(f).
It searches one ply with a full alpha-beta window. At each
greater depth it starts with the previous score and makes
zero-window searches until the lower and upper bounds meet.
It keeps the move that established the lower bound. The
transposition table lets these searches reuse earlier work.

    cargo run --release --bin woodpieces -- \
        --white id:1 --black ab:4 --ttable 18

If late move pruning produces contradictory bounds, the
player retries that depth with a full window. On timeout it
plays the last completed iteration's move. If even the first
search times out, it finishes one ply without a timer.

Scores can alternate between odd and even depths. To try
guessing from the score two plies back, add this setting to
the evaluation weights file passed to `--eval`. It defaults
to false and takes effect from depth three.

    [search]
    mtdf_two_plies = true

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
* `see` weights the best material gain available to the side
  to move. Static exchange evaluation (SEE) tries each
  capture or promotion, then follows recaptures on that
  square with the least valuable attacker first. Either
  side can decline a losing trade.

The files `evals/center.toml`, `evals/hanging.toml` and
`evals/center-hanging.toml` add the first two bonuses separately
and together to `evals/mob-1.toml`. To try both, run

    cargo run --release --bin woodpieces -- \
        --analyze ab:6 --eval evals/center-hanging.toml

`evals/see.toml` adds `see = 1.0` to `mob-1`. This credits
the full gain at a search leaf. It leaves `hanging` off
because SEE already counts undefended captures.

    cargo run --release --bin woodpieces -- \
        --analyze ab:6 --eval evals/see.toml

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

---

This program is licensed under the "MIT License".
Please see the file COPYING in the source
distribution of this software for license terms.
