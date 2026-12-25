//! # A ceiling that cannot be checked is refused (VER06 §10.3)
//!
//! This binary deliberately does **not** install the counting allocator.

use std::cell::Cell;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_with, FuzzLimits, FuzzOptions, FuzzOutcome, LimitError,
};

#[test]
fn a_ceiling_without_the_allocator_is_a_typed_error_and_runs_nothing() {
    let calls = Cell::new(0);
    let limits = FuzzLimits::default().max_alloc_bytes(1);
    let error = fuzz_target_with(&[vec![1]], &FuzzOptions::default(), &limits, |_, _, _| {
        calls.set(calls.get() + 1);
        FuzzOutcome::Pass
    })
    .expect_err("nothing could ever be measured");
    assert_eq!(error, LimitError::AllocatorNotInstalled);
    assert!(error.to_string().contains("install_counting_allocator"));
    assert_eq!(calls.get(), 0);
}
