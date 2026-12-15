//! # Constant folding of `const` / `static` initialisers keeps operand types
//!
//! NIB00 N1 types a comparison's two literal operands as `u8` (they are
//! typed by their *sibling*, and two literals have none, so they default),
//! and only the comparison's RESULT is `bool`.  The `const`/`static` folder
//! used to apply the *declared* type to every literal, so with `bool`
//! declared `3 == 12` became `1 == 1` and folded to true.
//!
//! Each test runs the program on the VM interpreter and reads what `main`
//! returns, so it observes the folded value the whole pipeline agrees on.

use nib_iir_compiler::compile_source;
use vm_core::core::VMCore;

/// Run `main` and return its value as an integer (a `bool` as 0 / 1).
fn run(source: &str) -> i64 {
    let mut module = compile_source(source, "const_fold").expect("must compile");
    let mut vm = VMCore::new();
    let v = vm
        .execute(&mut module, "main", &[])
        .expect("must run")
        .expect("main returns a value");
    v.as_i64()
        .or_else(|| v.as_bool().map(i64::from))
        .unwrap_or_else(|| panic!("unexpected value {v:?}"))
}

fn bool_const(init: &str) -> i64 {
    run(&format!(
        "const K: bool = {init}; fn main() -> bool {{ return K; }}"
    ))
}

fn bool_static(init: &str) -> i64 {
    run(&format!(
        "static s: bool = {init}; fn main() -> bool {{ return s; }}"
    ))
}

#[test]
fn a_bool_const_of_a_comparison_of_two_literals_compares_them_as_u8() {
    assert_eq!(bool_const("3 == 12"), 0);
    assert_eq!(bool_const("3 != 12"), 1);
    assert_eq!(bool_const("200 > 100"), 1);
    assert_eq!(bool_const("100 > 200"), 0);
    assert_eq!(bool_const("5 <= 5"), 1);
    assert_eq!(bool_const("6 >= 7"), 0);
}

#[test]
fn a_bool_static_of_a_comparison_of_two_literals_compares_them_as_u8() {
    assert_eq!(bool_static("200 > 100"), 1);
    assert_eq!(bool_static("3 == 12"), 0);
    assert_eq!(bool_static("1 < 2"), 1);
}

#[test]
fn a_comparison_against_a_named_const_uses_that_consts_type() {
    assert_eq!(
        run("const A: u8 = 5; const B: bool = A == 6; fn main() -> bool { return B; }"),
        0
    );
    assert_eq!(
        run("const A: u8 = 5; const B: bool = A == 5; fn main() -> bool { return B; }"),
        1
    );
    // A literal beside a `u4` const is a u4: 15 + 1 wraps to 0.
    assert_eq!(
        run("const A: u4 = 0; const B: bool = A == 15 + 1; fn main() -> bool { return B; }"),
        1
    );
    assert_eq!(
        run("const A: u4 = 0; static s: bool = (15 + 1) == A; fn main() -> bool { return s; }"),
        1
    );
    // Two u4 operands that differ.
    assert_eq!(
        run("const A: u4 = 9; const C: u4 = 3; const B: bool = A < C; fn main() -> bool { return B; }"),
        0
    );
}

#[test]
fn logical_operators_combine_comparisons_not_their_squashed_operands() {
    assert_eq!(bool_const("3 == 12 || 200 > 100"), 1);
    assert_eq!(bool_const("3 == 12 && 200 > 100"), 0);
    assert_eq!(bool_const("200 > 100 && 1 < 2"), 1);
    assert_eq!(bool_const("3 == 12 || 5 == 6"), 0);
    assert_eq!(bool_const("!(3 == 12)"), 1);
    assert_eq!(bool_static("200 > 100 && 3 != 12"), 1);
}

#[test]
fn non_bool_globals_still_fold_at_their_declared_width() {
    assert_eq!(
        run("const K: u8 = 200 + 100; fn main() -> u8 { return K; }"),
        44
    );
    assert_eq!(
        run("const K: u4 = 15 + 1; fn main() -> u4 { return K; }"),
        0
    );
    assert_eq!(
        run("static s: u4 = 7 + 7 + 7; fn main() -> u4 { return s; }"),
        5
    );
    assert_eq!(
        run("const A: u8 = 250; static s: u8 = A + 10; fn main() -> u8 { return s; }"),
        4
    );
    assert_eq!(
        run("const K: u8 = 5; static s: u8 = K + 1; fn main() -> u8 { return s; }"),
        6
    );
}
