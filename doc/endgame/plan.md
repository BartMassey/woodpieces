# Endgame Tablebase Plan
Bart Massey and Claude, 2026-12-06

This is the working plan for finishing `endgame.rs`, the
endgame tablebase builder. It supersedes the design
described in `endgame.md` and in the old header comment
of `endgame.rs`, though like that design it stores only
positions with White on move.

## Starting Point

In 2017 `endgame.rs` was left unfinished, and it is not
currently built: it is not a Cargo binary target, and it is
written against a move API that no longer exists.
Usable pieces:

* `Board::flip()`, piece-set extraction, and enumeration of
  all placements of a piece set (with a test).
* Argument parsing for a piece list such as `KQk`.
* A design write-up in `endgame.md` and pseudocode in
  `build-tablebase.pseu`.

## Design Decisions

The code is partly pedagogical, so clarity wins over size
and speed until size and speed become the problem.

* **Retrograde analysis by unmoving from the start.** The
  solver works backward from decided positions using an
  unmove generator, rather than sweeping all positions
  forward until nothing changes.

* **White on move only.** A position with Black on move
  has the value of its flipped board, colors swapped and
  board turned over, with White on move, so tables store
  only positions with White on move: `KQk` with Black on
  move is found in the `Kkq` table. This halves the
  tables. The solver still works on both sides on move,
  solving a material and its flip together. No other
  symmetry is used: left-right mirror symmetry serves as a
  test oracle, since a correct table must agree with
  itself under it.

* **No uncapturing.** Unmoves never put a captured piece
  back and never unpromote a queen. A table for a piece set
  is built only from positions with exactly that piece set.
  Moves that capture or promote leave the table: their
  values are looked up in previously-built tables for the
  smaller (or queened) piece set. Tables are built
  recursively in dependency order.

* **Values are plies to game end, matching `PosnValue`.**
  `Win(n)` means the side on move captures the king on
  the `n`th ply from now with best play; `Loss(n)` means
  the opponent does. A position with no legal moves is
  `Loss(0)`, as in the search. Positions absent from a
  table are draws.

* **The move-40 rule is applied at lookup time.** A table
  value `Win(n)` or `Loss(n)` holds in a game only if
  `n` plies remain before the game ends; otherwise the
  position is a draw. This is exact: a side with a forced
  win in `n` can always avoid losing for fewer than `n`
  plies, and no shorter forced result exists. So one table
  serves every move number.

* **Results longer than a game are draws.** A game lasts at
  most 80 plies, so a forced result that takes longer can
  never happen in play, and tables record it as a draw.
  Every result recorded is exact, verification checks all
  of them, and one byte holds any value no matter how many
  pieces a table has.

* **Hash maps first.** Tables started as hash maps keyed
  by board and side on move. They were replaced by a dense
  index (step 6) when 5-piece tables needed it.

* **Look tables up on disk.** A game touches only a tiny
  part of any table, so the engine does not load tables.
  On the first lookup of a position, the engine reads
  one byte from the uncompressed table file. Each open
  file keeps a B-tree of these bytes keyed by position
  index. The tree retains every entry until the file
  is closed.

## The Solver

For one piece set, with both sides on move, which gives
the tables for the piece set and its flip:

1. Enumerate every legal placement (both kings present,
   pawns only on ranks 2–5) with each side on move.

2. For each position, examine every legal move:
   * Capturing the king is a win in 1.
   * A capture or promotion leaves the table; look its
     value up in the smaller table (absent means draw).
   * Any other move stays in the table; count it as an
     unresolved child.

   From this, each position knows its shortest exit win,
   its longest exit loss, whether some exit is a draw, and
   how many children are unresolved.

3. Process positions in order of increasing distance,
   using one bucket per distance:
   * A position is `Win(n)` once some child is known to be
     `Loss(n-1)` for the opponent, and no shorter win
     exists.
   * A position is `Loss(n)` once every child is known to
     be a win for the opponent and no exit is a draw; `n`
     is one more than the longest of those wins.
   * When a position is solved, unmove from it to find its
     predecessors and update them. A `Loss(n)` gives each
     predecessor a `Win(n+1)` candidate. A `Win(n)` removes
     one unresolved child from each predecessor, and may
     complete a predecessor's loss.

4. Anything never solved is a draw and is not stored.

Processing in distance order guarantees shortest wins and
longest losses without ever revising a solved value.

## Steps

1. **Make it build.** Add `endgame` as a Cargo binary,
   with the tablebase code in `src/game/tablebase.rs` so
   the engine can use it later. Drop the `multiset`
   dependency in favor of a small piece-count type.

2. **Unmove generator.** `Board::unmovegen()` produces the
   non-capturing, non-promoting moves the given side could
   have just made. Test that it exactly inverts the
   in-table forward moves, exhaustively over small piece
   sets covering every kind of piece.

3. **Solver.** Implement the algorithm above, building
   the tables a piece set depends on recursively.

4. **Verification.**
   * Local consistency: every position's stored value must
     equal the best value of its children. This check is
     independent of the solver's processing order.
   * Symmetry: values must be unchanged under color flip
     and under left-right mirror.
   * Search: depth-limited alpha-beta from sample positions
     must agree with the table within its horizon.

5. **Driver.** `endgame <pieces>` builds tables and reports
   win/loss/draw counts, longest results and an example
   deepest win, with an option to run verification.

6. **Dense indexing.** Replace hash maps with an index
   computed from piece placements, so that 5-piece tables
   fit comfortably in memory. See "The Dense Index"
   below.

