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

4. **Matches and tuning by play.** Each searching player
   owns its evaluation weights, read from a TOML file
   (`woodpieces --eval`). `self-play --schedule` plays a
   list of games, each naming White's and Black's weights,
   and records them in the trace.

   Single games between nearly equal players say little:
   resolving 20 Elo takes about 1,200 games, and playing
   White is worth tens of Elo here, so every pairing plays
   both colors. Results are analyzed by Bradley-Terry fits,
   White's score modeled as the logistic function of a
   White advantage plus the difference in strengths:
   `tune --players` gives each weights file a strength.

   Tuning follows Coulom's CLOP: strength is modeled as a
   quadratic function of the piece values, fitted to every
   game so far (`tune --clop`). Each step moves the center
   to the values that maximize the predicted gain less one
   standard error, so that it moves only as far as the
   games justify, then samples players around it, each
   playing a pair of games against the center
   (`testing/clop.sh`). Every game also feeds the position
   fits of steps 2 and 3.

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

2026-12-09: Restricting the fit to quiet positions, where
the side on move has no capture or promotion, brings the
value of the move from 0.7 to about 0 pawns. Fitting every
quiet position with 6 to 12 pieces in the 653 games, each
game weighted once, gives `evals/fit-1.toml`: knight 2.73,
bishop 3.31, rook 3.22, queen 6.98, with bootstrap
standard deviations of 0.36, 0.44, 0.47 and 0.99. With
`fit-1`, White's first move varies (6 different ones in
100 games); Black still scores about 0.56.

2026-12-09: A paired match of `fit-1` against the original
weights, 200 pairs with colors swapped
(`traces/match1/`), took 20 minutes at 1.5 seconds a
move. `fit-1` scored 171 wins, 118 draws and 111 losses:
0.575 ± 0.020, or +53 Elo (95% interval +24 to +81). The
pair results were 0, ½, 1, 1½ and 2 points in 10, 43, 63,
45 and 39 pairs. Playing White was worth -20 ± 18 Elo in
this match: `fit-1` scored 0.55 as White and 0.60 as
Black.

2026-12-09: 25 steps of the CLOP-like search
(`testing/clop.sh`, `traces/clop/`), 24 players of 2
games each a step, 1,200 games in all, starting from
`fit-1` with spreads of twice its bootstrap deviations.
The center ended at knight 3.77, bishop 4.29, rook 4.92,
queen 9.65 (`traces/clop/g024-center.toml`), estimated by
the model at +57 ± 36 Elo over `fit-1`; the estimate is
likely optimistic, since the same model chose where to
sample. Every piece rose about 1.4 times against the
pawn, and the model's peak lies at the edge of the
searched box. With few games the quadratic model overfit
and twice threw the center far away (steps 1 and 8, and
again at 12); a trust region, limiting each move of the
center to one spread, now prevents that. Over the run,
playing White went from 0.46 to 0.49 to 0.49 in the
three thirds; over all 1,600 games, -12 ± 9 Elo.

2026-12-09: `tune --pawn-ranks` fits a value for each pawn
rank, counted from the pawn's own side, against the flat
pawn, on quiet positions of all 2,353 games:

| pieces | pawn 2 | pawn 3 | pawn 4 | pawn 5 | gain, bits |
|--------|--------|--------|--------|--------|------------|
| 6–12   | 0.68   | 1.05   | 1.24   | 1.50   | 8.8 ± 2.9  |
| 13–20  | 0.84   | 0.79   | 1.20   | 1.30   | 1.1 ± 1.1  |

Advanced pawns are worth more, modestly; the rank-5 value
is likely understated, since in a quiet position the side
on move cannot promote. The flat piece values rise in the
opening (13–20 pieces: knight 3.13, bishop 3.80, rook
3.98, queen 8.65, against 2.65, 3.31, 3.27, 7.03 with 6–12
pieces), the same direction as the tournament values:
being a pawn down early costs little. A phase-dependent
(tapered) evaluation may reconcile the two.

2026-12-09: Advanced pawns now get a bonus, 1 pawn by
default (`[pawns] advanced`). `tune --mobility` adds each
side's number of legal moves to the flat fit. With 6 to
12 pieces, a legal move of difference is worth 0.11 ± 0.02
pawns, improving the fit by 12.5 ± 3.1 bits; the two
sides' moves weigh the same (+0.12 and -0.11), and the
piece values fall by about a fifth (knight 2.27, bishop
2.59, rook 2.62, queen 5.88), mobility having carried part
of their value. With 13 to 20 pieces, mobility predicts
nothing (-0.02 ± 0.02). The evaluator now adds mobility at
the leaves of the search (`[mobility] moves`, 0.1 by
default), at the cost of two move generations a leaf.

