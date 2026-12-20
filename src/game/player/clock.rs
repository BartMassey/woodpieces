//! Allocate a move's time and decide between completed
//! depths whether to start another MTD(f) iteration.

use crate::posn::Posn;
use crate::tablebase::plies_left;
use std::time::{Duration, Instant};

/// A timed search may stop earlier only for a proven result.
pub(super) const MIN_DEPTH: usize = 4;

pub(super) struct Timer {
    start: Instant,
    limit: Duration,
    forecast: Option<Forecast>,
}

/// All probes at one depth count as a single iteration.
/// The player's node count spans moves, so start counting
/// from the total at the beginning of this turn.
struct Forecast {
    target: Duration,
    elapsed: Duration,
    nodes: usize,
    last_count: usize,
}

/// Estimate how many turns, including this one, will still
/// need substantial search. Many games are solved well before
/// move 40, often before reaching a tablebase position.
fn search_turns(turns: u32, pieces: usize) -> u32 {
    // Fit to five-minute games (see testing/README.md).
    // Round up and stop discounting below twelve pieces.
    // Sparse positions can still require a long search,
    // especially with short clocks or missing tables.
    let pieces = pieces.max(12) as u32;
    (turns * (pieces + 3)).div_ceil(36).min(turns)
}

impl Timer {
    pub(super) fn fixed(limit: Duration) -> Self {
        Self {
            start: Instant::now(),
            limit,
            forecast: None,
        }
    }

    pub(super) fn managed(left: Duration, posn: &Posn, nodes: usize) -> Self {
        let turns = u32::from(plies_left(posn)).div_ceil(2).max(1);
        // Leave time for sending moves and for the minimum
        // search on later turns, even on a very short clock.
        let reserve = (left / 20).max(Duration::from_millis(100));
        let available = left.saturating_sub(reserve);
        let target = available / search_turns(turns, posn.npieces);
        Self {
            start: Instant::now(),
            limit: target.saturating_add(target / 2).min(available),
            forecast: Some(Forecast {
                target,
                elapsed: Duration::ZERO,
                nodes,
                last_count: 0,
            }),
        }
    }

    /// Once started, a depth has the whole allowance,
    /// including the extra half turn.
    pub(super) fn expired(&self) -> bool {
        self.start.elapsed() >= self.limit
    }

    /// Collect the early iteration costs too, so the first
    /// optional depth has a forecast.
    pub(super) fn next_depth(&mut self, depth: usize, nodes: usize) -> bool {
        let Some(forecast) = &mut self.forecast else {
            return depth < MIN_DEPTH || !self.expired();
        };
        forecast.fits(depth, nodes, self.start.elapsed(), self.limit) || depth < MIN_DEPTH
    }
}

impl Forecast {
    fn fits(&mut self, depth: usize, nodes: usize, elapsed: Duration, limit: Duration) -> bool {
        if elapsed >= self.target {
            return false;
        }
        let count = nodes - self.nodes;
        let cost = elapsed - self.elapsed;
        // Expect three times as many nodes per ply. For
        // depths six and up, take the geometric mean of
        // 3 times the latest count and 9 times the preceding
        // one. This smooths out odd/even fluctuations.
        let predicted = if depth < 5 {
            3.0 * count as f64
        } else {
            (27.0 * count as f64 * self.last_count as f64).sqrt()
        };
        self.elapsed = elapsed;
        self.nodes = nodes;
        self.last_count = count;

        // Use the node rate of the last completed depth.
        cost.as_secs_f64() * predicted <= (limit - elapsed).as_secs_f64() * count as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Black, White};
    use std::time::Duration as D;

    #[test]
    fn reserve_and_turns() {
        let start = Posn::initial();
        assert_eq!(search_turns(40, start.npieces), 26);
        let clock = Timer::managed(D::from_secs(26), &start, 0);
        assert_eq!(clock.forecast.unwrap().target, D::from_millis(950));
        assert_eq!(clock.limit, D::from_millis(1425));
        for side in [White, Black] {
            let posn = Posn::new(side, 40, &start.board);
            let clock = Timer::managed(D::from_secs(1), &posn, 0);
            assert_eq!(clock.limit, D::from_millis(900));
            assert_eq!(clock.forecast.unwrap().target, clock.limit);
        }
    }

    #[test]
    fn material_and_move_limit_bound_the_estimate() {
        for turns in 1..=40 {
            assert!((1..=search_turns(turns, 20)).contains(&search_turns(turns, 3)));
            assert!(search_turns(turns, 20) <= turns);
        }
        assert_eq!(search_turns(40, 3), 17);
        assert_eq!(search_turns(40, 12), 17);
        assert_eq!(search_turns(20, 20), 13);
    }

    #[test]
    fn allow_for_sending_moves_on_short_clocks() {
        let last = Posn::new(Black, 40, &Posn::initial().board);
        for (left, limit) in [
            (0, 0),
            (27, 0),
            (100, 0),
            (101, 1),
            (2000, 1900),
            (3000, 2850),
        ] {
            assert_eq!(
                Timer::managed(D::from_millis(left), &last, 0).limit,
                D::from_millis(limit)
            );
        }
    }

    #[test]
    fn allow_overrun_only_for_the_current_iteration() {
        let limit = D::from_millis(150);
        let mut f = Forecast {
            target: D::from_millis(100),
            elapsed: D::ZERO,
            nodes: 5000,
            last_count: 0,
        };
        assert!(f.fits(4, 5100, D::from_millis(10), limit));
        // A 30 ms iteration predicts 90 ms more. It should
        // finish at 130 ms, between the target and limit.
        assert!(f.fits(5, 5400, D::from_millis(40), limit));
        assert_eq!(f.last_count, 300);
        // Even a cheap iteration cannot start at the target.
        f.elapsed = D::from_millis(99);
        assert!(!f.fits(6, 6300, f.target, limit));
    }

    #[test]
    fn skip_depth_that_would_exceed_limit() {
        let mut f = Timer::managed(D::from_secs(26), &Posn::initial(), 0)
            .forecast
            .unwrap();
        assert!(!f.fits(1, 20, D::from_millis(400), D::from_millis(1425)));
    }
}
