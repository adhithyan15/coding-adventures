//! The backward-jump cap of `BasicCirJit` (#23050).
//!
//! A program must end the same way whichever tier runs it.  The interpreter
//! runs a loop for as long as the program asks, so the compiled tier has no
//! cap unless an embedder passes one, and a cap that stops a run is reported
//! as the tier's own limit.
//!
//! ## Why the terminating loops here are hand-built IIR
//!
//! BASIC lowers its numbers to `f64`, and `BasicCirJit` compiles only `i64`,
//! so a BASIC `FOR` loop is declined and interpreted.  The one BASIC loop
//! this backend does compile is a bare `GOTO` loop, which never ends and so
//! can only be run under a cap.  The "compiled and interpreted agree" half
//! therefore uses the same shape of loop written directly in `i64` IIR.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use dartmouth_basic_iir_compiler::{compile_source, BasicCirJit};
use interpreter_ir::function::{FunctionTypeStatus, IIRFunction};
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use jit_core::backend::Backend;
use jit_core::core::JITCore;
use jit_core::{ExecutionTier, RefusalReason, TierLimit};
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::value::Value;

/// A `BasicCirJit` with private buffers and the given cap.
fn backend(cap: Option<u64>) -> BasicCirJit {
    BasicCirJit::new(
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(Mutex::new(VecDeque::new())),
        Arc::new(Mutex::new(0)),
        Arc::new(Mutex::new(None)),
        cap,
        None,
    )
}

fn engine(cap: Option<u64>) -> (VMCore, JITCore) {
    let mut vm = VMCore::new();
    let jit = JITCore::new(&mut vm, Box::new(backend(cap)));
    (vm, jit)
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn ins(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(str::to_string), srcs, ty)
}

