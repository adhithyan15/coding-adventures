//! Inputs chosen to break things.

use schedule_policy::{
    check_laws, Aging, Cost, DueWindow, EarliestDeadline, Escalate, Fifo, Filter, IndexConfig,
    IndexError, ItemId, ItemOrder, LawViolation, OrderingPolicy, Pick, Priority, Rank, ReadyIndex,
    Stage, StrictPriority, ValueDensity, WallSecs, MAX_STAGES,
};

fn item(id: u64, priority: u16, deadline: Option<u64>, cost: u32) -> ItemOrder {
    ItemOrder {
        id: ItemId(id),
        priority: Priority(priority),
        deadline: deadline.map(WallSecs),
        cost: Cost(cost),
    }
}

fn config(capacity: u32, bounds: &[u32], max_scan: u16) -> IndexConfig {
    IndexConfig {
        capacity,
        cost_bounds: bounds.iter().map(|&b| Cost(b)).collect(),
        max_scan,
    }
}

fn index(policy: impl OrderingPolicy + 'static, config: IndexConfig) -> ReadyIndex {
    ReadyIndex::new(Box::new(policy), config).unwrap()
}

#[test]
fn bad_configurations_are_refused() {
    let new = |bounds: &[u32]| ReadyIndex::new(Box::new(Fifo), config(1, bounds, 1)).err();
    assert_eq!(new(&[1, 1]), Some(IndexError::BadConfig));
    assert_eq!(new(&[2, 1]), Some(IndexError::BadConfig));
    assert_eq!(new(&[0; 17]), Some(IndexError::BadConfig));
    assert_eq!(new(&(0..16).collect::<Vec<_>>()), None);
    let stage = |lead_secs, boost| Stage { lead_secs, boost };
    let bad = [
        vec![stage(1, 0), stage(1, 0)],
        vec![stage(1, 0), stage(2, 0)],
        vec![stage(2, 5), stage(1, 4)],
        (0..=MAX_STAGES as u64).rev().map(|l| stage(l, 0)).collect(),
    ];
    for stages in bad {
        assert_eq!(
            Escalate::new(&stages, Fifo).err(),
            Some(IndexError::BadConfig)
        );
    }
}

#[test]
fn limits_of_zero_and_the_id_bound() {
    let mut none = index(Fifo, config(0, &[], 0));
    assert!(none.is_empty());
    assert_eq!(
        none.insert(item(1, 0, None, 0), WallSecs(0)),
        Err(IndexError::Full)
    );
    assert_eq!(none.first(WallSecs(0), &Filter::ALL), Pick::Empty);
    let mut one = index(Fifo, config(1, &[], 0));
    let big = item(1 << 62, 0, None, 0);
    assert_eq!(
        one.insert(item((1 << 62) + 1, 0, None, 0), WallSecs(0)),
        Err(IndexError::IdOutOfRange)
    );
    one.insert(big, WallSecs(0)).unwrap();
    assert!(one.contains(big.id));
    assert_eq!(one.len(), 1);
    assert_eq!(one.insert(big, WallSecs(0)), Err(IndexError::Duplicate));
    assert_eq!(
        one.update(item(2, 0, None, 0), WallSecs(0)),
        Err(IndexError::Unknown)
    );
    assert!(!one.remove(ItemId(2)));
    // `max_scan = 0` still returns an eligible head.
    assert_eq!(one.first(WallSecs(0), &Filter::ALL), Pick::Item(big.id));
    let never = |_| false;
    let filter = Filter {
        budget: None,
        accept: Some(&never),
    };
    assert_eq!(
        one.first(WallSecs(0), &filter),
        Pick::NoneEligible {
            scan_limited: false
        }
    );
}

#[test]
fn extreme_numbers_neither_panic_nor_wrap() {
    let extreme = item(1 << 62, u16::MAX, Some(u64::MAX), u32::MAX);
    let aging = Aging { bypass: u32::MAX };
    let rank = aging.rank(&extreme, WallSecs(u64::MAX)).rank;
    // 2^62 minus (2^16 - 1)(2^32 - 1): far from either end of i64.
    assert_eq!(rank, Rank((1i64 << 62) - 65_535 * 4_294_967_295));
    let direct = item(u64::MAX, 0, None, 0);
    assert_eq!(aging.rank(&direct, WallSecs(0)).rank, Rank(i64::MAX));
    let edf = EarliestDeadline;
    assert!(edf.rank(&extreme, WallSecs(0)).rank < edf.rank(&direct, WallSecs(0)).rank);
    let value = ValueDensity { scale: u32::MAX };
    assert!(value.rank(&item(1, u16::MAX, None, 0), WallSecs(0)).rank < Rank(0));
    assert_eq!(
        StrictPriority.rank(&extreme, WallSecs(0)).rank,
        Rank(-65_535)
    );
}

