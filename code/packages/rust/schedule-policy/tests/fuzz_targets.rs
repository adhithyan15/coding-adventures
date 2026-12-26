//! E4: byte-decoded operation, time and policy sequences against a model that
//! sorts everything (500,000 cases in release, a tenth in debug).

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use schedule_policy::{
    Aging, Cost, DueWindow, EarliestDeadline, Escalate, Fifo, Filter, IndexConfig, ItemId,
    ItemOrder, OrderingPolicy, Pick, Priority, ReadyIndex, Stage, StrictPriority, ValueDensity,
    WallSecs,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };
const MAX_BYTES_PER_CASE: u64 = 64 * 1024;

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

fn policy(which: u8, scale: u32) -> Box<dyn OrderingPolicy> {
    let stages = [
        Stage {
            lead_secs: u64::from(scale % 50) + 1,
            boost: 2,
        },
        Stage {
            lead_secs: 0,
            boost: u16::MAX,
        },
    ];
    match which % 7 {
        0 => Box::new(Fifo),
        1 => Box::new(StrictPriority),
        2 => Box::new(Aging { bypass: scale }),
        3 => Box::new(EarliestDeadline),
        4 => Box::new(ValueDensity { scale }),
        5 => Box::new(DueWindow {
            window_secs: u64::from(scale % 100),
        }),
        _ => Box::new(Escalate::new(&stages, Aging { bypass: scale }).unwrap()),
    }
}

/// Mostly small numbers, sometimes the largest.
fn number(input: &mut &[u8]) -> u64 {
    match byte(input) {
        b if b < 240 => u64::from(b % 64),
        b => u64::MAX - u64::from(b - 240),
    }
}

fn sequence(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let which = byte(&mut input);
    let scale = number(&mut input) as u32;
    let config = IndexConfig {
        capacity: u32::from(byte(&mut input) % 12),
        cost_bounds: (0..byte(&mut input) % 4)
            .map(|i| Cost(u32::from(i) * 7 + 2))
            .collect(),
        max_scan: u16::from(byte(&mut input) % 8),
    };
    let capacity = config.capacity as usize;
    let bounds = config.cost_bounds.clone();
    let allowance = config.max_scan.max(1);
    let mut ready = ReadyIndex::new(policy(which, scale), config).unwrap();
    let mut model: BTreeMap<u64, ItemOrder> = BTreeMap::new();
    let (mut clock, mut high, mut next) = (0u64, 0u64, 0u64);
    while !input.is_empty() {
        let what = byte(&mut input);
        match what % 5 {
            0 | 1 => {
                let item = ItemOrder {
                    id: ItemId(if what.is_multiple_of(5) {
                        next += 1;
                        next
                    } else {
                        number(&mut input) % (next + 1)
                    }),
                    priority: Priority(number(&mut input) as u16),
                    deadline: (what & 8 != 0).then(|| WallSecs(number(&mut input))),
                    cost: Cost(number(&mut input) as u32),
                };
                let now = WallSecs(clock);
                let held = model.contains_key(&item.id.0);
                let result = if what.is_multiple_of(5) {
                    ready.insert(item, now)
                } else {
                    ready.update(item, now)
                };
                let expected = match what % 5 {
                    0 => !held && model.len() < capacity,
                    _ => held,
                };
                assert_eq!(result.is_ok(), expected);
                if expected {
                    high = high.max(clock);
                    model.insert(item.id.0, item);
                }
            }
            2 => {
                let id = number(&mut input) % (next + 1);
                assert_eq!(ready.remove(ItemId(id)), model.remove(&id).is_some());
            }
            3 => clock = number(&mut input),
            _ => {
                high = high.max(clock);
                let budget = (what & 8 != 0).then(|| Cost(number(&mut input) as u32));
                let modulus = u64::from(what >> 5);
                let accept = move |id: ItemId| modulus < 2 || !id.0.is_multiple_of(modulus);
                let filter = Filter {
                    budget,
                    accept: Some(&accept),
                };
                let got = ready.first(WallSecs(clock), &filter);
                let oracle = policy(which, scale);
                // Everything in order; after `allowance` items over the
                // budget, the rest of the partly affordable bucket is left out.
                let mut order: Vec<_> = model
                    .values()
                    .map(|i| (oracle.rank(i, WallSecs(high)).rank, i.id, i.cost))
                    .collect();
                order.sort_by_key(|&(rank, id, _)| (rank, id));
                let whole = bounds
                    .iter()
                    .rfind(|&&limit| budget.is_none_or(|b| limit <= b));
                let upper = bounds
                    .iter()
                    .find(|&&limit| budget.is_some_and(|b| limit > b));
                let mut over = 0;
                let mut best = None;
                for (_, id, cost) in order {
                    let cut = whole.is_none_or(|&limit| cost > limit)
                        && upper.is_none_or(|&limit| cost <= limit);
                    if over >= allowance && cut {
                        continue;
                    }
                    if budget.is_some_and(|b| cost > b) {
                        over += u16::from(cut);
                    } else if accept(id) {
                        best = Some(id);
                        break;
                    }
                }
                match got {
                    Pick::Item(id) => assert_eq!(best, Some(id)),
                    Pick::Empty => assert!(model.is_empty()),
                    Pick::NoneEligible { scan_limited } => {
                        assert!(!model.is_empty());
                        assert!(scan_limited || best.is_none());
                    }
                }
                edges(match got {
                    Pick::Item(_) => 1,
                    Pick::Empty => 2,
                    Pick::NoneEligible { scan_limited } => 3 + usize::from(scan_limited),
                });
            }
        }
        assert_eq!(ready.len(), model.len());
        edges(8 + model.len().min(15));
    }
}

#[test]
fn operation_sequences_agree_with_a_full_sort() {
    let seeds = [
        vec![5, 9, 8, 2, 4, 8, 1, 30, 2, 0, 3, 40, 4],
        vec![2, 3, 8, 3, 1, 0, 1, 0, 5, 0, 2, 0, 9, 4, 12, 3],
    ];
    let options = FuzzOptions {
        max_iterations: 500_000 / SCALE,
        seed: 0x5D03_00E1,
        max_input_len: 96,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                sequence(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["sequence".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, options.max_iterations);
    // Only counts are printed, never an input.
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
}
