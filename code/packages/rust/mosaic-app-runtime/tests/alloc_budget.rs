//! # Allocation budgets for `mosaic-app-runtime`
//!
//! The runtime validates every host event before the application sees it. A
//! rejected event must cost nothing: a host that replays stale events in a
//! loop cannot make the runtime allocate.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_app_runtime::{
    AppUpdate, Event, MosaicApp, MosaicRuntime, Platform, RuntimeError, Snapshot, StartContext,
};
use serde_json::{json, Value};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// The smallest application: no state, a constant prop.
struct Still;

impl MosaicApp for Still {
    type Error = std::fmt::Error;

    fn start(&mut self, _context: StartContext) -> Result<AppUpdate, Self::Error> {
        Ok(AppUpdate::new(json!({ "ready": true })))
    }

    fn dispatch(&mut self, _event: Event) -> Result<AppUpdate, Self::Error> {
        Ok(AppUpdate::new(json!({ "ready": true })))
    }

    fn snapshot(&self) -> Result<Option<Snapshot>, Self::Error> {
        Ok(None)
    }

    fn restore(&mut self, _snapshot: Snapshot) -> Result<AppUpdate, Self::Error> {
        Ok(AppUpdate::new(Value::Null))
    }
}

/// Starting and dispatching once stays within its budget.
#[test]
fn a_start_and_a_dispatch_stay_within_budget() {
    let context = StartContext::new("en-US", Platform::Linux);
    let event = Event::new(1, "tap", Value::Null);
    let mut runtime = MosaicRuntime::new(Still);
    let (ok, bytes) =
        allocated(|| runtime.start(context).is_ok() && runtime.dispatch(event).is_ok());
    assert!(ok);
    // Measured 1274 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 3 * 1024, "{bytes} bytes");
}

/// An event before start, and an event out of sequence, are refused with
/// no allocation at all.
#[test]
fn refused_events_allocate_nothing() {
    let mut runtime = MosaicRuntime::new(Still);
    let early = Event::new(1, "tap", Value::Null);
    let (outcome, bytes) = allocated(|| runtime.dispatch(early));
    assert!(matches!(outcome, Err(RuntimeError::NotStarted)));
    // Measured 0 bytes on Linux x86-64, rustc 1.100.
    assert_eq!(bytes, 0);

    runtime
        .start(StartContext::new("en-US", Platform::Linux))
        .expect("start");
    let skipped = Event::new(9, "tap", Value::Null);
    let (outcome, bytes) = allocated(|| runtime.dispatch(skipped));
    assert!(matches!(
        outcome,
        Err(RuntimeError::UnexpectedSequence { received: 9, .. })
    ));
    // Measured 0 bytes on Linux x86-64, rustc 1.100.
    assert_eq!(bytes, 0);
}
