//! #22950 — the entry function runs its compiled code.
//!
//! `JITCore::execute_with_jit` compiled `main` and then handed it to the
//! interpreter anyway: compiled handlers fire only on a `call` instruction,
//! and nothing calls the entry. A program whose hot loop sits in `main` never
//! ran compiled, and nothing said so.
//!
//! Every test here reads [`JITCore::report`], the engine-private diagnostics,
//! because the program's own output cannot tell the two tiers apart — which
//! is the point of having two tiers.

use interpreter_ir::function::FunctionTypeStatus;
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use jit_core::core::JITCore;
use jit_core::{ExecutionTier, GenericCirJit, RefusalReason};
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::value::Value;

fn v(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn ins(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(String::from), srcs, ty)
}

/// `main() = 0 + 1 + … + (n - 1)` as a loop in `main` itself.
///
/// Marked `FullyTyped` by hand, as the front ends that emit loops do
/// (ALGOL, Nib, BASIC, …): `infer_type_status` counts the `void` hint of
/// `label` and `jmp` as untyped.
fn sum_loop(n: i64) -> IIRFunction {
    let mut main = partially_typed_sum_loop(n);
    main.type_status = FunctionTypeStatus::FullyTyped;
    main
}

fn partially_typed_sum_loop(n: i64) -> IIRFunction {
    IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            ins("const", Some("i"), vec![Operand::Int(0)], "i64"),
            ins("const", Some("s"), vec![Operand::Int(0)], "i64"),
            ins("const", Some("n"), vec![Operand::Int(n)], "i64"),
            ins("const", Some("one"), vec![Operand::Int(1)], "i64"),
            ins("label", None, vec![v("top")], "void"),
            ins("cmp_lt", Some("more"), vec![v("i"), v("n")], "bool"),
            ins("jmp_if_false", None, vec![v("more"), v("end")], "void"),
            ins("add", Some("s"), vec![v("s"), v("i")], "i64"),
            ins("add", Some("i"), vec![v("i"), v("one")], "i64"),
            ins("jmp", None, vec![v("top")], "void"),
            ins("label", None, vec![v("end")], "void"),
            ins("ret", None, vec![v("s")], "i64"),
        ],
    )
}

fn module_of(functions: Vec<IIRFunction>) -> IIRModule {
    let mut module = IIRModule::new("entry", "test");
    for f in functions {
        module.add_or_replace(f);
    }
    module
}

fn engine() -> (VMCore, JITCore) {
    let mut vm = VMCore::new();
    let jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    (vm, jit)
}

#[test]
fn a_compiled_entry_loop_runs_compiled() {
    let mut module = module_of(vec![sum_loop(1000)]);
    let (mut vm, mut jit) = engine();
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
    assert_eq!(result.unwrap(), Some(Value::Int(499_500)));

    let report = jit.report();
    let main = report.function("main").expect("main is reported");
    assert!(main.compiled, "{:?}", main.refusal);
    assert_eq!(main.compiled_entries, 1);
    assert_eq!(main.interpreted_entries, 0);
    assert_eq!(main.refusal, None);
    assert_eq!(report.tier(), ExecutionTier::Compiled);
    // The independent cross-check: the interpreter dispatched nothing.
    assert_eq!(vm.metrics_instrs(), 0, "the loop ran on the interpreter");

    // A second run counts again, on the same compiled code.
    jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    assert_eq!(jit.report().function("main").unwrap().compiled_entries, 2);
}

#[test]
fn a_refused_function_is_interpreted_and_says_why() {
    // `mod` has no JIT lowering. The operands are parameters so that the
    // optimiser cannot fold the operation away first.
    let main = IIRFunction::new(
        "main",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "i64",
        vec![
            ins("mod", Some("r"), vec![v("a"), v("b")], "i64"),
            ins("ret", None, vec![v("r")], "i64"),
        ],
    );
    let mut module = module_of(vec![main]);
    let (mut vm, mut jit) = engine();
    assert_eq!(
        jit.execute_with_jit(&mut vm, &mut module, "main", &[Value::Int(7), Value::Int(3)]).unwrap(),
        Some(Value::Int(1))
    );
    let report = jit.report();
    let main = report.function("main").unwrap();
    assert!(!main.compiled);
    assert_eq!((main.compiled_entries, main.interpreted_entries), (0, 1));
    assert!(
        matches!(&main.refusal, Some(RefusalReason::UnsupportedOp { op }) if op.starts_with("mod")),
        "{:?}",
        main.refusal
    );
    assert_eq!(report.tier(), ExecutionTier::Interpreted);
}

