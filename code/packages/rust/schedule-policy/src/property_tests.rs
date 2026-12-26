//! SP-P1 to SP-P10 of DQ03.
//!
//! Each property is a function of the [`Switches`] (or of the policy). It must
//! pass with the sound ones and fail with the one switch that reintroduces the
//! bug it is there to catch.

extern crate std;

use std::boxed::Box;
use std::collections::BTreeMap;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::index::{Filter, IndexConfig, Pick, ReadyIndex, Switches};
use crate::laws::{check_laws, LawViolation};
use crate::policy::{
    Aging, Cost, DueWindow, EarliestDeadline, Escalate, EscalateSwitches, Fifo, ItemId, ItemOrder,
    OrderingPolicy, Priority, Ranked, Stage, StrictPriority, ValueDensity, WallSecs,
    MAX_TRANSITIONS,
};

const SEED: u64 = 0x5D03_0001;

fn check<T, P>(cases: usize, gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    // `is_ci: true`: a failure reports a digest, never the generated input.
    let options = PbtOptions {
        num_tests: cases,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

const STAGES: [Stage; 3] = [
    Stage {
        lead_secs: 20,
        boost: 1,
    },
    Stage {
        lead_secs: 5,
        boost: 3,
    },
    Stage {
        lead_secs: 0,
        boost: 7,
    },
];

/// The provided policies, numbered so a case can name one.
const POLICIES: usize = 8;

fn policy(which: usize, switches: EscalateSwitches) -> Box<dyn OrderingPolicy> {
    let escalate = |mut e: Escalate<Aging>| {
        e.switches = switches;
        Box::new(e)
    };
    match which {
        0 => Box::new(Fifo),
        1 => Box::new(StrictPriority),
        2 => Box::new(Aging { bypass: 3 }),
        3 => Box::new(EarliestDeadline),
        4 => Box::new(ValueDensity { scale: 100 }),
        7 => Box::new(DueWindow { window_secs: 15 }),
        5 => escalate(Escalate::new(&STAGES, Aging { bypass: 4 }).unwrap()),
        _ => Box::new(
            Escalate::new(&STAGES, Escalate::new(&STAGES, StrictPriority).unwrap()).unwrap(),
        ),
    }
}

fn config(max_scan: u16) -> IndexConfig {
    IndexConfig {
        capacity: 24,
        cost_bounds: vec![Cost(1), Cost(4), Cost(8)],
        max_scan,
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Insert(u8, Option<u8>, u8),
    Update(u8, u8, Option<u8>, u8),
    Remove(u8),
    /// Move the clock by this (may go backwards), then ask.
    First(i8, Option<u8>, u8),
    /// Ask and remove what was answered.
    Take(i8),
}

#[derive(Clone, Debug)]
struct Case {
    policy: usize,
    max_scan: u16,
    steps: Vec<Step>,
}

fn case(rng: &mut SplitMix64) -> Case {
    let deadline = |rng: &mut SplitMix64| (rng.bounded(2) == 0).then(|| rng.bounded(60) as u8);
    let steps = (0..1 + rng.bounded(40))
        .map(|_| match rng.bounded(10) {
            0..=3 => Step::Insert(rng.bounded(6) as u8, deadline(rng), rng.bounded(12) as u8),
            4 => Step::Update(
                rng.bounded(24) as u8,
                rng.bounded(6) as u8,
                deadline(rng),
                rng.bounded(12) as u8,
            ),
            5 => Step::Remove(rng.bounded(24) as u8),
            6..=8 => Step::First(
                rng.bounded(15) as i8 - 4,
                (rng.bounded(3) == 0).then(|| rng.bounded(12) as u8),
                [0, 2, 3][rng.bounded(3) as usize],
            ),
            _ => Step::Take(rng.bounded(9) as i8 - 2),
        })
        .collect();
    Case {
        policy: rng.bounded(POLICIES as u64) as usize,
        max_scan: [1, 3, 64][rng.bounded(3) as usize],
        steps,
    }
}

fn order(id: u64, priority: u8, deadline: Option<u8>, cost: u8) -> ItemOrder {
    ItemOrder {
        id: ItemId(id),
        priority: Priority(u16::from(priority)),
        deadline: deadline.map(|d| WallSecs(u64::from(d))),
        cost: Cost(u32::from(cost)),
    }
}

/// `accept` in the tests: ids not divisible by `m`.
fn accepts(m: u8, id: u64) -> bool {
    m == 0 || !id.is_multiple_of(u64::from(m))
}

/// One step's observable result.
#[derive(PartialEq, Eq, Debug)]
struct Seen {
    pick: Pick,
    now: u64,
    budget: Option<u8>,
    modulus: u8,
}

/// Drives an index, calling `check` with the pick, the sorted-everything
/// model and the effective time. `false` as soon as `check` says so.
fn drive(
    switches: Switches,
    escalate: EscalateSwitches,
    c: &Case,
    check: &mut dyn FnMut(&Seen, &BTreeMap<u64, ItemOrder>) -> bool,
) -> bool {
    let mut index = ReadyIndex::new(policy(c.policy, escalate), config(c.max_scan)).unwrap();
    index.switches = switches;
    let mut model: BTreeMap<u64, ItemOrder> = BTreeMap::new();
    let (mut clock, mut high, mut next_id) = (10u64, 0u64, 0u64);
    for &step in &c.steps {
        match step {
            Step::Insert(p, d, cost) => {
                next_id += 1;
                let item = order(next_id, p, d, cost);
                // A refused insert does not move the index's clock.
                if index.insert(item, WallSecs(clock)).is_ok() {
                    high = high.max(clock);
                    model.insert(next_id, item);
                }
            }
            Step::Update(n, p, d, cost) => {
                let Some(&id) = model.keys().nth(usize::from(n)) else {
                    continue;
                };
                high = high.max(clock);
                let item = order(id, p, d, cost);
                if index.update(item, WallSecs(clock)).is_err() {
                    return false;
                }
                model.insert(id, item);
            }
            Step::Remove(n) => {
                let Some(&id) = model.keys().nth(usize::from(n)) else {
                    continue;
                };
                if !index.remove(ItemId(id)) {
                    return false;
                }
                model.remove(&id);
            }
            Step::First(by, budget, modulus) => {
                clock = clock.saturating_add_signed(i64::from(by));
                high = high.max(clock);
                let accept = move |id: ItemId| accepts(modulus, id.0);
                let filter = Filter {
                    budget: budget.map(|b| Cost(u32::from(b))),
                    accept: (modulus != 0).then_some(&accept as &dyn Fn(ItemId) -> bool),
                };
                let seen = Seen {
                    pick: index.first(WallSecs(clock), &filter),
                    now: high,
                    budget,
                    modulus,
                };
                if !check(&seen, &model) {
                    return false;
                }
            }
            Step::Take(by) => {
                clock = clock.saturating_add_signed(i64::from(by));
                high = high.max(clock);
                let seen = Seen {
                    pick: index.first(WallSecs(clock), &Filter::ALL),
                    now: high,
                    budget: None,
                    modulus: 0,
                };
                if !check(&seen, &model) {
                    return false;
                }
                if let Pick::Item(id) = seen.pick {
                    index.remove(id);
                    model.remove(&id.0);
                }
            }
        }
    }
    true
}

fn eligible(seen: &Seen, item: &ItemOrder) -> bool {
    seen.budget.is_none_or(|b| item.cost.0 <= u32::from(b)) && accepts(seen.modulus, item.id.0)
}

/// The answer the obvious way: rank everything now, sort, and walk. After
/// `max_scan` items over the budget, the rest of the partly affordable bucket
/// (from the last bucket limit within the budget to the next) is left out.
fn best(which: usize, max_scan: u16, seen: &Seen, model: &BTreeMap<u64, ItemOrder>) -> Option<u64> {
    let policy = policy(which, EscalateSwitches::SOUND);
    let mut order: Vec<_> = model
        .values()
        .map(|i| (policy.rank(i, WallSecs(seen.now)).rank, i.id.0, i))
        .collect();
    order.sort_by_key(|&(rank, id, _)| (rank, id));
    let budget = seen.budget.map_or(u32::MAX, u32::from);
    let whole = config(max_scan)
        .cost_bounds
        .iter()
        .rfind(|b| b.0 <= budget)
        .map(|b| b.0);
    let upper = config(max_scan)
        .cost_bounds
        .iter()
        .find(|b| b.0 > budget)
        .map_or(u32::MAX, |b| b.0);
    let cut = |i: &ItemOrder| whole.is_none_or(|limit| i.cost.0 > limit) && i.cost.0 <= upper;
    let mut over = 0;
    for (_, id, item) in order {
        if over >= max_scan.max(1) && cut(item) {
            continue;
        }
        if item.cost.0 > budget {
            over += u16::from(cut(item));
        } else if eligible(seen, item) {
            return Some(id);
        }
    }
    None
}

/// SP-P1: an answer is a present item that passes the filter.
fn safe(seen: &Seen, model: &BTreeMap<u64, ItemOrder>) -> bool {
    match seen.pick {
        Pick::Item(id) => model.get(&id.0).is_some_and(|i| eligible(seen, i)),
        Pick::Empty => model.is_empty(),
        Pick::NoneEligible { .. } => !model.is_empty(),
    }
}

/// SP-P2: unless the scan limit was hit, the answer is the model's.
fn first_of_the_order(c: (usize, u16), seen: &Seen, model: &BTreeMap<u64, ItemOrder>) -> bool {
    let (which, max_scan) = c;
    match seen.pick {
        Pick::Item(id) => best(which, max_scan, seen, model) == Some(id.0),
        Pick::Empty => model.is_empty(),
        Pick::NoneEligible {
            scan_limited: false,
        } => best(which, max_scan, seen, model).is_none() && !model.is_empty(),
        Pick::NoneEligible { scan_limited: true } => true,
    }
}

fn with(edit: impl FnOnce(&mut Switches)) -> Switches {
    let mut s = Switches::SOUND;
    edit(&mut s);
    s
}

#[test]
fn sp_p1_first_returns_only_present_eligible_items() {
    let p1 = |s| {
        check(3_000, case, move |c| {
            drive(s, EscalateSwitches::SOUND, c, &mut safe)
        })
    };
    assert_eq!(p1(Switches::SOUND), Verdict::Pass);
    // Mutant: `remove` leaves the item in the order.
    assert_ne!(p1(with(|s| s.remove_from_set = false)), Verdict::Pass);
}

fn p2(switches: Switches) -> Verdict {
    check(4_000, case, move |c| {
        let which = (c.policy, c.max_scan);
        drive(switches, EscalateSwitches::SOUND, c, &mut |seen, model| {
            first_of_the_order(which, seen, model)
        })
    })
}

#[test]
fn sp_p2_the_answer_is_the_least_eligible_rank() {
    assert_eq!(p2(Switches::SOUND), Verdict::Pass);
    // Mutant: items whose rank is due to change are not re-ranked.
    assert_ne!(p2(with(|s| s.rerank_due = false)), Verdict::Pass);
}

#[test]
fn sp_p3_update_leaves_the_item_in_exactly_one_place() {
    // The model has each item once, so a left-over entry shows as an answer
    // from the old place (or one that was removed).
    assert_ne!(p2(with(|s| s.drop_old_place = false)), Verdict::Pass);
}

#[test]
fn sp_p4_equal_rank_is_first_come_first_served() {
    let p4 = |switches: Switches| {
        check(1_000, case, move |c| {
            let mut index = ReadyIndex::new(Box::new(Fifo), config(64)).unwrap();
            index.switches = switches;
            let n = 2 + c.steps.len() as u64 % 20;
            // Inserted in an order that is not the id order.
            for id in (1..=n).rev().step_by(2).chain((1..n).rev().step_by(2)) {
                index.insert(order(id, 0, None, 1), WallSecs(0)).unwrap();
            }
            (1..=n).all(|id| {
                index.first(WallSecs(0), &Filter::ALL) == Pick::Item(ItemId(id))
                    && index.remove(ItemId(id))
            })
        })
    };
    assert_eq!(p4(Switches::SOUND), Verdict::Pass);
    // Mutant: a tie is broken by insertion into the set.
    assert_ne!(p4(with(|s| s.tie_by_id = false)), Verdict::Pass);
}

/// SP-P5: under `Aging`, a later item passes an earlier one only within the
/// bound, whatever is submitted, reprioritised and taken.
fn bounded_bypass(switches: Switches, c: &Case) -> bool {
    const BYPASS: u64 = 3;
    let mut index = ReadyIndex::new(Box::new(Aging { bypass: 3 }), config(64)).unwrap();
    index.switches = switches;
    let mut model: BTreeMap<u64, ItemOrder> = BTreeMap::new();
    let mut next_id = 0;
    for &step in &c.steps {
        match step {
            Step::Insert(p, d, cost) => {
                next_id += 1;
                let item = order(next_id, p, d, cost);
                if index.insert(item, WallSecs(0)).is_ok() {
                    model.insert(next_id, item);
                }
            }
            Step::Update(n, p, d, cost) => {
                if let Some(&id) = model.keys().nth(usize::from(n)) {
                    let item = order(id, p, d, cost);
                    index.update(item, WallSecs(0)).unwrap();
                    model.insert(id, item);
                }
            }
            Step::Remove(n) => {
                if let Some(&id) = model.keys().nth(usize::from(n)) {
                    index.remove(ItemId(id));
                    model.remove(&id);
                }
            }
            Step::First(..) | Step::Take(_) => {
                let Pick::Item(id) = index.first(WallSecs(0), &Filter::ALL) else {
                    continue;
                };
                let y = model[&id.0];
                let within = model.values().filter(|x| x.id < y.id).all(|x| {
                    let gained = u64::from(y.priority.0.saturating_sub(x.priority.0));
                    y.id.0 - x.id.0 < gained * BYPASS
                });
                if !within {
                    return false;
                }
                index.remove(id);
                model.remove(&id.0);
            }
        }
    }
    true
}

#[test]
fn sp_p5_aging_bounds_how_often_an_item_is_overtaken() {
    let p5 = |s| check(4_000, case, move |c| bounded_bypass(s, c));
    assert_eq!(p5(Switches::SOUND), Verdict::Pass);
    // Mutant: rank uses when the index last saw the item, not its id.
    assert_ne!(p5(with(|s| s.rank_by_id = false)), Verdict::Pass);
}

#[test]
fn sp_p6_escalation_never_lowers_urgency() {
    let p6 = |switches: EscalateSwitches| {
        check(
            2_000,
            |rng| {
                (
                    rng.bounded(100),
                    rng.bounded(6) as u8,
                    rng.bounded(80) as u8,
                )
            },
            move |&(start, priority, deadline)| {
                let mut e = Escalate::new(&STAGES, StrictPriority).unwrap();
                e.switches = switches;
                let item = order(1, priority, Some(deadline), 1);
                let ranks: Vec<_> = (start..start + 100)
                    .map(|t| e.rank(&item, WallSecs(t)).rank)
                    .collect();
                // Rank only falls (urgency only rises), and ends at the top.
                ranks.windows(2).all(|w| w[1] <= w[0])
                    && ranks.last() == Some(&crate::policy::Rank(-i64::from(priority) - 7))
            },
        )
    };
    assert_eq!(p6(EscalateSwitches::SOUND), Verdict::Pass);
    // Mutant: the first stage that applies wins, not the latest.
    let mutant = EscalateSwitches {
        latest_stage_wins: false,
    };
    assert_ne!(p6(mutant), Verdict::Pass);
}

#[test]
fn sp_p7_a_clock_that_goes_backwards_changes_nothing() {
    let p7 = |switches: Switches| {
        check(4_000, case, move |c| {
            let which = (c.policy, c.max_scan);
            // The model always ranks at the highest time seen.
            drive(switches, EscalateSwitches::SOUND, c, &mut |seen, model| {
                first_of_the_order(which, seen, model)
            })
        })
    };
    assert_eq!(p7(Switches::SOUND), Verdict::Pass);
    assert_ne!(p7(with(|s| s.monotonic = false)), Verdict::Pass);
}

#[test]
fn sp_p8_order_depends_only_on_the_items_and_the_time() {
    let p8 = |switches: Switches| {
        check(2_000, case, move |c| {
            let run = |c: &Case| {
                let mut picks = Vec::new();
                drive(switches, EscalateSwitches::SOUND, c, &mut |seen, model| {
                    picks.push((seen.pick, seen.now, model.clone()));
                    true
                });
                picks
            };
            let first = run(c);
            if first != run(c) {
                return false;
            }
            // Rebuilding from the items alone, in reverse, gives the same.
            let Some((_, now, items)) = first.last() else {
                return true;
            };
            let drain = |index: &mut ReadyIndex| {
                let mut out = Vec::new();
                while let Pick::Item(id) = index.first(WallSecs(*now), &Filter::ALL) {
                    out.push(id);
                    index.remove(id);
                }
                out
            };
            let build = |reverse: bool| {
                let p = policy(c.policy, EscalateSwitches::SOUND);
                let mut index = ReadyIndex::new(p, config(64)).unwrap();
                index.switches = switches;
                let mut list: Vec<_> = items.values().copied().collect();
                if reverse {
                    list.reverse();
                }
                for item in list {
                    index.insert(item, WallSecs(*now)).unwrap();
                }
                index
            };
            drain(&mut build(false)) == drain(&mut build(true))
        })
    };
    assert_eq!(p8(Switches::SOUND), Verdict::Pass);
    // Mutant: rank depends on the history of the index.
    assert_ne!(p8(with(|s| s.rank_by_id = false)), Verdict::Pass);
}

#[test]
fn sp_p9_work_per_call_is_bounded() {
    let p9 = |switches: Switches| {
        check(
            300,
            |rng| {
                (
                    20 + rng.bounded(200),
                    1 + rng.bounded(8) as u16,
                    rng.bounded(3),
                )
            },
            move |&(n, max_scan, shape)| {
                let cfg = IndexConfig {
                    capacity: 1000,
                    cost_bounds: vec![Cost(1), Cost(4)],
                    max_scan,
                };
                let mut index = ReadyIndex::new(Box::new(StrictPriority), cfg).unwrap();
                index.switches = switches;
                for id in 1..=n {
                    // All too expensive for the budget below, but one.
                    let cost = if id == n { 1 } else { 9 };
                    index
                        .insert(order(id, u8::from(id != n), None, cost), WallSecs(0))
                        .unwrap();
                }
                let never = |_: ItemId| false;
                let filter = match shape {
                    0 => Filter::ALL,
                    1 => Filter {
                        budget: Some(Cost(2)),
                        accept: None,
                    },
                    _ => Filter {
                        budget: None,
                        accept: Some(&never),
                    },
                };
                index.work = 0;
                index.first(WallSecs(0), &filter);
                index.work <= 2 * u64::from(max_scan) + 1
            },
        )
    };
    assert_eq!(p9(Switches::SOUND), Verdict::Pass);
    // Mutant: a linear scan where buckets should skip.
    let linear = with(|s| s.use_buckets = false);
    let mut index = ReadyIndex::new(Box::new(StrictPriority), config(1000)).unwrap();
    index.switches = linear;
    for id in 1..=20 {
        let cost = if id == 20 { 1 } else { 9 };
        index.insert(order(id, 0, None, cost), WallSecs(0)).unwrap();
    }
    let filter = Filter {
        budget: Some(Cost(2)),
        accept: None,
    };
    assert_eq!(index.first(WallSecs(0), &filter), Pick::Item(ItemId(20)));
    assert!(index.work > 10, "the mutant scans");
}

/// A wrapper that promises each change one second late.
struct Late<P>(P);

impl<P: OrderingPolicy> OrderingPolicy for Late<P> {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        let r = self.0.rank(item, now);
        Ranked {
            changes_at: r.changes_at.map(|c| WallSecs(c.0.saturating_add(1))),
            ..r
        }
    }
}

#[test]
fn sp_p10_the_provided_policies_keep_the_laws() {
    let lawful = |late: bool| {
        check(1_500, case, move |c| {
            let items: Vec<ItemOrder> = c
                .steps
                .iter()
                .filter_map(|&s| match s {
                    Step::Insert(p, d, cost) => Some(order(7, p, d, cost)),
                    _ => None,
                })
                .collect();
            let times = [0, 1, 19, 20, 39, 55, 100].map(WallSecs);
            let p = policy(c.policy, EscalateSwitches::SOUND);
            match late {
                false => check_laws(p.as_ref(), &items, &times).is_ok(),
                true => check_laws(
                    &Late(Escalate::new(&STAGES, StrictPriority).unwrap()),
                    &items,
                    &times,
                )
                .is_ok(),
            }
        })
    };
    assert_eq!(lawful(false), Verdict::Pass);
    assert_ne!(lawful(true), Verdict::Pass);
    // And `DueWindow`, which the random cases also reach, at every time.
    let due = DueWindow { window_secs: 15 };
    let items = [order(1, 2, Some(40), 1), order(2, 2, None, 1)];
    let times: Vec<WallSecs> = (0..80).map(WallSecs).collect();
    assert_eq!(check_laws(&due, &items, &times), Ok(()));
    assert_eq!(
        check_laws(&Late(due), &items, &times),
        Err(LawViolation::ChangedEarly)
    );
}

// ── Policies that break the laws ────────────────────────────────────────────

/// Changes every second, for ever; or lies about the past.
struct Unlawful {
    past: bool,
}

impl OrderingPolicy for Unlawful {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        Ranked {
            rank: crate::policy::Rank((now.0 % 7) as i64 + item.id.0 as i64),
            changes_at: Some(WallSecs(match self.past {
                true => 0,
                false => now.0 + 1,
            })),
        }
    }
}

#[test]
fn a_law_breaking_policy_costs_bounded_work() {
    for past in [false, true] {
        let mut index = ReadyIndex::new(Box::new(Unlawful { past }), config(8)).unwrap();
        for id in 1..=10 {
            index.insert(order(id, 0, None, 1), WallSecs(1)).unwrap();
        }
        for t in 2..2_000 {
            assert!(matches!(
                index.first(WallSecs(t), &Filter::ALL),
                Pick::Item(_)
            ));
        }
        assert!(index.work <= 10 * u64::from(MAX_TRANSITIONS) + 2_000);
    }
    let items = [order(1, 0, None, 1)];
    let times = [WallSecs(3)];
    assert_eq!(
        check_laws(&Unlawful { past: true }, &items, &times),
        Err(LawViolation::NotInTheFuture)
    );
    assert_eq!(
        check_laws(&Unlawful { past: false }, &items, &times),
        Err(LawViolation::TooManyChanges)
    );
}

/// `advance` spreads a burst of transitions and reports when it is done.
#[test]
fn advance_works_in_batches() {
    let escalate = Escalate::new(&STAGES, StrictPriority).unwrap();
    let mut index = ReadyIndex::new(Box::new(escalate), config(8)).unwrap();
    for id in 1..=10 {
        index
            .insert(order(id, 0, Some(100), 1), WallSecs(0))
            .unwrap();
    }
    assert!(index.advance(WallSecs(10), 0));
    assert!(!index.advance(WallSecs(90), 4));
    assert!(!index.advance(WallSecs(90), 4));
    assert!(index.advance(WallSecs(90), 4));
    assert_eq!(index.work, 10);
}
