//! # Allocation budgets for `mosaic-app-wasm`
//!
//! A wasm host asks the bridge for input buffers by length and hands back
//! raw offsets. Both are untrusted numbers, so an impossible length or an
//! unknown offset must be refused without allocating.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_app_runtime::{AppUpdate, Event, MosaicApp, Snapshot, StartContext};
use mosaic_app_wasm::Bridge;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// The bridge is generic over an application; none of these tests starts one.
struct Never;

impl MosaicApp for Never {
    type Error = std::fmt::Error;

    fn start(&mut self, _context: StartContext) -> Result<AppUpdate, Self::Error> {
        Err(std::fmt::Error)
    }

    fn dispatch(&mut self, _event: Event) -> Result<AppUpdate, Self::Error> {
        Err(std::fmt::Error)
    }

    fn snapshot(&self) -> Result<Option<Snapshot>, Self::Error> {
        Err(std::fmt::Error)
    }

    fn restore(&mut self, _snapshot: Snapshot) -> Result<AppUpdate, Self::Error> {
        Err(std::fmt::Error)
    }
}

/// A zero length, a length past the 64 MiB cap and the largest possible
/// length are all refused with no allocation.
#[test]
fn impossible_buffer_lengths_allocate_nothing() {
    let mut bridge = Bridge::<Never>::default();
    for length in [0, 64 * 1024 * 1024 + 1, usize::MAX] {
        let (offset, bytes) = allocated(|| bridge.alloc(length));
        assert_eq!(offset, 0);
        // Measured 0 bytes on Linux x86-64, rustc 1.100.
        assert_eq!(bytes, 0);
    }
}

/// A call on an offset the bridge never handed out is refused without
/// allocating and without dereferencing it.
#[test]
fn an_unknown_offset_allocates_nothing() {
    let mut bridge = Bridge::<Never>::default();
    let (response, bytes) = allocated(|| bridge.call(0xdead_beef, || Never));
    assert_eq!(response, 0);
    // Measured 0 bytes on Linux x86-64, rustc 1.100.
    assert_eq!(bytes, 0);
}

/// An accepted length costs that many bytes plus a little bookkeeping.
#[test]
fn an_accepted_buffer_stays_within_budget() {
    let mut bridge = Bridge::<Never>::default();
    let (offset, bytes) = allocated(|| bridge.alloc(4096));
    assert_ne!(offset, 0);
    assert!(bytes >= 4096, "{bytes} bytes");
    // Measured 4376 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 10 * 1024, "{bytes} bytes");
}
