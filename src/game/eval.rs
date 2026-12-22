// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Position evaluation, both full and incremental.

use crate::board::*;
use crate::moves::*;
use crate::posn::*;

use serde::Deserialize;
use thiserror::Error;

use std::cmp::Ordering;
use std::cmp::Ordering::*;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::str::FromStr;

/// Scores and pawn-denominated weights are in hundredths of
/// a pawn. Accumulate in i32 so even large custom weights
/// can cancel without overflowing or losing information.
pub type Centipawns = i16;

/// Value of current position.
#[derive(Clone, Copy, Debug)]
pub enum PosnValue {
    /// Given side can win in n plies.
    Win(u8),
    /// Given side will lose in n plies.
    Loss(u8),
    /// Game is a definite draw.
    Draw,
    /// Estimated value in centipawns. Exclude i16::MIN
    /// so every score has an exact negation.
    Playing(Centipawns),
}
pub use self::PosnValue::*;

impl fmt::Display for PosnValue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match *self {
            Win(n) => write!(f, "+ [{}]", n),
            Loss(n) => write!(f, "- [{}]", n),
            Draw => write!(f, "="),
            Playing(val) => write!(f, "{:+.2}", f64::from(val) / 100.0),
        }
    }
}

impl Ord for PosnValue {
    fn cmp(&self, other: &Self) -> Ordering {
        match (*self, *other) {
            (Win(n), Win(m)) => m.cmp(&n),
            (Loss(n), Loss(m)) => n.cmp(&m),
            (Win(_), _) | (_, Loss(_)) => Greater,
            (Loss(_), _) | (_, Win(_)) => Less,
            // Draw and Playing(0) tie, but only Draw is final.
            (Draw, Draw) => Equal,
            (Draw, Playing(v)) => 0.cmp(&v),
            (Playing(v), Draw) => v.cmp(&0),
            (Playing(v), Playing(w)) => v.cmp(&w),
        }
    }
}

impl PartialOrd for PosnValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[test]
fn posnvalue_ord_tests() {
    let values = [
        Loss(1),
        Loss(2),
        Playing(-100),
        Playing(-50),
        Draw,
        Playing(50),
        Playing(100),
        Win(3),
        Win(2),
    ];
    for i in 0..values.len() {
        for j in 0..values.len() {
            if i < j {
                assert!(values[i] < values[j]);
            } else if i > j {
                assert!(values[i] > values[j]);
            } else {
                assert!(values[i] == values[j]);
            }
        }
    }
    for &value in &values {
        if value < Draw {
            assert!(value < Playing(0));
        } else if value > Draw {
            assert!(value > Playing(0));
        } else {
            assert!(value == Playing(0));
        }
    }
}

impl PartialEq for PosnValue {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Equal
    }
}

impl Eq for PosnValue {}

/// Convert a decimal weight once, rounding ties away from
/// zero. Compare in the original units at the halfway point:
/// multiplying 1.005 by 100 first gives just under 100.5.
fn scaled(value: f64, scale: f64) -> Result<i16, toml::de::Error> {
    let whole = (value.abs() * scale).floor();
    let up = value.abs() >= (whole + 0.5) / scale;
    let rounded = (whole + f64::from(up)).copysign(value);
    if !(f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&rounded) {
        return Err(serde::de::Error::custom(format!(
            "weight out of range: {value}"
        )));
    }
    Ok(rounded as i16)
}

fn centipawns(pawns: f64) -> Result<Centipawns, toml::de::Error> {
    scaled(pawns, 100.0)
}

/// A multiplier in thousandths. Keep e.g. 0.625 exact until
/// we know the value of the piece or exchange it weights.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Weight(i16);

impl Weight {
    const SCALE: i64 = 1000;

    fn new(value: f64) -> Result<Self, toml::de::Error> {
        Ok(Self(scaled(value, Self::SCALE as f64)?))
    }

    fn apply(self, gain: i32) -> i32 {
        let product = i64::from(self.0) * i64::from(gain);
        ((product + product.signum() * (Self::SCALE / 2)) / Self::SCALE) as i32
    }
}

