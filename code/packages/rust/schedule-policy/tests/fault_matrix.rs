//! The one collaborator that can fail is the injected policy (and the
//! caller's `accept` filter): neither has a medium, but either may panic.
//! Each fault is injected, the handling asserted (the panic reaches the
//! caller and the index is unharmed), then recovery.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use schedule_policy::{
    Cost, EarliestDeadline, Filter, IndexConfig, ItemId, ItemOrder, OrderingPolicy, Pick, Priority,
    Rank, Ranked, ReadyIndex, WallSecs,
};

/// Higher priority first; an item with a deadline goes before everything once
/// the deadline is reached. Panics while `broken` is set.
struct Faulty {
    broken: Rc<Cell<bool>>,
}

impl OrderingPolicy for Faulty {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        assert!(!self.broken.get(), "injected policy fault");
        let due = item.deadline.is_some_and(|d| now >= d);
        Ranked {
            rank: Rank(if due {
                i64::MIN
            } else {
                -i64::from(item.priority.0)
            }),
            changes_at: item.deadline.filter(|_| !due),
        }
    }
}

fn item(id: u64, priority: u16, deadline: Option<u64>) -> ItemOrder {
    ItemOrder {
        id: ItemId(id),
        priority: Priority(priority),
        deadline: deadline.map(WallSecs),
        cost: Cost(1),
    }
}

/// Items 1 (priority 1, due at 10) and 2 (priority 5), and the fault switch.
fn setup() -> (ReadyIndex, Rc<Cell<bool>>) {
    let broken = Rc::new(Cell::new(false));
    let policy = Faulty {
        broken: broken.clone(),
    };
    let config = IndexConfig {
        capacity: 8,
        cost_bounds: vec![Cost(4)],
        max_scan: 8,
    };
    let mut index = ReadyIndex::new(Box::new(policy), config).unwrap();
    index.insert(item(1, 1, Some(10)), WallSecs(0)).unwrap();
    index.insert(item(2, 5, None), WallSecs(0)).unwrap();
    (index, broken)
}

fn drain(index: &mut ReadyIndex, now: u64) -> Vec<u64> {
    let mut out = Vec::new();
    while let Pick::Item(id) = index.first(WallSecs(now), &Filter::ALL) {
        out.push(id.0);
        index.remove(id);
    }
    out
}

fn panics(f: impl FnOnce()) -> bool {
    catch_unwind(AssertUnwindSafe(f)).is_err()
}

#[test]
fn a_panic_during_insert_adds_nothing() {
    let (mut index, broken) = setup();
    broken.set(true);
    assert!(panics(|| {
        let _ = index.insert(item(3, 9, None), WallSecs(0));
    }));
    assert_eq!((index.len(), index.contains(ItemId(3))), (2, false));
    broken.set(false);
    index.insert(item(3, 9, None), WallSecs(0)).unwrap();
    assert_eq!(drain(&mut index, 0), [3, 2, 1]);
}

#[test]
fn a_panic_during_update_keeps_the_item_where_it_was() {
    let (mut index, broken) = setup();
    broken.set(true);
    assert!(panics(|| {
        let _ = index.update(item(2, 0, None), WallSecs(0));
    }));
    assert_eq!((index.len(), index.contains(ItemId(2))), (2, true));
    broken.set(false);
    assert_eq!(
        index.first(WallSecs(0), &Filter::ALL),
        Pick::Item(ItemId(2))
    );
    index.update(item(2, 0, None), WallSecs(0)).unwrap();
    assert_eq!(drain(&mut index, 0), [1, 2]);
}

#[test]
fn a_panic_during_re_ranking_is_retried() {
    let (mut index, broken) = setup();
    broken.set(true);
    assert!(panics(|| {
        let _ = index.first(WallSecs(10), &Filter::ALL);
    }));
    broken.set(false);
    // Item 1 is due: the transition that failed must still happen.
    assert_eq!(drain(&mut index, 10), [1, 2]);
}

