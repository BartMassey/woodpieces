// Copyright © 2017 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

// Wood Pieces

//! Negamax player.

use super::clock::{MIN_DEPTH, Timer};
use crate::board::*;
use crate::eval::*;
use crate::game::representation::Killer;
use crate::moves::*;
use crate::player::*;
use crate::posn::*;
use crate::tablebase::*;
use crate::ttable::*;

use std::cell::RefCell;
use std::cmp::*;
use std::collections::VecDeque;
use std::rc::Rc;

/// Check the clock often enough for short searches, and
/// before possible disk I/O for endgame tables.
const TIMER_CHECK_INTERVAL: usize = 256;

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
    /// Cumulative root attempts, including retries.
    pub root_searches: usize,
    /// Active only for timed iterative deepening.
    pub(super) search_timer: Option<Timer>,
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
    gain: i32,
    attacker: i32,
}

impl Tactical {
    fn new(posn: &Posn, eval: &Eval, m: Move) -> Self {
        let (source, dest) = posn.board.move_squares(&m, posn.on_move);
        let Full(piece) = source else { unreachable!() };
        let king_capture = dest.rank() == Some(King);
        let mut gain = match dest {
            Full(victim) if !king_capture => eval.piece_value(victim),
            _ => 0,
        };
        if piece.rank.promotes_on(m.end().r) {
            gain += eval.piece_value(Piece {
                rank: Queen,
                ..piece
            }) - eval.piece_value(piece);
        }
        let attacker = if piece.rank == King {
            i32::MAX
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
            .then_with(|| self.gain.cmp(&other.gain))
            .then_with(|| other.attacker.cmp(&self.attacker))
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

/// Two distinct quiet moves that caused beta cutoffs at this
/// ply, most recent first. A move that refuted one line may
/// also refute a sibling.
#[derive(Default)]
pub(crate) struct Killers([Option<Killer>; 2]);

impl Killers {
    fn remember(&mut self, board: &Board, m: &Move) {
        if self.0[0].as_ref().is_some_and(|k| k.matches(board, m)) {
            return;
        }
        self.0[1] = self.0[0].replace(Killer::new(board, m));
    }
}

/// Try the previous iteration's best move at the root, then
/// tactical moves. A cutoff here saves probing the
/// transposition table for every quiet move. Of the remaining
/// moves, try those with a table entry in order of promise,
/// then killers, then the rest in their original order.
struct MovePicker {
    first: Option<Move>,
    tactical: Vec<Tactical>,
    guessed: Vec<(PosnValue, Move)>,
    quiet: VecDeque<Move>,
    probe: bool,
    killer_slot: usize,
}

impl MovePicker {
    fn new(
        posn: &Posn,
        eval: &Eval,
        mut moves: Vec<Move>,
        depth: usize,
        previous: Option<&Move>,
    ) -> Self {
        // Pull this move out before sorting or partitioning.
        // Even a quiet best move goes ahead of all captures,
        // and it must not turn up again in any later stage.
        let first = previous.and_then(|best| {
            let i = moves.iter().position(|m| m == best)?;
            Some(moves.remove(i))
        });
        // Generation order differs between the boards. For
        // reproducible tests, start with the same order before
        // breaking ties in any of the stages. Otherwise
        // preserve generation order or a deliberate shuffle.
        if eval.deterministic {
            moves.sort_unstable_by_key(Move::algebraic_key);
        }
        let tactical = moves
            .extract_if(.., |m| posn.board.changes_material(m))
            .map(|m| Tactical::new(posn, eval, m))
            .collect();
        Self {
            first,
            tactical,
            guessed: Vec::new(),
            quiet: moves.into(),
            probe: depth >= 2,
            killer_slot: 0,
        }
    }

    /// Only the previous best move can be quiet while
    /// there are still tactical moves waiting.
    fn next_is_quiet(&self, board: &Board) -> bool {
        match &self.first {
            Some(m) => !board.changes_material(m),
            None => self.tactical.is_empty(),
        }
    }

    /// Ask for each quiet move's table value just once, when
    /// we reach the quiet moves. Passing a function lets the
    /// recursive search update the table between calls.
    fn next(
        &mut self,
        board: &Board,
        killers: &Killers,
        mut guess: impl FnMut(&Move) -> Option<PosnValue>,
    ) -> Option<Move> {
        if let Some(m) = self.first.take() {
            return Some(m);
        }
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
        // Match only against legal quiet moves still waiting.
        // A killer may be illegal here, capture or promote, or
        // already have been searched as a table move.
        while let Some(Some(killer)) = killers.0.get(self.killer_slot) {
            self.killer_slot += 1;
            if let Some(i) = self.quiet.iter().position(|m| killer.matches(board, m)) {
                return self.quiet.remove(i);
            }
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

/// Observations from fixed-depth search. For a played move the
/// board already shows the child, but depth still belongs to
/// the parent. All scores are relative to the mover.
pub enum SearchEvent<'a> {
    Probe(Probe),
    Generated(usize),
    Played(&'a Move, Option<GameEnd>),
    Improved(&'a Move),
    Scored(PosnValue, Bound),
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
            root_searches: 0,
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
        self.iteration(posn, depth, window, &mut Vec::new(), None)
    }

    /// A fixed-depth search starts fresh. Iterative deepening
    /// keeps the same killers across iterations of one root,
    /// indexed by distance from that root, not remaining depth.
    /// Only the root gets the previous iteration's best move.
    pub(super) fn iteration(
        &mut self,
        posn: &mut Posn,
        depth: usize,
        window: (PosnValue, PosnValue),
        killers: &mut Vec<Killers>,
        previous: Option<&Move>,
    ) -> NegamaxResult {
        self.observe_iteration(posn, depth, window, killers, previous, &mut |_, _, _| {})
    }

    /// The ordinary player supplies a no-op, compiled away.
    /// Observers must discard incomplete iterations on timeout.
    pub(crate) fn observe_iteration(
        &mut self,
        posn: &mut Posn,
        depth: usize,
        window: (PosnValue, PosnValue),
        killers: &mut Vec<Killers>,
        previous: Option<&Move>,
        observe: &mut impl FnMut(&Posn, usize, SearchEvent),
    ) -> NegamaxResult {
        self.root_searches += 1;
        killers.resize_with(depth.min(usize::from(MAX_PLIES)), Killers::default);
        let score = self.eval.material(&posn.board, posn.on_move);
        self.search(posn, depth, window, score, (killers, previous), observe)
    }

    /// The search behind `negamax()`. `score` is the
    /// material value of `posn` for the side on move, kept up
    /// to date move by move. Mobility is counted at the leaf.
    fn search(
        &mut self,
        posn: &mut Posn,
        depth: usize,
        (alpha, beta): (PosnValue, PosnValue),
        score: i32,
        (killers, previous): (&mut [Killers], Option<&Move>),
        observe: &mut impl FnMut(&Posn, usize, SearchEvent),
    ) -> NegamaxResult {
        if unsafe { CHECK_INCREMENTAL_EVAL } {
            let full = self.eval.material(&posn.board, posn.on_move);
            if score != full {
                panic!("incremental value {} full value {}\n{}", score, full, posn);
            }
        }
        self.nodes_searched += 1;
        // Check for timeout.
        if let Some(timer) = &self.search_timer
            && self.search_depth > MIN_DEPTH
            && (depth == self.search_depth
                || self.nodes_searched.is_multiple_of(TIMER_CHECK_INTERVAL)
                || self
                    .tablebase
                    .as_ref()
                    .is_some_and(|tb| posn.npieces <= tb.borrow().max_pieces()))
            && timer.expired()
        {
            return NegamaxTimeout;
        }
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
        // Depth prune.
        if depth == 0 {
            assert!(!top_level);
            return NegamaxValue(self.eval.evaluate(posn, score));
        };
        let context = SearchContext::new(posn, depth);
        // The root must find a move, which the table does
        // not store. Elsewhere a hit may settle the search
        // or just narrow the window. Classify the result
        // below against the window we actually searched.
        let (alpha, beta) = match &self.ttable {
            Some(table) if !top_level => {
                let probe = table.lookup(posn.hash, (alpha, beta), context);
                if probe != Probe::Window(alpha, beta) {
                    observe(posn, depth, SearchEvent::Probe(probe));
                }
                match probe {
                    Probe::Cutoff(value) => return NegamaxValue(value),
                    Probe::Window(a, b) => (a, b),
                }
            }
            _ => (alpha, beta),
        };
        // Check ab if required.
        if self.ab && self.check_ab {
            let mut player = NegamaxPlayer {
                search_depth: self.search_depth,
                ab: true,
                color: self.color,
                check_ab: false,
                nodes_searched: 0,
                root_searches: 0,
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
        observe(posn, depth, SearchEvent::Generated(moves.len()));
        if moves.is_empty() {
            observe(posn, depth, SearchEvent::Scored(Loss(0), Exact));
            if let Some(ref mut ttable) = self.ttable {
                ttable.insert(posn.hash, Loss(0), Exact, context)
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
        let mut picker = MovePicker::new(posn, &self.eval, moves, depth, previous);
        let (here, below) = killers.split_first_mut().unwrap();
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
            let quiet = picker.next_is_quiet(&posn.board);
            if quiet {
                if let Some(limit) = late_limit
                    && quiet_searched >= limit
                    && !matches!(best_value, Loss(_))
                {
                    break;
                }
                quiet_searched += 1;
            }
            let Some(m) = picker.next(&posn.board, here, |m| {
                self.ttable.as_ref()?.guess(posn.hash_after(m))
            }) else {
                break;
            };
            let (result, undo) = posn.make_move(&m);
            observe(posn, depth, SearchEvent::Played(&m, result));
            let v = match result {
                None => {
                    let child_score = -(score + self.eval.move_delta(posn, &m, &undo));
                    // Only a move better than both alpha and
                    // the best move so far matters.
                    let floor = max(move_alpha, best_value);
                    let window = (move_beta.negate(), floor.negate());
                    let v_opp =
                        self.search(posn, depth - 1, window, child_score, (below, None), observe);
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
                observe(posn, depth, SearchEvent::Improved(&m));
                let cutoff = self.ab && best_value >= move_beta;
                if cutoff && quiet {
                    here.remember(&posn.board, &m);
                }
                if top_level {
                    best_move = Some(m);
                };
                if cutoff {
                    break;
                };
            };
        }
        let best_value = one_ply_longer(best_value);
        // Save result in ttable. Every move that was not
        // searched to an exact value was cut off below the
        // best value found, or below alpha, so a value
        // outside the window is a bound.
        let bound = if best_value <= alpha {
            Upper
        } else if best_value >= beta {
            Lower
        } else {
            Exact
        };
        observe(posn, depth, SearchEvent::Scored(best_value, bound));
        if let Some(ref mut ttable) = self.ttable {
            ttable.insert(posn.hash, best_value, bound, context)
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
mod regression;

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
            let mut picker = MovePicker::new(&posn, &eval, moves, depth, None);
            // The capturing promotion comes first, followed
            // by the quiet promotion. Neither needs the table.
            for name in ["e5-d6", "e5-e6"] {
                let m = picker
                    .next(&posn.board, &Killers::default(), |_| {
                        panic!("premature table probe")
                    })
                    .unwrap();
                assert_eq!(m.to_string(), name);
            }
            let mut probes = 0;
            let mut names = Vec::new();
            while let Some(m) = picker.next(&posn.board, &Killers::default(), |m| {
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
    fn previous_best_precedes_captures_exactly_once() {
        let posn: Posn = "1 W\nk..n.\n....P\n.....\n.....\nP..PP\n.N..K\n"
            .parse()
            .unwrap();
        for best in ["d2-d3", "e5-e6", "e5-d6"] {
            let previous = posn.parse_move(best).unwrap();
            let moves = posn.movegen();
            let count = moves.len();
            let mut eval = Eval::default();
            eval.deterministic = true;
            let mut picker = MovePicker::new(&posn, &eval, moves, 2, Some(&previous));
            let killers = Killers::default();
            assert_eq!(picker.next_is_quiet(&posn.board), best == "d2-d3");
            let first = picker.next(&posn.board, &killers, |_| panic!("premature probe"));
            assert_eq!(first, Some(previous));
            assert!(!picker.next_is_quiet(&posn.board));
            let mut searched = 1;
            while let Some(m) = picker.next(&posn.board, &killers, |_| Some(Draw)) {
                assert_ne!(m.to_string(), best);
                searched += 1;
            }
            assert_eq!(searched, count);
        }
    }

    #[test]
    fn killers_follow_table_moves_and_match_the_mover() {
        let posn = Posn::initial();
        let mut killers = Killers::default();
        let order = |posn: &Posn, killers: &Killers, table_move: &str| {
            let moves = ["a2-a3", "b2-b3", "c2-c3", "d2-d3", "e2-e3"]
                .map(|name| posn.parse_move(name).unwrap());
            let mut picker = MovePicker::new(posn, &Eval::default(), moves.into(), 2, None);
            let mut names = Vec::new();
            while let Some(m) = picker.next(&posn.board, killers, |m| {
                (m.to_string() == table_move).then_some(Draw)
            }) {
                names.push(m.to_string());
            }
            names
        };
        // Evict the oldest, ignore a repeated first killer,
        // then promote the second one to first.
        for name in ["c2-c3", "d2-d3", "e2-e3", "e2-e3", "d2-d3"] {
            killers.remember(&posn.board, &posn.parse_move(name).unwrap());
        }
        assert_eq!(
            order(&posn, &killers, "b2-b3"),
            ["b2-b3", "d2-d3", "e2-e3", "a2-a3", "c2-c3"]
        );
        assert_eq!(
            order(&posn, &killers, "e2-e3"),
            ["e2-e3", "d2-d3", "a2-a3", "b2-b3", "c2-c3"]
        );

        // A rook can also play d2-d3. Only the pawn earned
        // that killer slot, so the rook waits its turn.
        let other: Posn = "1 W\nkqbnr\nppppp\n.....\n.....\nPPPRP\nRNBQK\n"
            .parse()
            .unwrap();
        assert_eq!(
            order(&other, &killers, "b2-b3"),
            ["b2-b3", "e2-e3", "a2-a3", "c2-c3", "d2-d3"]
        );
    }

    #[test]
    fn only_quiet_cutoffs_supply_killers() {
        let mut player = NegamaxPlayer::new(1, true, White, None);
        player.eval.deterministic = true;
        let mut posn = Posn::initial();
        let mut killers = Vec::new();
        let cutoff = (Loss(0), Loss(1));
        player.iteration(&mut posn, 1, cutoff, &mut killers, None);
        let first = posn.parse_move("a2-a3").unwrap();
        assert!(
            killers[0].0[0]
                .as_ref()
                .unwrap()
                .matches(&posn.board, &first)
        );

        // The next iteration adds a ply but keeps the root
        // slot. The full window gives no new root cutoff.
        player.search_depth = 2;
        player.iteration(&mut posn, 2, (Loss(0), Win(0)), &mut killers, None);
        assert_eq!(killers.len(), 2);
        assert!(
            killers[0].0[0]
                .as_ref()
                .unwrap()
                .matches(&posn.board, &first)
        );
        assert!(killers[1].0[0].is_some());

        let mut promotion: Posn = "1 W\nk....\n....P\n.....\n.....\n.....\n....K\n"
            .parse()
            .unwrap();
        player.search_depth = 1;
        let mut fresh = Vec::new();
        player.iteration(&mut promotion, 1, cutoff, &mut fresh, None);
        assert!(fresh[0].0[0].is_none());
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
        let mut picker = MovePicker::new(&posn, &Eval::default(), moves, 1, None);
        let mut names = Vec::new();
        while let Some(m) = picker.next(&posn.board, &Killers::default(), |_| None) {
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
        let mut player = IDPlayer::new(
            SearchLimit::MoveTime(std::time::Duration::from_millis(100)),
            White,
        );
        assert!(matches!(player.select_move(&mut posn), GameOver(Loss(0))));
    }

    #[test]
    fn move_40_rule() {
        let mut posn = Posn::initial();
        assert_eq!(plies_left(&posn), MAX_PLIES);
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
        let disk = DiskTablebase::open(&dir).unwrap();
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
        regression::compare(&mut posn, Eval::default(), 2, Some(tablebase.clone()));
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
        // The root shortcut leaves draws to normal move
        // ordering. Exact child scores still settle this
        // draw on the first iteration, even with a clock.
        let mut search = player(White);
        search.search_timer = Some(Timer::managed(std::time::Duration::from_secs(60), &late, 0));
        assert!(matches!(
            search.deepen(&mut late, 4),
            NextMove(_, Some(Draw))
        ));
        assert_eq!(search.search_depth, 1);
        assert_eq!(search.root_searches, 1);
        let mut in_time = Posn::new(White, GAME_LENGTH - 7, &start);
        assert!(players[0].table_move(&mut in_time).is_some());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
