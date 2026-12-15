//! # Every operand of an operator chain is typed, not just the first two
//!
//! `a + b + c` is `(a + b) + c`.  An earlier checker typed an add / shift /
//! multiply chain from its FIRST TWO operands only, so the third and later
//! operands were never visited: they got no recorded type and the lowering
//! emitted their arithmetic with no width hint.  Masking commutes with `+`
//! and `-`, so a plain third *variable* hid the bug.  A literal-only third
//! operand whose value goes through a non-homomorphic operator (`>>`) does
//! not: `(200 + 100) >> 1` is 22 when the `200 + 100` wraps at `u8`
//! (NIB00 N1: the whole literal-only subtree takes its sibling's type) and 150
//! when it is left unmasked.
//!
//! These tests run the program on the VM interpreter and read what `main`
//! returns.

use nib_iir_compiler::compile_source;
use vm_core::core::VMCore;

fn run(source: &str) -> i64 {
    let mut module = compile_source(source, "chain").expect("must compile");
    let mut vm = VMCore::new();
    vm.execute(&mut module, "main", &[])
        .expect("must run")
        .expect("main returns a value")
        .as_i64()
        .expect("an integer")
}

#[test]
fn a_literal_only_third_operand_is_typed_u8_and_wraps_before_the_shift() {
    assert_eq!(
        run("fn main() -> u8 { let a: u8 = 0; let b: u8 = 0; let r: u8 = a + b + ((200 + 100) >> 1); return r; }"),
        22
    );
}

#[test]
fn a_literal_only_third_operand_is_typed_u4_and_wraps_before_the_shift() {
    assert_eq!(
        run("fn main() -> u4 { let a: u4 = 1; let b: u4 = 1; let r: u4 = a + b + ((15 + 1) >> 1); return r; }"),
        2
    );
}

#[test]
fn a_fourth_operand_is_typed_too() {
    assert_eq!(
        run("fn main() -> u8 { let a: u8 = 1; let b: u8 = 1; let c: u8 = 1; let r: u8 = a + b + c + ((200 + 100) >> 1); return r; }"),
        25
    );
}

/// The same distinction with `+?` (the operator the lang-aot matrix rows use,
/// because every backend lowers it): a third operand left untyped stays 300
/// and the saturating add clamps it to 255; typed, it wraps to 44 first.
#[test]
fn a_literal_only_third_operand_wraps_before_a_saturating_add() {
    assert_eq!(
        run("fn main() -> u8 { let a: u8 = 0; let b: u8 = 0; let r: u8 = a +? b +? (200 + 100); return r; }"),
        44
    );
    assert_eq!(
        run("fn main() -> u4 { let a: u4 = 1; let b: u4 = 1; let r: u4 = a +? b +? (15 + 1); return r; }"),
        2
    );
}
