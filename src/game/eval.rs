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

/// Value of current position.
#[derive(Clone, Copy, Debug)]
pub enum PosnValue {
    /// Given side can win in n moves.
    Win(usize),
    /// Given side will lose in n moves.
    Loss(usize),
    /// Game is a definite draw.
    Draw,
    /// Game is still in progress, with given estimated
    /// value.
    Playing(f32),
}
pub use self::PosnValue::*;

impl fmt::Display for PosnValue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match *self {
            Win(n) => write!(f, "+ [{}]", n),
            Loss(n) => write!(f, "- [{}]", n),
            Draw => write!(f, "="),
            Playing(val) => write!(f, "{:+.2}", val),
        }
    }
}

impl Ord for PosnValue {
    fn cmp(&self, other: &Self) -> Ordering {
        match *self {
            Win(n) => match *other {
                Win(m) => m.cmp(&n),
                _ => Greater,
            },
            Loss(n) => match *other {
                Loss(m) => n.cmp(&m),
                _ => Less,
            },
            Draw => match *other {
                Win(_) => Less,
                Loss(_) => Greater,
                Draw => Equal,
                Playing(ov) => {
                    if ov == 0.0 {
                        Equal
                    } else if ov < 0.0 {
                        Greater
                    } else {
                        Less
                    }
                }
            },
            Playing(sv) => match *other {
                Win(_) => Less,
                Loss(_) => Greater,
                Draw => {
                    if sv == 0.0 {
                        Equal
                    } else if sv < 0.0 {
                        Less
                    } else {
                        Greater
                    }
                }
                Playing(ov) => {
                    if sv < ov {
                        Less
                    } else if sv > ov {
                        Greater
                    } else {
                        Equal
                    }
                }
            },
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
        Playing(-1.0),
        Playing(-0.5),
        Draw,
        Playing(0.5),
        Playing(1.0),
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
            assert!(value < Playing(0.0));
        } else if value > Draw {
            assert!(value > Playing(0.0));
        } else {
            assert!(value == Playing(0.0));
        }
    }
}

impl PartialEq for PosnValue {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Equal
    }
}

impl Eq for PosnValue {}

/// Position evaluation weights. Each searching player owns
/// an `Eval`, and its search keeps the evaluation of the
/// position it is at up to date, move by move, with
/// `move_delta()`.
///
/// Weights files are TOML, and name each weight, so that a
/// hand-edited file cannot get them mixed up. Every piece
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
/// ```
///
/// The `[mobility]` section may also give `exact = true`, to
/// count the legal moves at each leaf of the search rather
/// than estimate them: see `evaluate()`.
///
/// Under `[position]`, `center` gives the bonus for a non-king
/// piece on b3, c3, d3, b4, c4 or d4 (default 0).
/// `hanging` gives the fraction of the most valuable attacked,
/// undefended enemy piece to credit at a leaf (default 0).
///
/// An optional `[search]` section holds search settings that
/// go with the weights, so that each side of a self-play
/// match can have its own. `deterministic` disables shuffling
/// and breaks ties algebraically for repeatable fixed-depth
/// searches (default false). `late_moves` turns on late move
/// pruning near the leaves (default 0, off), and
/// `late_depth` says how near (default 2): see
/// `late_move_limit()`.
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
    piece_values: [f32; NRANKS - 1],
    /// Bonus for a pawn a step from promotion.
    advanced_pawn: f32,
    /// Bonus for occupying one of the six center squares.
    center: f32,
    /// Fraction of the best hanging capture's material value.
    hanging: f32,
    /// Value of each legal move of the side on move beyond
    /// its opponent's.
    mobility: f32,
    /// Count legal moves at search leaves rather than
    /// estimate them.
    exact_mobility: bool,
    /// Order tied moves algebraically and disable shuffling.
    pub deterministic: bool,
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
    #[serde(default)]
    pawns: PawnValues,
    #[serde(default)]
    mobility: MobilityValues,
    #[serde(default)]
    position: PositionValues,
    #[serde(default)]
    search: SearchSettings,
}

/// Optional positional bonuses.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct PositionValues {
    center: f32,
    hanging: f32,
}

/// The search settings in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct SearchSettings {
    deterministic: bool,
    late_moves: usize,
    late_depth: usize,
}

impl Default for SearchSettings {
    fn default() -> Self {
        SearchSettings {
            deterministic: Eval::DEFAULT.deterministic,
            late_moves: Eval::DEFAULT.late_moves,
            late_depth: Eval::DEFAULT.late_depth,
        }
    }
}

