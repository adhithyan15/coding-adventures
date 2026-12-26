//! # Allocation budgets for `mosaic-emit-paint`
//!
//! `render_scene` takes raw source text. Its 64 KiB size cap is the guard
//! that keeps the recursive parser away from input deep enough to overflow
//! the stack, so an oversized source must be refused before anything else
//! happens to it.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_emit_paint::render_scene;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small component renders to a scene within its budget.
#[test]
fn a_small_component_renders_within_budget() {
    let source = "component Card { Column { Text { content: \"Hi\"; } } }";
    let (scene, bytes) = allocated(|| render_scene(source, 200.0, 100.0));
    assert!(scene.is_ok());
    // Measured 2051580 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 5 * 1024 * 1024, "{bytes} bytes");
}

/// A source one byte over the cap, and one of 8 MiB, both cost only the
/// error message: not a copy of the source, not a token.
#[test]
fn an_oversized_source_is_refused_before_any_work() {
    for length in [64 * 1024 + 1, 8 * 1024 * 1024] {
        let source = "{".repeat(length);
        let (scene, bytes) = allocated(|| render_scene(&source, 200.0, 100.0));
        let error = scene.expect_err("refused");
        assert!(error.contains("too large"), "not the size cap");
        // Measured 82 bytes on Linux x86-64, rustc 1.100.
        assert!(bytes <= 256, "{bytes} bytes");
    }
}
