//! `+%` must wrap at the width of its *operand type*.
//!
//! The Rust Nib IR compiler used to mask every wrapping add with 15, which is
//! right for `u4` and wrong for `u8` (and `bcd`): `200 +% 100` came out as
//! `300 & 15 = 12` instead of `300 & 255 = 44`.  WebAssembly is the one
//! back end in this lane whose registers are wide enough to hold a `u8`, so the
//! width tests run there; the 4004 tests live in `nib-compiler`.
//!
//! Expected values are worked out by hand from the Nib spec (NIB00: "`+%`: add,
//! then mask to type width"), not read back from the compiler.

use nib_wasm_compiler::compile_source;
use wasm_runtime::WasmRuntime;

/// NIB00 N11: every program declares a `main`.  These tests exercise one
/// function `f`, so each program gets an empty `main` appended.
fn with_main(source: &str) -> String {
    format!("{source} fn main() {{ }}")
}

fn run(source: &str, entry: &str) -> i64 {
    let source = with_main(source);
    let source = source.as_str();
    let result = compile_source(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    WasmRuntime::new()
        .load_and_run(&result.binary, entry, &[])
        .expect("runtime should execute compiled Nib")[0]
}

#[test]
fn u8_wrapping_add_wraps_at_256() {
    // 200 + 100 = 300; 300 mod 256 = 44.
    let source = "fn f() -> u8 { let a: u8 = 200; return a +% 100; }";
    assert_eq!(run(source, "f"), 44);
}

#[test]
fn u8_wrapping_add_of_two_literals_uses_the_context_type() {
    // Neither operand names a variable; the `u8` return type is the context.
    assert_eq!(run("fn f() -> u8 { return 150 +% 150; }", "f"), 44);
}

#[test]
fn u8_wrapping_add_below_the_limit_is_exact() {
    // 15 + 1 = 16 must NOT wrap for a u8 (it did when masked with 15).
    assert_eq!(
        run("fn f() -> u8 { let a: u8 = 15; return a +% 1; }", "f"),
        16
    );
}

#[test]
fn u4_wrapping_add_still_wraps_at_16() {
    assert_eq!(
        run("fn f() -> u4 { let a: u4 = 15; return a +% 1; }", "f"),
        0
    );
    assert_eq!(
        run("fn f() -> u4 { let a: u4 = 9; return a +% 9; }", "f"),
        2
    );
}

#[test]
fn bcd_wrapping_add_is_refused() {
    // `+%` is not defined on `bcd` (NIB00 N3, `nib.E03-operator-type`).  This
    // test used to assert that a bcd `+%` wraps at 256, a behaviour the
    // language does not have: the checker refuses the program.
    let err = compile_source(&with_main(
        "fn f() -> bcd { let a: bcd = 9; return a +% 9; }",
    ))
    .expect_err("bcd +% must be refused");
    assert!(err.to_string().contains("nib.E03-operator-type"), "{err}");
}

#[test]
fn u8_loop_accumulates_past_a_nibble() {
    // 200 iterations: a u8 count that a 4-bit mask would have broken.
    let source = "fn f() -> u8 { let n: u8 = 0; for i: u8 in 0..200 { n = n +% 1; } return n; }";
    assert_eq!(run(source, "f"), 200);
}
