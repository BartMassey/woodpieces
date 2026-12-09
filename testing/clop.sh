#!/bin/sh
# Run the CLOP-like search of piece values: alternate
# `tune --clop` steps, which fit every game so far and write
# the next batch of players and its schedule, with
# `self-play` batches that play the schedule. See
# doc/eval/plan.md.
#
# Usage: testing/clop.sh DIR STEPS [tune options...]
#
# Extra options go to `tune`, typically `--traces FILE` for
# earlier games to fit. Settings come from the environment:
#   BIN        directory of the tune, self-play and
#              woodpieces executables (target/release)
#   CENTER     starting knight,bishop,rook,queen values
#   SPREAD     standard deviations of the sampled values
#   PROPOSE    players per step (24; two games each)
#   PLAYER     engine player (id:1.5)
#   TABLEBASE  endgame table directory, if any
#
# The report of each step is appended to DIR/report.txt. An
# interrupted batch is finished before the next step.

set -e
DIR="$1"
STEPS="$2"
shift 2
BIN="${BIN:-target/release}"
CENTER="${CENTER:-2.73,3.31,3.22,6.98}"
SPREAD="${SPREAD:-0.72,0.88,0.94,1.98}"
PROPOSE="${PROPOSE:-24}"
PLAYER="${PLAYER:-id:1.5}"
mkdir -p "$DIR"

play() {
    if [ -n "$TABLEBASE" ]; then
        "$BIN/self-play" --schedule "$1" --trace "${1%-schedule.txt}-trace.txt" \
            --player "$PLAYER" --tablebase "$TABLEBASE" 2>>"$DIR/self-play.log"
    else
        "$BIN/self-play" --schedule "$1" --trace "${1%-schedule.txt}-trace.txt" \
            --player "$PLAYER" 2>>"$DIR/self-play.log"
    fi
}

# Finish an interrupted batch: self-play plays only the
# games its trace lacks.
last=$(ls "$DIR"/g*-schedule.txt 2>/dev/null | tail -1)
if [ -n "$last" ]; then
    play "$last"
fi

for i in $(seq "$STEPS"); do
    schedule=$("$BIN/tune" --clop "$DIR" --center "$CENTER" \
        --spread "$SPREAD" --propose "$PROPOSE" "$@" 2>>"$DIR/report.txt")
    play "$schedule"
done
