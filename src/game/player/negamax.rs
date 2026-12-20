// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Negamax player.

use crate::board::*;
use crate::eval::*;
use crate::moves::*;
use crate::player::*;
use crate::posn::*;
use crate::tablebase::*;
use crate::ttable::*;

use std::cell::RefCell;
use std::cmp::*;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::*;

/// How many nodes to search before checking the timer again
/// during ID.
const TIMER_CHECK_INTERVAL: usize = 10000;

// If true, ensure that ab-pruned result is same as unpruned
// at each search step.
pub static mut CHECK_AB: bool = false;

// If true, shuffle the move list in negamax;
pub static mut SHUFFLE_MOVES: bool = false;

// If true, shuffle the top-level move list in negamax;
pub static mut SHUFFLE_TOP: bool = true;

/// Endgame tables that several players can share.
pub type SharedTablebase = Rc<RefCell<DiskTablebase>>;

/// Negamax player state.
pub struct NegamaxPlayer {
    /// Search depth.
    pub search_depth: usize,
    /// Use alpha-beta pruning.
    pub ab: bool,
    /// Ensure select_move() is called only with positions
    /// of correct color.
    pub color: Color,
    /// Check ab pruning if requested.
    pub check_ab: bool,
    /// Node count of current search.
    pub nodes_searched: usize,
    /// Start time and duration of current search, if ID.
    pub search_timer: Option<(Instant, Duration)>,
    /// Transposition table if desired.
    pub ttable: Option<Box<TTable>>,
    /// Endgame tables if desired.
    pub tablebase: Option<SharedTablebase>,
    /// Evaluation weights.
    pub eval: Eval,
}

/// The value of a position whose best move has value `v`:
/// a win or loss one ply further away.
fn one_ply_longer(v: PosnValue) -> PosnValue {
    match v {
        Win(n) => Win(n + 1),
        Loss(n) => Loss(n + 1),
        v => v,
    }
}

/// The search window bound `bound` on a position's value,
/// as a bound on the values of its moves, which are one ply
/// shorter (see `one_ply_longer()`): a win or loss one ply
/// nearer. A move value `v` is at least `one_ply_shorter(b)`
/// exactly when `one_ply_longer(v)` is at least `b`, so the
/// search can compare move values with the window directly.
///
/// The one exception is an upper bound of `Win(0)`, which
/// no position value can reach: as a move value, it is
/// reached by capturing the king, which nothing can beat.
fn one_ply_shorter(bound: PosnValue) -> PosnValue {
    match bound {
        Win(n) if n > 0 => Win(n - 1),
        Loss(n) if n > 0 => Loss(n - 1),
        v => v,
    }
}

/// Captures and promotions. A king capture ends the game.
/// Otherwise prefer the most valuable victim, breaking ties
/// with the least valuable attacker (MVV-LVA). Add the
/// material gained by promotion to the value of the victim.
struct Tactical {
    m: Move,
    king_capture: bool,
    gain: f32,
    attacker: f32,
}

impl Tactical {
    fn new(posn: &Posn, eval: &Eval, m: Move) -> Self {
        let (source, dest) = posn.board.move_squares(&m, posn.on_move);
        let Full(piece) = source else { unreachable!() };
        let king_capture = dest.rank() == Some(King);
        let mut gain = match dest {
            Full(victim) if !king_capture => eval.piece_value(victim),
            _ => 0.0,
        };
        if piece.rank.promotes_on(m.end().r) {
            gain += eval.piece_value(Piece {
                rank: Queen,
                ..piece
            }) - eval.piece_value(piece);
        }
        let attacker = if piece.rank == King {
            f32::INFINITY
        } else {
            eval.piece_value(piece)
        };
        Self {
            m,
            king_capture,
            gain,
            attacker,
        }
    }

    fn priority(&self, other: &Self) -> Ordering {
        self.king_capture
            .cmp(&other.king_capture)
            .then_with(|| self.gain.total_cmp(&other.gain))
            .then_with(|| other.attacker.total_cmp(&self.attacker))
    }
}