/// A deadline closer to zero than a stage lead, and a clock stuck at zero.
#[test]
fn deadline_smaller_than_the_lead() {
    let stages = [Stage {
        lead_secs: u64::MAX,
        boost: u16::MAX,
    }];
    let policy = Escalate::new(&stages, StrictPriority).unwrap();
    let soon = item(1, 1, Some(5), 0);
    // Saturates to "from time zero", with the priority saturating too.
    assert_eq!(policy.rank(&soon, WallSecs(0)).rank, Rank(-65_535));
    assert_eq!(policy.rank(&soon, WallSecs(0)).changes_at, None);
    let items = [soon, item(2, 0, Some(u64::MAX), 0), item(3, 9, None, 0)];
    let times = [0, 1, u64::MAX - 1, u64::MAX].map(WallSecs);
    assert_eq!(check_laws(&policy, &items, &times), Ok(()));
}

#[test]
fn times_at_the_end_of_the_range() {
    let stages = [Stage {
        lead_secs: 0,
        boost: 1,
    }];
    let policy = Escalate::new(&stages, StrictPriority).unwrap();
    let mut ready = index(policy, config(4, &[], 4));
    ready.insert(item(1, 0, None, 0), WallSecs(0)).unwrap();
    ready
        .insert(item(2, 0, Some(u64::MAX), 0), WallSecs(0))
        .unwrap();
    assert_eq!(
        ready.first(WallSecs(0), &Filter::ALL),
        Pick::Item(ItemId(1))
    );
    assert_eq!(
        ready.first(WallSecs(u64::MAX), &Filter::ALL),
        Pick::Item(ItemId(2))
    );
}

/// Budgets on, below and above every bucket limit.
#[test]
fn budgets_at_bucket_edges() {
    let mut ready = index(Fifo, config(16, &[0, 5, u32::MAX], 16));
    for (id, cost) in [(1, u32::MAX), (2, 6), (3, 5), (4, 1), (5, 0)] {
        ready.insert(item(id, 0, None, cost), WallSecs(0)).unwrap();
    }
    let expect = [(0, 5), (1, 4), (4, 4), (5, 3), (6, 2), (u32::MAX, 1)];
    for (budget, id) in expect {
        let filter = Filter {
            budget: Some(Cost(budget)),
            accept: None,
        };
        assert_eq!(
            ready.first(WallSecs(0), &filter),
            Pick::Item(ItemId(id)),
            "budget {budget}"
        );
    }
}

/// The conformance function names each broken law.
#[test]
fn check_laws_names_what_is_broken() {
    use schedule_policy::Ranked;
    use std::cell::Cell;

    struct Counting(Cell<i64>);
    impl OrderingPolicy for Counting {
        fn rank(&self, _: &ItemOrder, _: WallSecs) -> Ranked {
            self.0.set(self.0.get() + 1);
            Ranked {
                rank: Rank(self.0.get()),
                changes_at: None,
            }
        }
    }
    /// Says it never changes, and does.
    struct Drifting;
    impl OrderingPolicy for Drifting {
        fn rank(&self, _: &ItemOrder, now: WallSecs) -> Ranked {
            Ranked {
                rank: Rank(i64::from(now.0 > 0)),
                changes_at: None,
            }
        }
    }
    let items = [item(1, 0, None, 0)];
    let times = [WallSecs(0)];
    assert_eq!(
        check_laws(&Counting(Cell::new(0)), &items, &times),
        Err(LawViolation::Impure)
    );
    assert_eq!(
        check_laws(&Drifting, &items, &times),
        Err(LawViolation::ChangedEarly)
    );
}