/// Position evaluation weights. Each searching player owns
/// an `Eval`, and its search keeps the evaluation of the
/// position it is at up to date, move by move, with
/// `move_delta()`.
///
/// Weights files are TOML, and name each weight, so that a
/// hand-edited file cannot get them mixed up. Pawn values
/// round to centipawns and multipliers to thousandths on
/// input. Halfway cases round away from zero. Every piece
/// must be given; the other weights have defaults; nothing
/// else may be given. This is `evals/original.toml`, the
/// hand-picked values the engine used before it had any
/// weights but the pieces':
///
/// ```toml
/// # Material values of the pieces, in pawns.
/// [pieces]
/// pawn = 1.0
/// knight = 1.5
/// bishop = 3.0
/// rook = 4.0
/// queen = 6.0
///
/// # Bonus for a pawn a step from promotion (default 1.0).
/// [pawns]
/// advanced = 0.0
///
/// # Value of each legal move the side on move has beyond its
/// # opponent's, at the leaves of the search (default 0.1).
/// [mobility]
/// moves = 0.0
///
/// # Bonus for having the move (default 0.07).
/// [position]
/// tempo = 0.0
/// ```
///
/// Optional `[opening]` weights `pawn` and `moves` apply with
/// 20 pieces. Both taper linearly to their ordinary values
/// at 12 pieces, counting kings.
///
/// Under `[position]`, `center` gives the bonus for a non-king
/// piece on b3, c3, d3, b4, c4 or d4 (default 0).
/// `see` weights the best static exchange gain available
/// to the side on move (default 0).
/// `hanging` gives the fraction of the most valuable attacked,
/// undefended enemy piece to credit at a leaf (default 0).
///
/// An optional `[search]` section holds search settings that
/// go with the weights, so that each side of a self-play
/// match can have its own. `deterministic` disables shuffling
/// and breaks ties algebraically for repeatable fixed-depth
/// searches (default false). `mtdf_two_plies` starts MTD(f)
/// with the score from two plies ago (default false).
/// `late_moves` turns on late move pruning near the leaves
/// (default 0, off), and `late_depth` says how near
/// (default 2): see `late_move_limit()`.
///
/// ```toml
/// [search]
/// late_moves = 3
/// late_depth = 2
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eval {
    /// Material values of the pieces other than the king,
    /// indexed by rank.
    piece_values: [Centipawns; NRANKS - 1],
    /// Bonus for a pawn a step from promotion.
    advanced_pawn: Centipawns,
    /// Bonus for occupying one of the six center squares.
    center: Centipawns,
    /// Fraction of the best hanging capture's material value.
    hanging: Weight,
    /// Fraction of the best exchange gain for the mover.
    see: Weight,
    /// Bonus for having the move at a search leaf.
    tempo: Centipawns,
    /// Value of each legal move of the side on move beyond
    /// its opponent's.
    mobility: Centipawns,
    /// Pawn and mobility weights on a full board.
    opening: Option<Opening<Centipawns>>,
    /// Order tied moves algebraically and disable shuffling.
    pub deterministic: bool,
    /// Guess from the last iteration of the same parity
    /// when possible, instead of the most recent score.
    pub mtdf_two_plies: bool,
    /// Late move pruning: non-captures searched per ply of
    /// remaining depth before the rest are skipped, or 0
    /// for none.
    late_moves: usize,
    /// The greatest remaining depth at which late moves are
    /// pruned.
    late_depth: usize,
}

/// The layout of an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvalFile {
    pieces: PieceValues,
    opening: Option<Opening<f64>>,
    #[serde(default)]
    pawns: PawnValues,
    #[serde(default)]
    mobility: MobilityValues,
    #[serde(default)]
    position: PositionValues,
    #[serde(default)]
    search: SearchSettings,
}

/// Opening endpoints in file units or in centipawns.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Opening<T> {
    pawn: T,
    moves: T,
}

impl Opening<Centipawns> {
    /// Interpolate in eighths, rounding to the nearest
    /// centipawn and away from zero at a tie.
    fn blend(self, pieces: usize, pawn: Centipawns, moves: Centipawns) -> Self {
        let n = pieces.clamp(12, 20) as i32 - 12;
        let mix = |early: Centipawns, late: Centipawns| {
            let sum = n * i32::from(early) + (8 - n) * i32::from(late);
            ((sum + 4 * sum.signum()) / 8) as Centipawns
        };
        Self {
            pawn: mix(self.pawn, pawn),
            moves: mix(self.moves, moves),
        }
    }
}

/// Optional positional bonuses.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct PositionValues {
    center: f64,
    hanging: f64,
    see: f64,
    tempo: Option<f64>,
}

/// The search settings in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct SearchSettings {
    deterministic: bool,
    mtdf_two_plies: bool,
    late_moves: usize,
    late_depth: usize,
}

impl Default for SearchSettings {
    fn default() -> Self {
        SearchSettings {
            deterministic: Eval::DEFAULT.deterministic,
            mtdf_two_plies: Eval::DEFAULT.mtdf_two_plies,
            late_moves: Eval::DEFAULT.late_moves,
            late_depth: Eval::DEFAULT.late_depth,
        }
    }
}

/// The mobility weights in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct MobilityValues {
    moves: f64,
}

impl Default for MobilityValues {
    fn default() -> Self {
        MobilityValues {
            moves: f64::from(Eval::DEFAULT.mobility) / 100.0,
        }
    }
}

/// The pawn bonuses in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct PawnValues {
    advanced: f64,
}

