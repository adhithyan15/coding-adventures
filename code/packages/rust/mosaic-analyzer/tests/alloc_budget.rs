//! # Allocation budgets for `mosaic-analyzer`
//!
//! The analyzer turns a parsed `.mosaic` file into the typed IR every
//! System A backend consumes.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling with headroom, not an exact figure: it is there to
//! catch work that grows by an order of magnitude, and, for a refused input,
//! work that should not have started at all.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_analyzer::{analyze, analyze_ast};
use parser::grammar_parser::GrammarASTNode;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small component analyses within its budget.
#[test]
fn a_small_component_analyses_within_budget() {
    let source = "component Card { slot title: text; Column { Text { content: @title; } } }";
    let (file, bytes) = allocated(|| analyze(source));
    assert!(file.is_ok(), "analysis failed");
    assert!(bytes <= 8 * 1024 * 1024, "{bytes} bytes");
}

/// A tree whose root is not `file` is refused before it is walked: the
/// only allocation is the error message.
#[test]
fn a_wrong_root_is_refused_without_walking_it() {
    let ast = GrammarASTNode {
        rule_name: "component_decl".to_string(),
        children: Vec::new(),
        start_line: None,
        start_column: None,
        end_line: None,
        end_column: None,
    };
    let (outcome, bytes) = allocated(|| analyze_ast(&ast));
    assert!(outcome.is_err());
    assert!(bytes <= 256, "{bytes} bytes");
}
