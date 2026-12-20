//! Check that pruning, transpositions and iterative deepening
//! preserve the fixed-depth minimax score.

use super::*;

const OPEN: (PosnValue, PosnValue) = (Loss(0), Win(0));

/// Score by unpruned negamax without a transposition table.
/// Trying a candidate first checks the move as well as the
/// score: it will keep first place on a tie, but lose it if
/// any other move is better.
fn reference(
    player: &mut NegamaxPlayer,
    posn: &mut Posn,
    depth: usize,
    first: Option<&Move>,
) -> PosnValue {
    player.search_depth = depth;
    let NegamaxMove(best, score) = player.iteration(posn, depth, OPEN, &mut Vec::new(), first)
    else {
        panic!("incomplete reference search");
    };
    if first.is_some() {
        assert_eq!(
            best.as_ref(),
            first,
            "suboptimal move at depth {depth}\n{posn}"
        );
    }
    score
}

/// Run both fixed-depth and iterative searches. A solved
/// position can stop deepening early, so check the depth
/// actually completed against the corresponding reference.
pub(super) fn compare(
    posn: &mut Posn,
    eval: Eval,
    depth: usize,
    tables: Option<SharedTablebase>,
) -> PosnValue {
    let original = Posn::new(posn.on_move, posn.move_num, &posn.board);
    let mut eval = eval.without_pruning();
    eval.deterministic = true;
    let player = |ab, table| {
        NegamaxPlayer::new(depth, ab, original.on_move, table)
            .with_tablebase(tables.clone())
            .with_eval(eval)
    };
    let mut plain = player(false, None);
    let expected = reference(&mut plain, posn, depth, None);
    for (use_table, warm) in [(false, false), (true, false), (true, true)] {
        for iterative in [false, true] {
            let mut search = player(
                true,
                use_table.then(|| Box::new(TTable::with_capacity(1 << 12))),
            );
            if warm {
                // Leave entries from both sides of the requested
                // depth, including deeper scores on the main line.
                for other in [depth - 1, depth + 1] {
                    search.search_depth = other;
                    search.select_move(posn);
                }
            }
            search.search_depth = depth;
            let result = if iterative {
                search.deepen(posn, depth)
            } else {
                search.select_move(posn)
            };
            let reached = search.search_depth;
            let (candidate, score) = match &result {
                NextMove(m, Some(v)) => {
                    assert!(posn.movegen().contains(m));
                    (Some(m), *v)
                }
                GameOver(v) => {
                    assert!(posn.movegen().is_empty());
                    (None, *v)
                }
                _ => panic!("missing score"),
            };
            assert!(*posn == original, "search changed the position");
            assert!(reached == depth || (iterative && score.terminal()));
            let optimum = reference(&mut plain, posn, reached, candidate);
            assert_eq!(
                score, optimum,
                "depth {reached}, table {use_table}, warm {warm}, iterative {iterative}\n{posn}"
            );
            if reached == depth {
                assert_eq!(score, expected);
            }
            if let Some(table) = &search.ttable {
                assert_eq!(table.conflicts(), 0, "contradictory bounds\n{posn}");
            }
        }
    }
    expected
}

fn opening(line: &str) -> Posn {
    let mut posn = Posn::initial();
    for name in line.split_whitespace() {
        let m = posn.parse_move(name).unwrap();
        assert!(posn.make_move(&m).0.is_none());
    }
    posn
}

fn weights(exact: bool) -> Eval {
    let file = include_str!("../../../../evals/see.toml");
    file.replace("[mobility]", &format!("[mobility]\nexact = {exact}"))
        .parse()
        .unwrap()
}

#[test]
fn different_horizons() {
    for exact in [false, true] {
        let eval = weights(exact);
        let mut mid = opening("d2-d3 c5-c4 b1-a3 c4-d3 d1-d3 e5-e4 d3-b3");
        compare(&mut mid, eval, 3, None);
        // Each knight can return to the starting square.
        let mut cycle = opening("b1-c3 d6-c4 c3-b1 c4-d6");
        assert_eq!(cycle.hash, Posn::initial().hash);
        compare(&mut cycle, eval, 4, None);
    }
}

#[test]
fn terminal_values_and_zero() {
    for (turn, expected) in [("1 W", Win(3)), ("1 B", Loss(2)), ("40 W", Draw)] {
        let mut posn: Posn = format!("{turn}\nk....\n..Q..\n.Q...\n.....\n.....\n....K\n")
            .parse()
            .unwrap();
        let score = compare(&mut posn, Eval::ORIGINAL, 3, None);
        assert!(score.terminal());
        assert_eq!(score, expected);
    }
    let mut kings: Posn = "1 W\nk....\n.....\n.....\n.....\n.....\n....K\n"
        .parse()
        .unwrap();
    assert!(matches!(
        compare(&mut kings, Eval::ORIGINAL, 3, None),
        Playing(0)
    ));
}

#[test]
#[ignore = "full opening suite, run in release mode"]
fn all_search_starts() {
    let starts = include_str!("../../../../testing/starts-1.txt");
    for exact in [false, true] {
        let eval = weights(exact);
        for line in starts.lines() {
            compare(&mut opening(line), eval, 3, None);
        }
    }
}