impl Default for PawnValues {
    fn default() -> Self {
        PawnValues {
            advanced: f64::from(Eval::DEFAULT.advanced_pawn) / 100.0,
        }
    }
}

/// The piece values in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PieceValues {
    pawn: f64,
    knight: f64,
    bishop: f64,
    rook: f64,
    queen: f64,
}

/// Failure to read an evaluation weights file.
#[derive(Error, Debug)]
pub enum EvalFileError {
    #[error("could not read weights file: {0}")]
    ErrEvalRead(#[from] io::Error),
    #[error("bad weights file: {0}")]
    ErrEvalParse(#[from] toml::de::Error),
}
pub use EvalFileError::*;

impl Default for Eval {
    fn default() -> Self {
        Eval::DEFAULT
    }
}

impl FromStr for Eval {
    type Err = toml::de::Error;

    /// Read weights in the weights file format.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let EvalFile {
            pieces: p,
            opening,
            pawns,
            mobility,
            position,
            search,
        } = toml::from_str(s)?;
        Ok(Eval {
            piece_values: [
                centipawns(p.pawn)?,
                centipawns(p.knight)?,
                centipawns(p.bishop)?,
                centipawns(p.rook)?,
                centipawns(p.queen)?,
            ],
            advanced_pawn: centipawns(pawns.advanced)?,
            center: centipawns(position.center)?,
            hanging: Weight::new(position.hanging)?,
            see: Weight::new(position.see)?,
            tempo: position
                .tempo
                .map(centipawns)
                .transpose()?
                .unwrap_or(Eval::DEFAULT.tempo),
            mobility: centipawns(mobility.moves)?,
            opening: match opening {
                Some(weights) => Some(Opening {
                    pawn: centipawns(weights.pawn)?,
                    moves: centipawns(weights.moves)?,
                }),
                None => None,
            },
            deterministic: search.deterministic,
            mtdf_two_plies: search.mtdf_two_plies,
            late_moves: search.late_moves,
            late_depth: search.late_depth,
        })
    }
}

impl Eval {
    /// The hand-picked weights the engine used before it had
    /// any weights but the pieces'.
    pub const ORIGINAL: Eval = Eval {
        piece_values: [100, 150, 300, 400, 600],
        advanced_pawn: 0,
        center: 0,
        hanging: Weight(0),
        see: Weight(0),
        tempo: 0,
        mobility: 0,
        opening: None,
        deterministic: false,
        mtdf_two_plies: false,
        late_moves: 0,
        late_depth: 2,
    };

    /// The weights used when none are given: the original
    /// piece values, with the default weights for the rest.
    pub const DEFAULT: Eval = Eval {
        advanced_pawn: 100,
        mobility: 10,
        tempo: 7,
        ..Eval::ORIGINAL
    };

    /// Read weights from the weights file at `path`.
    pub fn load(path: impl AsRef<Path>) -> Result<Eval, EvalFileError> {
        Ok(fs::read_to_string(path)?.parse()?)
    }

    /// How many non-captures to search at a position with
    /// `depth` plies of search remaining before skipping the
    /// rest, or `None` to search them all. Late move pruning
    /// assumes that captures and the moves the transposition
    /// table likes are searched first, so that by then the
    /// moves left are unlikely to matter. The limit grows
    /// with the remaining depth, since skipping a move skips
    /// more search there.
    pub fn late_move_limit(&self, depth: usize) -> Option<usize> {
        if self.late_moves == 0 || depth > self.late_depth {
            return None;
        }
        Some(self.late_moves * depth)
    }

    /// The same weights and settings without late move
    /// pruning.
    pub fn without_pruning(self) -> Eval {
        Eval {
            late_moves: 0,
            ..self
        }
    }

    /// Material value of a piece. Should not be called with
    /// a King.
    pub fn piece_value(&self, piece: Piece) -> i32 {
        match piece.rank {
            King => panic!("king has no defined value"),
            r => i32::from(self.piece_values[r as usize]),
        }
    }

    /// A piece's material value and bonuses that depend only
    /// on its square. The same calculation serves a full
    /// evaluation and both ends of a move.
    fn square_value(&self, square: Square, at: Loc) -> i32 {
        match square {
            Empty => 0,
            Full(piece) if piece.rank == King => 0,
            Full(piece) => {
                let advanced_row = match piece.color {
                    White => NROWS - 2,
                    Black => 1,
                };
                let mut value = self.piece_value(piece);
                if piece.rank == Pawn && at.r == advanced_row {
                    value += i32::from(self.advanced_pawn);
                }
                if (2..=3).contains(&at.r) && (1..=3).contains(&at.c) {
                    value += i32::from(self.center);
                }
                value
            }
        }
    }

    /// Material and square bonuses for the given side, less
    /// those for its opponent.
    pub fn material(&self, board: &Board, on_move: Color) -> i32 {
        let mut value = 0;
        for (loc, piece) in board.pieces() {
            let sv = self.square_value(Full(piece), loc);
            if piece.color == on_move {
                value += sv;
            } else {
                value -= sv;
            }
        }
        value
    }