#[test]
fn a_panic_in_the_filter_changes_nothing() {
    let (mut index, _) = setup();
    let bad = |_: ItemId| -> bool { panic!("injected filter fault") };
    assert!(panics(|| {
        let filter = Filter {
            budget: None,
            accept: Some(&bad),
        };
        index.first(WallSecs(0), &filter);
    }));
    assert_eq!(index.len(), 2);
    assert_eq!(drain(&mut index, 0), [2, 1]);
}

/// Item 1 is ranked once; from time 10 on, ranking it panics every time.
struct Poisoned;

impl OrderingPolicy for Poisoned {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        assert!(item.id.0 != 1 || now.0 < 10, "injected persistent fault");
        Ranked {
            rank: Rank(-i64::from(item.priority.0)),
            changes_at: (item.id.0 == 1).then_some(WallSecs(10)),
        }
    }
}

#[test]
fn a_re_ranking_that_always_panics_does_not_block_the_others() {
    let config = IndexConfig {
        capacity: 8,
        cost_bounds: vec![],
        max_scan: 8,
    };
    let mut index = ReadyIndex::new(Box::new(Poisoned), config).unwrap();
    // Item 1 has the highest priority, so it heads the order.
    for (id, priority) in [(1, 9), (2, 1), (3, 1)] {
        index.insert(item(id, priority, None), WallSecs(0)).unwrap();
    }
    // Tried, and tried once more in case the fault was passing.
    for now in [10, 11] {
        assert!(panics(|| {
            index.first(WallSecs(now), &Filter::ALL);
        }));
    }
    // Then set aside, behind everything healthy, and reported; not lost.
    assert_eq!(index.stuck(), None);
    assert_eq!(
        index.first(WallSecs(12), &Filter::ALL),
        Pick::Item(ItemId(2))
    );
    assert_eq!((index.len(), index.stuck()), (3, Some(ItemId(1))));
    assert_eq!(drain(&mut index, 12), [2, 3, 1]);
    assert_eq!(index.stuck(), None);
}

/// A successful `update` or a `remove` takes the item off the stuck list.
#[test]
fn a_stuck_item_recovers_by_update_or_remove() {
    let (mut index, broken) = setup();
    broken.set(true);
    for _ in 0..2 {
        assert!(panics(|| {
            index.first(WallSecs(10), &Filter::ALL);
        }));
    }
    assert!(index.advance(WallSecs(10), u32::MAX));
    assert_eq!(index.stuck(), Some(ItemId(1)));
    broken.set(false);
    index.update(item(1, 1, Some(10)), WallSecs(10)).unwrap();
    assert_eq!(index.stuck(), None);
    assert_eq!(drain(&mut index, 10), [1, 2]);
}

/// `EarliestDeadline`, except that re-ranking item 1 always panics. Items
/// without a deadline rank `i64::MAX`, the same rank a set-aside item gets.
struct PoisonedEdf;

impl OrderingPolicy for PoisonedEdf {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        assert!(item.id.0 != 1 || now.0 < 10, "injected persistent fault");
        Ranked {
            changes_at: (item.id.0 == 1).then_some(WallSecs(10)),
            ..EarliestDeadline.rank(item, now)
        }
    }
}

#[test]
fn a_set_aside_item_goes_behind_items_that_share_its_rank() {
    let config = IndexConfig {
        capacity: 8,
        cost_bounds: vec![Cost(4)],
        max_scan: 8,
    };
    let mut index = ReadyIndex::new(Box::new(PoisonedEdf), config).unwrap();
    for id in 1..=3 {
        index.insert(item(id, 0, None), WallSecs(0)).unwrap();
    }
    for now in [10, 11] {
        assert!(panics(|| {
            index.first(WallSecs(now), &Filter::ALL);
        }));
    }
    assert_eq!(drain(&mut index, 12), [2, 3, 1]);
}
