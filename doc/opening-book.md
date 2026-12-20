# Opening Book Plan
Bart Massey and Claude, 2026-12-06

For the threaded builder, checkpoints and first opening
lines, see [Opening experiments](opening-search.md). The
original plan below predates the builder. The playing engine
does not use a book yet.

Wood Pieces has no opening book yet. This is the plan for
building one. It is separate from the endgame tablebase
(see `endgame/plan.md`): retrograde analysis cannot reach
the 20-piece starting position, so a book has to come from
forward deep search.

## Starting Point

`openings/` holds a few hand-made positions (`start`,
`q-gambit-1`) in the usual position format. Nothing reads
them yet.

## Steps

1. **Book format.** A map from board plus side on move to
   a list of moves, each with a value and the depth it was
   searched to. Use a readable text format in the style of
   the existing position files, small enough to commit.

2. **Builder.** A `--build-book` mode or a separate binary.
   * Expand the tree from the start position to about
     6–10 plies.
   * On the book's side, keep the few best moves within a
     value margin. On the opponent's side, keep every move,
     or the best few by a shallow search.
   * Score leaf positions with long iterative-deepening
     searches and a large transposition table, then back
     the values up the tree by negamax.

3. **Parallelism.** The standalone builder now uses worker
   threads. Each owns its search state and table. The
   builder leaves engine flags unchanged during search.

4. **Player integration.** A book player wraps any other
   player. When the position is in the book it plays a
   book move, chosen randomly among near-best moves so
   that it is not predictable; otherwise it defers to the
   wrapped player. The local engine behind the IMCS player
   gets the same wrapper.

5. **Seeds.** Treat the named lines in `openings/` as
   forced inclusions in the book.

6. **Validation.** Self-play matches with the book on and
   off at a fixed time per move. Check that the book never
   plays a move that a fresh deep search rates much worse.

## Known Related Issue

The Zobrist hash ignores the move number. Book lookups are
early in the game, far from the move-40 rule, so this does
not affect the book, but it should be fixed separately.