/// `name()` sums `0..n`, taking exactly `n` backward jumps.
fn sum_loop(name: &str, n: i64) -> IIRFunction {
    let mut f = IIRFunction::new(
        name,
        vec![],
        "i64",
        vec![
            ins("const", Some("i"), vec![Operand::Int(0)], "i64"),
            ins("const", Some("sum"), vec![Operand::Int(0)], "i64"),
            ins("const", Some("n"), vec![Operand::Int(n)], "i64"),
            ins("const", Some("one"), vec![Operand::Int(1)], "i64"),
            ins("label", None, vec![var("top")], "void"),
            ins("cmp_lt", Some("more"), vec![var("i"), var("n")], "bool"),
            ins("jmp_if_false", None, vec![var("more"), var("end")], "void"),
            ins("add", Some("sum"), vec![var("sum"), var("i")], "i64"),
            ins("add", Some("i"), vec![var("i"), var("one")], "i64"),
            ins("jmp", None, vec![var("top")], "void"),
            ins("label", None, vec![var("end")], "void"),
            ins("ret", None, vec![var("sum")], "i64"),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

fn module_of(functions: Vec<IIRFunction>) -> IIRModule {
    let mut m = IIRModule::new("step_cap", "basic");
    for f in functions {
        m.add_or_replace(f);
    }
    m
}

fn interpret(module: &IIRModule) -> Option<Value> {
    VMCore::new()
        .execute(&mut module.clone(), "main", &[])
        .expect("the interpreter has no loop cap")
}

fn limit_of(jit: &JITCore, function: &str) -> Option<TierLimit> {
    jit.report().function(function).expect("in the report").limit_hit
}

/// Asserted on the accessor because running past the old 100M default is far
/// too slow for a test; the cases below show what a `Some` cap does.
#[test]
fn there_is_no_backward_jump_cap_by_default() {
    assert_eq!(backend(None).step_cap(), None);
    assert_eq!(backend(Some(7)).step_cap(), Some(7));
}

/// With no cap the compiled loop finishes like the interpreted one; with a
/// small cap (the negative control) the same loop is an error that the report
/// names as this tier's limit.
#[test]
fn an_uncapped_loop_agrees_and_a_capped_one_reports_the_tier_limit() {
    let mut module = module_of(vec![sum_loop("main", 1_000)]);

    let (mut vm, mut jit) = engine(None);
    let compiled = jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    assert_eq!(jit.report().tier(), ExecutionTier::Compiled);
    assert_eq!(compiled, Some(Value::Int(499_500)));
    assert_eq!(compiled, interpret(&module));
    assert_eq!(limit_of(&jit, "main"), None);

    let (mut vm, mut jit) = engine(Some(999));
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
    assert!(
        matches!(&result, Err(VMError::Custom(m)) if m.contains("step cap exceeded")),
        "{result:?}"
    );
    assert_eq!(limit_of(&jit, "main"), Some(TierLimit::BackwardJumps { cap: 999 }));
}

/// The cap is a budget per run: a reused `JITCore` starts each run at zero.
/// One jump fewer than a run needs (the negative control) fails every time.
#[test]
fn a_reused_jit_core_does_not_accumulate_the_count() {
    let mut module = module_of(vec![sum_loop("main", 100)]);

    let (mut vm, mut jit) = engine(Some(100));
    for run in 0..3 {
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert_eq!(result.unwrap(), Some(Value::Int(4_950)), "run {run}");
    }
    let result = jit.execute(&mut vm, &mut module, "main", &[]);
    assert_eq!(result.unwrap(), Some(Value::Int(4_950)));
    assert_eq!(limit_of(&jit, "main"), None);

    let (mut vm, mut jit) = engine(Some(99));
    for run in 0..2 {
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert!(result.is_err(), "run {run}: {result:?}");
    }
}

/// The negative control for the reset itself: without `begin_run` the second
/// run inherits the first one's count and trips the cap.
#[test]
fn begin_run_is_what_resets_the_count() {
    let jit = backend(Some(150));
    let cir = jit_core::specialise::specialise(&sum_loop("main", 100), 5);
    let binary = jit.compile(&cir).expect("an i64 loop compiles");

    assert_eq!(jit.run(&binary, &[]), Value::Int(4_950));
    assert!(jit.take_error().is_none());
    jit.run(&binary, &[]);
    assert!(jit.take_error().is_some());
    assert_eq!(jit.take_limit_hit(), Some(TierLimit::BackwardJumps { cap: 150 }));

    jit.begin_run();
    assert_eq!(jit.run(&binary, &[]), Value::Int(4_950));
    assert!(jit.take_error().is_none());
    assert_eq!(jit.take_limit_hit(), None);
}

/// A compiled callee of an interpreted entry fails closed and is named too.
#[test]
fn a_capped_callee_stops_the_program_and_is_reported() {
    let mut main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            // `call` is not compiled by this backend, so `main` is interpreted.
            ins("call", Some("v"), vec![var("spin")], "i64"),
            ins("ret", None, vec![var("v")], "i64"),
        ],
    );
    main.type_status = FunctionTypeStatus::FullyTyped;
    let mut module = module_of(vec![main, sum_loop("spin", 100)]);

    let (mut vm, mut jit) = engine(Some(10));
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
    assert!(result.is_err(), "{result:?}");
    assert!(!jit.is_compiled("main"));
    assert_eq!(limit_of(&jit, "spin"), Some(TierLimit::BackwardJumps { cap: 10 }));
}

/// Real BASIC source: an endless `GOTO` is compiled, and an opted-in cap ends
/// it with a typed limit.  Without a cap it would run for ever, as it does
/// interpreted.
#[test]
fn an_endless_basic_goto_stops_only_at_an_opted_in_cap() {
    let mut module = compile_source("10 GOTO 10\n", "goto").unwrap();
    let (mut vm, mut jit) = engine(Some(1_000));
    assert!(jit.execute_with_jit(&mut vm, &mut module, "main", &[]).is_err());
    assert!(jit.is_compiled("main"));
    assert_eq!(limit_of(&jit, "main"), Some(TierLimit::BackwardJumps { cap: 1_000 }));
}

/// A BASIC `FOR` loop is `f64`, so this backend declines it and no cap of its
/// own can end it.
#[test]
fn a_basic_for_loop_is_interpreted_whatever_the_cap() {
    let mut module = compile_source("10 FOR I = 1 TO 1000\n20 NEXT I\n30 END\n", "for").unwrap();
    let (mut vm, mut jit) = engine(Some(1));
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    assert_eq!(result, interpret(&module));
    let report = jit.report();
    assert_eq!(report.function("main").unwrap().refusal, Some(RefusalReason::BackendDeclined));
    assert_eq!(limit_of(&jit, "main"), None);
}

/// Other failures of a compiled run are errors too, with the interpreter's
/// variant for division by zero.
#[test]
fn a_compiled_division_by_zero_is_an_error() {
    let mut f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            ins("const", Some("a"), vec![Operand::Int(1)], "i64"),
            ins("const", Some("b"), vec![Operand::Int(0)], "i64"),
            ins("div", Some("c"), vec![var("a"), var("b")], "i64"),
            ins("ret", None, vec![var("c")], "i64"),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    let mut module = module_of(vec![f]);
    let (mut vm, mut jit) = engine(None);
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
    assert!(matches!(result, Err(VMError::DivisionByZero)), "{result:?}");
}

/// A message already in the shared slot, pre-filled by the embedder or left
/// by a direct `run`, is not this run's failure.
#[test]
fn a_stale_error_message_does_not_fail_the_next_run() {
    let error = Arc::new(Mutex::new(Some("left over".to_string())));
    let jit_backend = BasicCirJit::new(
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(Mutex::new(VecDeque::new())),
        Arc::new(Mutex::new(0)),
        Arc::clone(&error),
        None,
        None,
    );
    let mut module = module_of(vec![sum_loop("main", 100)]);
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(jit_backend));

    for run in 0..2 {
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert_eq!(result.unwrap(), Some(Value::Int(4_950)), "run {run}");
        *error.lock().unwrap() = Some("left over".to_string());
    }
    assert_eq!(jit.report().tier(), ExecutionTier::Compiled);
}

/// The negative control: without `begin_run` the leftover is still there to
/// be taken, and `begin_run` is what removes it.
#[test]
fn begin_run_is_what_clears_a_stale_error() {
    // A direct run that fails, whose message nobody drains.
    let jit = backend(Some(1));
    let cir = jit_core::specialise::specialise(&sum_loop("main", 100), 5);
    let binary = jit.compile(&cir).expect("an i64 loop compiles");

    jit.run(&binary, &[]);
    assert!(jit.take_error().is_some(), "the slot holds the failure");

    jit.run(&binary, &[]);
    jit.begin_run();
    assert!(jit.take_error().is_none());
}
