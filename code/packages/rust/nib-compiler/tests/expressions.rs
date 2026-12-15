//! Source-to-4004 regressions for arithmetic, comparisons and nesting.
//!
//! Each program is compiled by `nib_compiler::compile_source` and run on the
//! behavioural 4004 simulator.  Expected values come from the Nib source
//! semantics (`2 + 3` is 5, `1 < 2` is 1), computed here in Rust, never read
//! back from a simulator.
//!
//! Register layout: `v0` unused, `v1` return value, and each `let` takes the
//! next register in declaration order (first variable R2, second R3, ...).
//! Expression temporaries live above the variables, so they never move the
//! variables.
//!
//! Comparison results are bound with `let r: bool`: a comparison has type
//! `bool` (NIB00 N5), and the type checker refuses `let r: u4 = x == y`
//! (`nib.E02-type-mismatch`).  These tests used to bind them as `u4` only
//! because an older checker typed a comparison as its operand type.

use intel4004_simulator::Intel4004Simulator;
use nib_compiler::compile_source;

fn run(source: &str) -> Vec<u8> {
    let compiled = compile_source(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    let mut sim = Intel4004Simulator::new(4096);
    sim.run(&compiled.binary, 20_000).unwrap();
    assert!(sim.halted, "did not halt\n{}", compiled.assembly);
    sim.registers.clone()
}

/// Value of `let r: <ty> = <expr>;` as the first (and only) variable, in R2.
/// The binding type follows the expression: `bool` for a comparison, else `u4`.
fn eval(expr: &str) -> u8 {
    let is_comparison = [" == ", " != ", " < ", " > ", " <= ", " >= "]
        .iter()
        .any(|op| expr.contains(op));
    let ty = if is_comparison { "bool" } else { "u4" };
    run(&format!("fn main() {{ let r: {ty} = {expr}; }}"))[2]
}

#[test]
fn two_literal_operands_use_distinct_registers() {
    // `2 +% 3` used to be computed as 3 + 3 when both literals shared a scratch.
    for (expr, expected) in [
        ("2 +% 3", 5),
        ("7 +% 8", 15),
        ("9 +% 9", 2), // 18 mod 16
        ("1 +% 2 +% 3", 6),
        ("1 + 2 + 3", 6),
        ("(1 +% 2) +% (3 +% 4)", 10),
        ("((1 +% 2))", 3),
        ("5 - 2", 3),
        ("9 - 4 - 2", 3),
        ("(6 +% 5) - (1 +% 1)", 9),
        ("2 +% 3 == 5", 1),
        ("2 +% 3 != 5", 0),
    ] {
        assert_eq!(eval(expr), expected, "{expr}");
    }
}

#[test]
fn nested_expressions_over_variables() {
    let regs = run("fn main() { let a: u4 = 4; let r: u4 = (a +% 1) +% 2; \
         let s: u4 = (a +% 1) +% (a +% 2); let t: u4 = a +% (a +% 1); }");
    assert_eq!(regs[3], 7);
    assert_eq!(regs[4], 11);
    assert_eq!(regs[5], 9);
}

#[test]
fn assignment_may_read_its_own_target_on_the_right() {
    // `x = y - x` must read x before overwriting it.
    let regs = run(
        "fn main() { let x: u4 = 3; let y: u4 = 9; x = y - x; let z: u4 = 5; z = z +% (z - 2); }",
    );
    assert_eq!(regs[2], 6, "9 - 3");
    assert_eq!(regs[4], 8, "5 + (5 - 2)");
}

#[test]
fn comparisons_over_all_u4_pairs() {
    type Oracle = fn(u8, u8) -> bool;
    let ops: [(&str, Oracle); 6] = [
        ("==", |x, y| x == y),
        ("!=", |x, y| x != y),
        ("<", |x, y| x < y),
        ("<=", |x, y| x <= y),
        (">", |x, y| x > y),
        (">=", |x, y| x >= y),
    ];
    for (op, oracle) in ops {
        for x in 0..16u8 {
            for y in 0..16u8 {
                let regs = run(&format!(
                    "fn main() {{ let x: u4 = {x}; let y: u4 = {y}; let r: bool = x {op} y; }}"
                ));
                assert_eq!(regs[4], oracle(x, y) as u8, "{x} {op} {y}");
            }
        }
    }
}

#[test]
fn subtraction_over_all_u4_pairs_without_borrow() {
    for x in 0..16u8 {
        for y in 0..=x {
            let regs = run(&format!(
                "fn main() {{ let x: u4 = {x}; let y: u4 = {y}; let r: u4 = x - y; }}"
            ));
            assert_eq!(regs[4], x - y, "{x} - {y}");
        }
    }
}

#[test]
fn comparison_operands_may_be_expressions() {
    for (expr, expected) in [
        ("1 < 2", 1),
        ("2 < 1", 0),
        ("(1 +% 1) == 2", 1),
        ("(3 - 1) < (1 +% 1 +% 1)", 1),
        ("(3 - 1) > (1 +% 1 +% 1)", 0),
    ] {
        assert_eq!(eval(expr), expected, "{expr}");
    }
}

#[test]
fn stale_carry_does_not_affect_subtraction_or_comparison() {
    // 15 + 1 overflows and leaves carry set; the next statements must not care.
    let regs = run("fn main() { let a: u4 = 15; let b: u4 = a +% 1; \
         let c: u4 = 9 - 4; let d: bool = 1 < 2; let e: bool = 2 < 1; }");
    assert_eq!(regs[3], 0);
    assert_eq!(regs[4], 5);
    assert_eq!(regs[5], 1);
    assert_eq!(regs[6], 0);
}
