//! `nib_compiler::compile_source` must reject constructs the Rust Nib IR
//! compiler does not implement, instead of compiling a program with them
//! silently removed.  (`if`, `for`, `&`, `&&`, comparisons, `-` and chained `+`
//! are implemented now; see `control_flow.rs` and `expressions.rs`.)

use nib_compiler::compile_source;

#[test]
fn unimplemented_constructs_fail_to_compile() {
    for (source, needle) in [
        (
            "fn main() { let x: u4 = 1; while x < 3 { x = x +% 1; } }",
            "while_stmt",
        ),
        (
            "fn main() { let a: u4 = 12; let b: u4 = 10; let r: u4 = a | b; }",
            "|",
        ),
        (
            "fn main() { let a: u4 = 12; let b: u4 = 10; let r: u4 = a ^ b; }",
            "^",
        ),
        ("fn main() { let a: u4 = 12; let r: u4 = ~a; }", "~"),
        ("fn main() { let a: u4 = 12; let r: u4 = a +? 1; }", "+?"),
        ("fn main() { let a: u4 = 3; let r: u4 = a * 2; }", "*"),
        ("fn main() { let a: u4 = 3; let r: u4 = a << 1; }", "<<"),
    ] {
        let error = compile_source(source).expect_err(source);
        // NIB00 N13: `while` and `*` are not in v1, so the type checker
        // refuses them first (`nib.E25-not-in-v1`); the others reach the IR
        // compiler, which names itself and the construct.
        if needle == "while_stmt" || needle == "*" {
            assert!(error.contains("nib.E25-not-in-v1"), "{source}: {error}");
            continue;
        }
        assert!(
            error.contains("nib-ir-compiler") && error.contains(needle),
            "unexpected error for {source}: {error}"
        );
    }
}

#[test]
fn straight_line_code_still_compiles() {
    assert!(compile_source("fn main() { let x: u4 = 5; }").is_ok());
}