/// The mobility weights in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct MobilityValues {
    moves: f32,
    exact: bool,
}

impl Default for MobilityValues {
    fn default() -> Self {
        MobilityValues {
            moves: Eval::DEFAULT.mobility,
            exact: Eval::DEFAULT.exact_mobility,
        }
    }
}

/// The pawn bonuses in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct PawnValues {
    advanced: f32,
}

impl Default for PawnValues {
    fn default() -> Self {
        PawnValues {
            advanced: Eval::DEFAULT.advanced_pawn,
        }
    }
}

/// The piece values in an evaluation weights file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PieceValues {
    pawn: f32,
    knight: f32,
    bishop: f32,
    rook: f32,
    queen: f32,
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
            pawns,
            mobility,
            position,
            search,
        } = toml::from_str(s)?;
        Ok(Eval {
            piece_values: [p.pawn, p.knight, p.bishop, p.rook, p.queen],
            advanced_pawn: pawns.advanced,
            center: position.center,
            hanging: position.hanging,
            mobility: mobility.moves,
            exact_mobility: mobility.exact,
            deterministic: search.deterministic,
            late_moves: search.late_moves,
            late_depth: search.late_depth,
        })
    }
}

impl Eval {
    /// The hand-picked weights the engine used before it had
    /// any weights but the pieces'.
    pub const ORIGINAL: Eval = Eval {
        piece_values: [1.0, 1.5, 3.0, 4.0, 6.0],
        advanced_pawn: 0.0,
        center: 0.0,
        hanging: 0.0,
        mobility: 0.0,
        exact_mobility: false,
        deterministic: false,
        late_moves: 0,
        late_depth: 2,
    };

