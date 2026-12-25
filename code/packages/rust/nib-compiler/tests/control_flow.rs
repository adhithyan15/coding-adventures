//! Source-to-4004 regressions for `if`, `for` and `&` / `&&`.
//!
//! Each program is compiled by `nib_compiler::compile_source` and run on the
//! behavioural 4004 simulator.  Expected values are computed in Rust from the
//! Nib semantics, never read back from a simulator.
//!
//! Register layout: `v1` is the return value and each `let` takes the next
//! register in declaration order (first variable R2, second R3, ...).  A `for`
//! loop keeps its loop variable and its (evaluated-once) end bound in the next
//! two registers.

use intel4004_simulator::Intel4004Simulator;
use nib_compiler::compile_source;

fn run(source: &str) -> Vec<u8> {
    let compiled = compile_source(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    let mut sim = Intel4004Simulator::new(4096);
    sim.run(&compiled.binary, 100_000).unwrap();
    assert!(sim.halted, "did not halt\n{}", compiled.assembly);
    sim.registers.clone()
}

#[test]
fn bitwise_and_over_all_u4_pairs() {
    // The 4004 has no AND instruction; `&` is built from rotates and adds.
    for x in 0..16u8 {
        for y in 0..16u8 {
            let regs = run(&format!(
                "fn main() {{ let x: u4 = {x}; let y: u4 = {y}; let r: u4 = x & y; }}"
            ));
            assert_eq!(regs[4], x & y, "{x} & {y}");
            assert_eq!(regs[2], x, "AND must not clobber its operands");
            assert_eq!(regs[3], y, "AND must not clobber its operands");
        }
    }
}

#[test]
fn logical_and_of_comparisons() {
    for a in 0..2u8 {
        for b in 0..2u8 {
            let regs = run(&format!(
                "fn main() {{ let a: u4 = {a}; let b: u4 = {b}; let r: bool = (a == 1) && (b == 1); }}"
            ));
            assert_eq!(regs[4], a & b, "{a} && {b}");
        }
    }
}

#[test]
fn and_operands_may_be_expressions() {
    let regs = run("fn main() { let x: u4 = 12; let r: u4 = (x +% 3) & (x - 4); }");
    assert_eq!(regs[3], (12 + 3) & (12 - 4));
}

const IF_ELSE: &str = "fn main() {{ let x: u4 = {x}; let y: u4 = {y}; let r: u4 = 0; \
     if x {op} y {{ r = 1; }} else {{ r = 2; }} }}";

#[test]
fn if_else_over_all_u4_pairs_for_every_comparison() {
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
                let source = IF_ELSE
                    .replace("{{", "{")
                    .replace("}}", "}")
                    .replace("{x}", &x.to_string())
                    .replace("{y}", &y.to_string())
                    .replace("{op}", op);
                let want = if oracle(x, y) { 1 } else { 2 };
                assert_eq!(run(&source)[4], want, "if {x} {op} {y}");
            }
        }
    }
}

#[test]
fn if_without_else_and_with_else() {
    assert_eq!(
        run("fn main() { let r: u4 = 3; if 1 < 2 { r = 7; } }")[2],
        7
    );
    assert_eq!(
        run("fn main() { let r: u4 = 3; if 2 < 1 { r = 7; } }")[2],
        3
    );
    assert_eq!(
        run("fn main() { let r: u4 = 3; if 2 < 1 { r = 7; } else { r = 9; } }")[2],
        9
    );
}

#[test]
fn if_condition_with_and() {
    let source = |a, b| {
        format!(
            "fn main() {{ let a: u4 = {a}; let b: u4 = {b}; let r: u4 = 0; \
             if a < 5 && b > 5 {{ r = 1; }} else {{ r = 2; }} }}"
        )
    };
    assert_eq!(run(&source(1, 9))[4], 1);
    assert_eq!(run(&source(9, 9))[4], 2);
    assert_eq!(run(&source(1, 1))[4], 2);
}

#[test]
fn for_loops_run_the_right_number_of_times() {
    // `n` is the first variable (R2); the loop variable and bound follow.
    for (lo, hi) in [(0u8, 4u8), (2, 7), (0, 15), (3, 4)] {
        let regs = run(&format!(
            "fn main() {{ let n: u4 = 0; for i: u4 in {lo}..{hi} {{ n = n +% 1; }} }}"
        ));
        assert_eq!(regs[2], hi - lo, "{lo}..{hi}");
    }
}

