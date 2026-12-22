# Building an opening book during search

The first pilot used D8. D10 is the proposed next scale.
A depth of eight means eight moves by individual players.

## D8 pilot

Run from the repository root with a fresh output directory.

    cargo build --release --bin build-book
    target/release/build-book --graph --depth 8 --rounds 96 pilot

Omit `--rounds` for just the seed. Here a round means
one decision anywhere in the book. First cover the start
and the seven positions after White's first move.
Then choose a frontier position by the path cost in
[the scheduler trial](#d8-scheduler-trial).
Stop before expanding a position at ply 16.

At each decision run D8. Reuse exact D7 scores after
each move. Run separate D7 searches for the rest, even
when a bound already excludes a move. Check that the
best score matches the D8 search before backing up
the book. Reuse the existing TSV exporter. First moves
now have initial scores too. The frontier depth is seven.
The usual sensitivity tests have no D8 calibration yet.

The raw search graph lives in memory for one run.
There is no checkpoint or memory limit in this pilot.
`seed.tsv` and `grown.tsv` count positions and edges
by ply. Bound counts use the deepest observation.
`expansions.tsv` traces the choices and search work.
The log breaks root ties by move text. The exported
book uses sensitivity to break ties.

### Original discrepancy scheduler

The seed matched the control at every iteration. D8
took 72,419 search nodes and kept 14,972 positions.
Median search time over nine pairs rose from 26.3 ms
to 37.5 ms with recording. Only one first move had
an exact score at the final horizon.

At 96 decisions the graph held 9,359,130 positions
and 12,276,170 edges. Of 1,057 alternatives, 176 had
exact scores after the local D8 search. The 881 extra
searches cost 73% of all search nodes. For 217 of those
moves the bound already showed a loss above 5 cp.

Every one of the 88 discretionary expansions cost zero.
As long as a current best line reaches an eligible leaf,
every move along that path costs zero. Changing the
discrepancy penalty alone cannot bring in sidelines.

### Coverage from the same searches

The repeat run took 61 seconds and peaked at 4.77 GiB.
It reproduced the book and expansion log byte for byte.
The 1,009 book positions include 96 recommendations.

The separate `choices.tsv` gives the deepest direct
choice we could establish at each reachable position.
Require a complete move list, an exact score and a move
with that score. At the same horizon the child bounds
must also prove that no rival does better. This test
does no extra searching. It uses graph IDs local to
this file. An absent target row ends the line.

We replayed the same 58 IMCS and 60 self-play prefixes
used for the preload experiment. The last two columns
give mean consecutive plies with a recommendation,
whether or not the recorded player chose that move.

| Source | Decisions | IMCS | Self-play |
|---|---:|---:|---:|
| Pilot book | 96 | 2.45 | 2.57 |
| Direct D7 or deeper | 1,003 | 3.69 | 3.80 |
| Direct D6 or deeper | 2,429 | 4.17 | 4.23 |
| Earlier D14 book | 184 | 3.45 | 3.40 |

The earlier book had a different budget and evaluation.
These figures measure coverage only. The trial below
checks a sample of extra choices against D8.
Prefer backed-up recommendations at book positions.

## D8 scheduler trial

The current pilot keeps the first eight decisions fixed.
After that it minimizes the following cost.

    sum of move losses + 8 × ply − 8 if the move changed

Here loss means the difference in cp from the mover's best
backed-up choice at each step. Use the cheapest actual path
to a transposition. At the frontier, subtract eight once if
the two most recent exact horizons (D6 and D7 here) have
different best moves. A missing move earns no bonus.
This affects expansion order only. Run the command above
with `--rounds 109` to reproduce the tuned sample.

### Predicting useful searches

Take the D7 move and measure its loss against the best
D8 move. Score both at D8. A switch between tied moves
costs zero. Count a loss of at least 10 cp as a correction.
D8 is a reference for this test. It can itself be wrong.

We split 1,200 five-minute games into two groups of 600.
We sampled distinct prefixes at plies 2–8 from the first
group and collapsed transpositions. We also checked the
earlier pilot positions, excluding overlaps. We used
positions that completed all eight iterations.

| Sample | Positions | D6–7 changed | Unchanged |
|---|---:|---:|---:|
| Game prefixes | 1,028 | 29.1% | 8.2% |
| Other pilot positions | 854 | 33.3% | 6.8% |

The percentages are correction rates. Score swings predicted
further score swings better than they predicted corrections.
On the game sample, splitting by the median D6–7 score
swing gave rates of 15.7% and 15.3%. Captures, exchange
gains, absolute evaluation and static score disagreement
gave little reason to spend more on tactical positions.
D7 node count predicted D8 work well (Spearman 0.93).
This measures one search. Filling all alternatives accounts
for most of the work of expanding a position.

### Comparing schedules

We screened 16 policies at about 40 million search nodes.
Trials included a 20 cp charge for losses above 5 cp,
charges of 4 to 12 cp per ply, bonuses for score swings
and move changes, and weighting each path by the product
of normalized move weights exp(−loss / temperature).
For the latter we added the weights of transposing paths.
Temperatures were 5, 10 and 20 cp.

Five finalists completed the first expansion crossing
90 million nodes (90.09–90.59 million). The table gives
mean consecutive plies in the exported book, with separate
columns for the 58 IMCS games, 600 reserved games and
553 older games beginning d2–d3. Scheduled starts in the
five-minute games heavily influence these results. Splitting
by game still leaves many common opening positions.

| Policy | IMCS | Reserved | Older | Jobs | Fixes |
|---|---:|---:|---:|---:|---:|
| Original discrepancy | 2.45 | 2.65 | 2.90 | 95 | 13 |
| 8 per ply | 3.29 | 3.35 | 3.45 | 114 | 18 |
| 8 per ply, 8 for change | 3.28 | 3.39 | 3.48 | 109 | 19 |
| 4 per ply, 8 for change | 3.14 | 3.17 | 3.08 | 104 | 21 |
| 8 and 8, plus cost | 3.34 | 3.46 | 3.42 | 119 | 19 |

Jobs count expanded positions. Fixes count corrections
after the first eight jobs, comparing the graph's earlier
move with the direct D8 best before backup. They measure
discoveries, not necessarily the final choice in the book.
The cost variant added 8 × ln(legal moves / 10). Its small
advantage varied by sample. We kept the simpler 8 and 8
rule. Most of the gain came from charging for path length.
The longest line shrank from 11 plies to 6.

For the next D8 trial, aim for at least 20 well-distributed
lines reaching 8–12 plies along good continuations. Favor
broad coverage through the first four plies. Beyond that,
track how many distinct lines reach each depth and where
they diverge. Report transpositions so several move orders
leading to one continuation are easy to spot.

### Where to spend the next search

With the tuned schedule the IMCS average rises to 4.34
plies if we also use D7 choices, and 4.78 with D6.
On the reserved games the corresponding figures are
4.50 and 4.90. On distinct positions reached in those
games, 29 of 227 extra D7 choices lost at least 10 cp
against D8. For the extra D6 choices it was 30 of 134.
These choices remain separate from the published book.

Check disputed interior decisions too. After d2–d3,
the book favors e5–e4 at +2 over b5–b4 at +11 for White.
With a fresh D8 search from the parent, those moves score
+23 and +9. With D8 searches from each child, they score
+7 and +1. Both uniform comparisons favor b5–b4. This
is a good case for spending some budget on rechecking
close alternatives before publishing a mixed-depth choice.

## Two jobs for a book

1. Save time on the moves people and programs actually
   play. A useful book should cover several plausible
   replies and follow good lines well into the game.
2. Teach us something a player would miss at the board.
   Look for a move that seems ordinary at first and wins
   material much later, or a natural move with a hidden
   refutation. Check both gains and losses.

Measure the two jobs separately. A common quiet line can
save a great deal of time without yielding a surprise.
An unusual defense may overturn a whole opening.

### What we learned from preloading a table

We replayed 58 IMCS and 60 self-play histories. A D10
player started each line with a full-window alpha-beta
search of the initial position already in its table.
It could use deeper bounds at the same game clock. The
controls started empty. Both kept their writes. These
measurements predate exact mobility as the default.

| Nodes saved over plies 3–8 | IMCS | Self-play |
|---|---:|---:|
| D16 in 1.5 GiB | 3.0% | 7.0% |
| D14 in 24 GiB | 16.0% | 15.6% |
| D16 in 24 GiB | 26.6% | 28.0% |

The D16 preload saved 29% after six plies and 2% after
seven. A D10 player had reached the limit of the stored
work. Of 350 distinct positions on those lines at plies
3–8 present at D14, 72 had disappeared by D16 in the
same table. A deeper root search costs us both time and
some of the positions we want.

Instead, put the next search where the book needs it.
For example, a D10 search after six plies reaches ply
16 along that line. The other first moves still have
their own coverage. We need to know the difference.

## First experiment

Keep the playing program easy to read. Put the recorder,
graph, reports and eventually the scheduler in the
standalone builder under `src/book/`. Keep the existing
[builder](opening-search.md) available for comparisons.
The only engine addition should be a small optional
observer for search events. Ordinary play should have
no graph allocation, book policy or per-node logging.

Use one thread, the initial board, `evals/book.toml`,
exact mobility with SEE, deterministic ordering, a fresh
96 MiB table and iterative deepening through D10. Start
with ordinary full-window alpha-beta at each iteration,
with the previous best move first and the usual killers.
Keep exact-depth table reuse and the move limit. Disable
late move pruning, pondering and tablebases.
Use no frozen table or old evaluation results.

Run a small D4 correctness test first. Then measure the
same D10 search with recording off and on. Keep all
iterations in one graph. Report D8 on the way to D10.
Compare MTD(f) separately after bound handling works.
Do not start a scheduled run until we know what one
search costs.

### What to record

Record every position visited with positive remaining
depth. This includes the root, cutoff nodes, repeated
visits and table hits. Recording only successful writes
to the [table](ttable.md) would lose some of these.

1. On entry, find or create the node. Connect it to its
   parent by the move just tried, even if a table hit
   will answer immediately. Keep the node ID on the
   search stack. A direct job on an existing node starts
   there without adding another edge from the start.
2. On a table hit, record the depth, bound and its use.
   A hit can close the window or merely narrow it.
   A move-ordering probe alone creates no child.
3. At move generation, record the legal move count.
   Record moves actually searched, marking terminal
   edges even when negamax never recurses. At depth one
   keep a count of ordinary static evaluations. Omit
   their boards and edges. A later visit with more
   depth can materialize those children.
4. At the point the search classifies its result, pass
   the same value, bound and depth to the recorder,
   regardless of table replacement. Use the window
   after probing. Handle no moves and terminal scores
   explicitly. Record the move responsible for a bound
   separately from a confirmed recommendation.
5. On completion of an iteration, record the root move,
   value, nodes and time. Never promote a timeout or
   unfinished iteration to a completed result.

A search can generate every move and try only one.
Track generated, tried and linked moves separately.
At D1 a position with a direct score may still be on
the graph frontier.

For example, suppose two siblings transpose later. The
first path searches the shared position. The second path
finds an exact table hit. We still need two incoming
edges, one node and one source of search evidence.
A later collision in the table changes none of these.

### Identity and storage

Use the board, side to move and absolute game ply as
the key. Index by hash and verify the full position on
a match. The engine's Zobrist key alone omits the game
clock. Two move orders can reach one node. Returning
to the same board four plies later gives a new node.
Every edge advances one ply, so the graph is acyclic.

Start with a position index, a vector of nodes and
move-labelled edges. Keep both incoming and outgoing
links. Deduplicate by parent and move. A second visit
must lead to the same child. Use stable local IDs and
check capacity before narrowing an index. Store terminal
results without manufacturing a playable kingless board.

Keep hot search data small. Derive features after search
from compact observations. Measure the space taken by
boards, edges in both directions, index, score histories
and features separately. Count reserved capacity too.
Reserve memory for a checkpoint and the next job. If
a job exceeds its budget, abandon its uncommitted graph
changes and checkpoint the last complete job. We need
growth over successive jobs before promising a long run.

## Scores and backup

Keep three records distinct.

- The first completed observation is immutable. It may
  be a bound. Also retain the first exact score if one
  becomes available later.
- Direct search observations carry depth, interval,
  move evidence and search settings. Keep the deepest
  completed result and the latest one separately.
- The backed-up book estimate comes from successors.
  It can change without another search of the parent.

Convert scores to White's perspective at the boundary.
For Black, negate and exchange the two interval ends.
Store proven results separately from centipawns. Respect
distance to a win or loss when crossing an edge. A zero
estimate alone never proves a draw.

Combine compatible bounds only for the same horizon and
evaluation policy. Flag disjoint intervals and recheck
with a fresh full window. Never average them. An exact
D8 result and a lower bound at D10 are separate evidence.

For a uniform depth d, use child bounds at d−1. At a
White node take the maximum of all lower ends and the
maximum of all upper ends. At Black take both minima.
Missing alternatives have the full possible interval.
For example, a White move worth at least +30 cp supplies
a lower bound even if ten other moves are missing. It
cannot establish an upper bound on the position.

Run backup in decreasing game ply. Revisit every parent
of a changed node, including parents outside this job.
Start with a whole-graph pass as a reference. Compare
an incremental work list against it before optimizing.

### Making a book decision

Keep mixed-depth estimates out of the search table.
For the first version use a direct estimate where a
complete comparison is unavailable. Mark gaps explicitly.
Where every move has an estimate or a settled outcome,
back them up by minimax. Keep both scores if a deeper
direct search disagrees. Recheck the proposed move and
its strongest rival at comparable depth before replacing
a recommendation on disputed evidence.

For each choice report depth along the chosen move,
minimum depth among plausible alternatives and minimum
coverage over all moves. Add one for the move itself.
Treat solved lines as requiring no further search.
Unknown coverage stays unknown. A long best line alone
does not establish the depth of the decision.

The search graph can contain incomplete nodes. Publish
a connected book starting at the initial position.
For the first export, require all legal successors and
a checked recommendation at each interior position.
Otherwise stop at that frontier and fall back to play.
A transposition can still make a descendant available
by another route. Preserve the existing [book format][fmt]
where its meanings apply. Keep partial bounds and research
features in the builder.

[fmt]: opening-book-format.md

## Choosing the next search

Schedule actions, since two jobs on the same node can
have quite different purposes.

- **Expand** a frontier or fill missing alternatives at
  a partial node. Generate the full legal list. Search
  children lacking adequate evidence as job roots.
  Connect each scheduled child to the parent that
  requested it before dispatching the job.
- **Deepen** an interior or frontier position. Try two
  more plies of direct search to preserve parity. If
  the backed-up score disagrees, investigate the moves
  responsible. Every new search contributes its whole
  positive-depth graph.
- **Verify** a suspected discovery with independent,
  matched-depth searches of both choices. Start with
  cold tables for the final check.

Use D10 as the initial local search budget. Consider
D12 after measuring costs. Never repeat an identical
completed job without a recorded reason. Keep a limit
on the ply at which jobs may start, initially 16. A job
can record descendants beyond that limit. Respect the
game's 80-ply limit throughout.

### Features for every node

Record raw data before settling on weights. Distinguish
zero, unknown and inapplicable. Refresh derived data
after each completed job. Retain the old values in the
decision log before changing them.

| Group | Examples |
|---|---|
| Identity | Ply, side, piece count, opening routes |
| Discovery | First job, first depth, first bound, PV use |
| Reuse | Distinct jobs, visits, table hits, parents |
| Structure | Frontier, partial, complete, solved |
| Branches | Legal, tried, linked, competitive, missing |
| Play | Discrepancies, loss in cp, plausible paths |
| Value | First, latest, deepest, backed-up, best gap |
| Changes | Same-parity drift, parity swing, move changes |
| Coverage | Direct, best, competitive and minimum depths |
| Tactics | Both SEE gains, captures, king threats |
| Work | Nodes, time, deepenings, new nodes and edges |

Mark membership in the initial search and the fraction
of immediate successors it found. These replace frozen
D16 membership. Presence can indicate relevance or work
already done. Measure which effect dominates. Compute
tactical features once per board when feasible. Time
this pass separately from recording.

### First scheduling policy to test

Use discrepancy count as one cost, with no explicit
length penalty. For each side, measure loss against its
best move from its own perspective. Start by counting
a discrepancy above 5 cp. A 30 cp loss and three 10 cp
losses need not receive the same priority.

For a first baseline, charge loss in cp plus 20 per
discrepancy. Compute the cheapest path to each node in
a forward pass after backup. Combine costs along one
real path. The fewest discrepancies and the smallest
loss might occur on different paths. Keep both individual
minima as features. A bound can rule a move out, but
a missing score cannot establish a discrepancy. Give
unresolved moves a chance to be searched.

Compare this baseline with an uncertainty bonus. Start
by favoring a challenger within 30 cp whose coverage
lags the leader, or a decision whose direct and backed-up
moves disagree. Compare same-parity changes separately
from adjacent-depth swings. Give ties a reproducible
order and log the reason for every selection. Keep a
small seeded random sample of eligible jobs to see what
the policy is overlooking. All constants are trial values.

Keep ordinary alpha-beta inside each job initially.
If too many near-best moves have only one-sided bounds,
try a threshold search to ask whether a move comes
within 30 cp of best at that depth. Re-search survivors
that need a score. Apply this test at any book decision.
Compare against directly scoring all alternatives at
equal total work.

## Validation and stopping points

### 1. Instrument one search

- Match move, score, node count and table behavior at
  every iteration with the recorder off and on.
- Test a transposition, a four-ply repeat, forced slot
  collisions, a table cutoff, a king capture, no moves,
  promotion and the last legal turn. Replay each stored
  edge and check both directions.
- Compare shallow intervals with exhaustive minimax.
  Test both colors, partial move lists and bound signs.
- Report visits by ply, unique positions, edges, repeat
  visits, complete move lists and bound types. Compare
  median elapsed time over repeated runs, peak memory
  and bytes per distinct node and edge. Include feature
  extraction and backup as separate timings.

**Stop for review here.** Decide whether D10 is practical,
what to retain in memory and when to try D12.

### 2. Grow and recover a small book

Try a fixed sequence of expansions and deepenings.
Check ancestor revisions through multiple parents.
Measure new positions per job, overlap, peak memory and
time spent maintaining the graph. Compare one worker
with a few independent search workers only after the
serial implementation is trustworthy.

Use versioned checkpoints with the evaluation, rules,
search policy, horizon settings and random seeds. Keep
the graph and scheduler state plus a journal of completed
jobs and graph changes. A job name alone cannot recover
a search that used a warm table. Test interrupted writes,
restart with cold tables and compare the restored graph
before resuming. Keep old books and checkpoints intact.

### 3. Compare policies before a weekend run

For each job log the pre-search features, chosen action,
cost, revisions to ancestors, changed recommendations
and later verification. Keep training and evaluation
histories separate. Split by game and report repeated
positions so common starts do not inflate confidence.

- **Coverage.** At equal CPU budgets report first exit,
  reentry, consecutive book plies and cumulative search
  time saved against the same player without a book.
  Separate IMCS from self-play and break down by first
  move and ply. Include the earlier 3–8 interval and
  plies 9–12 to catch a new cliff.
- **Discovery.** Compare a conventional shallow choice
  and the proposed move at the same deeper horizon.
  Report signed revisions, verified improvements, missed
  refutations and false alarms per CPU hour. Recheck a
  sample of apparently stable choices too.
- **Strength.** Play paired openings with colors reversed,
  equal game clocks and identical fallback search.
  Report uncertainty by opening pair and count flags.

Compare with the earlier conspiracy, drop-out and UCT
books where configurations permit. Separate historical
results from matched reruns. Choose a longer build only
after examining cost, retained coverage and verified
discoveries together.
