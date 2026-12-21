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
