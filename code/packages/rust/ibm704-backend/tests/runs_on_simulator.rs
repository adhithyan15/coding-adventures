//! # Running `ibm704-backend` output on the IBM 704 simulator
//!
//! Byte-pinning tests (`test_backend.rs`) show which bytes come out.  These
//! show what those bytes DO: each program is written as IIR, lowered by the
//! back end, executed instruction by instruction on the repository's own
//! simulator, and compared with `vm-core` running the same IIR.
//!
//! The result convention is the accumulator when `HTR 0` stops the machine.
//! `CLA` reads its value from the literal pool after the code, so running the
//! image also proves that the pool addresses are right.
//!
use ibm704_simulator::{ExecutionResult, IBM704Simulator};
use ibm704_backend::{compile, BackendError};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use jit_core::backend::FunctionContext;
use vm_core::{VMCore, Value};

// ---------------------------------------------------------------------------
// IIR programs
// ---------------------------------------------------------------------------

fn iir(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(str::to_string), srcs, ty)
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn konst(dest: &str, value: i64) -> IIRInstr {
    iir("const", Some(dest), vec![Operand::Int(value)], "i64")
}

fn ret(name: &str) -> IIRInstr {
    iir("ret", None, vec![var(name)], "i64")
}

/// A module whose only function is `main`.
fn module(body: Vec<IIRInstr>) -> IIRModule {
    let mut module = IIRModule::new("sim", "test");
    module.functions.push(IIRFunction::new("main", vec![], "i64", body));
    module
}

/// Lower `main` the way `lang-aot` does: infer types, specialise, compile.
fn lower(module: &IIRModule) -> Result<Vec<u8>, BackendError> {
    let main = &module.functions[0];
    let inferred = aot_core::infer::infer_types(main);
    let cir = aot_core::specialise::aot_specialise(main, Some(&inferred));
    let params: Vec<(String, String)> = Vec::new();
    let ctx = FunctionContext {
        name: "main",
        params: &params,
        return_type: "i64",
    };
    compile(&ctx, &cir)
}

/// What `vm-core`, the reference interpreter, says the program returns.
fn oracle(module: &mut IIRModule) -> Option<i64> {
    match VMCore::new()
        .execute(module, "main", &[])
        .expect("vm-core runs the program")
    {
        Some(Value::Int(n)) => Some(n),
        Some(Value::Bool(b)) => Some(i64::from(b)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------

/// Load at word 0 and run to the halt.
fn run(bytes: &[u8]) -> ExecutionResult {
    IBM704Simulator::new()
        .execute(bytes, 64)
        .expect("every instruction is modelled and the program halts")
}

fn check(body: Vec<IIRInstr>, expected: u64) {
    let mut program = module(body);
    let bytes = lower(&program).expect("lowering");
    let state = run(&bytes).final_state;
    assert!(state.halted);
    assert!(!state.accumulator_sign, "positive");
    assert_eq!(state.accumulator_magnitude, expected, "simulator");
    assert_eq!(oracle(&mut program), Some(expected as i64), "vm-core");
}

#[test]
fn a_constant_is_loaded_into_the_accumulator() {
    for value in [0u64, 1, 42, 255, 256, 32_767] {
        check(vec![konst("v", value as i64), ret("v")], value);
    }
}

#[test]
fn the_last_of_two_constants_is_returned() {
    // Two `CLA`s and two literals: the second address must not alias the first.
    check(vec![konst("a", 7), konst("b", 9), ret("b")], 9);
}

#[test]
fn a_boolean_is_returned_as_one() {
    check(
        vec![
            iir("const", Some("b"), vec![Operand::Bool(true)], "bool"),
            iir("ret", None, vec![var("b")], "bool"),
        ],
        1,
    );
}

#[test]
fn ret_void_halts_straight_away() {
    let program = module(vec![iir("ret_void", None, vec![], "void")]);
    let result = run(&lower(&program).expect("lowering"));
    assert_eq!(result.steps, 1, "only HTR runs");
}

// ---------------------------------------------------------------------------
// What the back end does not lower yet
//
// The back end handles `const` and `ret` only, so there is no arithmetic,
// branch, loop or call to execute.  These tests pin that it REFUSES them
// rather than emitting something.  When one starts to compile, this test
// fails: replace it with a run on the simulator.
// ---------------------------------------------------------------------------

#[test]
fn arithmetic_is_refused() {
    let program = module(vec![
        konst("a", 40),
        konst("b", 2),
        iir("add", Some("c"), vec![var("a"), var("b")], "i64"),
        ret("c"),
    ]);
    assert!(matches!(lower(&program), Err(BackendError::UnsupportedOp(_))));
}

#[test]
fn a_branch_is_refused() {
    let program = module(vec![
        iir("const", Some("c"), vec![Operand::Bool(true)], "bool"),
        iir("jmp_if_true", None, vec![var("c"), var("yes")], "void"),
        konst("v", 1),
        ret("v"),
        iir("label", None, vec![var("yes")], "void"),
        konst("v", 2),
        ret("v"),
    ]);
    assert!(matches!(lower(&program), Err(BackendError::UnsupportedOp(_))));
}

#[test]
fn a_loop_is_refused() {
    let program = module(vec![
        iir("label", None, vec![var("top")], "void"),
        iir("jmp", None, vec![var("top")], "void"),
    ]);
    assert!(matches!(lower(&program), Err(BackendError::UnsupportedOp(_))));
}

#[test]
fn a_call_is_refused() {
    let program = module(vec![
        iir("call", Some("v"), vec![var("callee")], "i64"),
        ret("v"),
    ]);
    assert!(matches!(lower(&program), Err(BackendError::UnsupportedOp(_))));
}

#[test]
fn returning_a_value_that_is_not_in_the_one_register_is_refused() {
    // The back end tracks a single register, so `ret a` after `const b`
    // would return the wrong value.  It must refuse instead.
    let program = module(vec![konst("a", 1), konst("b", 2), ret("a")]);
    assert!(lower(&program).is_err());
}

#[test]
fn a_constant_wider_than_the_literal_range_is_refused() {
    let program = module(vec![konst("v", 32_768), ret("v")]);
    assert!(matches!(
        lower(&program),
        Err(BackendError::ImmediateOutOfRange(32_768))
    ));
}
