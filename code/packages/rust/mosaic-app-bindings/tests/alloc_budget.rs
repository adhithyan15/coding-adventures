//! # Allocation budgets for `mosaic-app-bindings`
//!
//! The bindings are generated host source text. Generating one is a single
//! template expansion and must cost in proportion to its output.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_app_bindings::{compose_jna_binding, swift_runtime_binding};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// The Compose binding costs at most fifteen times its own length.
#[test]
fn the_compose_binding_stays_within_budget() {
    let (binding, bytes) = allocated(compose_jna_binding);
    assert!(!binding.is_empty());
    // Measured 285002 bytes for a 46116-byte binding (6.2x) on Linux
    // x86-64, rustc 1.100.
    let budget = 15 * binding.len() as u64;
    assert!(bytes <= budget, "{bytes} bytes");
}

/// The three Swift files cost at most twelve times their total length.
#[test]
fn the_swift_binding_stays_within_budget() {
    let (binding, bytes) = allocated(swift_runtime_binding);
    let length = binding.host_swift.len() + binding.header.len() + binding.loader_c.len();
    // Measured 264297 bytes for 53557 bytes of Swift and C (4.9x) on Linux
    // x86-64, rustc 1.100.
    let budget = 12 * length as u64;
    assert!(bytes <= budget, "{bytes} bytes");
}
