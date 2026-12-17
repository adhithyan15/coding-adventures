//! NIB00 N17 (14a) on the Intel 4004 route.
//!
//! `widen`, `digit` and `lo` are inlined by `nib-ir-compiler` (a copy, a copy
//! and an `AND 15`); `hi` needs a right shift, which this IR does not have, so
//! it is a clean refusal (N12) rather than a call to a function that does not
//! exist.  Expected values are the N17 definitions worked out here, never read
//! back from the simulator.
//!
//! Register layout as in `expressions.rs`: the first `let` is R2, the second
//! R3, and so on.

use intel4004_simulator::Intel4004Simulator;
use nib_compiler::compile_source;

fn run(source: &str) -> Vec<u8> {
    let compiled = compile_source(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    let mut sim = Intel4004Simulator::new(4096);
    sim.run(&compiled.binary, 20_000).unwrap();
    assert!(sim.halted, "did not halt\n{}", compiled.assembly);
    sim.registers.clone()
}

#[test]
fn widen_and_lo_round_trip_every_nibble() {
    for x in 0u8..=15 {
        // widen(x) = x; lo(widen(x)) = x mod 16 = x.
        let regs = run(&format!(
            "fn main() {{ let x: u4 = {x}; let w: u8 = widen(x); let r: u4 = lo(w); }}"
        ));
        assert_eq!(regs[4], x, "lo(widen({x}))");
    }
}

#[test]
fn digit_is_the_same_integer_for_every_bcd_value() {
    for d in 0u8..=9 {
        let regs = run(&format!(
            "fn main() {{ let d: bcd = {d}; let r: u4 = digit(d); }}"
        ));
        assert_eq!(regs[3], d, "digit({d})");
    }
}

#[test]
fn nested_builtins_compose() {
    // digit(9) = 9, widen(9) = 9, lo(9) = 9.
    let regs = run("fn main() { let d: bcd = 9; let r: u4 = lo(widen(digit(d))); }");
    assert_eq!(regs[3], 9);
}

#[test]
fn hi_is_a_clean_refusal_never_a_panic_or_an_artifact() {
    for src in [
        "fn main() { let x: u8 = 171; let r: u4 = hi(x); }",
        "fn main() { let r: u4 = hi(240); }",
        "fn main() { let r: u8 = widen(hi(171)); }",
    ] {
        let error = compile_source(src).expect_err(src);
        assert!(
            error.contains("nib-ir-compiler") && error.contains("`hi`") && error.contains("shift"),
            "{src}: {error}"
        );
    }
}

#[test]
fn a_built_in_is_never_emitted_as_a_call_to_a_missing_function() {
    let compiled = compile_source("fn main() { let x: u4 = 3; let r: u8 = widen(x); }").unwrap();
    assert!(
        !compiled.assembly.contains("_fn_widen"),
        "{}",
        compiled.assembly
    );
}
