//! FP-P1 to FP-P5 of DIO00, each run against the real plan and against a
//! deliberately broken one. The properties are written against the small
//! [`Plan`] trait so a mutant is just another implementation.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use fault_plan::FaultPlan;

const SEED: u64 = 0x0D10_00A0;

/// Operations and effects are small numbers here.
trait Plan {
    fn queue_after(&mut self, op: u8, skip: u32, effect: u32);
    fn next(&mut self, op: u8) -> Option<u32>;
}

impl Plan for FaultPlan<u8, u32> {
    fn queue_after(&mut self, op: u8, skip: u32, effect: u32) {
        FaultPlan::queue_after(self, op, skip, effect);
    }
    fn next(&mut self, op: u8) -> Option<u32> {
        FaultPlan::next(self, op)
    }
}

type Make = fn() -> Box<dyn Plan>;
type MakeRandom = fn(u64, u16, Vec<(u8, u32)>, u32) -> Box<dyn Plan>;

fn real() -> Box<dyn Plan> {
    Box::new(FaultPlan::<u8, u32>::new())
}

fn real_random(seed: u64, per_mille: u16, table: Vec<(u8, u32)>, max: u32) -> Box<dyn Plan> {
    Box::new(FaultPlan::random(seed, per_mille, table, max))
}

/// `is_ci: true`: a failure reports a digest, never the generated input.
fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: 1_000,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn ops(rng: &mut SplitMix64) -> Vec<u8> {
    let n = rng.bounded(24);
    (0..n).map(|_| rng.bounded(3) as u8).collect()
}

// ── FP-P1: queued faults for one op fire once, in order ─────────────────────

fn fp_p1(make: Make) -> Verdict {
    check(
        |rng| (rng.bounded(6) as u32, rng.bounded(4) as usize),
        move |&(queued, extra)| {
            let mut plan = make();
            for i in 0..queued {
                plan.queue_after(0, 0, i);
            }
            let calls = queued as usize + extra;
            let seen: Vec<u32> = (0..calls).filter_map(|_| plan.next(0)).collect();
            seen == (0..queued).collect::<Vec<u32>>()
        },
    )
}

/// Mutant: last in, first out.
#[derive(Default)]
struct Lifo(Vec<(u8, u32)>);
impl Plan for Lifo {
    fn queue_after(&mut self, op: u8, _skip: u32, effect: u32) {
        self.0.push((op, effect));
    }
    fn next(&mut self, _op: u8) -> Option<u32> {
        self.0.pop().map(|(_, e)| e)
    }
}

#[test]
fn fp_p1_queued_faults_fire_once_in_order() {
    assert_eq!(fp_p1(real), Verdict::Pass);
    assert_ne!(fp_p1(|| Box::new(Lifo::default())), Verdict::Pass);
}

// ── FP-P2: a fault for op A never fires for op B ────────────────────────────

fn fp_p2(make: Make, make_random: MakeRandom) -> Verdict {
    check(
        |rng| (rng.next_u64(), ops(rng)),
        move |(seed, ops)| {
            // The effect records which operation it belongs to.
            let mut queued = make();
            queued.queue_after(1, 0, 1);
            queued.queue_after(2, 0, 2);
            let mut random = make_random(*seed, 1000, vec![(1, 1), (2, 2)], u32::MAX);
            ops.iter().all(|&op| {
                [queued.next(op), random.next(op)]
                    .iter()
                    .all(|got| got.is_none_or(|effect| effect == u32::from(op)))
            })
        },
    )
}

/// Mutant: ignores which operation was asked about.
#[derive(Default)]
struct IgnoresOp(Vec<u32>);
impl Plan for IgnoresOp {
    fn queue_after(&mut self, _op: u8, _skip: u32, effect: u32) {
        self.0.push(effect);
    }
    fn next(&mut self, _op: u8) -> Option<u32> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }
}

#[test]
fn fp_p2_faults_stay_with_their_operation() {
    assert_eq!(fp_p2(real, real_random), Verdict::Pass);
    assert_ne!(
        fp_p2(|| Box::new(IgnoresOp::default()), real_random),
        Verdict::Pass
    );
}

// ── FP-P3: the same seed and calls give the same faults ─────────────────────

fn fp_p3(make: MakeRandom) -> Verdict {
    check(
        |rng| (rng.next_u64(), rng.bounded(1001) as u16, ops(rng)),
        move |(seed, per_mille, ops)| {
            let table = vec![(0, 10), (0, 11), (1, 20), (2, 30), (2, 31)];
            let mut a = make(*seed, *per_mille, table.clone(), 8);
            let mut b = make(*seed, *per_mille, table, 8);
            ops.iter().all(|&op| a.next(op) == b.next(op))
        },
    )
}

/// Mutant: the random source is not reseeded; it carries on from wherever the
/// previous plan left it.
fn not_reseeded(_seed: u64, per_mille: u16, table: Vec<(u8, u32)>, max: u32) -> Box<dyn Plan> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(1);
    real_random(STATE.fetch_add(1, Ordering::Relaxed), per_mille, table, max)
}

#[test]
fn fp_p3_same_seed_same_faults() {
    assert_eq!(fp_p3(real_random), Verdict::Pass);
    assert_ne!(fp_p3(not_reseeded), Verdict::Pass);
}

// ── FP-P4: at most `max_faults` random faults ───────────────────────────────

fn fp_p4(make: MakeRandom) -> Verdict {
    check(
        |rng| (rng.next_u64(), rng.bounded(8) as u32, rng.bounded(20)),
        move |&(seed, max, calls)| {
            // With certainty of a fault, exactly min(max, calls) fire.
            let mut plan = make(seed, 1000, vec![(0, 1)], max);
            let fired = (0..calls).filter(|_| plan.next(0).is_some()).count();
            fired as u64 == u64::from(max).min(calls)
        },
    )
}

#[test]
fn fp_p4_random_faults_are_bounded() {
    assert_eq!(fp_p4(real_random), Verdict::Pass);
    // Mutant: off by one.
    let off_by_one: MakeRandom = |s, p, t, max| real_random(s, p, t, max + 1);
    assert_ne!(fp_p4(off_by_one), Verdict::Pass);
}

// ── FP-P5: `queue_after(k)` fires exactly on matching call k + 1 ────────────

fn fp_p5(make: Make) -> Verdict {
    check(
        |rng| (rng.bounded(8) as u32, ops(rng)),
        move |(k, ops)| {
            let mut plan = make();
            plan.queue_after(0, *k, 7);
            let mut matching = 0u32;
            ops.iter().all(|&op| {
                let got = plan.next(op);
                if op == 0 {
                    matching += 1;
                }
                got == (op == 0 && matching == *k + 1).then_some(7)
            })
        },
    )
}

/// Mutant: counts every call, not only matching ones.
#[derive(Default)]
struct CountsEverything(Option<(u8, u32, u32)>);
impl Plan for CountsEverything {
    fn queue_after(&mut self, op: u8, skip: u32, effect: u32) {
        self.0 = Some((op, skip, effect));
    }
    fn next(&mut self, op: u8) -> Option<u32> {
        let (want, skip, effect) = self.0?;
        if skip > 0 {
            self.0 = Some((want, skip - 1, effect));
            return None;
        }
        if op != want {
            return None;
        }
        self.0 = None;
        Some(effect)
    }
}

#[test]
fn fp_p5_queue_after_counts_matching_calls() {
    assert_eq!(fp_p5(real), Verdict::Pass);
    assert_ne!(
        fp_p5(|| Box::new(CountsEverything::default())),
        Verdict::Pass
    );
}
