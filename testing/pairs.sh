#!/bin/sh
# Write a self-play schedule that plays weights files A and
# B a pair of games from each starting position in
# POSITIONS, one with each color. Positions are lines of
# moves from the initial position, as `tune --positions`
# writes them; `-` names the engine's default weights.
#
# Usage: testing/pairs.sh POSITIONS A B >SCHEDULE

if [ $# -ne 3 ]; then
    echo "usage: $0 POSITIONS A B" >&2
    exit 1
fi
awk -v a="$2" -v b="$3" '{ print a, b, $0; print b, a, $0 }' "$1"
