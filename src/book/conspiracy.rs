// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! A conspiracy is a set of frontier scores that would have
//! to change together to move an opening across a threshold.
//! Costs guide exploration. They are not proof counts: a
//! transposition can contribute to more than one branch.

use super::{Book, Color, Id, Value, White};
use std::collections::HashMap;

const STEP: i32 = 50;

#[derive(Clone, Copy)]
pub(super) enum Policy {
    Absolute,
    Relative,
}

impl Policy {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Absolute => "absolute",
            Self::Relative => "relative",
        }
    }

    /// Pick one threshold for the whole descent. Re-centering
    /// on each child would change the question along the way.
    fn target(self, value: i32, up: bool) -> Option<i32> {
        match self {
            Self::Absolute => {
                let marks = [-100, -50, 0, 50, 100];
                if up {
                    marks.into_iter().find(|&m| m > value)
                } else {
                    marks.into_iter().rev().find(|&m| m < value)
                }
            }
            Self::Relative => Some(if up { value + STEP } else { value - STEP }),
        }
    }
}

#[derive(Clone, Copy)]
struct Goal {
    up: bool,
    target: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    cost: u64,
    leaf: Option<Id>,
}

const DONE: Plan = Plan {
    cost: 0,
    leaf: None,
};
const IMPOSSIBLE: Plan = Plan {
    cost: u64::MAX,
    leaf: None,
};

impl Goal {
    /// Charge one unit per half pawn or fraction thereof.
    /// No finite change can overturn a settled result.
    fn frontier(self, value: Value, id: Id) -> Plan {
        let gap = if self.up {
            self.target - value.cp
        } else {
            value.cp - self.target
        };
        if gap <= 0 {
            DONE
        } else if value.settled {
            IMPOSSIBLE
        } else {
            Plan {
                cost: (gap as u64).div_ceil(STEP as u64),
                leaf: Some(id),
            }
        }
    }

    fn combine(self, side: Color, plans: impl Iterator<Item = Plan>) -> Plan {
        // White maximizes. One move can push the value up,
        // but every move must fall to push it down. Black
        // reverses these roles.
        if (side == White) == self.up {
            return plans.min_by_key(|p| p.cost).unwrap();
        }
        let mut total = 0_u64;
        let mut next = IMPOSSIBLE;
        for plan in plans {
            if plan == IMPOSSIBLE {
                return IMPOSSIBLE;
            }
            total = total.saturating_add(plan.cost).min(u64::MAX - 1);
            // We need all these changes. Start with the
            // cheapest outstanding one, skipping satisfied
            // children. Ties retain algebraic move order.
            if plan.cost > 0 && plan.cost < next.cost {
                next = plan;
            }
        }
        Plan {
            cost: total,
            leaf: next.leaf,
        }
    }

    fn plan(self, book: &Book, id: Id, memo: &mut HashMap<Id, Plan>) -> Plan {
        if let Some(&plan) = memo.get(&id) {
            return plan;
        }
        let node = &book.nodes[id];
        let direct = self.frontier(node.value, id);
        if direct.leaf.is_none() || node.moves.is_empty() {
            return direct;
        }
        let children = node
            .moves
            .iter()
            .map(|edge| self.plan(book, edge.child, memo));
        let result = self.combine(node.pos.on_move, children);
        memo.insert(id, result);
        result
    }
}

/// Search the cheaper of the upward and downward challenges.
/// On equal cost prefer the nearer threshold, then upwards.
pub(super) fn select(book: &Book, root: Id, policy: Policy) -> Option<Id> {
    let value = book.nodes[root].value;
    if value.settled {
        return None;
    }
    [true, false]
        .into_iter()
        .filter_map(|up| {
            let target = policy.target(value.cp, up)?;
            let plan = Goal { up, target }.plan(book, root, &mut HashMap::new());
            Some((plan.cost, target.abs_diff(value.cp), plan.leaf?))
        })
        .min_by_key(|&(cost, distance, _)| (cost, distance))
        .map(|(_, _, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Black;

    #[test]
    fn targets_straddle_opening_value() {
        assert_eq!(Policy::Absolute.target(-22, true), Some(0));
        assert_eq!(Policy::Absolute.target(-22, false), Some(-50));
        assert_eq!(Policy::Absolute.target(50, true), Some(100));
        assert_eq!(Policy::Absolute.target(120, true), None);
        assert_eq!(Policy::Absolute.target(120, false), Some(100));
        assert_eq!(Policy::Relative.target(-22, true), Some(28));
        assert_eq!(Policy::Relative.target(-22, false), Some(-72));
    }

    #[test]
    fn changing_a_score_requires_one_or_all_replies() {
        for up in [true, false] {
            let goal = Goal { up, target: 0 };
            let side = if up { White } else { Black };
            let price = |cp: i32| Value::estimate(if up { -cp } else { cp });
            let a = goal.frontier(price(51), 3);
            let b = goal.frontier(price(50), 4);
            assert_eq!(a.cost, 2);
            assert_eq!(b.cost, 1);
            assert_eq!(goal.combine(side, [a, b].into_iter()), b);
            assert_eq!(
                goal.combine(side.opponent(), [a, b, DONE].into_iter()),
                Plan {
                    cost: 3,
                    leaf: Some(4)
                }
            );
            assert_eq!(
                goal.combine(side.opponent(), [a, IMPOSSIBLE].into_iter()),
                IMPOSSIBLE
            );
            assert_eq!(goal.combine(side, [a, DONE].into_iter()), DONE);
            assert_eq!(goal.frontier(Value::win(side.opponent()), 1), IMPOSSIBLE);
            assert_eq!(goal.frontier(Value::DRAW, 1), DONE);
        }
    }
}
