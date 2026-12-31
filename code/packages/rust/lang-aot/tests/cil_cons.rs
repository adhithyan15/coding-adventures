//! # CLR cons + run tests (LANG77 / McCarthy W6b).
//!
//! McCarthy cons cells (`System.Object[]`) run on the in-repo `clr-simulator`
//! (which gained an object/reference value model in W6b-1). `compile_source_to_cil_artifact`
//! runs the *same* shared structural passes as the wasm/JVM paths; the CLR
//! backend lowers the backend-agnostic `box`/`unbox`/`alloc`/`field_*` to
//! `box [int32]`/`unbox.any` + `newarr`/`stelem.ref`/`ldelem.ref`.

use clr_simulator::{fake::FakeClr, CLRSimulator, Value};
use lang_aot::{compile_source_to_cil_artifact, Language};

/// Compile a program to CIL, run its `main` on the simulator, return the int
/// left on the stack by `ret`.
///
/// Every run also loads the same bytes into the validating fake: the load
/// must succeed (the backend emits only known opcodes with complete
/// operands) and the fake must agree with the bare oracle. A backend change
/// that emits an unknown opcode or truncated tail fails here, loudly, before
/// any execution.
fn run(src: &str) -> i32 {
    let artifact = compile_source_to_cil_artifact(Language::McCarthyLisp, src, "Main")
        .unwrap_or_else(|e| panic!("compile {src:?}: {e}"));
    let main = artifact.methods.iter().find(|m| m.name == "main").expect("a `main` method");
    let mut sim = CLRSimulator::new();
    sim.load(&main.body, main.local_types.len());
    let bare_traces = sim.run(10_000);
    let bare = match sim.stack.last() {
        Some(Some(Value::Int(n))) => *n,
        other => panic!("`{src}` left {other:?} on the stack"),
    };
    let mut fake = FakeClr::new();
    fake.load(&main.body, main.local_types.len())
        .unwrap_or_else(|e| panic!("fake refused backend output for {src:?}: {e}"));
    let fake_traces = fake.run(10_000);
    assert_eq!(fake.loads().len(), 1, "one load recorded for {src:?}");
    assert_eq!(fake.loads()[0].lens, vec![main.body.len()]);
    assert_eq!(
        fake_traces.len(),
        bare_traces.len(),
        "fake agrees with the bare oracle for {src:?}"
    );
    bare
}

#[test]
fn mccarthy_cons_car_cdr_run_on_clr() {
    assert_eq!(run("(CAR (CONS 7 9))"), 7, "car of a cons");
    assert_eq!(run("(CDR (CONS 7 9))"), 9, "cdr of a cons");
    assert_eq!(run("(CAR (CDR (CONS 1 (CONS 2 3))))"), 2, "car of cdr of nested cons");
    assert_eq!(run("42"), 42, "scalar still works through the cons pipeline");
}
