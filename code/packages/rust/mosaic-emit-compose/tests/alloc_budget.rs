//! # Allocation budgets for `mosaic-emit-compose`
//!
//! The compose backend turns a `.mil` / `.mll` / `.msl` triple into source code.
//! Compiling one small component has a ceiling, and a component name that
//! is not an identifier is refused before any code is written.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_emit_compose::pipeline::{from_pipeline, PipelineEmitError};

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

/// Run the three front-end compilers, outside any measurement.
fn front_end(
    mll: &str,
) -> (
    mosmodel_compiler::MosmodelComponent,
    moslayout_compiler::LayoutDef,
    mosstyle_compiler::StyleDef,
) {
    let interface = mosmodel_compiler::compile(MIL).expect("MIL compiles");
    let layout = moslayout_compiler::compile(mll, None).expect("MLL compiles");
    let style = mosstyle_compiler::compile(MSL, None).expect("MSL compiles");
    (interface.component, layout.def, style.def)
}

/// Emitting a small component stays within its budget.
#[test]
fn a_small_component_is_emitted_within_budget() {
    let (interface, layout, style) = front_end(MLL);
    let (output, bytes) = allocated(|| from_pipeline(&interface, &layout, &style));
    assert!(output.is_ok(), "emit failed");
    // Measured 17686 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 44 * 1024, "{bytes} bytes");
}

/// This emitter has no component-name check, so its early refusal is the
/// identifier check: a hand-built interface whose name is not a Kotlin
/// identifier is rejected before a line of output is written.
#[test]
fn an_unsafe_component_name_is_refused_without_emitting() {
    let (mut interface, layout, style) = front_end(MLL);
    interface.component = "Card { }".to_string();
    let (output, bytes) = allocated(|| from_pipeline(&interface, &layout, &style));
    // Several checks raise this variant; the payload says it was this one.
    assert!(matches!(
        output,
        Err(PipelineEmitError::UnsafeSlotName(name)) if name == "Card { }"
    ));
    // Measured 203 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 512, "{bytes} bytes");
}
