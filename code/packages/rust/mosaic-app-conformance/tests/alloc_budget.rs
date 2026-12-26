//! # Allocation budgets for `mosaic-app-conformance`
//!
//! This application is the fixture every native binding is accepted against,
//! so its own cost must stay small and predictable.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_app_conformance::ConformanceApp;
use mosaic_app_runtime::{Event, MosaicRuntime, Platform, RuntimeError, StartContext};
use serde_json::Value;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// Starting the fixture stays within its budget.
#[test]
fn a_start_stays_within_budget() {
    let context = StartContext::new("en-US", Platform::Linux);
    let mut runtime = MosaicRuntime::new(ConformanceApp::default());
    let (outcome, bytes) = allocated(|| runtime.start(context));
    assert!(outcome.is_ok());
    // Measured 677 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 2 * 1024, "{bytes} bytes");
}

/// An out-of-sequence event is refused by the runtime before the fixture
/// sees it, with no allocation.
#[test]
fn a_stale_event_allocates_nothing() {
    let mut runtime = MosaicRuntime::new(ConformanceApp::default());
    runtime
        .start(StartContext::new("en-US", Platform::Linux))
        .expect("start");
    let stale = Event::new(0, "increment", Value::Null);
    let (outcome, bytes) = allocated(|| runtime.dispatch(stale));
    assert!(matches!(
        outcome,
        Err(RuntimeError::UnexpectedSequence { received: 0, .. })
    ));
    // Measured 0 bytes on Linux x86-64, rustc 1.100.
    assert_eq!(bytes, 0);
}
