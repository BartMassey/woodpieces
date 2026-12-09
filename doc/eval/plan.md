# Evaluator Plan
Bart Massey and Claude, 2026-12-09

The position evaluator, `Board::value()`, is pure material,
with hand-picked piece values: pawn 1, knight 1.5, bishop
3, rook 4, queen 6. It has no positional terms at all. So
in the opening, where nothing can be won within the search
horizon, nearly every move gets exactly the same score. The
opening book (`../opening-book.md`) waits on a better
evaluator: a book built on this one would hold little more
than short tactics and random tie-breaking.

## Approach

An evaluator is features times weights. The features can be
hand-written, as in old-school engines (material, center
control, attacks, x-ray attacks), or come almost directly
from the board representation (piece-square tables and up).
Either way the weights should be fitted to game outcomes
rather than chosen by intuition, and every change should be
measured by playing games. So the plan builds those tools
first and uses them on the simplest features: the piece
values themselves.

* **Fit weights to outcomes.** Model the expected score of
  a position for the side on move, counting a draw as half
  a win, as the logistic function of its evaluation, and
  choose weights to fit the outcomes of many labeled
  positions. This is Texel tuning. It works the same for
  any linear evaluator.

* **Measure by matches.** A fitted evaluator is only better
  if it wins more games. Matches play both colors from
  varied starting positions, at fixed depth (judgment) and
  at fixed time (judgment plus speed), with enough games to
  tell a real difference from noise.

* **No IMCS games.** Game logs from the Internet MiniChess
  Server exist, but the play is too uneven to learn from.

## Steps

1. **Piece values from the endgame tables.** The tables give
   the exact result of every position with up to 5 pieces,
   with no dependence on any evaluator. Fit piece values to
   them by logistic regression on the difference in piece
   counts, with an intercept for having the move. Fit each
   number of pieces separately too, to see how the values
   shift as material comes off.

   This is a first, exact look, not the answer: endgame
   values are not middlegame values. Pawns in particular
   gain value as the board empties, and with only four
   ranks to go, a pawn is never far from promoting.

2. **Self-play traces.** `self-play` is a stripped-down
   IMCS server that starts its own games: for each game it
   runs two `woodpieces` processes that connect to it as
   ordinary IMCS clients, one offering and one accepting.
   It relays and times the moves and keeps the position,
   but does not referee. The first trace is 10,000 games
   with the current weights, one minute per side (1.5
   seconds a move over 40 moves), the default
   transposition table and the endgame tables. The
   engine's random choice among equally valued moves gives
   the games their variety.

3. **Piece values from game positions.** Fit piece values
   again, as in step 1, to the first 5-piece position of
   each game in the trace (`tune --traces`), labeled with
   the game's result. These positions come from play, not
   from every legal placement. Fitting the same positions
   to their table values shows how much the move-40 rule
   changes the results. Then fit positions with more
   pieces, perhaps as two sets of values, middlegame and
   endgame, blended by the material left on the board.

4. **Matches.** Each searching player owns its evaluation
   weights, read from a TOML file (`woodpieces --eval`;
   `self-play --white-eval`, `--black-eval`). A match mode
   for `self-play` plays two sets of weights against each
   other, alternating colors, from a varied set of
   starting positions, and reports the score with its
   statistical uncertainty.

5. **Better features.** With fitting and matches in place,
   try richer features: hand-written ones such as center
   control, attacks and x-ray attacks, or free ones such as
   piece-square tables. Keep whatever wins matches.
   Features that change by a fixed amount for each move,
   like piece-square tables, keep the engine's incremental
   evaluation cheap.

6. **Opening book.** Resume the opening book plan with the
   new evaluator.

## Status

2026-12-09: step 1 is done: `tune --tablebase DIR` fits
piece values to the endgame tables. Every table position
has a single material, so each table adds just its counts
of wins, draws and losses for White on move. Positions
where White can capture the king at once are left out:
they come only from a blunder, and are 45% of all table
positions. In pawns:

| pieces | knight | bishop | rook | queen | move |
|--------|--------|--------|------|-------|------|
| 3      | 1.33   | 1.42   | 1.41 | 1.41  | 0.48 |
| 4      | 1.37   | 1.49   | 1.61 | 2.19  | 0.37 |
| 5      | 1.54   | 1.83   | 2.15 | 3.54  | 0.92 |
| now    | 1.5    | 3      | 4    | 6     | -    |

The fitted values predict the results better than the
current ones, even when those are scaled and given a value
for the move: 0.370 against 0.405 bits per position, over
all tables. With one piece each, averaged over who has the
move, a knight scores 0.66 against a pawn, so a knight is
worth more than a pawn in these endgames.

Two cautions. Table positions are every legal placement,
not positions from play, so pieces are often hanging; that
pulls values together and makes the move worth a lot. And
when either of two pieces wins outright, the results cannot
say which is worth more, so the values bunch up when there
are few pieces. The 5-piece tables, with the most balanced
material, say the most.

2026-12-09: `self-play` written. The 10,000-game trace
was stopped after 553 games (`traces/selfplay-1.txt`,
not committed) to make the evaluation weights belong to
each player (`evals/original.toml` holds the current
ones). `tune --traces` fits the first 5-piece position of
each game. In the 553 games, 254 reach 5 pieces. Their
game results match their table values in 184; the other
70 are all table wins or losses drawn by the move-40
rule, as they should be.

2026-12-09: 100 more games with the original weights
(`traces/og-100.txt`) took under 6 minutes on 24
threads. In all 653 games White opens `d2-d3`, and Black
scores better: White's score is 0.43 to 0.44. Fitting
the first position with N pieces of each game, in pawns:

| pieces | positions | knight | bishop | rook | queen |
|--------|-----------|--------|--------|------|-------|
| 5      | 306       | 1.56   | 1.55   | 1.81 | 2.74  |
| 6      | 333       | 1.98   | 2.08   | 1.97 | 3.60  |
| 8      | 457       | 2.40   | 2.31   | 2.29 | 5.04  |
| 10     | 580       | 2.74   | 2.41   | 2.29 | 5.27  |
| 12     | 631       | 2.68   | 2.04   | 1.58 | 4.14  |

The minor pieces and the rook come out about equal, and
the queen near 4 to 5 pawns. The fits beat the current
values at every count, by 0.03 to 0.05 bits a position.
But the first position with N pieces comes just after a
capture, often mid-exchange, which likely inflates the
value of the move (0.7 to 0.8 pawns); each fit rests on
a few hundred positions; and the games were played by an
engine using the current values.