    /// Material gain on the destination square, or `floor`
    /// if that is better. At each step try the least valuable
    /// recapturer, and let that side decline a losing trade.
    /// Each recapture removes a piece, so the line is finite.
    /// i32::MAX means a king capture, never a material score.
    fn exchange_gain(&self, board: &Board, side: Color, m: &Move, floor: i32) -> i32 {
        let (source, dest) = board.move_squares(m, side);
        let mut gain = match dest {
            Empty => 0,
            Full(p) if p.rank == King => return i32::MAX,
            Full(p) => self.piece_value(p),
        };
        let landed = m.destination(source);
        if landed != source {
            gain += i32::from(self.piece_values[Queen as usize])
                - i32::from(self.piece_values[Pawn as usize]);
        }

        // A reply can only reduce the gain. Skip the rest
        // of this exchange if even a free capture cannot
        // improve on the best alternative.
        if gain <= floor {
            return floor;
        }

        // Only the new board matters here. The exchange has
        // no game clock or position hash to maintain.
        let mut next = board.clone();
        next.make_move(side, 1, m, 0);
        let other = side.opponent();
        let cost = |reply: &Move| {
            let Full(p) = next.move_squares(reply, other).0 else {
                unreachable!()
            };
            if p.rank == King {
                i32::MAX
            } else {
                self.piece_value(p)
            }
        };
        let reply = next.recaptures(other, m.end()).min_by_key(cost);
        if let Some(reply) = reply {
            let cost = self.exchange_gain(&next, other, &reply, 0);
            if cost == i32::MAX {
                // Our king would be recaptured.
                return floor;
            }
            gain -= cost;
        }
        gain.max(floor)
    }

    /// Try each initial capture or promotion. Only the
    /// subsequent exchanges are restricted to one square.
    /// Return the best gain and the number of legal moves.
    /// A zero gain can mean a quiet position. Only a zero
    /// move count means the mover has lost.
    fn best_exchange(&self, board: &Board, side: Color) -> (i32, usize) {
        let mut best = 0;
        let moves = board.visit_tactical(side, |m| {
            best = self.exchange_gain(board, side, &m, best);
        });
        (best, moves)
    }

    /// Score a leaf for the side on move. Add exact mobility
    /// and tactical bonuses to the material and square bonuses
    /// already kept up to date by the search.
    pub fn evaluate(&self, posn: &Posn, material: i32) -> PosnValue {
        // Search keeps the ordinary material sum incrementally.
        // A capture can change the value of *every* remaining
        // pawn. Correct the pawn balance once at the leaf and
        // use that same price throughout its static exchanges.
        if let Some(opening) = self.opening
            && posn.npieces > 12
        {
            let pawn = self.piece_values[Pawn as usize];
            let weights = opening.blend(posn.npieces, pawn, self.mobility);
            let balance = posn.board.pawn_count(posn.on_move)
                - posn.board.pawn_count(posn.on_move.opponent());
            let correction = balance * (i32::from(weights.pawn) - i32::from(pawn));
            let mut leaf = *self;
            leaf.piece_values[Pawn as usize] = weights.pawn;
            leaf.mobility = weights.moves;
            return leaf.score_leaf(posn, material + correction);
        }
        self.score_leaf(posn, material)
    }

    /// Evaluate with the phase and material already resolved.
    fn score_leaf(&self, posn: &Posn, material: i32) -> PosnValue {
        let board = &posn.board;
        let on_move = posn.on_move;
        let mut value = material;
        // SEE visits every moving piece to find captures and
        // promotions. Save the count for mobility so we only
        // need a separate scan for the opponent.
        let own_moves = if self.see != Weight(0) {
            let (gain, moves) = self.best_exchange(board, on_move);
            if moves == 0 {
                return Loss(0);
            }
            if gain == i32::MAX {
                return Win(1);
            }
            if on_move == Black && posn.move_num >= GAME_LENGTH {
                return Draw;
            }
            value += self.see.apply(gain);
            Some(moves)
        } else {
            None
        };
        if self.mobility != 0 {
            let own = own_moves.unwrap_or_else(|| board.move_count(on_move)) as i32;
            let theirs = board.move_count(on_move.opponent()) as i32;
            value += i32::from(self.mobility) * (own - theirs);
        }
        if self.hanging != Weight(0) {
            // Only the side on move can cash in a threat now,
            // and it can take at most one piece this turn.
            let best = board
                .hanging(on_move)
                .map(|piece| self.piece_value(piece))
                .fold(0, i32::max);
            value += self.hanging.apply(best);
        }
        // Credit the mover once at the horizon. From the root
        // this raises even-depth scores and lowers odd-depth
        // scores, reducing the swing between iterations.
        value += i32::from(self.tempo);
        // Keep even extreme custom evaluations negatable.
        // Only the final score is limited, never a move delta.
        let limit = i32::from(Centipawns::MAX);
        Playing(value.clamp(-limit, limit) as Centipawns)
    }