2026-12-09: Mobility at 1.5 seconds a move lost to the
same evaluator without it (`traces/match2/`, 100 pairs):
0.405 ± 0.027, -67 Elo. Its two move generations a leaf
make the search about five times slower. At a fixed depth
of 6 (`traces/match3/`, 400 pairs each against
`evals/fit-1-adv.toml`), mobility (`evals/mob-1.toml`)
scored 0.716 ± 0.009, +160 Elo (95% interval +145 to
+176), winning 355 games and losing 10, while its piece
values alone (`evals/mob-1-pieces.toml`) scored 0.511 ±
0.009, +8 Elo: mobility is the whole effect. The 1,600
depth-6 games took 3.5 minutes; 64% were drawn.

2026-12-09: The search now estimates mobility at a leaf
from the moves generated at its parent and grandparent,
free at the leaf (`[mobility] exact = true` counts
instead). Searching 40 positions to depth 6, the estimate
runs as many nodes a second as no mobility at all, but
searches 22% more nodes, ties between leaves being
rarer; exact counting runs at 43% of the speed.

Matches at a fixed depth turned out to be nearly
deterministic: from the initial position, engines with
mobility repeat a handful of games, so `traces/match3/`
and `traces/match4/` overstate their precision and are
superseded. `tune --positions` now draws starting
positions, one each from distinct timed games, 4 to 24
plies deep, quiet, with equal material; `testing/starts-1.txt`
holds 400 of them, and `testing/pairs.sh` schedules a pair
of games, one with each color, from each. From those
positions at depth 6 (`traces/match5/`, 400 pairs each, all
1,600 games distinct), estimated mobility beat
`fit-1-adv` by +108 Elo (95% interval +91 to +124) and
lost to exact mobility by -27 (-42 to -12); fitted
together, exact is +135 ± 18 over `fit-1-adv`, estimated
+108 ± 13. Playing White was worth -7 ± 9 Elo from these
positions: much of Black's edge came from the opening. At
1.5 seconds a move (`traces/match6/`, 100 positions),
estimated mobility beat `fit-1-adv` by +81 Elo (+47 to
+117), where exact mobility had lost by 67.

2026-12-09: The search now orders moves with
transposition table entries first, then captures and
promotions, then the rest; before, only table entries
were ordered, and only at depth 2 or more. Searching the
40 positions to depth 6 with `evals/mob-1.toml`, nodes fell
from 12.05 M to 3.22 M and time from 1.83 s to 0.92 s,
for the same search values.

Late move pruning (`[search] late_moves`, `late_depth`,
off by default) skips the non-captures beyond
`late_moves` per ply of remaining depth, at most
`late_depth` plies from the leaves, unless every move
searched so far loses, since then the skipped move might
be the one that saves the king. With 3 and 3, depth 6
took 1.10 M nodes and 0.63 s, and settings from 2 to 4
and depths 2 and 3 ranged from 0.76 M nodes and 0.53 s to
1.63 M and 0.78 s. Each ply of depth costs about 3.3
times the last, so pruning's 1.5 times is about 0.4 ply.
At 1.5 seconds a move (`traces/match7/`, 100 positions,
both sides with the new ordering), `evals/mob-1-lmp.toml`
scored 0.490 ± 0.026 against `evals/mob-1.toml`: -7 Elo
(-42 to +28), no measurable effect.

Timing with the default transposition table (2^22
entries, 168 MB) adds about 0.1 s a process, as the
table's pages are zeroed on first touch, which swamped
these small searches; the times above use `--ttable 18`.
Earlier per-position times in this plan, such as exact
mobility's 43% speed, include that overhead and
understate the differences. A game pays it only once.

2026-12-19: Keep estimated mobility as the default and
select exact counting with `exact = true` in `[mobility]`.
With bitboards at 8e7511e, exact counting took 32% to 44%
longer at depths 6 through 9 on `testing/starts-1.txt`
with the two `mob-1` weights files and `--ttable 18`.
At 100 ms per position, iterative deepening completed
7.31 plies on average with exact mobility and 7.61 with
estimates.

Match 5 gave exact mobility a 27 Elo advantage at depth 6.
To see whether it pays for its cost with bitboards, run a
timed match from the same suite with colors swapped. Give
one player `exact = true` and the other `exact = false`.

2026-12-19. Use `evals/see.toml` to add static exchange
evaluation to `mob-1`. Credit the side to move with the
full gain of its best exchange. The opponent may have a
threat, but the mover can often save the threatened piece.
Fitting the two gains separately on matches 1 through 4
gave weights of +0.81 and −0.06. Dropping the opponent's
term also saves a second scan of the board at every leaf.

At 100 ms per move with the five-piece tables, one-sided
SEE at weight 0.8 scored 66% against `mob-1` and 50.875%
against weight 1.0. Each match used the same 200 starts
with colors swapped. The latter difference was +6 Elo
with a paired 95% interval of −13 to +25. We chose 1.0
for simplicity. These matches used no search extensions.
