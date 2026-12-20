This directory contains tests written in Bourne Shell. As
such, it is not integrated with Cargo, because I don't know
how. The debug version of Wooden Pieces must be built with
Cargo in the usual way before running the tests.

Currently, just "sh genmoves-test.sh" is supported. It will
print differences between the output of the Wooden Pieces
move generator and the output of an older Minichess program
I wrote in Java. There are 100 random positions resulting
from search in a depth-8 negamax-ab self-game, and a few
handcrafted positions.

## Search regression tests

The normal Rust tests compare fixed-depth and iterative
searches with unpruned negamax on selected positions.
They check that the chosen move attains the optimum even
when several moves tie. Each driver runs without a table,
with an empty table, and with a table populated by searches
at different depths.

To run all 400 starts with estimated and exact mobility
on both board implementations, use these commands from the
project root.

    cargo test --release --bin woodpieces all_search_starts \
        -- --ignored
    cargo test --release --bin woodpieces --features pieceboard \
        all_search_starts -- --ignored

## Time management

All MTD(f) probes at a depth count toward one iteration.
Unless the result is proven sooner, timed search finishes
four plies even if the budget is zero. After that, the soft
deadline controls whether to start another depth. A managed
search in progress can use up to 1.5 times the target,
capped at the time left after reserving the greater of
100 ms and 5% of the remaining clock.

### Estimating turns that need search

In 1,200 games with five minutes per side and five-piece
tables, 45,899 of the 74,169 played plies took at least one
second. At each such ply, count those expensive turns left
for the mover, including this one. The remaining turns
through move 40 overestimate that count, since the search
can prove the outcome long before the game ends.

Let T be the mover's turns through move 40 and N the
number of pieces including kings. A least squares fit
using T, N and their product gave

    0.31 + 0.061 T + 0.016 N + 0.0271 T N

Use the simpler estimate T (N + 3) / 36. Round up and
count at least 12 pieces to leave time for unexpectedly
long endgames. The floor kept every simulated expensive
turn's target above one second on the validation games.

The split used each machine's schedule index modulo five.
Groups 0–2 trained the model, 3 selected the formula and
4 tested it. On the 8,962 expensive turns in 239 test
games, mean absolute error fell from 12.59 turns to 4.67.
For a rough clock simulation, preserve cheap move times
and scale expensive moves by the ratio of new to old
targets, keeping the usual hard limit. Mean time used per
side rose from 156 to 223 seconds in simulation. Real
searches can change depth, move choice and game length.

### Clock matches

The short matches used four seconds per side, managed
clocks, five-piece tables and 12 games at once. Each pair
played both colors. We used the experimental pawn and
mobility taper with piece values 100, 250, 300, 325 and
650, mobility 10 and full SEE throughout. The opening
pawn and mobility weights were 85 and 5 at 20 pieces,
interpolated to their usual values at 12 pieces.

We shuffled `starts-1.txt` with Python's Random(20261220).
On the first 144 starts, the new turn estimate, reserve
and four-ply minimum together scored 84 wins, 143 draws
and 61 losses against the original clock. Average time
used rose from 2.32 to 3.18 seconds per side. Neither
player lost on time.

On the next 160 starts, we compared three versions of the
clock. The neutral version ignored the score. The step
version increased the target by 75% at or below −300 cp
and reduced it by 15% at or above +300 cp. The linear
version interpolated from zero adjustment at equality
to the same endpoints.

| Match | W | D | L | Score | 95% interval |
|---|---:|---:|---:|---:|---:|
| Step vs linear | 85 | 159 | 76 | 51.4% | 49.1–53.7% |
| Step vs neutral | 73 | 170 | 77 | 49.4% | 47.1–51.6% |
| Linear vs neutral | 76 | 171 | 73 | 50.5% | 48.2–52.7% |

Intervals use the standard error of the 160 pair scores
per match. Linear lost once on time against step. None
of the differences clearly establishes a strength gain.
We kept the neutral clock. It adjusts for the number of
pieces and turns left and ignores the evaluation score.

### Estimating the next depth

Let A and B be the node counts in the last iteration and
the iteration before that. Assuming threefold growth, the
forecasts from those two depths are 3A and 9B. Take their
geometric mean, sqrt(27AB), starting at depth six. Use 3A
for earlier depths. Estimate the time from the node rate
of the last complete iteration.

The calibration used release bitboards, deterministic
ordering, MTD(f) with the previous score, evals/see.toml,
a fresh table of 2^18 slots and no disk tables. Search
to depth ten or a proven result. Log the cumulative nodes
at each completed depth.

The sample included the 400 starts in starts-1.txt and
564 distinct later lines from the local match7 trace,
at plies 18, 28 and 40 where play continued. Group by the
zero-based opening index modulo five. Groups 0–2 were used
for calibration, 3 for model selection and 4 for testing.

On 940 held-out iterations at depths 6–10, the geometric
mean was within a factor of 1.5 of the actual count 75.7%
of the time. The estimate A sqrt(A/C), where C is the
count two depths before A, achieved 68.1%. Simply using
3A achieved 67.6%.

We also tried estimating the probability of finishing
at the soft deadline. Over three runs of 196 held-out
positions with a 500 ms target, this saved 8.5 ms per
move and cost 0.027 ply on average. We kept the simpler
policy of always allowing the extra time.

These measurements are specific to the evaluator, move
ordering, transposition table and search used here. Recheck
them after substantial changes to those components.