/// Pick just the next move from a short list. Prefer the
/// first of equal moves and leave the other ties in order.
fn take_best<T>(moves: &mut Vec<T>, cmp: impl Fn(&T, &T) -> Ordering) -> Option<T> {
    let (i, _) = moves
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| cmp(b, a))?;
    Some(moves.remove(i))
}

/// Try tactical moves first. A cutoff here saves probing the
/// transposition table for every quiet move. Of the remaining
/// moves, try those with a table entry in order of promise,
/// then the rest in their original order.
struct MovePicker {
    tactical: Vec<Tactical>,
    guessed: Vec<(PosnValue, Move)>,
    quiet: VecDeque<Move>,
    probe: bool,
}

impl MovePicker {
    fn new(posn: &Posn, eval: &Eval, mut moves: Vec<Move>, depth: usize) -> Self {
        // Generation order differs between the boards. For
        // reproducible tests, start with the same order before
        // breaking ties in any of the three stages. Otherwise
        // preserve generation order or a deliberate shuffle.
        if eval.deterministic {
            moves.sort_unstable_by_key(Move::algebraic_key);
        }
        let tactical = moves
            .extract_if(.., |m| posn.board.changes_material(m))
            .map(|m| Tactical::new(posn, eval, m))
            .collect();
        Self {
            tactical,
            guessed: Vec::new(),
            quiet: moves.into(),
            probe: depth >= 2,
        }
    }

    /// Ask for each quiet move's table value just once, when
    /// we reach the quiet moves. Passing a function lets the
    /// recursive search update the table between calls.
    fn next(&mut self, mut guess: impl FnMut(&Move) -> Option<PosnValue>) -> Option<Move> {
        if let Some(t) = take_best(&mut self.tactical, Tactical::priority) {
            return Some(t.m);
        }
        if self.probe {
            self.probe = false;
            self.quiet.retain(|m| {
                if let Some(v) = guess(m) {
                    // The table gives the opponent's value.
                    self.guessed.push((v.negate(), m.to_owned()));
                    false
                } else {
                    true
                }
            });
        }
        if let Some((_, m)) = take_best(&mut self.guessed, |a, b| a.0.cmp(&b.0)) {
            return Some(m);
        }
        self.quiet.pop_front()
    }
}

/// Negamax returns a move at top-level and a position value
/// everywhere else.
#[derive(Clone)]
pub enum NegamaxResult {
    /// Value of the position.
    NegamaxValue(PosnValue),
    /// Some best move in position, or None if
    /// there are no moves.
    NegamaxMove(Option<Move>, PosnValue),
    /// Search timed out in ID.
    NegamaxTimeout,
}

impl NegamaxPlayer {
    /// Create a new negamax player.
    pub fn new(search_depth: usize, ab: bool, color: Color, ttable: Option<Box<TTable>>) -> Self {
        NegamaxPlayer {
            search_depth,
            ab,
            color,
            check_ab: unsafe { CHECK_AB },
            nodes_searched: 0,
            search_timer: None,
            ttable,
            tablebase: None,
            eval: Eval::default(),
        }
    }

    /// Evaluate positions with the given weights.
    pub fn with_eval(mut self, eval: Eval) -> Self {
        self.eval = eval;
        self
    }

    /// Consult the given endgame tables during search.
    pub fn with_tablebase(mut self, tablebase: Option<SharedTablebase>) -> Self {
        self.tablebase = tablebase;
        self
    }

    /// The value of the position in the endgame tables, if
    /// they have it, with the move-40 rule applied.
    fn table_value(&self, posn: &Posn) -> Option<PosnValue> {
        let tablebase = self.tablebase.as_ref()?;
        tablebase
            .borrow_mut()
            .game_value(posn)
            .unwrap_or_else(|e| panic!("endgame table lookup failed: {}", e))
    }

