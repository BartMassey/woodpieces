# Wood Pieces endgame table format, version 6

Each `.tb` file holds one set of pieces and the exact
results for all placements with White to move. The files
covering two through five pieces total 286 tables. A
missing table means the result is unknown.

## Choosing a file

For White to move, use the board as given. For Black to
move, swap the colors and reflect every rank `r` to `7 - r`,
keeping the file unchanged. For example, a1 becomes a6.
After this transformation White represents the original
player on move. Keep the result from that player's
perspective.

List all pieces on the transformed board in this order,
repeating each as often as it occurs.

    K Q R B N P k q r b n p

Uppercase denotes White, lowercase Black. The letters
stand for king, queen, rook, bishop, knight and pawn.
Concatenate without spaces and append `.tb`. Each side
has exactly one king. With a white queen and both kings,
use `KQk.tb` on White's turn and `Kkq.tb` on Black's.
Filenames are case sensitive.

## File layout

The header is one ASCII line with single spaces between
fields and a single LF byte at the end.

    woodpieces tablebase 6 MATERIAL COUNT

`MATERIAL` is the filename without `.tb`. `COUNT` is the
decimal number of placements. Exactly that many unsigned
bytes follow immediately, one per placement. There is no
padding, trailer or stored key. Check the version, material,
computed count and exact file length before reading values.
Only files ending in `.tb` are opened by the engine.

## Finding a placement

Number squares 0 through 29 in increasing rank order,
from a1, b1, c1, d1, e1 through a6, b6, c6, d6, e6.
Use this **placement order**, which differs from the name.

    P p Q R B N q r b n K k

Start with index 0, count 1 and every square free. For
each letter present, handle all copies as one group.

1. List the free squares in increasing order. For pawns
   restrict the list to ranks 2 through 5. Other pieces
   can use any free square. Let `n` be the list length
   and `k` the number of copies.
2. Find the zero-based offsets `a1 < ... < ak` of the
   group's squares within that list. Use the same list
   for every member of this group.
3. Compute the group's radix and digit using binomial
   coefficients. Take `C(a, i) = 0` when `a < i`.

       radix = C(n, k)
       digit = C(a1, 1) + C(a2, 2) + ... + C(ak, k)
       index = index * radix + digit
       count = count * radix

4. Remove all squares occupied by this group and continue.

The final count must match the header. Read the byte at
zero-based file offset `header_length + index`, including
the LF in the header length.

## Decoding the byte

| Hexadecimal | Result for the original side to move |
|---|---|
| `00` | Draw |
| `01`–`50` | Win in the indicated number of plies |
| `80`–`D0` | Loss in the low seven bits' number of plies |
| `51`–`7F`, `D1`–`FF` | Invalid |

A ply is one player's move. `80` means loss in zero plies
because there is no legal move. Wins use shortest play
and losses use longest resistance. Results beyond 80 plies
are stored as draws.

Apply the game limit separately. With move number `m`
starting at 1, the plies already played are `2 * (m - 1)`
plus one when Black is on move. Subtract this from 80,
with a minimum of zero remaining. If the stored distance
exceeds the remaining plies, return a draw. An exact fit
still counts. Use the original side for this calculation.

## Worked lookup

With White on move, place the white queen on b2, the white
king on a1 and the black king on e6. The file `KQk.tb`
starts with the following 33 bytes, including LF.

    woodpieces tablebase 6 KQk 24360

The group order is Q, K, k. The radices are 30, 29 and
28. The queen takes square 6. The white king takes the
first remaining square and the black king the last.
The digits are therefore 6, 0 and 27.

    index = (6 * 29 + 0) * 28 + 27 = 4899
    offset = 33 + 4899 = 4932

The byte there is `03`, a win in three plies. At the
start of move 40 only two plies remain, so this position
would count as a draw.

The source implementation is in `src/game/tablebase.rs`
and its `index.rs` and `probe.rs` submodules.
