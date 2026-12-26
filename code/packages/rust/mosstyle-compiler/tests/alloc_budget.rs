//! # Allocation budgets for `mosstyle-compiler`
//!
//! `.msl` style files and JSON token palettes are author input; both must be
//! handled within a budget.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling with headroom, not an exact figure: it is there to
//! catch work that grows by an order of magnitude, and, for a refused input,
//! work that should not have started at all.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosstyle_compiler::{compile, parse_token_palette};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small style sheet compiles within its budget.
#[test]
fn a_small_style_compiles_within_budget() {
    let source = "style Card { part root { color: #ffffff ; } }";
    let (output, bytes) = allocated(|| compile(source, None));
    assert!(output.is_ok());
    assert!(bytes <= 8 * 1024 * 1024, "{bytes} bytes");
}

/// A token palette of an unknown schema version is refused after the JSON
/// is read, before any token is resolved.
#[test]
fn an_unknown_palette_version_is_refused_within_budget() {
    let source = r##"{"schema_version": 2, "tokens": {"a": "#000000"}}"##;
    let (palette, bytes) = allocated(|| parse_token_palette(source, None));
    assert!(palette.is_err());
    assert!(bytes <= 4 * 1024, "{bytes} bytes");
}
