#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # Allocation budgets for `mosaic-package-resolver`
//!
//! Composition inlines components into a tree, so a small layout can ask for
//! a very large one. The resolve budget is what stops it, and a layout over
//! budget must be refused without building the composed tree.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_package_resolver::{
    BudgetLimit, LayoutPackageResolver, LayoutResolveError, ResolveBudget,
};
use moslayout_compiler::{compile, LayoutDef};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A layout of kernel primitives only, so no package is read from disk.
fn layout(source: &str) -> LayoutDef {
    compile(source, None).expect("layout compiles").def
}

/// Resolving a small kernel-only layout stays within its budget.
#[test]
fn a_small_layout_resolves_within_budget() {
    let mut layout = layout("layout Card { Column [ root ] { Text ( content : \"Hi\" ) } }");
    let resolver = LayoutPackageResolver::new(Vec::new());
    let (outcome, bytes) = allocated(|| resolver.resolve(&mut layout));
    assert!(outcome.is_ok());
    // Measured 132 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 384, "{bytes} bytes");
}

/// The same layout under a one-node budget is refused, within the same
/// ceiling as accepting it.
#[test]
fn a_layout_over_budget_is_refused_within_budget() {
    let mut layout = layout("layout Card { Column [ root ] { Text ( content : \"Hi\" ) } }");
    let resolver = LayoutPackageResolver::new(Vec::new()).with_budget(ResolveBudget {
        max_nodes: 1,
        ..ResolveBudget::DEFAULT
    });
    let (outcome, bytes) = allocated(|| resolver.resolve(&mut layout));
    let Err(LayoutResolveError::BudgetExceeded(exceeded)) = outcome else {
        panic!("not refused by the budget");
    };
    assert_eq!(exceeded.limit, BudgetLimit::Nodes);
    // Measured 172 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 448, "{bytes} bytes");
}
