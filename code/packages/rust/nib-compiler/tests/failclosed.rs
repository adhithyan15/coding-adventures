//! `nib_compiler::compile_source` must reject constructs the Rust Nib IR
//! compiler does not implement, instead of compiling a program with the
//! `if` / `for` / `&` silently removed.
//!
//! (Implementing those constructs in the Rust lane is out of scope here; the
//! Python, TypeScript and Go lanes implement them.)

use nib_compiler::compile_source;

#[test]
fn if_for_and_bitwise_and_fail_to_compile() {
    for (source, needle) in [
        (
            "fn main() { let x: u4 = 1; if x == 1 { x = 2; } }",
            "if_stmt",
        ),
        (
            "fn main() { let n: u4 = 0; for i: u4 in 0..3 { n = n +% 1; } }",
            "for_stmt",
        ),
        (
            "fn main() { let a: u4 = 12; let b: u4 = 10; let r: u4 = a & b; }",
            "&",
        ),
    ] {
        let error = compile_source(source).expect_err(source);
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
