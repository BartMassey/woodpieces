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
The soft deadline controls whether to start another depth.
An iteration in progress can use the full hard limit of
1.5 times the target, capped at 95% of the remaining clock.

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
