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