    /// The weights used when none are given: the original
    /// piece values, with the default weights for the rest.
    pub const DEFAULT: Eval = Eval {
        advanced_pawn: 1.0,
        mobility: 0.1,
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
    pub fn piece_value(&self, piece: Piece) -> f32 {
        match piece.rank {
            King => panic!("king has no defined value"),
            r => self.piece_values[r as usize],
        }
    }

    /// A piece's material value and bonuses that depend only
    /// on its square. The same calculation serves a full
    /// evaluation and both ends of a move.
    fn square_value(&self, square: Square, at: Loc) -> f32 {
        match square {
            Empty => 0.0,
            Full(piece) if piece.rank == King => 0.0,
            Full(piece) => {
                let advanced_row = match piece.color {
                    White => NROWS - 2,
                    Black => 1,
                };
                let mut value = self.piece_value(piece);
                if piece.rank == Pawn && at.r == advanced_row {
                    value += self.advanced_pawn;
                }
                if (2..=3).contains(&at.r) && (1..=3).contains(&at.c) {
                    value += self.center;
                }
                value
            }
        }
    }

    /// Material and square bonuses for the given side, less
    /// those for its opponent.
    pub fn material(&self, board: &Board, on_move: Color) -> f32 {
        let mut value = 0.0;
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

    /// Score a leaf for the side on move. Add mobility and
    /// hanging captures to the material and square bonuses
    /// already kept up to date by the search.
    ///
    /// `estimates` are the numbers of legal moves of the side
    /// on move and of its opponent, if known, as a search
    /// knows them from the positions two plies and one ply
    /// before. Unless mobility is exact, they stand in for
    /// the counts in this position, which are generated only
    /// when not known: each costs a move generation.
    pub fn evaluate(
        &self,
        board: &Board,
        on_move: Color,
        material: f32,
        estimates: (Option<usize>, Option<usize>),
    ) -> f32 {
        let mut value = material;
        if self.mobility != 0.0 {
            let count = |estimate: Option<usize>, color: Color| match estimate {
                Some(n) if !self.exact_mobility => n,
                _ => board.move_count(color),
            };
            let own = count(estimates.0, on_move) as f32;
            let theirs = count(estimates.1, on_move.opponent()) as f32;
            value += self.mobility * (own - theirs);
        }
        if self.hanging != 0.0 {
            // Only the side on move can cash in a threat now,
            // and it can take at most one piece this turn.
            let best = board
                .hanging(on_move)
                .map(|piece| self.piece_value(piece))
                .fold(0.0, f32::max);
            value += self.hanging * best;
        }
        value
    }

    /// Change in material and square bonuses for the mover.
    /// The move and undo record together describe both old
    /// squares, including the pawn in a promotion.
    pub fn move_delta(&self, posn: &Posn, m: &Move, undo: &Undo) -> f32 {
        let (source, dest) = undo.squares(m, posn.on_move.opponent());
        assert!(dest.rank() != Some(King));
        self.square_value(m.destination(source), m.end()) - self.square_value(source, m.start())
            + self.square_value(dest, m.end())
    }
}

impl PosnValue {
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
    assert_eq!(advanced.advanced_pawn, 2.5);
    assert!(good.replace("advanced", "advance").parse::<Eval>().is_err());
    let mobile: Eval = good.replace("moves = 0.0", "moves = 0.25").parse().unwrap();
    assert_eq!(mobile.mobility, 0.25);
    assert!(good.replace("moves =", "move =").parse::<Eval>().is_err());
    let exact: Eval = format!("{}exact = true\n", good).parse().unwrap();
    assert!(exact.exact_mobility);
    assert!(!mobile.deterministic);
    let ordered: Eval = format!("{good}\n[search]\ndeterministic = true\n")
        .parse()
        .unwrap();
    assert!(ordered.without_pruning().deterministic);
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
fn center_occupation() {
    let eval: Eval = include_str!("../../evals/center.toml").parse().unwrap();
    let mut posn: Posn = "1 W\n.....\n.....\n..kp.\n.K...\n...P.\n.....\n"
        .parse()
        .unwrap();
    // Neither king counts. Black alone has a central pawn.
    assert_eq!(eval.material(&posn.board, White), -0.5);
    let m = posn.parse_move("d2-d3").unwrap();
    let (_, undo) = posn.make_move(&m);
    assert_eq!(eval.move_delta(&posn, &m, &undo), 0.5);
    assert_eq!(eval.material(&posn.board, Black), 0.0);
}

#[test]
fn best_hanging_capture() {
    let mut eval: Eval = include_str!("../../evals/hanging.toml").parse().unwrap();
    eval.mobility = 0.0;
    // The c3 pawn attacks both b4 and d4. The rook also
    // attacks d4. Score just the more valuable victim, once.
    let board: Board = "....k\n.....\n.p.n.\n..P..\n...R.\nK....\n"
        .parse()
        .unwrap();
    assert_eq!(board.hanging(White).count(), 2);
    let bonus = |eval: &Eval, board: &Board, side| eval.evaluate(board, side, 0.0, (None, None));
    assert_eq!(bonus(&eval, &board, White), 0.625 * 2.41);
    assert_eq!(bonus(&eval, &board.flip(), Black), 0.625 * 2.41);
    // The choice follows the configured values, even when
    // the pawn is worth more than the knight.
    eval.piece_values[Pawn as usize] = 3.0;
    assert_eq!(bonus(&eval, &board, White), 0.625 * 3.0);
}

#[test]
fn hanging_requires_attack_and_no_defense() {
    let eval: Eval = include_str!("../../evals/center-hanging.toml")
        .parse()
        .unwrap();
    let bonus = |rows: &str| {
        let board: Board = rows.parse().unwrap();
        eval.evaluate(&board, White, 0.0, (Some(0), Some(0)))
    };
    // A loose queen. Neither a pawn push nor the extra
    // orthogonal bishop step is an attack.
    assert_eq!(bonus("....k\n.....\n.Bq..\n..P..\n.....\nK....\n"), 0.0);
    // The same two moves cannot defend a queen either.
    // Only its material value enters the bonus.
    assert_eq!(
        bonus("....k\n..p..\n.bq..\n.....\n..R..\nK....\n"),
        0.625 * 6.26
    );
    // Defenses by a pawn, a sliding piece and a king.
    assert_eq!(bonus("....k\n.p...\n..q..\n.....\n..R..\nK....\n"), 0.0);
    assert_eq!(bonus("..r.k\n.....\n..q..\n.....\n..R..\nK....\n"), 0.0);
    assert_eq!(bonus(".....\n...k.\n..q..\n.....\n..R..\nK....\n"), 0.0);
    // An attack on the king is for search to resolve.
    assert_eq!(bonus("..k..\n.....\n.....\n.....\n..R..\nK....\n"), 0.0);
}

#[test]
fn move_delta_tracks_material() {
    // Values chosen to be exact in binary, so that
    // incremental and full sums agree exactly.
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
