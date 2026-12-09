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

## Endgame Tables

The `endgame` program builds endgame tables by retrograde
analysis; see `doc/endgame/plan.md`. Give `woodpieces` the
option `--tablebase tablebases` to have its searching
players use them: they play won and lost endgames straight
from the tables, and use exact table values inside search.

The tables for up to five pieces take 4.7 GB, too much for
the repository. They are available on request: ask Bart.
Plans for publishing them are in
`doc/endgame/distribution.md`.

You can also build them yourself. This builds and verifies
every table with up to five pieces, one table per CPU at a
time; it takes about 25 minutes on 24 CPUs:

    cargo run --release --bin endgame -- \
        --dir tablebases --all 5 --verify

Use `--all 4` for a quick start: the tables with up to
four pieces take under a minute and 56 MB.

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