    /// If the endgame tables show the position is won or
    /// lost, return the best move by the tables and its
    /// value: the shortest win, or the longest loss. Returns
    /// `None` for a drawn position, a position with no
    /// moves, or one the tables do not cover.
    fn table_move(&self, posn: &mut Posn) -> Option<(Move, PosnValue)> {
        self.tablebase.as_ref()?;
        let mut best: Option<(Move, PosnValue)> = None;
        for m in posn.movegen() {
            let (result, undo) = posn.make_move(&m);
            let value = match result {
                // The game goes on. The move leads to the
                // opponent's value for the new position, one
                // ply further on.
                None => self.table_value(posn).map(|v| match v {
                    Win(n) => Loss(n + 1),
                    Loss(n) => Win(n + 1),
                    v => v,
                }),
                // The move captures the king: a win on this
                // ply.
                Some(KingCapture) => Some(Win(1)),
                Some(MoveLimit) => Some(Draw),
            };
            posn.unmake_move(&m, &undo);
            let value = value?;
            // Table play bypasses the search sort and shuffle.
            // Apply the same optional tiebreaker here too.
            if best.as_ref().is_none_or(|(other, b)| {
                value > *b
                    || (self.eval.deterministic
                        && value == *b
                        && m.algebraic_key() < other.algebraic_key())
            }) {
                best = Some((m, value));
            }
        }
        best.filter(|(_, v)| matches!(v, Win(_) | Loss(_)))
    }

    /// Return the negamax value of the given position,
    /// pruned at the given depth.
    pub fn negamax(
        &mut self,
        posn: &mut Posn,
        depth: usize,
        window: (PosnValue, PosnValue),
    ) -> NegamaxResult {
        let score = self.eval.material(&posn.board, posn.on_move);
        self.search(posn, depth, window, score, (None, None))
    }