#[test]
fn empty_and_reversed_ranges_run_zero_times() {
    for (lo, hi) in [(3u8, 3u8), (0, 0), (9, 2), (15, 0)] {
        let regs = run(&format!(
            "fn main() {{ let n: u4 = 5; for i: u4 in {lo}..{hi} {{ n = 9; }} }}"
        ));
        assert_eq!(regs[2], 5, "{lo}..{hi} must not execute its body");
    }
}

#[test]
fn for_loop_variable_is_visible_in_the_body() {
    // 0 + 1 + 2 + 3 + 4 = 10
    let regs = run("fn main() { let s: u4 = 0; for i: u4 in 0..5 { s = s +% i; } }");
    assert_eq!(regs[2], 10);
}

#[test]
fn for_bounds_are_constants_so_the_trip_count_ignores_the_body() {
    // NIB00 N8: a `for` bound is a constant expression, so the trip count
    // cannot depend on the body: this loop runs 6 - 2 = 4 times however the
    // body treats other variables.  (This test used to give the loop variable
    // bounds `lb..ub` and assign `ub = 0` inside it to show the end bound was
    // read once; NIB00 refuses variable bounds, `nib.E18-for-bound-nonconst`,
    // so the same property now holds by construction and is pinned with
    // literal bounds; the IR compiler does not read `const`s yet.)
    // The locals are `lb`/`ub`, not `lo`/`hi`: NIB00 0.3.0 (N17) reserves
    // `lo`, `hi`, `widen` and `digit` as built-in names, so a local of that
    // name is `nib.E12`.
    let regs = run("fn main() { let ub: u4 = 6; let n: u4 = 0; \
         for i: u4 in 2..6 { n = n +% 1; ub = 0; } }");
    assert_eq!(regs[3], 4);
}

#[test]
fn variable_for_bounds_are_refused() {
    // The program the test above used to compile: NIB00 N8 refuses it.
    let error = compile_source(
        "fn main() { let lb: u4 = 2; let ub: u4 = 6; let n: u4 = 0; \
         for i: u4 in lb..ub { n = n +% 1; ub = 0; } }",
    )
    .expect_err("a variable bound must be refused");
    assert!(error.contains("nib.E18-for-bound-nonconst"), "{error}");
}

#[test]
fn nested_loops_and_conditionals() {
    // Count pairs (i, j) in 0..4 x 0..4 with i < j: 6.
    let regs = run("fn main() { let n: u4 = 0; \
         for i: u4 in 0..4 { for j: u4 in 0..4 { if i < j { n = n +% 1; } } } }");
    assert_eq!(regs[2], 6);
}

#[test]
fn early_return_inside_if() {
    let source = |x| {
        format!(
            "fn pick(x: u4) -> u4 {{ if x == 0 {{ return 7; }} return 9; }} \
             fn main() {{ let r: u4 = pick({x}); }}"
        )
    };
    assert_eq!(run(&source(0))[2], 7);
    assert_eq!(run(&source(5))[2], 9);
}

#[test]
fn stale_carry_does_not_leak_into_a_loop() {
    // 15 + 1 overflows (carry set); the loop count must still be exact.
    let regs = run(
        "fn main() { let a: u4 = 15; let b: u4 = a +% 1; let n: u4 = 0; \
         for i: u4 in 0..3 { n = n +% 1; } }",
    );
    assert_eq!(regs[4], 3);
}

#[test]
fn unimplemented_statements_are_still_errors() {
    // NIB00 N13: `while` is not in v1, so the type checker refuses it as
    // `nib.E25-not-in-v1` before the IR compiler is reached (the IR
    // compiler's own `while_stmt` refusal is pinned in its unit tests).
    let error = compile_source("fn main() { let x: u4 = 1; while x < 3 { x = x +% 1; } }")
        .expect_err("while is not in v1");
    assert!(error.contains("nib.E25-not-in-v1"), "{error}");
}

#[test]
fn a_branch_that_cannot_reach_its_target_is_an_error() {
    // JCN only reaches within its own 256-byte page.  Four bit-serial ANDs
    // (~90 bytes each) push the end of the `if` onto the next page.
    let body = "r = x & y; ".repeat(4);
    let source = format!(
        "fn main() {{ let x: u4 = 1; let y: u4 = 3; let r: u4 = 0; \
         if x == 1 {{ {body} }} }}"
    );
    let error = compile_source(&source).expect_err("branch out of page range");
    assert!(error.contains("JCN"), "{error}");
}
