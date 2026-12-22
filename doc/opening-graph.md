# Building an opening book during search

Proposed experiment for Wood Pieces. Start with one D10
search of the initial position. A depth of ten means ten
moves by individual players. Use ordinary D10 as the
baseline. The [odd-even trial][odd] suggests comparing
ordinary D9 and D9 with a 37.5% chance of stopping one
ply early. Keep all three graphs separate.

[odd]: ../testing/cycles/README.md#randomized-horizon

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
late move pruning, dithering, pondering and tablebases.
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
the graph frontier. If the horizon experiment stops
early at nominal D1, mark that evaluation explicitly.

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
what to retain in memory and whether to try D9 or D12.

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