    /// The search behind `negamax()`. `score` is the
    /// material value of `posn` for the side on move, kept up
    /// to date move by move. `mobility` estimates the number
    /// of legal moves of the side on move and of its
    /// opponent, from the moves generated at the grandparent
    /// and parent positions, where there were such
    /// positions: see `Eval::evaluate()`.
    fn search(
        &mut self,
        posn: &mut Posn,
        depth: usize,
        (alpha, beta): (PosnValue, PosnValue),
        score: f32,
        mobility: (Option<usize>, Option<usize>),
    ) -> NegamaxResult {
        if unsafe { CHECK_INCREMENTAL_EVAL } {
            let full = self.eval.material(&posn.board, posn.on_move);
            if (score - full).abs() > 1e-3 {
                panic!("incremental value {} full value {}\n{}", score, full, posn);
            }
        }
        self.nodes_searched += 1;
        // Check for timeout.
        #[allow(clippy::collapsible_if)]
        if let Some((start_time, search_duration)) = self.search_timer {
            if self.nodes_searched.is_multiple_of(TIMER_CHECK_INTERVAL) {
                if start_time.elapsed() >= search_duration {
                    return NegamaxTimeout;
                }
            }
        };
        // The top level is "special".
        assert!(depth <= self.search_depth);
        let top_level = depth == self.search_depth;
        // Endgame table lookup. Table values are exact, so
        // they end the search wherever they are found. At
        // the top level, a won or lost position is played
        // straight from the tables.
        if top_level {
            if let Some((m, value)) = self.table_move(posn) {
                return NegamaxMove(Some(m), value);
            }
        } else if let Some(value) = self.table_value(posn) {
            return NegamaxValue(value);
        }
        // TTable prune. Note that a top-level prune is
        // not useful, because there is no move there.
        if !top_level
            && let Some(ref ttable) = self.ttable
            && let Some(value) = ttable.lookup(posn.hash, (alpha, beta), depth)
        {
            return NegamaxValue(value);
        };
        // Depth prune.
        if depth == 0 {
            assert!(!top_level);
            return NegamaxValue(Playing(self.eval.evaluate(
                &posn.board,
                posn.on_move,
                score,
                mobility,
            )));
        };
        // Check ab if required.
        if self.ab && self.check_ab {
            let mut player = NegamaxPlayer {
                search_depth: self.search_depth,
                ab: true,
                color: self.color,
                check_ab: false,
                nodes_searched: 0,
                search_timer: None,
                ttable: None,
                tablebase: None,
                eval: self.eval.without_pruning(),
            };
            player.check_ab = false;
            player.search_timer = None;
            let abv = match player.negamax(posn, depth, (alpha, beta)) {
                NegamaxMove(_, v) => v,
                NegamaxValue(v) => v,
                NegamaxTimeout => panic!(
                    "unexpected timeout in \
                                              check_ab abv"
                ),
            };
            player.ab = false;
            let nmv = match player.negamax(posn, depth, (Loss(0), Win(0))) {
                NegamaxMove(_, v) => v,
                NegamaxValue(v) => v,
                NegamaxTimeout => panic!(
                    "unexpected timeout in \
                                              check_ab nmv"
                ),
            };
            // Alpha-beta must give the exact value, or a
            // lower bound at or above beta, or an upper
            // bound at or below alpha.
            let fails_high = abv >= beta && abv <= nmv;
            let fails_low = abv <= alpha && abv >= nmv;
            if abv != nmv && !fails_high && !fails_low {
                panic!(
                    "check_ab: d {}  abv {}  nmv {}  \
                       alpha {}  beta {}\n{}",
                    depth, abv, nmv, alpha, beta, posn
                );
            };
        };
        // Generate the moves, losing if there aren't any.
        let mut moves = posn.movegen();
        let nmoves = moves.len();
        if nmoves == 0 {
            if let Some(ref mut ttable) = self.ttable {
                ttable.insert(posn.hash, Loss(0), Exact, depth)
            };
            if top_level {
                return NegamaxMove(None, Loss(0));
            } else {
                return NegamaxValue(Loss(0));
            };
        };
        let shuffle =
            (unsafe { SHUFFLE_TOP } && top_level) || (unsafe { SHUFFLE_MOVES } && self.ab);
        if shuffle && !self.eval.deterministic {
            fastrand::shuffle(&mut moves);
        }
        let mut picker = MovePicker::new(posn, &self.eval, moves, depth);
        // Late move pruning: past the limit, non-captures are
        // skipped, except while every move searched loses,
        // since then a skipped move might be the one that
        // saves the king.
        let late_limit = if self.ab && !top_level {
            self.eval.late_move_limit(depth)
        } else {
            None
        };
        let mut quiet_searched = 0;
        // The actual search. Move values are compared with
        // the window as move values: see
        // `one_ply_shorter()`.
        let (move_alpha, move_beta) = (one_ply_shorter(alpha), one_ply_shorter(beta));
        let mut best_value = Loss(0);
        let mut best_move = None;
        loop {
            // Once the tactical list is empty, all remaining
            // moves are quiet, including those with guesses.
            if picker.tactical.is_empty() {
                if let Some(limit) = late_limit
                    && quiet_searched >= limit
                    && !matches!(best_value, Loss(_))
                {
                    break;
                }
                quiet_searched += 1;
            }
            let Some(m) = picker.next(|m| self.ttable.as_ref()?.guess(posn.hash_after(m))) else {
                break;
            };
            let (result, undo) = posn.make_move(&m);
            let v = match result {
                None => {
                    let child_score = -(score + self.eval.move_delta(posn, &m, &undo));
                    // Only a move better than both alpha and
                    // the best move so far matters.
                    let floor = max(move_alpha, best_value);
                    let window = (move_beta.negate(), floor.negate());
                    let child_mobility = (mobility.1, Some(nmoves));
                    let v_opp = self.search(posn, depth - 1, window, child_score, child_mobility);
                    match v_opp {
                        NegamaxValue(v) => v.negate(),
                        NegamaxTimeout => {
                            posn.unmake_move(&m, &undo);
                            return NegamaxTimeout;
                        }
                        _ => panic!("negamax returned unexpected result"),
                    }
                }
                Some(end) => end.value(),
            };
            posn.unmake_move(&m, &undo);
            if best_value == Loss(0) || v > best_value {
                best_value = v;
                if top_level {
                    best_move = Some(m);
                };
                if self.ab && best_value >= move_beta {
                    break;
                };
            };
        }
        let best_value = one_ply_longer(best_value);
        // Save result in ttable. Every move that was not
        // searched to an exact value was cut off below the
        // best value found, or below alpha, so a value
        // outside the window is a bound.
        if let Some(ref mut ttable) = self.ttable {
            let bound = if best_value <= alpha {
                Upper
            } else if best_value >= beta {
                Lower
            } else {
                Exact
            };
            ttable.insert(posn.hash, best_value, bound, depth)
        };
        // Report.
        if top_level {
            assert!(best_move.is_some());
            NegamaxMove(best_move, best_value)
        } else {
            NegamaxValue(best_value)
        }
    }
}

