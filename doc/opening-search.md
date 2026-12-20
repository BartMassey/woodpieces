# Opening experiments

The standalone `build-book` binary builds a graph of MiniChess
openings. The playing engine has no dependency on `src/book/`.

## Building a book

Choose a new output directory. For a quick test from the
project root, use small tables and shallow searches.

    cargo run --release --bin build-book -- \
        --depth 4 --rounds 2 --threads 4 --ttable 15 \
        --eval evals/book.toml book-results

The defaults are depth 14, 16 expansions per first move and
12 workers. Each worker keeps one private transposition table
across jobs for both colors. The default `--ttable 26` gives
2^26 slots per worker, 1.5 GiB each or 18 GiB total. Use
`--ttable 22` for 96 MiB per worker or 0 to disable tables.
Omitting `--eval` uses the engine defaults. The rounded
weights with the opening taper are in `evals/book.toml`.

### Scheduling searches

The coordinator queues all 49 replies to the seven first
moves. It derives the first moves' scores and the starting
score from those replies, saving eight searches. This counts
as the first round for each opening. Rounds limit the work
per opening. They impose no wall-clock limit.

Each worker runs depth-limited MTD(f) with deterministic move
ordering and late move pruning off. All jobs use the same
depth. The builder uses no disk endgame tables.

The coordinator owns the graph. It expands one position at
a time per opening, keeping every legal move. It schedules
each new nonterminal child once, matching transpositions by
board, side to move and move number. A shared child can finish
several expansions at once.

Until all children have scores the old leaf score stands.
Then the coordinator updates all parents in descending ply
order, maximizing for White and minimizing for Black. It
chooses the next leaf for that opening using relative
conspiracy costs. An opening can finish early if settled or
if neither target is reachable. Openings progress independently.
When lines transpose, the order in which searches finish
can affect later expansion choices.

### Checkpoints and reports

The coordinator appends each expansion start and completed
search to `checkpoint.tsv`. To resume an interrupted test or
extend the example to four rounds, run

    cargo run --release --bin build-book -- \
        --resume --depth 4 --rounds 4 --threads 2 --ttable 15 \
        --eval evals/book.toml book-results

Use the same depth and evaluation. Worker count and table
size can change. Only one builder can hold the checkpoint
lock. Replay restores the graph, discards an incomplete last
record and queues outstanding searches again. Worker tables
start cold. A completed build writes two reports.

* `relative-book.tsv` lists each position, initial and
  backed-up scores, and moves with child IDs. Node zero is
  the start. The eight unsearched initial scores are blank.
* `relative-replies.tsv` gives initial and backed-up scores
  for each of the 49 opening and reply pairs.

Scores are signed centipawns for White. W, B and D denote
settled results. A zero estimate is still open.

### One more expansion at the edge of the book

To check decisions that still rely entirely on direct search
scores, copy the checkpoint to a new directory first.

    mkdir book-extended
    cp book-results/checkpoint.tsv book-extended/
    cargo run --release --bin build-book -- \
        --resume --extend-best --depth 4 --threads 4 \
        --ttable 15 --eval evals/book.toml book-extended

This takes one fixed sample. For each unsettled position
whose children are all leaves, the builder expands every
tied best continuation, including every legal reply. It
shares transpositions and finishes any expansions already
in flight. The sample stays fixed even if scores change.
All seven openings must have their initial replies scored.

The copied checkpoint records the start of the extension.
Repeat the same command to resume it or regenerate reports.
Use the original checkpoint for ordinary rounds.

For the full graph schema, lookup rules, depth calculation
and uncertainty trials, see the [book format][format].

[format]: opening-book-format.md

## Comparing the two policies

Passing both `--verify` and `--reference` selects the original
serial comparison. This mode takes no `--threads` or `--resume`.

    cargo run --release --bin build-book -- \
        --depth 4 --rounds 32 --verify 6 --reference 8 \
        --eval evals/book.toml book-comparison

Each policy builds its graph at discovery depth. Then the
builder freezes that graph, searches every unsettled frontier
position at verification depth and backs up the new scores.
Independent searches after all 49 replies provide a common
reference. These searches never influence expansion choices.
Each pass starts with a fresh table.

Each policy gets its own `*-book.tsv` and `*-replies.tsv`.
Both report discovery and verification scores. The replies
file also gives the independent reference.

### Conspiracy costs

The absolute policy uses the nearest strictly higher and
lower marks from −100, −50, 0, +50 and +100 centipawns.
Outside the band it challenges only toward the band.
The relative policy asks for a 50-centipawn change in
either direction from the opening's current minimax value.

Keep the chosen target fixed throughout a descent. A
frontier score already satisfying it costs zero. Otherwise
charge one unit per 50 centipawns of distance, rounded up.
A settled result cannot change.

For an upward target White needs only one move, so take the
minimum cost. Black must allow it after every reply, so sum
the costs. Reverse the roles for a downward target. When
all children must change, start with the cheapest one still
needing work. Break move ties in algebraic order.

A sum can count a shared descendant twice. Costs are only
priorities. A forced win needs a winning continuation, and
a loss or draw backed up in the book needs all alternatives
settled. The builder treats an engine draw conservatively
as an estimate because it can tie a heuristic zero.

