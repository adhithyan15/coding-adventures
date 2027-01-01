//! # `bcd` arithmetic is decimal (NIB00 N3, issue #21473)
//!
//! A Nib `bcd` is one decimal digit, 0 to 9, with exactly two arithmetic
//! operators:
//!
//! | Expression | Meaning | Example |
//! |------------|---------|---------|
//! | `a + b`    | `(a + b) mod 10` (the 4004's `ADD` then `DAA`) | `9 + 1` is 0 |
//! | `a +? b`   | `min(a + b, 9)`  (saturate)                    | `9 +? 1` is 9 |
//!
//! The front end used to emit a plain binary add for `+` and clamp `+?` at
//! 255, so every backend silently returned values that are not digits.
//!
//! No expected value is written down in the exhaustive tests: each program is
//! run by the reference interpreter (`nib-semantics`) and by a backend, and
//! the two must agree.  A digit pair is small enough to try them all: ten
//! digits squared is 100 programs per operator.
//!
//! The backend runners are the ones `nib_conformance` uses, so "what a column
//! returns" means the same thing in both places.

#[allow(dead_code)]
mod nib_conformance {
    pub mod runners;
}

use nib_conformance::runners::{run, tool_missing, Backend, RunOutcome};

/// What NIB00 says `src` returns, according to the reference interpreter.
fn oracle(src: &str) -> i64 {
    let program = nib_semantics::check(src).unwrap_or_else(|r| panic!("oracle refuses {src}: {r}"));
    match nib_semantics::run(&program, nib_semantics::DEFAULT_FUEL) {
        nib_semantics::Outcome::Finished { r, .. } => i64::from(r.n),
        nib_semantics::Outcome::OutOfFuel => panic!("oracle out of fuel: {src}"),
    }
}

/// Run `src` on every column in `backends` and collect the disagreements.
fn disagreements(src: &str, backends: &[Backend]) -> Vec<String> {
    let want = oracle(src);
    backends
        .iter()
        .filter_map(|&b| {
            let got = run(b, src).outcome;
            (got != RunOutcome::Value(want)).then(|| format!("{}: want {want}, got {got:?}: {src}", b.name()))
        })
        .collect()
}

/// Every ordered pair of digits through `op`.  The operands travel through
/// parameters, so the addition happens at run time and cannot be folded.
fn every_digit_pair(op: &str) {
    let mut bad = vec![];
    for a in 0..10 {
        for b in 0..10 {
            let src = format!(
                "fn op(a: bcd, b: bcd) -> bcd {{ return a {op} b; }} \
                 fn main() -> bcd {{ return op({a}, {b}); }}"
            );
            // The VM is the interpreted column, WASM the compiled one; both
            // report the full-width result, so 10..=18 cannot hide.
            bad.extend(disagreements(&src, &[Backend::Vm, Backend::Wasm]));
        }
    }
    assert!(bad.is_empty(), "{} disagreements, first: {:#?}", bad.len(), &bad[..bad.len().min(5)]);
}

#[test]
fn bcd_add_agrees_with_the_oracle_on_every_digit_pair() {
    every_digit_pair("+");
}

#[test]
fn bcd_saturating_add_agrees_with_the_oracle_on_every_digit_pair() {
    every_digit_pair("+?");
}

/// The reproducers of #21473, plus the sites the fix touches separately
/// (chains, constant folding), on every column this host has a toolchain for.
#[test]
fn issue_21473_reproducers_agree_on_every_backend() {
    let programs = [
        "fn main() -> bcd { let a: bcd = 9; let b: bcd = 1; let c: bcd = a +? b; return c; }",
        "fn main() -> bcd { let c: bcd = 9 +? 9; return c; }",
        "fn main() -> bcd { let a: bcd = 9; let b: bcd = 1; let c: bcd = a + b; return c; }",
        "static d: bcd = 9; fn main() -> bcd { d = d +? 1; return d; }",
        "static d: bcd = 8; fn main() -> bcd { d = d + 5; return d; }",
        "fn main() -> bcd { let t: bcd = 0; for i: bcd in 0..9 { t = t +? i; } return t; }",
        "fn main() -> bcd { let t: bcd = 0; for i: bcd in 0..9 { t = t + i; } return t; }",
        // Each step of a chain adjusts, so no intermediate escapes 0..=9.
        "fn main() -> bcd { let a: bcd = 9; let c: bcd = a + a + a +? a + a; return c; }",
        // Initialisers are folded by the compiler, not run: same answer.
        "const K: bcd = 9 + 9; fn main() -> bcd { return K; }",
        "static s: bcd = 7 + 5; fn main() -> bcd { return s; }",
        "const K: bcd = 9 +? 9; fn main() -> bcd { return K; }",
        // A sum compared before it is stored is already a digit.
        "fn main() -> bcd { let a: bcd = 7; if a + 5 < a { return 1; } return 0; }",
        "fn main() -> u4 { let a: bcd = 6; return digit(a + a); }",
    ];
    let backends: Vec<Backend> = Backend::ALL.into_iter().filter(|&b| tool_missing(b).is_none()).collect();
    // A host without toolchains must still exercise the in-process columns.
    assert!(backends.contains(&Backend::Vm) && backends.contains(&Backend::Wasm));
    let bad: Vec<String> = programs.iter().flat_map(|src| disagreements(src, &backends)).collect();
    assert!(bad.is_empty(), "{bad:#?}");
}