7. **Save and load.** One binary file per piece set. The
   builder loads whole files; the engine reads single
   values from them through `DiskTablebase`.

8. **Engine integration.** Consult the tables in
   `negamax`, through `DiskTablebase`, before the
   transposition table when the piece set has a table,
   applying the move-40 rule. With a table hit at the
   root, play the best table move instantly. Turn this
   on with a runtime option.

9. **Coverage.** All 3- and 4-piece tables, then all
   5-piece tables, built in parallel by `endgame`. With
   pawns restricted to their 20 squares and White always
   on move, the 55 4-piece tables hold 28 million
   positions (one byte each on disk) and the 220 5-piece
   tables hold 2.3 billion; the largest table, with no
   pawns, holds 17 million.

## The Dense Index

`TableIndex` in `src/game/tablebase/index.rs` numbers the
boards of one material from 0 with no gaps, so a table
is a plain byte array. The pieces are placed in groups of
identical pieces: white pawns, black pawns, the other
non-king pieces, then the kings. Each group takes a set of
squares from those it may use that are still free. Placing
pawns first makes the number of free squares for each
group the same in every position, so each group has a
fixed number of placements, `C(free, count)`. A group's
placement is numbered with the combinatorial number
system, which handles identical pieces without any
special case; and the group numbers are the digits of a
mixed-radix number.
The module documentation gives the details.

## Status

2026-12-08 (last): tables now store only positions with
White on move, halving them. A material and its flip are
solved together, which also halves the solving: on 24
CPUs, building and verifying every table with up to 5
pieces now takes 12 minutes and 5.2 GB of memory, and the
tables take 2.3 GB. Each new table holds exactly the
White-on-move half of the old one.

2026-12-08 (later): results longer than 80 plies are now
recorded as draws, rather than as a special long length
that played as a draw anyway. Verification now checks
every value exactly. `endgame` builds tables in parallel,
one table per thread, as soon as the tables each depends
on are done; `--jobs` sets the number of threads. On 24
CPUs, building and verifying every table with up to 5
pieces takes 23 minutes and 6.6 GB of memory; up to 4
pieces takes 17 seconds. The rebuilt tables hold exactly
the old values, with the long results turned into draws.

The tables are no longer kept in Git. They are available
on request; `distribution.md` plans how to publish them.

2026-12-08: step 8 is done, as a runtime option rather
than a Cargo feature. `woodpieces --tablebase DIR` opens
every table file in `DIR` at startup, checking each, and
the searching players share one `DiskTablebase`. Below the
root, search returns the table value, with the move-40
rule applied, for any position the tables cover. At the
root, a won or lost position is played straight from the
tables; a drawn one is searched as usual. `Posn` now keeps
a piece count, so that positions too big for the tables
are skipped at no cost: a full depth-7 game is 2.5% slower
with the tables than without.

Lengths are now capped at 80 plies, a whole game. This
keeps one byte per position, and solver bookkeeping at 4
bytes per position, for the eventual 6-piece tables: 715
tables, 270 billion positions, 270 GB (half that with
White always on move).

2026-12-07: steps 1–7 are done, and every table with up to
5 pieces is built: 286 tables, 4.7 GB. With the dense
index, building and verifying all tables with up to 4
pieces takes about 3 minutes on one core with 14 MB peak
memory. The 220 5-piece tables took about 25 minutes,
built and verified 20 at a time in four waves by pawn
count: a 5-piece table depends on other 5-piece tables
only through promotion, which removes a pawn. The largest
took 2 minutes to solve and 250 MB of memory. Every table
passes verification, and the rebuilt 4-piece tables hold
exactly the same values as the hash-map versions. The
longest forced result with 5 pieces is a 212-ply loss, in
`KNNkr` and `KRknn`; tables now record results that long
as draws. Step 8 is next.

2026-12-06: steps 1–5 and 7 are done; step 6 is skipped
for now. The complete set of tables with up to 4 pieces
(66 tables) is built with `endgame --dir tablebases --all
4 --verify`. Every table passes verification. Every table
also agrees with depth-4 full-width search and depth-6
alpha-beta search on 200 sampled positions each. The build
takes about 11 minutes on one core with peak memory around
6 GB, and the table files total 56 MB. 5-piece tables wait
on step 6.

Table files hold a text header line, `woodpieces tablebase
<version> <material> <positions>`, then one byte per
position with White on move, in `TableIndex` order: 0 for
a draw, `n` for `Win(n)`, and `0x80 + n` for `Loss(n)`,
with `n` at most 80. The current format is version 6.
Older files are no longer read: version 1 used a different
order, version 2 overflowed at 127 plies, version 3 relied
on wins taking an odd number of plies and losses an even
number, version 4 marked results longer than 80 plies with
a special length, and version 5 stored both sides on
move.

The longest forced win with up to 4 pieces is 73 plies,
in `KNkp` and `KPkn`: nearly a whole 80-ply game.

Some results: a lone queen, rook or bishop wins every
position with White on move, in at most 11, 21 and 27
plies respectively. A lone knight wins nearly all of them,
taking up to 53 plies.

## Follow-up after the opening book

* Discuss tablebase compression and lookup time in search.
* Check how much parallelism tablebase construction uses
  and where it could benefit from more cores.

## Known Related Issue

The Zobrist hash, and so the transposition table, ignores
the move number, although values near move 40 depend on it.
Table lookups apply the move-40 rule themselves, so this
plan does not depend on fixing that, but it should be
fixed separately.
