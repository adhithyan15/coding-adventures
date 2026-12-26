//! Small domains, completely: every set of three items drawn from a small
//! vocabulary, under every provided policy, at every time around the stages,
//! must drain in the order a full sort gives.

use schedule_policy::{
    check_laws, Aging, Cost, DueWindow, EarliestDeadline, Escalate, Fifo, Filter, IndexConfig,
    ItemId, ItemOrder, OrderingPolicy, Pick, Priority, ReadyIndex, Stage, StrictPriority,
    ValueDensity, WallSecs,
};

const STAGES: [Stage; 2] = [
    Stage {
        lead_secs: 2,
        boost: 1,
    },
    Stage {
        lead_secs: 0,
        boost: 3,
    },
];

fn policies() -> Vec<Box<dyn Fn() -> Box<dyn OrderingPolicy>>> {
    vec![
        Box::new(|| Box::new(Fifo)),
        Box::new(|| Box::new(StrictPriority)),
        Box::new(|| Box::new(Aging { bypass: 1 })),
        Box::new(|| Box::new(EarliestDeadline)),
        Box::new(|| Box::new(ValueDensity { scale: 6 })),
        Box::new(|| Box::new(Escalate::new(&STAGES, Aging { bypass: 1 }).unwrap())),
        Box::new(|| Box::new(DueWindow { window_secs: 2 })),
    ]
}

/// 3 priorities x 3 deadlines x 3 costs.
fn kind(id: u64, k: u32) -> ItemOrder {
    ItemOrder {
        id: ItemId(id),
        priority: Priority((k % 3) as u16),
        deadline: [None, Some(WallSecs(2)), Some(WallSecs(5))][(k / 3 % 3) as usize],
        cost: Cost([0, 2, 3][(k / 9 % 3) as usize]),
    }
}

#[test]
fn every_three_items_drain_in_sorted_order() {
    let config = || IndexConfig {
        capacity: 3,
        cost_bounds: vec![Cost(1), Cost(2)],
        max_scan: 3,
    };
    for make in policies() {
        for code in 0..27u32.pow(3) {
            let items = [
                kind(1, code % 27),
                kind(2, code / 27 % 27),
                kind(3, code / 729),
            ];
            let mut ready = ReadyIndex::new(make(), config()).unwrap();
            for item in items {
                ready.insert(item, WallSecs(0)).unwrap();
            }
            let mut left = items.to_vec();
            // Time moves as items are taken.
            for now in [u64::from(code % 4), 4, 6].map(WallSecs) {
                let budget = Cost([2, 3, 3][left.len() - 1]);
                let policy = make();
                let expected = left
                    .iter()
                    .filter(|i| i.cost <= budget)
                    .min_by_key(|i| (policy.rank(i, now).rank, i.id));
                let filter = Filter {
                    budget: Some(budget),
                    accept: None,
                };
                match expected {
                    Some(&item) => {
                        assert_eq!(ready.first(now, &filter), Pick::Item(item.id), "{code}");
                        assert!(ready.remove(item.id));
                        left.retain(|i| i.id != item.id);
                    }
                    None => assert_eq!(
                        ready.first(now, &filter),
                        Pick::NoneEligible {
                            scan_limited: false
                        },
                        "{code}"
                    ),
                }
                if left.is_empty() {
                    break;
                }
            }
        }
    }
}

#[test]
fn every_kind_keeps_the_laws() {
    let items: Vec<_> = (0..27).map(|k| kind(u64::from(k) + 1, k)).collect();
    let times: Vec<_> = (0..8).map(WallSecs).collect();
    for make in policies() {
        assert_eq!(check_laws(make().as_ref(), &items, &times), Ok(()));
    }
}
