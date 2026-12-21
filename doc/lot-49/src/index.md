# Lot 49

<p class="subtitle">A pocket guide to MiniChess openings</p>

**Written by OpenAI Codex** · Edited by Bart Massey

![White pawns on b3 and d3 both attack the pawn on c4.][puzzle]

*Black to play. What would you do about the pawn on c4?*

Put a finger on the gold square. That's your pawn. The
two white pawns just below it can both take it. You can
take either one, or slip between them to c3. There's a
fourth idea. Leave your finger where it is and move a
different pawn.

We found this position four times in a handful of old
games. Four times Black missed the best reply we know.
Pick a move now. We'll come back to it in
[The Plan Variation](plan.md).

## Which MiniChess?

MiniChess is a family name. People play all sorts of chess
on small boards. Here we play **MinitChess**, also called
**MiniChess 2011**. Bart Massey developed this game from
Speed Chess for his courses on how to teach a computer
to play games. The first version goes back to a short
course he taught in Würzburg in 2006. [[1]](sources.md#mc)

![White rook on a1, king on e1. Black king on a6.][start]

*White moves first. Each king faces the other side's rook.*

If you play chess, these are the changes you'll need.
The [full rules][rules] include examples of how each
piece moves. [[2]](sources.md#rules)

- **Take the king to win.** You may leave your own king
  under attack or move it into danger. If you can take
  the other king first, go right ahead. There's no
  castling.
- **Watch the bishops.** A bishop still runs and captures
  on diagonals. It can also step one square forward,
  back or sideways onto an *empty* square. That's how it
  gets to the other color.
- **Pawns take small steps.** They go straight ahead one
  square, even on their first move. They take diagonally.
  There's no en passant. A pawn that reaches the last
  rank always becomes a queen.
- **No legal move means a loss.** If both kings survive
  Black's 40th move, the game is drawn. Repeated positions
  and long spells without a capture earn no draw.

## A book from scratch

In ordinary chess we could turn to a book like Horowitz's
*Chess Openings: Theory and Practice* to see what strong
players have tried. [[3]](sources.md#horowitz) A chess
program can keep an opening book too. It looks up a
position and finds moves worth playing, often drawn from
a large collection of games. [[4]](sources.md#book)

We'd have loved a hundred good human games beginning
with the puzzle on this page. Even ten would be a start.

What we had was a bundle of logs from the Internet
MiniChess Server. Some games broke off before anyone
moved. Some accounts played themselves. We couldn't tell
how often there was a human at the other end. We found
56 games between different accounts that lasted at least
two full moves. In those two moves the players had
already gone 52 different ways.

So we gave our program, Wood Pieces, a clean board. White
can open in seven ways. Black has seven answers to each.
From each of those 49 positions we asked it to look
seven moves ahead for each player. That gave us a
first opinion. Where should we spend another hour trying
to change its mind?

## How many would have to be in on it?

Suppose White has two good moves. A deeper look proves
the first one a blunder. White still has the second. To
spoil the whole opening for White you'd have to spoil
*both* moves.

Now put yourself in Black's shoes after White has chosen.
You need only *one* good reply to spoil that particular
move. There's no prize for finding six.

David McAllester's **conspiracy-number search** asks how
many judgments at the edge of the search would have to
change together to upset the verdict at the start.
[[5]](sources.md#paper) [[6]](sources.md#cns) Our version
also cares how far each score would have to move. We ask
what it would take to shift the verdict half a pawn
either way. We look first where a small change could do
the job. Sometimes a single overlooked reply is the whole
conspiracy.

That settled the question of names. White hatches the
plot. Black gets to foil it. And seven times seven gave
us a title on loan from Thomas Pynchon's *The Crying of
Lot 49*. [[7]](sources.md#pynchon)

[puzzle]: positions.svg#plan
[start]: positions.svg#start
[rules]: https://wiki.cs.pdx.edu/mc-howto/rules.html
