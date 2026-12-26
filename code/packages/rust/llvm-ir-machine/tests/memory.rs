//! What loading really allocates (LANG110 SM18), measured with a counting
//! allocator: in proportion to the text, however hostile.

mod common;

use coding_adventures_test_bootstrap::counting_alloc;
use common::*;
use llvm_ir_machine::load;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// What a load may allocate whatever the text is.
const SLACK: u64 = 32 << 10;
/// Bytes asked for per byte of text, at most.
const PER_BYTE: u64 = 200;

#[test]
fn loading_allocates_in_proportion_to_the_text() {
    let many = |f: &dyn Fn(usize) -> String| (0..2000).map(f).collect::<String>();
    let hostile: Vec<(&str, String)> = vec![
        ("huge array type", module("@g = internal global [536870912 x i64] 0\n")),
        ("many globals", module(&many(&|i| format!("@g{i} = internal global [536870912 x i8] 0\n")))),
        ("many functions", module(&many(&|i| format!("define void @f{i}() {{\n  ret void\n}}\n")))),
        ("many blocks", main_with("", &(many(&|i| format!("  br label %b{i}\nb{i}:\n")) + "  ret i64 0"))),
        ("many values", main_with("", &(many(&|i| format!("  %v{i} = add i64 1, 1\n")) + "  ret i64 0"))),
        ("many types", module(&many(&|i| format!("@g{i} = internal global [{i} x i8] 0\n")))),
        ("one long line", module(&format!("; {}\n", "x".repeat(100_000)))),
    ];
    for (name, text) in &hostile {
        let (_, stats) = counting_alloc::measure(|| load(text).map(drop));
        let asked = stats.expect("the counting allocator is installed").bytes_allocated;
        let bound = SLACK + PER_BYTE * text.len() as u64;
        assert!(asked <= bound, "{name}: {asked} bytes for {} of text", text.len());
    }
}