## First comparison

The experiment used rounded piece values with the opening
taper enabled. See `evals/book.toml`.

The original comparison used direct alpha-beta with 2^16
entries per color. To repeat the largest comparison with
the current search defaults, run

    cargo run --release --bin build-book -- \
        --depth 4 --rounds 128 --verify 6 --reference 10 \
        --eval evals/book.toml book-128

Depths were 4 for discovery, 6 for verification and 10
for the independent reference. The numbers below are mean
absolute differences in centipawns over the 49 replies.
A round adds seven expansions. One round is the uniform
baseline with no selective expansion.

| Rounds | Absolute 4 | Relative 4 | Absolute 6 | Relative 6 |
|---:|---:|---:|---:|---:|
| 1 | 11.80 | 11.80 | 9.49 | 9.49 |
| 16 | 14.33 | 13.86 | 7.04 | 6.92 |
| 64 | 13.53 | 13.02 | 6.61 | 6.67 |
| 128 | 12.45 | 11.71 | 6.18 | 6.27 |

The largest books shared 719 of 896 expanded positions
excluding the initial position. Absolute reached 9 plies
and recorded 7,572 positions. Relative reached 14 plies
and recorded 7,547. Verification changed the set of best
replies completely for three openings under absolute and
two under relative. These are overlapping samples of one
opening graph, with equal expansion counts and slightly
different search costs. The reference is a deeper estimate.
Neither policy clearly wins.

The largest books also caution against discarding moves at
a one-pawn cutoff. Of 2,495 absolute and 2,507 relative
frontier estimates outside that band, 122 and 100 returned
inside it (including the boundary) on verification.

## First lines to investigate

The following scores are for White after Black's best
reply in each analysis, in centipawns. The book columns
use 128 rounds and verification. The last column gives
all Black replies tied for best at reference depth.

| White | Absolute | Relative | Reference | Black |
|---|---:|---:|---:|---|
| a2-a3 | +6 | +7 | +6 | any pawn |
| b1-a3 | −12 | −18 | −18 | b5-b4 |
| b1-c3 | −15 | −18 | −18 | b5-b4, d5-d4 |
| b2-b3 | 0 | 0 | 0 | c5-c4 |
| c2-c3 | +6 | +6 | 0 | e5-e4 |
| d2-d3 | +10 | +8 | +6 | e5-e4 |
| e2-e3 | 0 | 0 | +5 | b5-b4, c5-c4 |

**The knight retreat.** After either knight opening,
`b5-b4` attacks the knight. Both retreats to b1 reach
the same position. An independent depth-10 analysis
of White's alternatives scored both retreats at −18.
After `b1-a3`, the next choice was `c2-c3` at −161.
After `b1-c3`, the next choices were `a1-b1`, `b2-b3`
and `d2-d3`, all at −173.

**The e-pawn reply.** Both verified books favored
`a5-a4` against `d2-d3`. The reference scored that
reply at +18 for White and `e5-e4` at +6. They also
missed `e5-e4` against `c2-c3`. These disagreements
are candidates for further investigation.

## Depth-14 extension and confidence check

The first hour yielded 104 interior positions. At 63 of
these, every move led straight to a depth-14 leaf. We froze
that cohort and extended all 81 best moves, including ties.
They led to 79 distinct positions. We also finished the one
pending expansion from the original checkpoint. The extended
book has 1,627 positions, including 184 interior positions.

For each of the 63 decisions, compare the original move and
the updated recommendation against a fresh depth-16 MTD(f)
search. Both used the same engine and rounded weights. For
each recommended move we had every legal reply scored at
depth 14, so we could compute its depth-16 value from those
original scores. The reference searches did not change the
book. Loss measures the shortfall from the best score, so an
equally good move costs zero.

| Recommendation | Optimal | Loss >10 cp | Mean | Max |
|---|---:|---:|---:|---:|
| Original | 45/63 | 4 | 2.16 | 40 |
| Extended | 50/63 | 2 | 1.02 | 16 |

All the improvement came from the 15 positions with tied
leaders. Their total loss fell from 77 to 5 cp. After
`a2-a3 a5-a4 d2-d3`, for example, Black had three tied
moves. Algebraic order picked `b6-a5`. Expanding the ties
found `d5-d4`, worth 40 cp more to Black at depth 16.

| Extended uncertainty | Optimal | Loss >10 cp | Mean |
|---|---:|---:|---:|
| 0–10 cp | 35/43 | 0 | 0.67 |
| Over 10 cp | 15/20 | 2 | 1.75 |

The 10 cp cutoff caught both larger losses in this sample.
There were too few such losses to establish a reliable
cutoff. Four of the 26 moves with zero sensitivity still
lost value at depth 16.

On these 63 positions the sensitivity was exactly the gap
between 20 cp and the lead over the runner-up, floored at
zero. The graph calculation differs from that shortcut at
13 other interior positions, including the start. The
experiment leaves its additional value there untested.
Treat the field as a measure of sensitivity for a book
consumer to use alongside depth. It does not specify a
probability or a mandatory rule for leaving book.
