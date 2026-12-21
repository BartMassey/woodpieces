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

### Deferred indefinitely

- Explore a custom tablebase encoding with independently
  decodable blocks and a block index. Compare its size
  including the index with whole-file zstd, and its lookup
  cost with one-byte mmap probes.
- For larger tables, profile peak memory per active pair
  and time spent waiting for dependencies. Check whether to
  budget jobs by memory or parallelize work within a pair.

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
- [x] Try the classroom approach. Preload the surviving
      [transposition table](ttable.md) entries from one
      full-window alpha-beta search. In D10 replays after
      plies 3–8, with deeper bounds allowed, D16 saved
      3% of nodes on IMCS games and 7% on self-play with
      1.5 GiB. With 24 GiB it saved 27% and 28%. Savings
      fell to 2% by ply seven. These runs used estimated
      mobility before the switch to exact counts.
- [ ] Record a graph during search. Start with a single
      D10 search. Keep positive-depth positions, edges,
      and bounds even when table entries are replaced.
      Measure memory, overhead and completeness before
      scheduling further searches.
- [ ] Try both expanding the frontier and deepening interior
      positions. Measure coverage of conventional play
      and discovery of moves that change a deep evaluation.
- [ ] Compare coverage and move quality at matched budgets.
      Check disputed recommendations with deeper searches.
      Use the results to choose a weekend build.
