//! # CLR (CIL) emit + run tests (LANG77 / McCarthy W6a).
//!
//! The third *managed* `--emit` target. These RUN the emitted entry method's CIL
//! on the in-repo `clr-simulator` and assert the result (zero-external-dep, like
//! `jvm_emit.rs` uses `jvm-simulator`). W6a scope: **scalar** McCarthy programs;
//! the cons/symbol/lambda uniform-`object` value model is W6b+.

use clr_simulator::{CLRSimulator, Value};
use lang_aot::{compile_source_to_cil_artifact, Language};

#[test]
fn clr01_wide_literal_is_refused_before_artifact_creation() {
    let error = compile_source_to_cil_artifact(Language::McCarthyLisp, "4294967296", "Main")
        .err().expect("wide literals must not silently become zero").to_string();
    assert!(error.contains("4294967296") && error.contains("encoded CIL range"), "{error}");
}

#[test]
fn clr01_i32_boundaries_execute_without_loss() {
    for value in [i32::MIN, i32::MAX] {
        assert_eq!(compile_and_run(Language::McCarthyLisp, &value.to_string()), value);
    }
}

/// Compile a scalar program to CIL, run its `main` method on the in-repo
/// simulator, and return the `int` result left on the stack by `ret`.
fn compile_and_run(language: Language, source: &str) -> i32 {
    let artifact = compile_source_to_cil_artifact(language, source, "Main")
        .unwrap_or_else(|e| panic!("compile {source:?} to CIL: {e}"));
    let main = artifact
        .methods
        .iter()
        .find(|m| m.name == "main")
        .expect("a `main` method");

    let mut sim = CLRSimulator::new();
    sim.load(&main.body, main.local_types.len());
    sim.run(10_000);
    // CIL `ret` leaves the return value on top of the evaluation stack.  Since
    // W6b (#5296) the stack holds `Value` (an `Int` or an object `Ref`) rather
    // than a bare `i32`; a scalar program leaves an `Int`, so unwrap that.
    match sim.stack.last().and_then(|v| *v) {
        Some(Value::Int(n)) => n,
        Some(Value::Int64(_)) => panic!("expected an int32 scalar"),
        Some(Value::Ref(_)) => {
            panic!("`{source}` left an object reference, not an int, on the stack")
        }
        Some(Value::String(_)) => {
            panic!("`{source}` left a string reference, not an int, on the stack")
        }
        None => panic!("`{source}` left no value on the stack"),
    }
}

#[test]
fn mccarthy_scalar_emits_and_runs_on_clr() {
    assert_eq!(compile_and_run(Language::McCarthyLisp, "42"), 42, "McCarthy 42");
    assert_eq!(compile_and_run(Language::McCarthyLisp, "0"), 0, "McCarthy 0");
    assert_eq!(compile_and_run(Language::McCarthyLisp, "7"), 7, "McCarthy 7");
}

#[test]
fn twig_scalar_emits_and_runs_on_clr() {
    // Reusability: Twig flows through the identical CLR scalar path.
    assert_eq!(compile_and_run(Language::Twig, "42"), 42, "Twig 42");
}

#[test]
fn nib_remainder_and_not_execute_on_encoded_clr() {
    // NIB00 N13 removed `%` from Nib (`nib.E25-not-in-v1`), so the CIL `rem`
    // encoding is driven by ALGOL 60's `mod`; `~` stays a Nib test.
    assert_eq!(
        compile_and_run(Language::Algol60, "begin integer result; result := 86 mod 7 end"),
        2,
    );
    assert_eq!(
        compile_and_run(
            Language::Nib,
            "fn main() -> u8 { let x: u8 = 0; return ~x; }"
        ),
        255,
    );
}
