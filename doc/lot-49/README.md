# Lot 49

Build the guide from the Wood Pieces root with
`mdbook build doc/lot-49`. Open `target/lot-49/index.html`
or use `mdbook serve doc/lot-49` while editing.
The guide stands on its own. No engine or data files are
needed to read or build it.

Edit the chapters under `src/`. Each diagram in
`src/positions.svg` has a named view. For example,
`positions.svg#start` shows the initial position. The
piece drawings, board and coordinates are shared. Each
view has a comment giving the moves from the start.

Set moves in `<b>` tags, as in `<b>1. b2‑b3 c5‑c4 2. c2‑c3</b>`.
Use Markdown bold for ordinary emphasis. Use a narrow no-break
space after the move number's dot or ellipsis and an en space
between move pairs.

The guide bundles Montserrat SemiBold for moves in the chapters
and print edition. Open Sans from mdBook is the fallback.
Both work offline. The WOFF2 file in `src/type/` is the
600 weight of [Montserrat] 8.000, exported with FontTools.
Its SIL Open Font License is in [src/type/OFL.txt](src/type/OFL.txt).

[Montserrat]: https://github.com/JulietaUla/Montserrat
