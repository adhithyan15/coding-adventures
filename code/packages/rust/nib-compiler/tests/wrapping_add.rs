//! Source-to-4004 regressions for `+%`.
//!
//! Nib source is compiled by `nib_compiler::compile_source` and run on the
//! behavioural 4004 simulator.  Expected values come from the Nib semantics
//! (`a +% b` is `(a + b) mod 16` for `u4`), worked out by hand.
//!
//! Before this change `+%` did not compile at all: the compiler emitted
//! `AND_IMM`, which the 4004 back end rejected, so every wrapping add failed.

use intel4004_simulator::Intel4004Simulator;
use nib_compiler::compile_source;

/// Compile `source`, run it, and return the register file.
fn run(source: &str) -> Vec<u8> {
    let compiled = compile_source(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    let mut sim = Intel4004Simulator::new(4096);
    sim.run(&compiled.binary, 10_000).unwrap();
    assert!(sim.halted, "did not halt\n{}", compiled.assembly);
    sim.registers.clone()
}

#[test]
fn u4_wrapping_add_wraps_at_sixteen() {
    // 15 + 1 = 16 -> 0.  `a` lives in R2, `r` in R3.
    let regs = run("fn main() { let a: u4 = 15; let r: u4 = a +% 1; }");
    assert_eq!(regs[3], 0);
}

#[test]
fn u4_wrapping_add_of_two_literals() {
    let regs = run("fn main() { let r: u4 = 2 +% 3; }");
    assert_eq!(regs[2], 5);
}

#[test]
fn wrapping_add_does_not_leak_carry_into_the_next_statement() {
    // The 15 + 1 overflow leaves carry set; 2 + 3 afterwards must still be 5.
    let regs = run(
        "fn main() { let a: u4 = 15; let b: u4 = a +% 1; let c: u4 = 2; let d: u4 = c +% 3; }",
    );
    assert_eq!(regs[3], 0);
    assert_eq!(regs[5], 5);
}

#[test]
fn wrapping_add_of_two_variables() {
    // 9 + 9 = 18 -> 2.
    let regs = run("fn main() { let a: u4 = 9; let b: u4 = 9; let r: u4 = a +% b; }");
    assert_eq!(regs[4], 2);
}
