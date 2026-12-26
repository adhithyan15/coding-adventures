//! # Allocation budgets for `mosaic-microbenchmark`
//!
//! The benchmark guest bounds its own batch and tree sizes. An out-of-range
//! request must be refused before any guest work, or the refusal would show
//! up as time in somebody's measurement.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_mosaic_microbenchmark::{
    component_source, prepare_tree, render_batch, LEAF_COUNT, MAX_BATCH,
};
use coding_adventures_test_bootstrap::counting_alloc::measure;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// One render of a small tree stays within its budget.
#[test]
fn a_small_batch_stays_within_budget() {
    let tree = prepare_tree(4).expect("prepare");
    let (checksum, bytes) = allocated(|| render_batch(&tree, 1, false));
    assert!(checksum.is_ok());
    // Measured 4838 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 12 * 1024, "{bytes} bytes");
}

/// A batch over the cap and a leaf count over the cap are refused with
/// only the error message allocated.
#[test]
fn out_of_range_requests_are_refused_before_any_work() {
    let tree = prepare_tree(4).expect("prepare");
    let (outcome, bytes) = allocated(|| render_batch(&tree, MAX_BATCH + 1, false));
    let error = outcome.expect_err("refused");
    assert!(error.0.contains("operations exceed"), "wrong refusal");
    // Measured 36 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 96, "{bytes} bytes");

    let (outcome, bytes) = allocated(|| component_source(LEAF_COUNT + 1));
    let error = outcome.expect_err("refused");
    assert!(error.0.contains("leaf count"), "wrong refusal");
    // Measured 68 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 192, "{bytes} bytes");
}
