//! # Allocation budgets for `mosaic-lexer`
//!
//! Tokenising is the first pass over every `.mosaic` file, so its cost must
//! stay proportional to the text it is given.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_lexer::tokenize;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small component tokenises within its budget.
#[test]
fn a_small_component_tokenises_within_budget() {
    let source = "component Card { Column { Text { content: \"Hi\"; } } }";
    let (tokens, bytes) = allocated(|| tokenize(source));
    assert!(!tokens.is_empty());
    // Measured 2017721 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 5 * 1024 * 1024, "{bytes} bytes");
}

/// Past the fixed cost of one call (building the grammar), sixteen times the
/// text costs about sixteen times the bytes.
///
/// ```text
/// cost(n) = fixed + per-byte work
/// (cost(256 copies) - fixed) / (cost(16 copies) - fixed)   linear: ~16
///                                                          quadratic: ~256
/// ```
///
/// `fixed` is the cost of tokenising nothing. Without taking it off, it
/// swamps both measurements and a quadratic step still passes. The bound
/// leaves room for a vector that doubles at an unlucky moment.
#[test]
fn allocation_grows_linearly_with_the_input() {
    let small = "Box { } ".repeat(16 * 64);
    let large = small.repeat(16);
    let (_, fixed) = allocated(|| tokenize(""));
    let (_, small_bytes) = allocated(|| tokenize(&small));
    let (_, large_bytes) = allocated(|| tokenize(&large));
    let small_work = small_bytes.saturating_sub(fixed);
    let large_work = large_bytes.saturating_sub(fixed);
    // Measured fixed 1983437, then 985506 and 15423906 bytes (15.7x), on
    // Linux x86-64, rustc 1.100.
    assert!(
        large_work <= small_work * 24,
        "fixed {fixed}, then {small_work} and {large_work}"
    );
}
