# Transposition table layout

`TTable` is a private search cache in memory. It has no
file format. Each searching player or book worker owns
its table. Restarting from a book checkpoint starts with
empty tables. For the persistent endgame files, see the
[version 6 file format](endgame/format.md).

## Slots

`--ttable N` selects a vector of 2^N slots. Zero disables
the table. The index is the low N bits of the 64-bit
Zobrist hash. The hash combines piece placements and side
to move. The move number is checked separately through
the remaining ply count.

Each slot is an `Option<TTEntry>`. A populated slot has
these logical fields.

| Field | Type | Meaning |
|---|---|---|
| `hash` | `u64` | Full Zobrist key |
| `lower` | `Option<PosnValue>` | Greatest lower bound |
| `upper` | `Option<PosnValue>` | Least upper bound |
| `context` | `SearchContext` | Conditions on the bounds |

`SearchContext` contains three fields.

| Field | Type | Meaning |
|---|---|---|
| `depth` | `u8` | Remaining search depth, capped at 80 |
| `plies_left` | `u8` | Plies before the move-40 limit |
| `parent_moves` | `Option<u16>` | Parent move count if needed |

At depth one, estimated mobility can depend on the move
count inherited from the parent. Otherwise `parent_moves`
is absent. Evaluation settings belong to the player and
must remain consistent while reusing the table.

The current build uses 24 bytes per slot including the
empty indicator. This gives 96 MiB at N = 22 for play and
1.5 GiB at N = 26 for the book builder. Rust controls the
physical layout. The code measures it with
`size_of::<Option<TTEntry>>()`.

## Scores and lookups

A value is relative to the side on move at the stored
position. `Playing(i16)` holds signed centipawns, excluding
the minimum integer so the score can be negated. `Win(u8)`
and `Loss(u8)` count plies to the result. `Draw` ties
`Playing(0)` in ordering. If a draw and an estimated zero
meet, the table keeps an estimated zero.

Require the full key and matching context for a cutoff or
window change. Equal bounds give an exact value at this
search depth. A lower bound at least beta or an upper bound
at most alpha cuts off the search. Otherwise the bounds
can narrow the window. A matching key alone can guide move
ordering via the child's upper bound, falling back to its
lower bound. The entry stores no move.

A different key replaces the occupant directly. For the
same key, retain a deeper entry over a shallower insertion.
A different context otherwise starts a fresh entry.
Matching contexts combine compatible bounds. An exact
result sets both bounds. If a new bound crosses the old
opposite bound, the table counts the conflict and drops
the incompatible bound when recording the update. A
one-sided update cannot overwrite an exact pair.

See [ttable.rs](../src/game/ttable.rs) for the implementation.
