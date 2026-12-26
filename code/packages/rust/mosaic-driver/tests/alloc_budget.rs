//! # Allocation budgets for `mosaic-driver`
//!
//! The `mosaic` binary has no library of its own, so this measures the three
//! compiler calls its full pipeline makes, chained the way `main` chains
//! them: the interface descriptor feeds the layout stage, and the part map
//! feeds the style stage.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;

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

/// All three stages of a small component stay within their budget.
#[test]
fn the_three_stage_pipeline_stays_within_budget() {
    let (ok, bytes) = allocated(|| {
        let model = mosmodel_compiler::compile(MIL).expect("MIL compiles");
        let layout =
            moslayout_compiler::compile(MLL, Some(&model.descriptor_json)).expect("MLL compiles");
        mosstyle_compiler::compile(MSL, Some(&layout.part_map_json)).is_ok()
    });
    assert!(ok);
    // Measured 6362666 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 16 * 1024 * 1024, "{bytes} bytes");
}

/// A style that names a part the layout never declared is refused by the
/// third stage's validation: it costs no more than accepting the same sheet
/// with the part declared.
///
/// A compiler's first call can pay a one-off, deterministic cost that later
/// calls do not, so one unmeasured call goes first and neither measurement
/// depends on which of them runs first.
#[test]
fn an_undeclared_part_costs_no_more_than_accepting() {
    let model = mosmodel_compiler::compile(MIL).expect("MIL compiles");
    let layout =
        moslayout_compiler::compile(MLL, Some(&model.descriptor_json)).expect("MLL compiles");
    let style = |part: &str| {
        let source = format!("style Card {{ part {part} {{ color: #ffffff ; }} }}");
        allocated(|| mosstyle_compiler::compile(&source, Some(&layout.part_map_json)))
    };
    let _warm_up = style("root");
    let (accepted, accepted_bytes) = style("root");
    let (refused, refused_bytes) = style("nope");
    assert!(accepted.is_ok());
    let errors = refused.expect_err("refused");
    assert_eq!(errors[0].kind, mosstyle_compiler::ErrorKind::UnknownPart);
    // Measured 2201488 bytes refused, 2202118 accepted, on Linux x86-64,
    // rustc 1.100. No slack: after the warm-up the figures repeat exactly.
    assert!(
        refused_bytes <= accepted_bytes,
        "{refused_bytes} vs {accepted_bytes}"
    );
}
