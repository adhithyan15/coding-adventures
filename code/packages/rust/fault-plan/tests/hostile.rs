//! Extreme arguments and the trace bound.

use fault_plan::{FaultPlan, TRACE_LIMIT};

#[test]
fn a_huge_skip_never_fires_and_never_underflows() {
    let mut plan: FaultPlan<u8, u8> = FaultPlan::default();
    plan.queue_after(1, u32::MAX, 9);
    plan.queue(1, 8); // blocked behind the first
    assert!((0..10_000).all(|_| plan.next(1).is_none()));
    assert_eq!(plan.pending(), 2);
}

#[test]
fn an_empty_table_injects_nothing() {
    let mut plan: FaultPlan<u8, u8> = FaultPlan::random(1, 1000, Vec::new(), u32::MAX);
    assert!((0..100).all(|_| plan.next(0).is_none()));
}

#[test]
fn per_mille_above_one_thousand_means_always() {
    let mut plan = FaultPlan::random(1, u16::MAX, vec![(0u8, 1u8)], u32::MAX);
    assert!((0..1_000).all(|_| plan.next(0) == Some(1)));
}

#[test]
fn zero_per_mille_means_never() {
    let mut plan = FaultPlan::random(1, 0, vec![(0u8, 1u8)], u32::MAX);
    assert!((0..1_000).all(|_| plan.next(0).is_none()));
}

#[test]
fn the_trace_is_bounded_but_calls_keep_counting() {
    let mut plan: FaultPlan<u8, u8> = FaultPlan::new();
    for _ in 0..TRACE_LIMIT + 10 {
        plan.next(0);
    }
    assert_eq!(plan.trace().len(), TRACE_LIMIT);
    assert_eq!(plan.calls(), TRACE_LIMIT as u64 + 10);
    assert_eq!(plan.trace()[TRACE_LIMIT - 1].call, TRACE_LIMIT as u64);
}