impl Player for NegamaxPlayer {
    // Select a move based on negamax value at target depth.
    // Expects to be called in an ongoing position.
    fn select_move(&mut self, posn: &mut Posn) -> MoveResult {
        assert!(posn.on_move == self.color);
        let depth = self.search_depth;
        match self.negamax(posn, depth, (Loss(0), Win(0))) {
            NegamaxMove(None, Playing(_)) => panic!("game over in nonterminal position"),
            NegamaxMove(None, v) => GameOver(v),
            NegamaxMove(Some(m), v) => NextMove(m, Some(v)),
            NegamaxValue(_) => panic!("failed to choose a move"),
            NegamaxTimeout => panic!("negamax_player unexpected timeout"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exhaust the picker, recording the order in which it
    /// would visit moves. Guess values are from the child's
    /// point of view.
    #[test]
    fn move_order_and_deferred_guesses() {
        let posn: Posn = "1 W\nk..n.\n....P\n.....\n.....\nP..PP\n.N..K\n"
            .parse()
            .unwrap();
        let moves = [
            "b1-c3", "e5-d6", "a2-a3", "d2-d3", "b1-a3", "e2-e3", "e5-e6",
        ];
        let pick = |deterministic, depth| {
            let mut eval = Eval::default();
            eval.deterministic = deterministic;
            let moves = moves.map(|s| posn.parse_move(s).unwrap()).into();
            let mut picker = MovePicker::new(&posn, &eval, moves, depth);
            // The capturing promotion comes first, followed
            // by the quiet promotion. Neither needs the table.
            for name in ["e5-d6", "e5-e6"] {
                let m = picker.next(|_| panic!("premature table probe")).unwrap();
                assert_eq!(m.to_string(), name);
            }
            let mut probes = 0;
            let mut names = Vec::new();
            while let Some(m) = picker.next(|m| {
                probes += 1;
                match m.to_string().as_str() {
                    "d2-d3" => Some(Draw),
                    "e2-e3" => Some(Loss(3)),
                    _ => None,
                }
            }) {
                names.push(m.to_string());
            }
            assert_eq!(probes, if depth == 1 { 0 } else { 5 });
            names
        };
        assert_eq!(
            pick(false, 1),
            ["b1-c3", "a2-a3", "d2-d3", "b1-a3", "e2-e3"]
        );
        assert_eq!(
            pick(false, 2),
            ["e2-e3", "d2-d3", "b1-c3", "a2-a3", "b1-a3"]
        );
        assert_eq!(pick(true, 2), ["e2-e3", "d2-d3", "a2-a3", "b1-a3", "b1-c3"]);
    }

    #[test]
    fn most_valuable_victim_then_least_valuable_attacker() {
        let posn: Posn = "1 W\n..k..\n..R..\n..q..\n.P..p\n..R.R\n....K\n"
            .parse()
            .unwrap();
        let moves = ["e2-e3", "c2-c4", "b3-c4", "c5-c6"];
        let moves: Vec<_> = moves
            .into_iter()
            .map(|s| posn.parse_move(s).unwrap())
            .collect();
        let mut picker = MovePicker::new(&posn, &Eval::default(), moves, 1);
        let mut names = Vec::new();
        while let Some(m) = picker.next(|_| None) {
            names.push(m.to_string());
        }
        assert_eq!(names, ["c5-c6", "b3-c4", "c2-c4", "e2-e3"]);
    }

    /// A side with no legal move loses, whatever the search.
    #[test]
    fn no_legal_moves_loses() {
        let no_moves = "1 W\n.....\n.....\n.p...\npPp..\nPRP..\nKBk..\n";
        let mut posn: Posn = no_moves.parse().unwrap();
        let mut player = NegamaxPlayer::new(3, true, White, None);
        assert!(matches!(player.select_move(&mut posn), GameOver(Loss(0))));
        let mut player = IDPlayer::new(Some(0.1), true, White, None);
        assert!(matches!(player.select_move(&mut posn), GameOver(Loss(0))));
    }

    #[test]
    fn move_40_rule() {
        let mut posn = Posn::initial();
        assert_eq!(plies_left(&posn), 2 * GAME_LENGTH);
        posn.move_num = GAME_LENGTH;
        posn.on_move = Black;
        assert_eq!(plies_left(&posn), 1);
        assert!(in_game(Win(5), 5) == Win(5));
        assert!(in_game(Win(5), 4) == Draw);
        assert!(in_game(Loss(6), 5) == Draw);
        assert!(in_game(Loss(0), 0) == Loss(0));
        assert!(in_game(Draw, 80) == Draw);
    }

    /// Players using the tables must win a won position in
    /// exactly the number of plies the table gives, with
    /// each side playing from the tables, and must give up
    /// the tables at the root when the game is too short
    /// for the win.
    #[test]
    fn players_follow_tables() {
        let dir =
            std::env::temp_dir().join(format!("woodpieces-negamax-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let krk: Material = "KRk".parse().unwrap();
        let mut built = Tablebase::with_dir(&dir);
        built.build(krk).unwrap();
        let disk = DiskTablebase::open(&dir, 1000).unwrap();
        let tablebase: SharedTablebase = Rc::new(RefCell::new(disk));

        // Find a won position of middling length.
        let start = place_all(krk)
            .into_iter()
            .find(|b| built.value(b, White) == Some(Win(15)))
            .expect("no position won in 15");

        let player = |color| {
            NegamaxPlayer::new(1, true, color, None).with_tablebase(Some(tablebase.clone()))
        };
        let mut players = [player(White), player(Black)];
        // Both the rook on e2 and the king on b3 can capture
        // the black king. A row-by-row scan finds the rook
        // first, but b3-c2 comes first alphabetically.
        let mut tied: Posn = "1 W\n.....\n.....\n.....\n.K...\n..k.R\n.....\n"
            .parse()
            .unwrap();
        players[0].eval.deterministic = true;
        let (m, value) = players[0].table_move(&mut tied).unwrap();
        assert_eq!(m.to_string(), "b3-c2");
        assert!(value == Win(1));

        let mut posn = Posn::new(White, 1, &start);
        let mut expected = Win(15);
        let mut plies = 0;
        loop {
            let side = posn.on_move as usize;
            let NextMove(m, Some(value)) = players[side].select_move(&mut posn) else {
                panic!("no table move\n{}", posn);
            };
            assert!(value == expected, "{} != {}\n{}", value, expected, posn);
            plies += 1;
            let (result, _) = posn.make_move(&m);
            if let Some(KingCapture) = result {
                break;
            }
            expected = match expected {
                Win(n) => Loss(n - 1),
                Loss(n) => Win(n - 1),
                v => v,
            };
        }
        assert_eq!(plies, 15);
        assert_eq!(posn.on_move, Black);

        // Too near the end of the game for the win: the
        // tables give no move at the root.
        let mut late = Posn::new(White, GAME_LENGTH - 6, &start);
        assert_eq!(plies_left(&late), 14);
        assert!(players[0].table_move(&mut late).is_none());
        let mut in_time = Posn::new(White, GAME_LENGTH - 7, &start);
        assert!(players[0].table_move(&mut in_time).is_some());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