#[test]
fn an_unrepresentable_signature_and_an_unregistered_builtin_are_named() {
    let dynamic = IIRFunction::new(
        "dynamic",
        vec![("x".into(), "any".into())],
        "any",
        vec![ins("ret", None, vec![v("x")], "any")],
    );
    let prints = IIRFunction::new(
        "prints",
        vec![],
        "void",
        vec![
            ins("call_builtin", None, vec![v("nobody_registered_this")], "void"),
            ins("ret_void", None, vec![], "void"),
        ],
    );
    let module = module_of(vec![dynamic, prints]);
    let (mut vm, mut jit) = engine();
    assert!(!jit.compile(&mut vm, &module, "dynamic").unwrap());
    assert!(!jit.compile(&mut vm, &module, "prints").unwrap());
    let report = jit.report();
    assert_eq!(
        report.function("dynamic").unwrap().refusal,
        Some(RefusalReason::UnsupportedType { hint: "any".into() })
    );
    assert_eq!(
        report.function("prints").unwrap().refusal,
        Some(RefusalReason::UnregisteredBuiltin { name: "nobody_registered_this".into() })
    );
    assert_eq!(report.tier(), ExecutionTier::NotRun);
}

#[test]
fn a_call_keeps_the_caller_interpreted_and_the_report_says_partial() {
    let inc = IIRFunction::new(
        "inc",
        vec![("x".into(), "i64".into())],
        "i64",
        vec![
            ins("const", Some("one"), vec![Operand::Int(1)], "i64"),
            ins("add", Some("r"), vec![v("x"), v("one")], "i64"),
            ins("ret", None, vec![v("r")], "i64"),
        ],
    );
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            ins("const", Some("a"), vec![Operand::Int(41)], "i64"),
            ins("call", Some("r"), vec![v("inc"), v("a")], "i64"),
            ins("ret", None, vec![v("r")], "i64"),
        ],
    );
    let mut module = module_of(vec![inc, main]);
    let (mut vm, mut jit) = engine();
    assert_eq!(
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap(),
        Some(Value::Int(42))
    );
    let report = jit.report();
    assert_eq!(report.function("inc").unwrap().compiled_entries, 1);
    assert_eq!(report.function("main").unwrap().interpreted_entries, 1);
    assert_eq!(
        report.function("main").unwrap().refusal,
        Some(RefusalReason::UnsupportedOp { op: "call".into() })
    );
    assert_eq!(report.tier(), ExecutionTier::PartialJit);
}

/// A trap in a compiled entry is the call's `Err`, exactly as in the
/// interpreter.
#[test]
fn a_compiled_entry_that_divides_by_zero_fails_closed() {
    let main = IIRFunction::new(
        "main",
        vec![("d".into(), "i64".into())],
        "i64",
        vec![
            ins("const", Some("a"), vec![Operand::Int(1)], "i64"),
            ins("div", Some("q"), vec![v("a"), v("d")], "i64"),
            ins("ret", None, vec![v("q")], "i64"),
        ],
    );
    let mut module = module_of(vec![main]);
    let (mut vm, mut jit) = engine();
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[Value::Int(0)]);
    assert!(matches!(result, Err(VMError::DivisionByZero)), "{result:?}");
    assert_eq!(jit.report().function("main").unwrap().compiled_entries, 1);
}

/// The load-time checks the interpreter makes before any side effect still
/// apply when the entry would run compiled: a module the interpreter refuses
/// is refused by the JIT too, so no caller can tell the engines apart.
#[test]
fn a_module_the_interpreter_refuses_to_load_is_refused_with_a_compiled_entry() {
    let too_big = IIRFunction::new(
        "unused",
        vec![],
        "i64",
        (0..=vm_core::frame::VMFrame::MAX_FRAME_REGISTERS)
            .map(|i| ins("const", Some(&format!("r{i}")), vec![Operand::Int(0)], "i64"))
            .collect(),
    );
    let mut module = module_of(vec![sum_loop(3), too_big]);
    let (mut vm, mut jit) = engine();
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
    assert!(matches!(result, Err(VMError::RegisterLimitExceeded { .. })), "{result:?}");
}

/// The cache is keyed by name. Now that the entry runs from the cache, a
/// second module with a different `main` must not get the first one's code.
#[test]
fn a_changed_function_is_recompiled_not_replayed() {
    let (mut vm, mut jit) = engine();
    let mut first = module_of(vec![sum_loop(10)]);
    assert_eq!(
        jit.execute_with_jit(&mut vm, &mut first, "main", &[]).unwrap(),
        Some(Value::Int(45))
    );
    let mut second = module_of(vec![sum_loop(100)]);
    assert_eq!(
        jit.execute_with_jit(&mut vm, &mut second, "main", &[]).unwrap(),
        Some(Value::Int(4950))
    );
    assert_eq!(
        jit.execute(&mut vm, &mut first, "main", &[]).unwrap(),
        Some(Value::Int(45))
    );
}

/// A `PartiallyTyped` entry is compiled only once it is hot. The report says
/// that is why it was interpreted, and once promoted the entry runs compiled.
#[test]
fn a_cold_entry_says_it_is_not_promoted_and_runs_compiled_once_hot() {
    let mut module = module_of(vec![partially_typed_sum_loop(10)]);
    let (mut vm, mut jit) = engine();
    jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    assert_eq!(
        jit.report().function("main").unwrap().refusal,
        Some(RefusalReason::NotPromoted { calls_needed: Some(10) })
    );
    for _ in 0..10 {
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    }
    let report = jit.report();
    let main = report.function("main").unwrap();
    assert_eq!((main.interpreted_entries, main.compiled_entries), (10, 1));
    assert_eq!(main.interpreted_after_compile, 0);
}
