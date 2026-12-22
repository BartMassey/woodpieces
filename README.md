# Wood Pieces.
Copyright (c) 2017 Bart Massey

Wood Pieces is a Rustic
[Minichess](http://wiki.cs.pdx.edu/minichess) AI player.  It
is being actively implemented as part of Bart's Portland
State University CS 442/542 course on Adversary Search.

## Current Status

This is a work in progress.

* Uses MTD(f) for timed and fixed-depth searches.
* Plays on the Internet Minichess Server.
* Plays with a game clock or a fixed time per move.
* Has Transposition Tables with move ordering.
* Chooses shortest-win longest-loss moves.
* Uses endgame tables covering every position with up to
  five pieces (`--tablebase DIR`).
* Builds [opening books](doc/opening-search.md) offline
  with the threaded `build-book` program.

Still to do:

* Use an opening book during play.

## Board Representations

All programs use bitboards by default. Eight 32-bit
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
        -- --analyze 6 --deterministic

## Iterative Deepening

The default player uses MTD(f) with iterative deepening.
It searches one ply with a full alpha-beta window. At each
greater depth it starts with the previous score and makes
zero-window searches until the lower and upper bounds meet.
It keeps the move that established the lower bound. The
transposition table lets these searches reuse earlier work.

Give a depth as a player name to search to that depth
or until the result is proven. For example, `--analyze 6`
and `--analyze mtdf:6` both count the move being analyzed
as the first ply. Use `ab:6` for direct alpha-beta or
`negamax:6` for unpruned search.

Each searching player gets a 96 MiB transposition table
by default. `--ttable N` selects 2^N entries per player.
The default is 22. Use `--ttable 0` to disable tables.
See the [transposition table layout](doc/ttable.md) and
[table size measurements][sizes].

[sizes]: testing/README.md#transposition-table-size

If late move pruning produces contradictory bounds, the
player retries that depth with a full window. An unfinished
search always yields to the last completed depth.

Scores can alternate between odd and even depths. To try
guessing from the score two plies back, add this setting to
the evaluation weights file passed to `--eval`. It defaults
to false and takes effect from depth three.

    [search]
    mtdf_two_plies = true

### Time management

Use `id` to share time across a game. An omitted player
defaults to `id`, so `--white human` plays against the
engine and `--clock 30` plays two timed engines.
IMCS supplies the time left before each move. In local
play, `--clock` gives each side a number of seconds,
starting at the supplied position. It defaults to 60
seconds with `id`.

    cargo run --release --bin woodpieces -- \
        --white id --black id --clock 30 --eval evals/see.toml

The engine tries to reserve 100 ms or 5% of its remaining
time, whichever is greater. Each turn it estimates how many
searches are left from the move number and piece count. It
budgets for 26 searches from the initial position, since
search often solves the game well before move 40.

Timed search completes at least four plies unless it proves
the result sooner. This minimum can eat into the reserve.
After that, it starts another depth only before the target
and only if the forecast fits the hard limit. A search in
progress can use up to half a turn extra within the time
available after the reserve. See
[the timing measurements](testing/README.md#time-management).

Use `id:SECONDS` for a fixed time per move, including in
`--analyze`. On an untimed IMCS server, bare `id` uses
1.5 seconds per move. The four-ply minimum applies to
these searches too, even on a very short clock.

    cargo run --release --bin woodpieces -- \
        --white id:1 --black 4

In self-play, `--clock` sets an enforced game clock for
both players and selects `id` unless `--player` is given.
With neither option the default remains `id:1.5` without
a game clock. A clock loss adds `timeout=W` or `timeout=B`
to the trace. Use a fresh trace for each time control.

    cargo build --release --bin woodpieces --bin self-play
    target/release/self-play --clock 30 --games 2 --jobs 1 \
        --trace target/clock-30.txt

## Positional Evaluation

Under `[mobility]`, `moves` sets the value in pawns of
each extra legal move available to the side on move.
The engine counts both sides' moves at the leaf. When
static exchange evaluation is enabled, the same pass
counts the mover's options and finds tactical moves.
Remove the obsolete `exact` key from older weights files.

The optional weights under `[position]` default to zero
except for `tempo`.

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
* `tempo` gives the side to move 0.07 pawns by default at
  a search leaf. It leaves proven results unchanged.

The files `evals/center.toml`, `evals/hanging.toml` and
`evals/center-hanging.toml` add the first two bonuses separately
and together to `evals/mob-1.toml`. To try both, run

    cargo run --release --bin woodpieces -- \
        --analyze 6 --eval evals/center-hanging.toml

`evals/see.toml` adds `see = 1.0` to `mob-1`. This credits
the full gain at a search leaf. It leaves `hanging` off
because SEE already counts undefended captures.

    cargo run --release --bin woodpieces -- \
        --analyze 6 --eval evals/see.toml

`evals/taper.toml` adds optional `[opening]` weights to
`see.toml`. With 20 pieces, a pawn is worth 0.85 and a
move of mobility 0.05. These weights change linearly to
the usual 1.0 and 0.1 at 12 pieces, counting kings, and
stay there. SEE uses the pawn price at the search leaf.

## Opening Book

The generated opening book is kept separately from
the engine. See the [book format][book] for lookup rules,
search depth and move sensitivity. [Opening experiments][build]
describes how to build and validate a book. The playing
engine does not yet consult it.

[book]: doc/opening-book-format.md
[build]: doc/opening-search.md

## Endgame Tables

The `endgame` program builds endgame tables by retrograde
analysis; see `doc/endgame/plan.md`. Give `woodpieces` the
option `--tablebase tablebases` to have its searching
players use them. They play won and lost endgames straight
from the tables and use exact table values inside search.
With all successors covered, a drawn position is also
settled at depth one. All probes respect the move-40 rule.

The tables for up to five pieces take 2.3 GB, too much for
the repository. They are available on request: ask Bart.
See the [table file format](doc/endgame/format.md) and
[distribution plans](doc/endgame/distribution.md).

You can also build them yourself. This builds and verifies
every table with up to five pieces, one table per CPU at a
time; it takes about 12 minutes on 24 CPUs:

    cargo run --release --bin endgame -- \
        --dir tablebases --all 5 --verify

Use `--all 4` for a quick start: the tables with up to
four pieces take seconds and 29 MB.

Will possibly be done:

* Improved heuristic
* Check whether the engine searches during the opponent's
  turn (pondering) after the opening book experiment.
* Search Extensions

## Acknowledgments

[MiniChess] began in 2006 with a short course
taught in Würzburg. At the end of each course the students
entered their programs in a tournament. Thanks to
the students at Fachhochschule Würzburg-Schweinfurt and
Portland State University whose ideas and hard work shaped
the game we play today.

Special thanks to Andreas Junghanns for many discussion
about game engines and theory, and to Simon Niklaus for
co-teaching and/or outright teaching the course, and for
demonstrating what is possible with amazing implementations.

Here are some of the people whose research went into
Wood Pieces.

* Donald Knuth and Ronald Moore analyzed [alpha-beta
  pruning][ab]. Aske Plaat, Jonathan Schaeffer, Wim Pijls
  and Arie de Bruin developed [MTD(f)][mtdf], which finds
  the score by asking a series of yes-or-no questions.

* Albert Zobrist's [hashing method][zobrist] lets us update
  a position's key as we make and unmake moves. Ken Thompson
  described how to [work backward from known results][retro]
  to solve chess endgames.

* Peter Österlund's [work on Texel][texel] inspired our
  experiments fitting evaluation weights to game results.
  We use Ralph Bradley and Milton Terry's [model of paired
  comparisons][bt] to estimate player strengths.

* David McAllester's [conspiracy numbers][cns] gave us both
  a way to build our first opening book and an excuse to
  name the openings after conspiracies. Thomas Lincke's
  [work on opening books][lincke] suggested which lines
  to explore next.

Thanks to the contributors to the [Chessprogramming Wiki]
for explaining so much of the craft and providing guidance
on the papers.

Recent development on Wood Pieces (2026) uses code written
by Anthropic's Claude and OpenAI's Codex; these tools also
co-investigated some of the issues and helped to make
decisions around the new stuff. The *Lot 49 Guide*'s
[references][sources] credit the chess writers, novelists
and others who inspired it.

[MiniChess]: https://wiki.cs.pdx.edu/minichess/
[MiniChess HOWTO]: https://wiki.cs.pdx.edu/mc-howto/
[ab]: https://doi.org/10.1016/0004-3702(75)90019-3
[mtdf]: https://doi.org/10.1016/0004-3702(95)00126-3
[zobrist]: https://research.cs.wisc.edu/techreports/1970/TR88.pdf
[retro]: https://doi.org/10.3233/ICG-1986-9302
[texel]: https://www.chessprogramming.org/Texel%27s_Tuning_Method
[bt]: https://doi.org/10.2307/2334029
[cns]: https://doi.org/10.1016/0004-3702(88)90019-7
[lincke]: https://doi.org/10.3929/ethz-a-004442444
[Chessprogramming Wiki]: https://www.chessprogramming.org/
[guide]: doc/lot-49/src/index.md
[Montserrat]: https://github.com/JulietaUla/Montserrat
[sources]: doc/lot-49/src/sources.md

## License

This program is licensed under the "MIT License".  Please
see the file `LICENSE.txt` in the source distribution of
this software for license terms.
