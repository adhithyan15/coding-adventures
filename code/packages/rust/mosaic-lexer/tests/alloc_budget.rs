//! # Allocation budgets for `mosaic-lexer`
//!
//! Tokenising is the first pass over every `.mosaic` file, so its cost must
//! stay proportional to the text it is given.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling with headroom, not an exact figure: it is there to
//! catch work that grows by an order of magnitude, and, for a refused input,
//! work that should not have started at all.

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
    assert!(bytes <= 8 * 1024 * 1024, "{bytes} bytes");
}

/// The budget scales with the input: sixteen times the text costs no more
/// than thirty-two times the bytes, so there is no quadratic step.
#[test]
fn allocation_grows_linearly_with_the_input() {
    let small = "Box { } ".repeat(64);
    let large = small.repeat(16);
    let (_, small_bytes) = allocated(|| tokenize(&small));
    let (_, large_bytes) = allocated(|| tokenize(&large));
    assert!(
        large_bytes <= small_bytes * 32,
        "{small_bytes} then {large_bytes}"
    );
}
