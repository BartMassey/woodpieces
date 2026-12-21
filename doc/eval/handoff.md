# Evaluator work: handoff

Where the evaluator and search work stood on 2026-12-09,
for picking it up again. The full history, with every
result, is in `plan.md`, next to this file. Nothing has
changed since; this file was last updated on 2026-12-19,
for a change of model.

## Branches

Nothing has been pushed.

- `better-eval`, at 0f71ce6, holds all of this work, on
  top of `self-play`. The working tree is clean, apart
  from this file, which is not committed.
- `self-play`, at 35ada33, has the `self-play` server and
  the weights files.
- `main`, at 59f6d32, is two commits ahead of `origin/main`.
  One of them fixes two clippy warnings from newer lints;
  the branches were rebased onto it.

## What the engine has now

- **Weights files** (TOML, `--eval FILE`):
  - `[pieces]` is required;
  - `[pawns] advanced` is the bonus for a pawn a step from
    promotion, default 1.0;
  - `[mobility] moves` is the value of a legal move of
    difference at the leaves, default 0.1. `exact = true`
    counts the moves instead of estimating them;
  - `[search] late_moves` and `late_depth` set late move
    pruning, off by default.
- **Default weights.** With no file, the engine uses the
  original piece values (1, 1.5, 3, 4, 6) plus the defaults
  above. The fitted piece values live only in files. The
  best tested set is `evals/mob-1.toml`: knight 2.41,
  bishop 2.75, rook 2.78, queen 6.26.
- **Mobility at a leaf** is estimated from the move counts
  already made at its parent and grandparent, which makes
  it free.
- **Move ordering:** moves with transposition table entries
  first, then captures and promotions, then the rest. This
  is 2 to 3 times faster than before, with the same search
  values.
- **Late move pruning** is in the code but off: it made no
  measurable difference in a timed match.
- **No quiescence search and no extensions.** A leaf is
  scored as it stands, even in the middle of an exchange.

## Results so far

All of these are paired matches with colors swapped. The
intervals are 95%.

| match | setup | result (Elo) |
|---|---|---|
| 1 | `fit-1` vs original, timed | +53 (+24 to +81) |
| 5 | est. mobility vs `fit-1-adv`, depth 6 | +108 (+91 to +124) |
| 5 | estimated vs exact mobility, depth 6 | −27 (−42 to −12) |
| 6 | est. mobility vs `fit-1-adv`, timed | +81 (+47 to +117) |
| 7 | late move pruning vs none, timed | −7 (−42 to +28) |

Matches 5 to 7 start from the suite in
`testing/starts-1.txt`. Traces are in `traces/matchN/`,
which git ignores.

## Decisions on the search

- **No full quiescence search.** A capture search with
  stand pat, capture-value ordering and delta pruning was
  proposed and rejected as too involved for this tutorial
  program. A static quiet test with extra plies was also
  rejected as too involved.
- **Cheap, move-count-based rules instead.** Two were
  agreed:
  1. late move pruning, now done: no measurable effect in
     timed play;
  2. the capture extension at the leaves, described below.
- **Test each change alone, at fixed depth where
  possible.** Then run a timed match to check the cost.

## Next steps

1. **The capture extension at the leaves** (step 2 of the
   search plan, agreed but not started). If the move into
   a depth-0 leaf captured or promoted, search one more
   ply, full width, with at most 2 extra plies.
   - The test of whether the move captured is free, from
     `Board::changes_material()` before the move or from
     the undo record after it.
   - It changes what the search finds, so a depth-6 match
     from the suite can test it against `mob-1`, followed
     by a timed match.
2. **Candidates after that, not yet chosen:**
   - **A tapered, phase-dependent evaluation.** With 13 to
     20 pieces, the piece values fit higher, and pawn rank
     and mobility predict nothing.
   - **Retuning with the tournament loop**
     (`testing/clop.sh`), now with the trust region, the
     starting positions, fixed-depth games and a wider
     search box.
   - **Changing the defaults** to the fitted piece values.

## How to run things

A paired match from the suite:

```sh
mkdir -p traces/matchN
head -100 testing/starts-1.txt > traces/matchN/positions.txt
testing/pairs.sh traces/matchN/positions.txt A.toml B.toml \
    > traces/matchN/schedule.txt
self-play --trace traces/matchN/trace.txt \
    --schedule traces/matchN/schedule.txt \
    --player id:1.5 \
    --tablebase /storage/main/.cache/woodpieces/tablebases \
    2> traces/matchN/log.txt
tune --players --traces traces/matchN/trace.txt
```