    /// Change in material and square bonuses for the mover.
    /// The move and undo record together describe both old
    /// squares, including the pawn in a promotion.
    pub fn move_delta(&self, posn: &Posn, m: &Move, undo: &Undo) -> i32 {
        let (source, dest) = undo.squares(m, posn.on_move.opponent());
        assert!(dest.rank() != Some(King));
        self.square_value(m.destination(source), m.end()) - self.square_value(source, m.start())
            + self.square_value(dest, m.end())
    }
}

impl PosnValue {
    /// The next higher search score, or None above Win(0).
    /// A window from a score to its successor asks a single
    /// yes/no question: can we improve on this score?
    ///
    /// A longer loss is better and a shorter win is better.
    /// Even the longest win beats every heuristic score.
    /// Draw shares a step with Playing(0), so moving through
    /// zero never manufactures a terminal result.
    pub fn successor(self) -> Option<Self> {
        match self {
            Loss(MAX_PLIES) => Some(Playing(-Centipawns::MAX)),
            Loss(n) => Some(Loss(n + 1)),
            Playing(Centipawns::MAX) => Some(Win(MAX_PLIES)),
            Playing(n) => Some(Playing(n + 1)),
            Draw => Some(Playing(1)),
            Win(0) => None,
            Win(n) => Some(Win(n - 1)),
        }
    }

    /// The next lower search score, or None below Loss(0).
    pub fn predecessor(self) -> Option<Self> {
        self.negate().successor().map(Self::negate)
    }

    /// Center an aspiration window on a previous estimate.
    /// A centipawn margin has no meaning for terminal scores.
    /// Open either end that would leave the heuristic range
    /// so a wider retry can always reach a full search.
    pub fn aspiration_window(self, margin: u16) -> (Self, Self) {
        assert!(margin > 0);
        let Playing(score) = self else {
            return (Loss(0), Win(0));
        };
        let score = i32::from(score);
        let margin = i32::from(margin);
        let limit = i32::from(Centipawns::MAX);
        let bound = |v| match v {
            v if v < -limit => Loss(0),
            v if v > limit => Win(0),
            v => Playing(v as Centipawns),
        };
        (bound(score - margin), bound(score + margin))
    }

    /// This routine negates a position value in all the cases.
    pub fn negate(self) -> Self {
        match self {
            Playing(s) => Playing(-s),
            Win(n) => Loss(n),
            Loss(n) => Win(n),
            Draw => Draw,
        }
    }

    /// Indicate whether the given value is final or
    /// still playing.
    pub fn terminal(self) -> bool {
        !matches!(self, Playing(_))
    }
}

#[test]
fn adjacent_search_scores() {
    // Walk the entire search range, including the two
    // transitions between material and terminal scores.
    let losses = (0..=MAX_PLIES).map(Loss);
    let estimates = (-Centipawns::MAX..=Centipawns::MAX).map(Playing);
    let wins = (0..=MAX_PLIES).rev().map(Win);
    let mut scores = losses.chain(estimates).chain(wins);
    let mut prev = scores.next().unwrap();
    assert_eq!(prev.predecessor(), None);
    for score in scores {
        assert!(prev < score);
        assert_eq!(prev.successor(), Some(score));
        assert_eq!(score.predecessor(), Some(prev));
        prev = score;
    }
    assert_eq!(prev.successor(), None);
    assert_eq!(Draw.predecessor(), Some(Playing(-1)));
    assert_eq!(Draw.successor(), Some(Playing(1)));
    assert!(matches!(Playing(-1).successor(), Some(Playing(0))));
    assert!(matches!(Playing(1).predecessor(), Some(Playing(0))));
}

#[test]
fn aspiration_window_limits() {
    let limit = Centipawns::MAX;
    let open = (Loss(0), Win(0));
    assert_eq!(
        Playing(-20).aspiration_window(50),
        (Playing(-70), Playing(30))
    );
    assert_eq!(
        Playing(limit).aspiration_window(1),
        (Playing(limit - 1), Win(0))
    );
    assert_eq!(
        Playing(-limit).aspiration_window(1),
        (Loss(0), Playing(1 - limit))
    );
    assert_eq!(Playing(limit).aspiration_window(u16::MAX), open);
    for terminal in [Draw, Win(1), Loss(2)] {
        assert_eq!(terminal.aspiration_window(25), open);
    }
}

#[test]
fn original_weights_file() {
    let eval: Eval = include_str!("../../evals/original.toml").parse().unwrap();
    assert_eq!(eval, Eval::ORIGINAL);
}

