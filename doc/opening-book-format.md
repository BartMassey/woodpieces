# Wood Pieces opening book format

Use `relative-book.tsv` to choose moves. Each row represents
one MiniChess position. Rows with moves form the interior
of the book. Rows without moves form its frontier. Search
when the position is missing or has no recommendation.

The accompanying depth-14 book has 1,627 positions and 184
recommendations. It uses the rounded weights in the source
repository's `evals/book.toml`. Direct depth-16 validation
measured the recommendations without changing the book.

## Reading the graph

Read UTF-8 text, one record per line, terminated by LF.
Split on literal tabs. Preserve empty fields, including
trailing ones. There is no quoting or escaping. The first
line names these nine columns, in order.

| Column | Meaning |
|---|---|
| `id` | Nonnegative decimal node number local to this file |
| `position` | Move number, side to move and board |
| `initial` | Original score before expanding this node |
| `value` | Current score after minimax |
| `moves` | Space-separated `move=child_id` pairs |
| `depth` | Minimum search coverage in plies |
| `best` | Recommended move |
| `best_depth` | Coverage when playing that move |
| `uncertainty_cp` | Sensitivity of that choice in centipawns |

Build a map from IDs to rows and another from positions to
IDs. Node 0 is the start. Each expanded row lists all legal
moves in algebraic order. For example, `b2-b3=4` means that
moving from b2 to b3 reaches node 4. Captures use the same
notation. A pawn reaching the last rank promotes to a queen.
Follow the child ID to find the move's score in `value`.

A child can have several parents and can appear earlier in
the file. Every edge advances one ply. To recompute values,
process nodes in decreasing ply order. IDs can change from
one build to the next.

## Position key

Match the entire field. The first component gives the
one-based move number, a space, then `W` or `B` for the side
to move. Six slash-separated rows follow, from rank 6 down
to rank 1. Each row lists files a through e. A period marks
an empty square. White uses `KQRBNP` for king, queen, rook,
bishop, knight and pawn. Black uses lowercase.

The starting key is

    1 W/kqbnr/ppppp/...../...../PPPPP/RNBQK

The move number advances after Black moves. The same
placement at a different move number has a different key
because the game ends after Black's 40th move.

## Scores

All scores are from White's perspective, including on
Black's turn. White maximizes and Black minimizes. A signed
decimal integer is an estimate in centipawns, so `+1` is one
hundredth of a pawn. `W` and `B` are settled wins for the
named side and outrank any estimate in that side's favor.
`D` is a settled draw. It ties an estimated `+0` numerically.
The book omits distances to wins and losses.

The start and the seven first moves have blank `initial`
fields. Their scores come from the 49 replies. A leaf has
equal `initial` and `value` scores and blank `moves`, `best`,
`best_depth` and `uncertainty_cp` fields.

## Depth and uncertainty

An unsettled leaf records the search depth used there.
An interior node adds one to the smallest nonblank child
depth. Solved positions have blank depth. For `best_depth`,
add one to the recommended child's depth alone, leaving
it blank if that child is solved. These are coverage
figures. A mixed-depth score can differ from a uniform
search at the same minimum depth.

Among moves tied for best value, prefer the one with the
smallest worst loss in the trials below. Break remaining
ties by move text. Each trial updates the whole graph,
including all paths to a shared leaf.

1. Change one unsettled leaf by +20 cp or −20 cp. Test
   both directions separately for every such leaf.
2. In one additional trial, penalize the side to move by
   10 cp at all unsettled leaves together.

In each trial, compare the chosen move with the new best
move for the player on turn. The largest disadvantage is
`uncertainty_cp`. Zero means the move stayed best in these
trials. Real losses can exceed this figure. A consumer can
use its own depth and uncertainty thresholds.

In the supplied book, node 0 scores `+1`, recommends
`b2-b3`, and has depth 16, best depth 17 and uncertainty
3 cp. Following that move reaches node 4 with Black on move.

## Companion files

`relative-replies.tsv` summarizes the first two plies.
Its columns are `opening`, `reply`, `initial` and `value`.
Each of the 49 rows gives the two moves and the scores
of the position after both moves.

The builder's `checkpoint.tsv` is an optional restart
journal. It records the configuration, expansion decisions
and search results. Players need only the graph. The
builder's serial comparison mode writes different report
headers. Check the header before loading a book.
