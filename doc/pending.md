# Wood Pieces checklist

## Endgame tablebases

- [x] Check tablebase compression. Bart saw nearly a 5×
      reduction with `zstd --max`.
- [x] Check construction parallelism. Each worker solves a
      material class and its color flip together. Workers
      share read-only dependencies through `Arc`.
- [x] Compare one-byte reads, read-only mmap and on-demand
      decompression of whole tables. Use uncompressed files
      during play and cache each byte read in a B-tree
      per table.
- [ ] When setting up opening book and tablebase distribution,
      document how to decompress downloaded `.tb.zst` files
      with `zstd` into the `.tb` files that `--tablebase DIR`
      expects. See the
      [distribution plan](endgame/distribution.md).
- [ ] If revisiting table I/O, compare positioned reads
      with seek plus read. Include cold starts as well as
      the warm filesystem cache used in the first trials.
- [ ] Later, explore a custom tablebase encoding with
      independently decodable blocks and a block index.
      Compare its size including the index with whole-file
      zstd, and its lookup cost with one-byte mmap probes.
- [ ] Before building larger tables, profile peak memory per
      active pair and time spent waiting for dependencies.
      Check whether to budget jobs by memory or parallelize
      work within a large pair.

## Other follow-ups

- [x] Review attribution and acknowledgments in the project
      README, including the opening guide.
- [ ] Before competitive play, check whether Wood Pieces can
      think on the opponent's time (pondering). Keep it off
      for the current experiments.
- [ ] Tune the probability of skipping the last search ply.
      Sweep both sides of 50% across several fixed seeds.
      Compare odd-even score swings, move choice, search cost
      and playing strength at equal time. Check the saved
      examples in `testing/cycles/` and held-out positions.

## Opening books before a weekend run

- [ ] Revisit the newer opening-book papers. Look for a
      method simple enough to teach that keeps covering
      plausible sidelines as the search budget grows.
- [ ] Use the existing journals to track where additional
      searches go over time. Measure first exits from book
      separately from reentry through transpositions.
      Compare coverage by first move and by ply. Try
      separate first-move budgets for UCT.
- [ ] Try the classroom approach. Run deep full-window
      alpha-beta from the initial position with a large
      [transposition table](ttable.md). Save it and preload
      it for play. Measure the search time it saves.
- [ ] Try reconstructing a book graph from the saved table.
      Search through missing interior nodes to reconnect
      surviving entries. Distinguish bounds from exact
      scores when deriving move recommendations.
- [ ] Compare coverage and move quality at matched budgets.
      Check disputed recommendations with deeper searches.
      Use the results to choose a weekend build.
