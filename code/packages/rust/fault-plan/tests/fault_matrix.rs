//! Each way the plan can fire, driven through a small fake store: the fault
//! appears to the caller as a typed error, and once it has passed the caller
//! recovers with nothing lost and nothing stored twice.
//!
//! The two effects stand for the two shapes every real fault has: the
//! operation did not happen, or it happened and the answer was lost.

use fault_plan::FaultPlan;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Put;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Effect {
    Refused,
    AnswerLost,
}

#[derive(Debug, PartialEq)]
struct Failed(Effect);

struct Store {
    items: Vec<u32>,
    plan: FaultPlan<Put, Effect>,
}

impl Store {
    fn put(&mut self, item: u32) -> Result<(), Failed> {
        match self.plan.next(Put) {
            Some(Effect::Refused) => Err(Failed(Effect::Refused)),
            fault => {
                if !self.items.contains(&item) {
                    self.items.push(item);
                }
                fault.map_or(Ok(()), |e| Err(Failed(e)))
            }
        }
    }
}

/// Retries each item until it is acknowledged; returns the errors seen.
fn deliver(store: &mut Store, items: u32) -> Vec<Failed> {
    let mut errors = Vec::new();
    for item in 0..items {
        // Bounded: a plan that never stopped failing must fail the test.
        let done = (0..100).any(|_| store.put(item).map_err(|e| errors.push(e)).is_ok());
        assert!(done, "item {item} never went through");
    }
    errors
}

fn recovers(plan: FaultPlan<Put, Effect>, expected: &[Effect]) {
    let mut store = Store {
        items: Vec::new(),
        plan,
    };
    let errors: Vec<Effect> = deliver(&mut store, 20).into_iter().map(|f| f.0).collect();
    assert_eq!(errors, expected);
    assert_eq!(store.items, (0..20).collect::<Vec<_>>());
    assert_eq!(store.plan.pending(), 0);
    assert_eq!(store.put(20), Ok(()), "normal operation afterwards");
}

#[test]
fn queued_fault() {
    for effect in [Effect::Refused, Effect::AnswerLost] {
        let mut plan = FaultPlan::new();
        plan.queue(Put, effect);
        plan.queue(Put, effect);
        recovers(plan, &[effect, effect]);
    }
}

#[test]
fn skipped_fault() {
    for effect in [Effect::Refused, Effect::AnswerLost] {
        for skip in 0..20 {
            let mut plan = FaultPlan::new();
            plan.queue_after(Put, skip, effect);
            recovers(plan, &[effect]);
        }
    }
}

#[test]
fn random_faults_stop_at_the_limit() {
    for effect in [Effect::Refused, Effect::AnswerLost] {
        for seed in 0..50 {
            let plan = FaultPlan::random(seed, 1000, vec![(Put, effect)], 7);
            recovers(plan, &[effect; 7]);
        }
    }
}
