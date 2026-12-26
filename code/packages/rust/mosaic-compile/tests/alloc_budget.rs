//! # Allocation budgets for `mosaic-compile`
//!
//! The `mosaic-compile` binary has no library of its own, so this measures
//! the two library calls at the heart of its pipeline mode: reading the
//! package manifest and composing the component.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_package_artifact_builder::compose_component;
use mosaic_package_manifest::{parse, ManifestError};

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

/// Composing a small component stays within its budget.
#[test]
fn a_small_component_composes_within_budget() {
    let (composed, bytes) = allocated(|| compose_component("Card", MIL, MLL, MSL, &[], None));
    assert!(composed.is_ok());
    // Measured 6368446 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 16 * 1024 * 1024, "{bytes} bytes");
}

/// A manifest with no `[package]` table is refused within a budget.
#[test]
fn a_manifest_without_a_package_is_refused_within_budget() {
    let (manifest, bytes) = allocated(|| parse("[components]\nexports = []\n"));
    assert!(matches!(manifest, Err(ManifestError::MissingField { .. })));
    // Measured 7970 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 20 * 1024, "{bytes} bytes");
}
