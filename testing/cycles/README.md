# Repeated positions in search

Both positions have Black to move on turn 11. The first three
lines of each text file replay the game to the diagram. The
last line is a search continuation. The final four plies
restore the same board and side to move, two turns later.

To reproduce the fixed-depth scores from the project root,
build the release engine and run the following commands.

    cargo build --release --bin woodpieces
    for pos in testing/cycles/*.posn
    do
        for depth in 8 9 10 11
        do
            echo "$pos $depth"
            target/release/woodpieces --deterministic \
                --eval evals/book.toml --posn "$pos" \
                --analyze "$depth" | sed -n '8p'
        done
    done

The command prints Black's score. The examples below use
White's perspective, as in the opening explorer.

## Queen checks

From the explorer after 11. c3-d3. The nine-ply search
chooses the following sequence at the start of its line.

    11... a6-a5  12. d3-d5 a5-a6  13. d5-d3

Black has 59 plies left at the start and 55 at the end.
The move-40 limit still applies. Repetition by itself does
not end the game.

## Knight checks

From overnight game 411 on bartzen after 11. e2-e1.
After the knight gives check, the king and knight shuttle.

    11... e5-d3  12. e1-e2 d3-b2  13. e2-e1 b2-d3

The repeated position has White to move. This catches
detectors that only compare against the search root.

## Reference scores

Measured with commit 752b622 and no endgame tables. These
scores document the behavior under investigation. They can
change with evaluation or search policy.

| Position | D8 | D9 | D10 | D11 |
|---|---:|---:|---:|---:|
| Queen | −0.20 | +0.80 | +0.10 | +0.81 |
| Knight | −3.40 | +0.02 | −3.32 | −2.30 |

## Randomized horizon

With exact mobility and SEE at d31c7cb, try stopping
one ply early at some positions. At remaining depth one,
below the root, use a fixed seed and the position key to
decide. Always make the same decision on a repeated visit,
including MTD(f) retries. Keep the seed and probability
fixed while reusing the table. Probe endgame tables first.

Use the book weights, deterministic ordering, a fresh
96 MiB table and no endgame tables for fixed-depth tests.
At D8, 96 checks with the same horizon policy agreed with
full-window alpha-beta without a table.

On 60 distinct positions after 21 plies of self-play,
try four seeds and choose the smallest mean absolute
D8–D9 swing. Average the absolute swings across seeds.
D9 can evaluate some positions after eight plies.

| Skip probability | Swing (cp) | D9 nodes vs ordinary |
|---:|---:|---:|
| 0% | 20.23 | 100% |
| 25% | 16.22 | 77% |
| 37.5% | 14.81 | 68% |
| 50% | 15.09 | 62% |
| 62.5% | 16.23 | 55% |
| 75% | 18.73 | 48% |

Check 37.5% on 59 other positions at ply 21 and on
24 openings after plies 3–8. The deeper reference is
the average of ordinary D10 and D11. Distance to it
measures agreement, not playing strength.

| Mean in cp | Ordinary | Dithered |
|---|---:|---:|
| Opening D8–D9 swing | 18.08 | 8.78 |
| Opening D9–D10 swing | 17.46 | 7.43 |
| Opening D9 distance to reference | 10.58 | 9.05 |
| Ply 21 D8–D9 swing | 22.73 | 20.61 |
| Ply 21 D9–D10 swing | 19.75 | 16.83 |
| Ply 21 D9 distance to reference | 19.77 | 24.28 |

Dithered D9 took about 80% as long in both samples.
The four seeds disagreed on the move in seven of the 24
openings and 17 of the 59 later positions. At ply 21
the share of D8–D9 swings of at least 50 cp rose from
6.8% to 11.0% despite the smaller mean swing.

The two saved cycles were separate checks. For the queen,
ordinary D8, D9 and D10 now give 0, +20 and +10 cp for
White. Dithering increased the mean D8–D9 swing from
20 to 30 cp. For the knight, ordinary scores were −292,
−86 and −292 cp. Dithering cut the mean D8–D9 swing
from 206 to 100.5 cp. The four D9 scores were −90,
−256, −86 and −256 cp. Every seed chose `e5-d3`.

### Equal time

Play 200 starts from `testing/starts-1.txt` with colors
reversed, two seconds per side, managed clocks and the
five-piece tables enabled. Use 50 opening pairs per
seed, deterministic ties and a fresh table per player
per game. Pondering stays off. Depths for the dithered
player are nominal, including the four-ply minimum.

At 37.5%, the dithered player won 102, drew 182 and
lost 116, scoring 48.25%. That is −12 Elo with a
paired 95% bootstrap interval of −31 to +7 Elo.
All flags count. Dithering lost once on time and the
control three times. Dropping those pairs gives −12 Elo.
Neither side encountered contradictory table bounds.

Keep ordinary search for play. The match leaves room
for a loss larger than our 25 Elo tolerance. It says
little about longer clocks. For an opening graph, test
D9 with and without dithering against ordinary D10.
Check recommendations at greater depth before drawing
conclusions from the smoother opening scores.

### Five fixed depths

To separate playing depth from clock management, start
from each of the 400 quiet, equal-material positions in
`testing/starts-1.txt`. These start 4–24 plies into play.
Give every pair both colors at each start. That makes
800 games per matchup, 8,000 total. Use the same engine
and book weights as the timed trial, with no clocks.
Iterative MTD(f) stops at the requested depth or earlier
with a proven result. Play to the normal game ending.

D6.5 targets D7, with a 37.5% chance to evaluate one
ply early. D7.5 does the same at D8. Use the same seed
for both dithered players throughout each start and
its color swaps. Assign 100 starts to each of four seeds.
Use the ordinary horizon for D6, D7 and D8.

Fit relative Elo to all ten matchups with D6 at zero.
Give a draw half a point. Resample the 400 starts
30,000 times, keeping all 20 games at each start together.
The intervals cover individual comparisons. They reflect
variation across this sample of starting positions.

| Player | Elo | 95% interval | First search |
|---|---:|---:|---:|
| D6 | 0 | Reference | 5.7 ms |
| D6.5 | +61 | +49 to +73 | 13.9 ms |
| D7 | +97 | +85 to +109 | 19.1 ms |
| D7.5 | +156 | +143 to +169 | 45.3 ms |
| D8 | +186 | +172 to +200 | 66.7 ms |

Rows score the following percentages against columns.
Draws count half. Each result below the diagonal is the
complement of the corresponding result above it.

| Player | D6 | D6.5 | D7 | D7.5 | D8 |
|---|---:|---:|---:|---:|---:|
| D6 | — | 42.1 | 35.6 | 28.1 | 26.4 |
| D6.5 | 57.9 | — | 44.2 | 37.9 | 33.2 |
| D7 | 64.4 | 55.8 | — | 40.7 | 36.9 |
| D7.5 | 71.9 | 62.1 | 59.3 | — | 45.2 |
| D8 | 73.6 | 66.8 | 63.1 | 54.8 | — |

D7 beat D6 by 327 wins to 97, with 376 draws. Against
D8 it won 100, drew 390 and lost 310. Its fitted rating
was 4 Elo above the midpoint of D6 and D8, with a 95%
interval of −5 to +13. We saw no clear odd-depth penalty
in playing strength at D7.

On the first decision, D7 scored the side to move 13.9 cp
higher on average than the mean of D6 and D8. It was
higher on 346 of the 400 starts. D6.5 and D7.5 reduced
the mean difference to 5.0 and 7.5 cp. Where D6 and D8
chose the same first move, D7 agreed 203 times out of
231. The even-depth mean is a reference for the swing,
not a known correct evaluation.

For timings, take the median of each player's four fresh
searches at each start, then average across starts.
Twelve games ran concurrently on a Ryzen 9 3900X.
Interpolate Elo linearly and elapsed time logarithmically
between adjacent ordinary depths. D6.5 played like D6.63
at the cost of D6.74. D7.5 played like D7.67 at the cost
of D7.69. These local comparisons give little reason to
prefer dithering for speed. Smoother opening evaluations
remain worth testing separately.

All 8,000 bitboard games replayed correctly on pieceboard.
There were no conflicting table bounds.