- **Duration:** 200 timed games take about 9 minutes. At
  depth 6 (`--player ab:6`), 1,600 games take about 3.5
  minutes.
- **Copy the binaries first.** Run `self-play` and the
  engine from a copy, so that rebuilding mid-match does not
  change the engine under it.
- **Score from pairs.** `tune --players` fits each player's
  strength but treats games as independent. For the
  standard error over pairs, use the script below (it was
  lost with the session scratchpad). Run it as
  `python3 pairs.py TRACE PLAYER`, where `PLAYER` is the
  weights path as the schedule gives it. `game=` numbers
  pair up as 2k and 2k+1.

```python
import math, re, sys
from collections import Counter

trace, player = sys.argv[1], sys.argv[2]
res, secs = {}, {True: 0.0, False: 0.0}
for line in open(trace):
    w = line.split()
    g = int(re.search(r'game=(\d+)', line).group(1))
    white = re.search(r'white=(\S+)', line).group(1)
    s = {'W': 1, 'B': 0, 'D': 0.5}[w[0]]
    mine = white == player
    res[g] = s if mine else 1 - s
    secs[mine] += float(w[1])
    secs[not mine] += float(w[2])
pairs = [res[k] + res[k + 1]
         for k in range(0, max(res) + 1, 2)
         if k in res and k + 1 in res]
n = len(pairs)
mean = sum(pairs) / n / 2
se = math.sqrt(sum((p / 2 - mean) ** 2 for p in pairs)
               / (n - 1) / n)
elo = lambda p: -400 * math.log10(1 / p - 1)
lo, hi = elo(mean - 1.96 * se), elo(mean + 1.96 * se)
print(f"{n} pairs: {mean:.3f} ± {se:.3f}, "
      f"Elo {elo(mean):+.0f} ({lo:+.0f} to {hi:+.0f})")
print("pair scores", sorted(Counter(pairs).items()))
print(f"seconds: {player} {secs[True]:.0f}, "
      f"other {secs[False]:.0f}")
```

**Node counts.** The engine does not report them. To
measure, build a copy whose `NegamaxPlayer::select_move`
prints `nodes_searched` to standard error, then run
`--analyze ab:6 --no-shuffle-top --posn P` on each
position. The last count per process is the total. Pass
`--ttable 18` when timing: see the caveats below.

- **Build the copy apart:** use its own
  `CARGO_TARGET_DIR`, so the instrumented binary never
  replaces the real one.
- **Test positions:** the 40 used so far were lost with the
  scratchpad. Rebuilding them from `testing/starts-1.txt`
  makes new numbers incomparable with `plan.md`'s, so
  rerun the baseline too.

## Caveats learned the hard way

- **Fixed-depth games are nearly deterministic.** From the
  initial position they repeat a handful of games, so
  fixed-depth matches need the starting-position suite.
  `traces/match3/` and `match4/` are superseded for this
  reason.
- **Timed matches can't see small speedups.** Each ply
  costs about 3.3 times the last, so a 1.5 times speedup
  is only about 0.4 ply. Prefer changes that can be tested
  at fixed depth.
- **The default table distorts short timings.** The
  default transposition table is 168 MB, and its pages are
  zeroed on first touch. That adds about 0.1 s per
  process, which swamps short searches. Time with
  `--ttable 18`.
- **Regression checks:** `--no-shuffle-top` makes games
  repeatable. With it, `evals/original.toml` reproduced the
  old engine's games exactly, before the move-ordering
  change. Since that change, ties may break differently.
- **`--check-ab`** runs its inner comparison searches
  without pruning, so it still checks alpha-beta when
  pruning is on.
- **Ignored files:** git ignores `posns/` locally and all of
  `traces/`. Put anything to be committed elsewhere.

## Working with the user

- **Discuss before running.** Talk before starting a new
  match or a major piece of work. The user picks the
  direction.
- **Keep it simple.** This is a tutorial program. Prefer
  the simplest thing that could work, keep changes minimal,
  and don't switch approaches without saying so.
- **Back up claims with measurements.** The user doubts
  unmeasured claims (an "8% slower" figure turned out
  wrong), so measure before asserting.
- **Commits:**
  - only on request;
  - messages start with a lowercase past-tense verb, use
    bullets for complex changes, and end with
    `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`,
    or the current agent's equivalent;
  - never commit traces.
- **Never push** without explicit permission.
- **No `unsafe`** without approval. The existing `static
  mut` flags predate this work.
- **Markdown lines** at most 65 characters where possible.
- **Wording:** say "self-play" and "match", never
  gladiator terms such as "arena".