/// Due within the window first, earliest first; the rest by priority; and the
/// ends of every range.
#[test]
fn due_window_orders_urgent_items_first() {
    let policy = DueWindow { window_secs: 900 };
    let now = WallSecs(1_000_000);
    let rank = |i| policy.rank(&i, now);
    let overdue = rank(item(1, 0, Some(999_999), 0));
    let soon = rank(item(2, 0, Some(1_000_900), 0));
    let important = rank(item(3, u16::MAX, None, 0));
    let later = rank(item(4, 7, Some(1_000_901), 0));
    assert!(overdue.rank < soon.rank && soon.rank < important.rank);
    assert!(important.rank < later.rank);
    assert_eq!(later.changes_at, Some(WallSecs(1_000_001)));
    assert_eq!((soon.changes_at, important.changes_at), (None, None));
    // The same deadline: priority decides.
    assert!(rank(item(5, 2, Some(1_000_000), 0)).rank < rank(item(6, 1, Some(1_000_000), 0)).rank);
    // Extremes neither overflow nor cross over.
    let farthest = DueWindow {
        window_secs: u64::MAX,
    };
    let last = farthest.rank(&item(7, 0, Some(u64::MAX), 0), WallSecs(u64::MAX));
    assert!(last.rank < important.rank);
    let zero = farthest.rank(&item(8, u16::MAX, Some(0), 0), WallSecs(0));
    assert!(zero.rank < last.rank);
}

/// Each layer is lawful; three of them stacked change more often than the
/// index will follow, and the conformance function says so.
#[test]
fn a_stack_of_escalations_past_the_limit_is_reported() {
    let layer: Vec<Stage> = (0..MAX_STAGES as u64)
        .rev()
        .map(|i| Stage {
            lead_secs: i * 10,
            boost: 0,
        })
        .collect();
    let shifted = |by: u64| -> Vec<Stage> {
        layer
            .iter()
            .map(|s| Stage {
                lead_secs: s.lead_secs + by,
                boost: 0,
            })
            .collect()
    };
    let two = Escalate::new(&layer, Escalate::new(&shifted(1), StrictPriority).unwrap()).unwrap();
    let items = [item(1, 0, Some(1_000), 0)];
    let times = [WallSecs(0)];
    assert_eq!(check_laws(&two, &items, &times), Ok(()));
    let three = Escalate::new(&shifted(2), two).unwrap();
    assert_eq!(
        check_laws(&three, &items, &times),
        Err(LawViolation::TooManyChanges)
    );
}

/// Over-budget items that head the order must not use up the scan allowance
/// of a bucket the budget covers entirely.
#[test]
fn expensive_items_ahead_do_not_starve_an_affordable_one() {
    let mut ready = index(Fifo, config(16, &[5], 4));
    for id in 1..=4 {
        ready.insert(item(id, 0, None, 100), WallSecs(0)).unwrap();
    }
    ready.insert(item(5, 0, None, 1), WallSecs(0)).unwrap();
    let filter = Filter {
        budget: Some(Cost(50)),
        accept: None,
    };
    assert_eq!(ready.first(WallSecs(0), &filter), Pick::Item(ItemId(5)));
}

/// The limit that remains: inside the one partly affordable bucket, an item
/// behind `max_scan` over-budget ones is not reached, and the answer says so.
/// A budget equal to a bucket limit has no such bucket.
#[test]
fn the_partly_affordable_bucket_is_scanned_only_so_far() {
    let mut ready = index(Fifo, config(16, &[5], 2));
    ready.insert(item(1, 0, None, 100), WallSecs(0)).unwrap();
    ready.insert(item(2, 0, None, 100), WallSecs(0)).unwrap();
    ready.insert(item(3, 0, None, 10), WallSecs(0)).unwrap();
    let filter = Filter {
        budget: Some(Cost(50)),
        accept: None,
    };
    assert_eq!(
        ready.first(WallSecs(0), &filter),
        Pick::NoneEligible { scan_limited: true }
    );
}

/// The sizing rule for `accept`: `max_scan` must be more than the number of
/// items it can refuse, not merely equal to it.
#[test]
fn max_scan_must_exceed_the_refusals() {
    for (max_scan, expected) in [
        (4, Pick::NoneEligible { scan_limited: true }),
        (5, Pick::Item(ItemId(5))),
    ] {
        let mut ready = index(Fifo, config(8, &[], max_scan));
        for id in 1..=5 {
            ready.insert(item(id, 0, None, 1), WallSecs(0)).unwrap();
        }
        let accept = |id: ItemId| id.0 > 4;
        let filter = Filter {
            budget: None,
            accept: Some(&accept),
        };
        assert_eq!(
            ready.first(WallSecs(0), &filter),
            expected,
            "max_scan {max_scan}"
        );
    }
}
