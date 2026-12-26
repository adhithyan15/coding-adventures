//! # Allocation budgets for `mosaic-package-artifact-builder`
//!
//! The builder composes a component from its three source files before any
//! backend sees it. Composition of a small component has a ceiling, and an
//! interface that does not compile stops the pipeline early.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_package_artifact_builder::{compose_component, BuildError};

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
    // Measured 6368446 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 16 * 1024 * 1024, "{bytes} bytes");
}

/// A broken interface is refused first: the layout and style, however
/// large, are never read. The proof is a comparison: with 8 MiB of each the
/// call costs what it costs with both empty. Reading either, even once to
/// copy it, would add at least 8 MiB.
///
/// A compiler's first call can pay a one-off, deterministic cost that later
/// calls do not, so one unmeasured call goes first and neither measurement
/// depends on running first.
#[test]
fn a_broken_interface_stops_the_pipeline_early() {
    let huge = "{".repeat(8 * 1024 * 1024);
    let compose = |other: &str| {
        allocated(|| compose_component("Card", "not an interface", other, other, &[], None))
    };
    let _warm_up = compose("");
    let (empty_outcome, empty_bytes) = compose("");
    let (outcome, bytes) = compose(&huge);
    for composed in [empty_outcome, outcome] {
        // The builder reports the interface stage's own error, `mosmodel`'s
        // parse failure. A layout or style failure would read differently.
        let Err(BuildError::PipelineError { component, error }) = composed else {
            panic!("not refused by the pipeline");
        };
        assert_eq!(component, "Card");
        assert!(error.contains("component_def"), "{error}");
    }
    // Measured 1927126 bytes both ways on Linux x86-64, rustc 1.100.
    assert!(bytes <= empty_bytes + 4 * 1024, "{bytes} vs {empty_bytes}");
}