#[test]
fn weights_file_errors() {
    let good = include_str!("../../evals/original.toml");
    assert!(good.replace("knight", "knigt").parse::<Eval>().is_err());
    let missing: Vec<&str> = good.lines().filter(|l| !l.starts_with("queen")).collect();
    assert!(missing.join("\n").parse::<Eval>().is_err());
    assert!(format!("{}king = 100.0\n", good).parse::<Eval>().is_err());
    let advanced: Eval = good
        .replace("advanced = 0.0", "advanced = 2.5")
        .parse()
        .unwrap();
    assert_eq!(advanced.advanced_pawn, 250);
    assert!(good.replace("advanced", "advance").parse::<Eval>().is_err());
    let mobile: Eval = good.replace("moves = 0.0", "moves = 0.25").parse().unwrap();
    assert_eq!(mobile.mobility, 25);
    assert!(good.replace("moves =", "move =").parse::<Eval>().is_err());
    assert!(!mobile.deterministic);
    let ordered: Eval = format!("{good}\n[search]\ndeterministic = true\n")
        .parse()
        .unwrap();
    assert!(ordered.without_pruning().deterministic);
    assert!(!ordered.mtdf_two_plies);
    let alternating: Eval = format!("{good}\n[search]\nmtdf_two_plies = true\n")
        .parse()
        .unwrap();
    assert!(alternating.mtdf_two_plies);
    let pruned: Eval = format!("{}[search]\nlate_moves = 3\n", good)
        .parse()
        .unwrap();
    assert_eq!(pruned.late_move_limit(1), Some(3));
    assert_eq!(pruned.late_move_limit(2), Some(6));
    assert_eq!(pruned.late_move_limit(3), None);
    assert_eq!(pruned.without_pruning().late_move_limit(1), None);
    assert!(
        format!("{}[search]\nlate_move = 3\n", good)
            .parse::<Eval>()
            .is_err()
    );
    let pieces: String = good
        .lines()
        .take_while(|l| !l.starts_with("[pawns]"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(pieces.parse::<Eval>().unwrap(), Eval::DEFAULT);
}

#[test]
fn opening_taper() {
    let eval: Eval = include_str!("../../evals/taper.toml").parse().unwrap();
    let base: Eval = include_str!("../../evals/see.toml").parse().unwrap();
    assert_eq!(
        Eval {
            opening: None,
            ..eval
        },
        base
    );
    let opening = eval.opening.unwrap();
    for (pieces, pawn, moves) in [
        (20, 85, 5),
        (19, 87, 6),
        (16, 93, 8),
        (12, 100, 10),
        (6, 100, 10),
    ] {
        assert_eq!(opening.blend(pieces, 100, 10), Opening { pawn, moves });
    }
    // Compare the incremental score to a full evaluation
    // with the leaf's weights, including an exposed pawn.
    let board: Board = "kqbnr\np..pp\n.....\n..p..\nPP.PP\nRNBQK\n"
        .parse()
        .unwrap();
    assert_eq!(board.piece_count(), 18);
    let mut reference = base;
    reference.piece_values[Pawn as usize] = 89;
    reference.mobility = 6;
    assert_eq!(
        reference.best_exchange(&board, White),
        (89, board.move_count(White))
    );
    let mut posn = Posn::new(White, 1, &board);
    let mut material = eval.material(&posn.board, White);
    assert_eq!(
        eval.evaluate(&posn, material),
        reference.evaluate(&posn, reference.material(&posn.board, White))
    );
    let m = posn.parse_move("b2-c3").unwrap();
    let (_, undo) = posn.make_move(&m);
    material = -(material + eval.move_delta(&posn, &m, &undo));
    reference.piece_values[Pawn as usize] = 91;
    reference.mobility = 7;
    assert_eq!(
        eval.evaluate(&posn, material),
        reference.evaluate(&posn, reference.material(&posn.board, Black))
    );
}

#[test]
fn rounding_and_score_limits() {
    assert_eq!(centipawns(1.005).unwrap(), 101);
    assert_eq!(centipawns(-1.005).unwrap(), -101);
    assert_eq!(centipawns(1.0049).unwrap(), 100);
    assert_eq!(Weight::new(-0.625).unwrap().apply(300), -188);
    assert_eq!(Playing(-101).to_string(), "-1.01");
    assert_eq!(Playing(1).to_string(), "+0.01");
    assert!(centipawns(f64::NAN).is_err());
    assert!(centipawns(328.0).is_err());

    let eval = Eval::ORIGINAL;
    let posn = Posn::initial();
    let score = |material| eval.evaluate(&posn, material);
    assert_eq!(score(40_000), Playing(Centipawns::MAX));
    assert_eq!(score(-40_000).negate(), score(40_000));
}

#[test]
fn tempo_favors_either_mover() {
    let board = Board::initial();
    let book: Eval = include_str!("../../evals/book.toml").parse().unwrap();
    for side in [White, Black] {
        let posn = Posn::new(side, 1, &board);
        for eval in [Eval::DEFAULT, book] {
            assert_eq!(
                eval.evaluate(&posn, eval.material(&board, side)),
                Playing(7)
            );
        }
    }
}

#[test]
fn center_occupation() {
    let eval: Eval = include_str!("../../evals/center.toml").parse().unwrap();
    let mut posn: Posn = "1 W\n.....\n.....\n..kp.\n.K...\n...P.\n.....\n"
        .parse()
        .unwrap();
    // Neither king counts. Black alone has a central pawn.
    assert_eq!(eval.material(&posn.board, White), -50);
    let m = posn.parse_move("d2-d3").unwrap();
    let (_, undo) = posn.make_move(&m);
    assert_eq!(eval.move_delta(&posn, &m, &undo), 50);
    assert_eq!(eval.material(&posn.board, Black), 0);
}

#[test]
fn best_hanging_capture() {
    let mut eval: Eval = include_str!("../../evals/hanging.toml").parse().unwrap();
    eval.mobility = 0;
    eval.tempo = 0;
    // The c3 pawn attacks both b4 and d4. The rook also
    // attacks d4. Score just the more valuable victim, once.
    let board: Board = "....k\n.....\n.p.n.\n..P..\n...R.\nK....\n"
        .parse()
        .unwrap();
    assert_eq!(board.hanging(White).count(), 2);
    let bonus = |eval: &Eval, board: &Board, side| eval.evaluate(&Posn::new(side, 1, board), 0);
    assert_eq!(bonus(&eval, &board, White), Playing(151));
    assert_eq!(bonus(&eval, &board.flip(), Black), Playing(151));
    // The choice follows the configured values, even when
    // the pawn is worth more than the knight.
    eval.piece_values[Pawn as usize] = 300;
    assert_eq!(bonus(&eval, &board, White), Playing(188));
}

#[test]
fn hanging_requires_attack_and_no_defense() {
    let mut eval: Eval = include_str!("../../evals/center-hanging.toml")
        .parse()
        .unwrap();
    eval.mobility = 0;
    eval.tempo = 0;
    let bonus = |rows: &str| {
        let board: Board = rows.parse().unwrap();
        eval.evaluate(&Posn::new(White, 1, &board), 0)
    };
    // A loose queen. Neither a pawn push nor the extra
    // orthogonal bishop step is an attack.
    assert_eq!(
        bonus("....k\n.....\n.Bq..\n..P..\n.....\nK....\n"),
        Playing(0)
    );
    // The same two moves cannot defend a queen either.
    // Only its material value enters the bonus.
    assert_eq!(
        bonus("....k\n..p..\n.bq..\n.....\n..R..\nK....\n"),
        Playing(391)
    );
    // Defenses by a pawn, a sliding piece and a king.
    assert_eq!(
        bonus("....k\n.p...\n..q..\n.....\n..R..\nK....\n"),
        Playing(0)
    );
    assert_eq!(
        bonus("..r.k\n.....\n..q..\n.....\n..R..\nK....\n"),
        Playing(0)
    );
    assert_eq!(
        bonus(".....\n...k.\n..q..\n.....\n..R..\nK....\n"),
        Playing(0)
    );
    // An attack on the king is for search to resolve.
    assert_eq!(
        bonus("..k..\n.....\n.....\n.....\n..R..\nK....\n"),
        Playing(0)
    );
}

#[test]
fn only_the_mover_gets_the_best_exchange() {
    let mut eval: Eval = include_str!("../../evals/see.toml").parse().unwrap();
    let mut baseline: Eval = include_str!("../../evals/mob-1.toml").parse().unwrap();
    assert_eq!(baseline.see, Weight(0));
    baseline.see = Weight(1000);
    assert_eq!(eval, baseline);
    eval.mobility = 0;
    eval.tempo = 0;

    // White can take either a pawn or a knight. Black can
    // take the white pawn. Only count the mover's best gain.
    let board: Board = "....k\n.....\n.p.n.\n..P..\n...R.\nK....\n"
        .parse()
        .unwrap();
    let bonus = |side, board: &Board| eval.evaluate(&Posn::new(side, 1, board), 0);
    assert_eq!(bonus(White, &board), Playing(241));
    assert_eq!(bonus(Black, &board), Playing(100));
    assert_eq!(bonus(Black, &board.flip()), Playing(241));

    // The pawn can take this rook only if Black is on move.
    let threatened: Board = "...k.\n.....\n.p...\n..R..\n.....\nK....\n"
        .parse()
        .unwrap();
    assert_eq!(bonus(White, &threatened), Playing(0));
    assert_eq!(bonus(Black, &threatened), Playing(278));
}

#[test]
fn mobility_matches_move_generation_with_and_without_see() {
    // Include overlapping destinations, a bishop's quiet
    // step, and both quiet and capturing promotions.
    for rows in [
        "....k\n.....\n.p.n.\n..P..\n...R.\nK....\n",
        "...k.\n.....\n.....\n.B...\n.....\nK....\n",
        "k..n.\n....P\n.....\n.....\n.....\nK....\n",
    ] {
        let board: Board = rows.parse().unwrap();
        for side in [White, Black] {
            let posn = Posn::new(side, 1, &board);
            let own = board.movegen(side).len();
            let theirs = board.movegen(side.opponent()).len();
            let mut eval = Eval::ORIGINAL;
            let (gain, count) = eval.best_exchange(&board, side);
            assert_eq!(count, own);
            assert_ne!(gain, i32::MAX);
            eval.mobility = 10;
            let mobility = 10 * (own as i32 - theirs as i32);
            assert_eq!(eval.evaluate(&posn, 0), Playing(mobility as i16));
            eval.see = Weight(1000);
            assert_eq!(eval.evaluate(&posn, 0), Playing((mobility + gain) as i16));
        }
    }
}

#[test]
fn exchange_leaf_results() {
    let mut eval = Eval::ORIGINAL;
    eval.see = Weight(1000);
    eval.tempo = 7;
    let score = |text: &str| eval.evaluate(&text.parse().unwrap(), 0);
    // A quiet promotion gains the difference in piece values
    // plus tempo. The terminal results below get no bonus.
    assert_eq!(
        score("1 W\nk....\n....P\n.....\n.....\n.....\nK....\n"),
        Playing(507)
    );
    // No legal move, as distinct from no profitable capture.
    assert_eq!(
        score("1 W\n.....\n.....\n.p...\npPp..\nPRP..\nKBk..\n"),
        Loss(0)
    );
    // Only a king capture wins on Black's last turn.
    assert_eq!(
        score("40 B\n...k.\n.....\n.p...\n..R..\n.....\nK....\n"),
        Draw
    );
    assert_eq!(
        score("40 B\n.....\n.....\n.....\n.....\n.k...\nK....\n"),
        Win(1)
    );
}

#[test]
fn static_exchanges() {
    let eval = Eval::ORIGINAL;
    let gain = |rows: &str, name: &str| {
        let posn: Posn = format!("1 W\n{rows}").parse().unwrap();
        let m = posn.parse_move(name).unwrap();
        eval.exchange_gain(&posn.board, White, &m, i32::MIN)
    };
    // Rook takes pawn, pawn takes rook. With another rook
    // behind the first, the newly opened file wins a pawn back.
    assert_eq!(
        gain("....k\n...p.\n..p..\n..R..\n.....\nK....\n", "c3-c4"),
        -300
    );
    assert_eq!(
        gain("....k\n...p.\n..p..\n..R..\n.....\nK.R..\n", "c3-c4"),
        -200
    );
    // Black recaptures with the pawn before the queen.
    assert_eq!(
        gain("....k\n.q.p.\n..p..\n.PR..\n.....\nK....\n", "c3-c4"),
        -300
    );
    // A bishop's orthogonal step cannot recapture.
    assert_eq!(
        gain("....k\n..b..\n..p..\n..R..\n.....\nK....\n", "c3-c4"),
        100
    );
    // Quiet and capturing promotions, including a newly
    // promoted queen lost immediately to a rook.
    assert_eq!(
        gain("k..n.\n....P\n.....\n.....\n.....\nK....\n", "e5-e6"),
        500
    );
    assert_eq!(
        gain("k..n.\n....P\n.....\n.....\n.....\nK....\n", "e5-d6"),
        650
    );
    assert_eq!(
        gain("k.r..\n....P\n.....\n.....\n.....\nK....\n", "e5-e6"),
        -100
    );
}

#[test]
fn move_delta_tracks_material() {
    // Even with half-centipawn weights, incremental and
    // full sums must agree exactly after every move.
    let eval: Eval = "[pieces]\n\
         pawn = 0.75\n\
         knight = 2.25\n\
         bishop = 1.125\n\
         rook = 5.5\n\
         queen = 3.25\n\
         [pawns]\n\
         advanced = 0.625\n\
         [position]\n\
         center = 0.375\n"
        .parse()
        .unwrap();
    for _ in 0..50 {
        let mut posn = Posn::initial();
        let mut score = eval.material(&posn.board, posn.on_move);
        loop {
            let moves = posn.movegen();
            if moves.is_empty() {
                break;
            }
            let m = &moves[fastrand::usize(..moves.len())];
            let (result, undo) = posn.make_move(m);
            if result.is_some() {
                break;
            }
            score = -(score + eval.move_delta(&posn, m, &undo));
            assert_eq!(score, eval.material(&posn.board, posn.on_move));
        }
    }
}
