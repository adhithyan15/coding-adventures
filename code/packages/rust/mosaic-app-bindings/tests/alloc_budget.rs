//! # Allocation budgets for `mosaic-app-bindings`
//!
//! The bindings are generated host source text. Generating one is a single
//! template expansion and must cost in proportion to its output.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling with headroom, not an exact figure: it is there to
//! catch work that grows by an order of magnitude, and, for a refused input,
//! work that should not have started at all.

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

/// The Compose binding costs at most sixteen times its own length.
#[test]
fn the_compose_binding_stays_within_budget() {
    let (binding, bytes) = allocated(compose_jna_binding);
    assert!(!binding.is_empty());
    let budget = 16 * binding.len() as u64 + 4096;
    assert!(bytes <= budget, "{bytes} bytes");
}

/// The three Swift files cost at most sixteen times their total length.
#[test]
fn the_swift_binding_stays_within_budget() {
    let (binding, bytes) = allocated(swift_runtime_binding);
    let length = binding.host_swift.len() + binding.header.len() + binding.loader_c.len();
    let budget = 16 * length as u64 + 4096;
    assert!(bytes <= budget, "{bytes} bytes");
}
