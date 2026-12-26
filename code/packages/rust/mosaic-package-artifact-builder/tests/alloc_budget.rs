//! # Allocation budgets for `mosaic-package-artifact-builder`
//!
//! The builder composes a component from its three source files before any
//! backend sees it. Composition of a small component has a ceiling, and an
//! interface that does not compile stops the pipeline early.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling with headroom, not an exact figure: it is there to
//! catch work that grows by an order of magnitude, and, for a refused input,
//! work that should not have started at all.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_package_artifact_builder::compose_component;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// One small component in each of the three Mosaic languages.
const MIL: &str = "component Card { slot title : text ; emit onTap ; }";
const MLL: &str = "layout Card { Column [ root ] { Text [ label ] ( content : \"Hello\" ) } }";
const MSL: &str = "style Card { part root { color: #ffffff ; } }";

/// A small component composes within its budget.
#[test]
fn a_small_component_composes_within_budget() {
    let (composed, bytes) = allocated(|| compose_component("Card", MIL, MLL, MSL, &[], None));
    assert!(composed.is_ok());
    assert!(bytes <= 24 * 1024 * 1024, "{bytes} bytes");
}

/// A broken interface is refused first: the layout and style, however
/// large, are never read.
#[test]
fn a_broken_interface_stops_the_pipeline_early() {
    let huge = "{".repeat(8 * 1024 * 1024);
    let (composed, bytes) =
        allocated(|| compose_component("Card", "not an interface", &huge, &huge, &[], None));
    assert!(composed.is_err());
    assert!(bytes <= 4 * 1024 * 1024, "{bytes} bytes");
}
