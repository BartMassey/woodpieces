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

To run all 400 starts with exact mobility, with and
without SEE, on both board implementations, run these
commands from the project root.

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

## Transposition table size

We timed deterministic MTD(f) with the previous score on a
Ryzen 9 3900X. The engine used release bitboards, no
selective pruning and no disk tables. Experimental weights
were 1, 2.5, 3, 3.25 and 6.5 for material, 0.1 for
mobility and 1 for SEE. Pawn and mobility weights started
at 0.85 and 0.05, reaching full value at 12 pieces.
Up to 12 searches ran concurrently. The table has 24 bytes
per slot.

For each recorded game we replayed three successive turns
of one player with the table retained between turns. The
first turn was at ply 4, 7, 10, 13, 16, 19, 22 or 25.
There were 24 games at depth 11 and 16 other games at
depth 12. Table sizes ran in shuffled order. Each run
started with an empty table. Search time excludes table
allocation.

The opening sample used 12 positions from the frontier
of an experimental opening book, with a fresh table for
each position. Each column gives the sum of search times
divided by the total with the default 2^22 entries on
the same positions. Smaller ratios are faster.

Here lg is the exponent in `--ttable`. A dash marks an
untested combination. The last two rows use a second run
of the default for comparison at depths 11–13. Both
default runs visited identical node counts.

| lg | MiB | Game 11 | Game 12 | Book 13 | Book 14 |
|---:|---:|---:|---:|---:|---:|
| 16 | 1.5 | 7.12 | — | — | — |
| 18 | 6 | 3.02 | — | — | — |
| 20 | 24 | 1.10 | — | — | — |
| 21 | 48 | 0.99 | 1.06 | — | — |
| 22 | 96 | 1.00 | 1.00 | 1.00 | 1.00 |
| 23 | 192 | 1.00 | 1.03 | 0.97 | — |
| 24 | 384 | 1.03 | 1.07 | 0.83 | 0.84 |
| 25 | 768 | 1.05 | 1.12 | 0.81 | — |
| 26 | 1536 | 1.09 | 1.19 | 0.79 | 0.79 |
| 27 | 3072 | 1.08 | 1.22 | 0.80 | 0.80 |

The default took the least total time at depth 12. The
larger tables searched more nodes on these recorded turns.
Table scores affect move ordering as well as cutoffs, so
a larger table can change which branches are searched.

At depth 14 the mean search times for 96, 384, 1536 and
3072 MiB were 60.3, 50.8, 47.8 and 48.5 seconds. Median
allocation times were 0.04, 0.18, 0.69 and 1.38 seconds.
Both largest sizes beat the default on 9 of 12 positions.
These small samples differ in how the table is reused and
which positions were searched. They cannot establish a
general depth at which to switch sizes.

### Search driver check

With 96 MiB and a fresh table per opening position, direct
alpha-beta took 3.05 seconds across 36 depth-8 searches.
MTD(f) with iterative deepening took 1.84 seconds. At
depth 12 on the first 12 of those positions the totals
were 136.65 and 63.19 seconds respectively. This compares
both the windowing and the iterative search.

All scores agreed across drivers and table sizes at each
depth. When moves differed, searching both continuations
separately confirmed that they tied.

### Bloom filter experiment

We tried a 256 KiB Bloom filter per table and dropped it.
The low 15 bits of the key selected a 64-bit word. Three
groups of six high bits selected bits within the word.
Replacement left the bits set. A positive still required
a full key comparison.

On the Ryzen 9 3900X, each core has a unified 512 KiB L2.
Three cores share each 16 MiB L3. We pinned four workers
to CPUs 0, 3, 6 and 9, one per L3. Each worker compared
both builds in shuffled order, excluding allocation.
The table size experiment above supplied the positions
and search settings. The games used three consecutive
turns per player and the book used one fresh table per
position.

| Search | Positions | Table | Time change | Skipped | FP |
|---|---:|---:|---:|---:|---:|
| Game 11 | 36 | 96 MiB | −0.93% | 23.8% | 60.9% |
| Game 12 | 24 | 96 MiB | +0.05% | 9.8% | 84.3% |
| Book 13 | 12 | 1.5 GiB | −0.62% | 11.2% | 83.3% |

Time change compares total search times. All moves, scores
and node counts matched. A separate instrumented run
checked each probe, including move ordering. Skipped is
the share of all probes that avoided a table read. FP is
the share of absent keys that passed the filter.

At depth 12 the share skipped fell from 23.8% to 2.7%
to 0.3% over three turns. Only 8.3% of absent probes were
for previously evicted keys. Most false positives came
from other keys setting the same bits. Even with one
worker per L3, the changes in search time were under 1%.
The filter saturated too quickly to justify the extra
code. We kept the direct lookup and full key check.
