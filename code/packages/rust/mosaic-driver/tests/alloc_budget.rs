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

/// A broken interface stops the pipeline at the first stage. Chained with
/// `?`, as `main` chains them with `exit`, the later stages never see their
/// input: 8 MiB of layout and style cost what empty ones cost.
#[test]
fn a_broken_interface_stops_before_the_later_stages() {
    let run = |other: &str| {
        allocated(|| {
            let model = mosmodel_compiler::compile("not an interface").ok()?;
            let layout = moslayout_compiler::compile(other, Some(&model.descriptor_json)).ok()?;
            mosstyle_compiler::compile(other, Some(&layout.part_map_json)).ok()
        })
    };
    let huge = "{".repeat(8 * 1024 * 1024);
    let (empty_outcome, empty_bytes) = run("");
    let (outcome, bytes) = run(&huge);
    assert!(empty_outcome.is_none() && outcome.is_none());
    // Measured 1926750 bytes both ways on Linux x86-64, rustc 1.100.
    assert!(bytes <= empty_bytes + 4 * 1024, "{bytes} vs {empty_bytes}");
}

/// A style that names a part the layout never declared is refused by the
/// third stage's validation, before it emits anything: it costs no more
/// than accepting the same sheet with the part declared.
#[test]
fn an_undeclared_part_is_refused_before_emitting() {
    let model = mosmodel_compiler::compile(MIL).expect("MIL compiles");
    let layout =
        moslayout_compiler::compile(MLL, Some(&model.descriptor_json)).expect("MLL compiles");
    let style = |part: &str| {
        let source = format!("style Card {{ part {part} {{ color: #ffffff ; }} }}");
        allocated(|| mosstyle_compiler::compile(&source, Some(&layout.part_map_json)))
    };
    let (accepted, accepted_bytes) = style("root");
    let (refused, refused_bytes) = style("nope");
    assert!(accepted.is_ok());
    let errors = refused.expect_err("refused");
    assert_eq!(errors[0].kind, mosstyle_compiler::ErrorKind::UnknownPart);
    // Measured 2201488 bytes refused, 2202118 accepted, on Linux x86-64,
    // rustc 1.100. The slack absorbs allocator-request jitter.
    assert!(
        refused_bytes <= accepted_bytes + 1024,
        "{refused_bytes} vs {accepted_bytes}"
    );
}
