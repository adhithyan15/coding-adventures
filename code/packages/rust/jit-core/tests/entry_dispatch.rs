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
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use jit_core::backend::{Backend, FunctionContext, NullBackend};
use jit_core::core::JITCore;
use jit_core::specialise::specialise;
use jit_core::{ExecutionTier, GenericCirJit, RefusalReason, TierLimit};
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

// ---------------------------------------------------------------------------
// Limits: swapping engines must not change what a program is allowed to do
// ---------------------------------------------------------------------------

/// How one run ended, comparable across tiers.
fn ending(result: Result<Option<Value>, VMError>) -> String {
    format!("{result:?}")
}

/// What the plain interpreter, given `fuel` instructions, does with `module`.
fn interpreted_with_fuel(module: &IIRModule, fuel: u64) -> String {
    let mut vm = VMCore::new();
    vm.max_instructions = Some(fuel);
    ending(vm.execute(&mut module.clone(), "main", &[]))
}

/// The compiled tier has no fuel counter, so under `max_instructions` a
/// looping entry must not run on it: same ending as the interpreter.
#[test]
fn an_instruction_limit_ends_a_looping_entry_the_same_way_with_the_jit() {
    let mut module = module_of(vec![sum_loop(100_000)]);
    let want = interpreted_with_fuel(&module, 500);
    assert!(want.contains("step limit"), "{want}");
    let (mut vm, mut jit) = engine();
    vm.max_instructions = Some(500);
    assert_eq!(ending(jit.execute_with_jit(&mut vm, &mut module, "main", &[])), want);
    let report = jit.report();
    assert_eq!(report.function("main").unwrap().refusal, Some(RefusalReason::LimitsNotEnforcedByTier));
    assert_eq!(report.tier(), ExecutionTier::Interpreted);
}

/// Code compiled while there was no limit must not answer once there is one,
/// whether it is the entry or a callee reached through a JIT handler.
#[test]
fn a_limit_set_after_compiling_withdraws_the_compiled_code() {
    let mut callee = sum_loop(100_000);
    callee.name = "work".into();
    let caller = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            ins("call", Some("r"), vec![v("work")], "i64"),
            ins("ret", None, vec![v("r")], "i64"),
        ],
    );
    for mut module in [module_of(vec![sum_loop(100_000)]), module_of(vec![callee, caller])] {
        let (mut vm, mut jit) = engine();
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        vm.max_instructions = Some(500);
        // The VM counts instructions over its life, so the message's number
        // grows with each run; the outcome is what has to match.
        for result in [
            jit.execute_with_jit(&mut vm, &mut module, "main", &[]),
            jit.execute(&mut vm, &mut module, "main", &[]),
        ] {
            assert!(ending(result).contains("step limit"));
        }

        // Lift the limit and the compiled tier is used again.
        vm.max_instructions = None;
        let before: u64 = jit.report().functions.values().map(|f| f.compiled_entries).sum();
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        let after: u64 = jit.report().functions.values().map(|f| f.compiled_entries).sum();
        assert_eq!(after, before + 1);
    }
}

/// Call depth and heap limits count as limits too.
#[test]
fn a_tightened_depth_or_heap_limit_keeps_the_entry_interpreted() {
    type Tighten = fn(&mut VMCore);
    let limits: [Tighten; 4] = [
        |vm| vm.max_frames = 4,
        |vm| vm.max_register_slots = 4_096,
        |vm| vm.max_memory_entries = 10,
        |vm| vm.max_gc_heap_bytes = 1_024,
    ];
    for tighten in limits {
        let mut module = module_of(vec![sum_loop(10)]);
        let (mut vm, mut jit) = engine();
        tighten(&mut vm);
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        let report = jit.report();
        assert_eq!(report.tier(), ExecutionTier::Interpreted);
        assert_eq!(report.function("main").unwrap().refusal, Some(RefusalReason::LimitsNotEnforcedByTier));
    }
}

fn engine_with_cap(cap: u64) -> (VMCore, JITCore) {
    let mut vm = VMCore::new();
    let backend = GenericCirJit::new().with_step_cap(Some(cap));
    let jit = JITCore::new(&mut vm, Box::new(backend));
    (vm, jit)
}

/// The interpreter has no loop cap unless a limit is set, so neither does the
/// compiled tier: a cap a real program can reach would end it on one engine
/// only.
#[test]
fn the_compiled_tier_has_no_backward_jump_cap_by_default() {
    assert_eq!(GenericCirJit::new().step_cap(), None);
}

/// An opted-in cap is a budget per run, not per `JITCore` lifetime.
#[test]
fn a_backward_jump_cap_does_not_accumulate_across_runs() {
    let mut module = module_of(vec![sum_loop(100)]);
    let (mut vm, mut jit) = engine_with_cap(150);
    for run in 0..3 {
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert_eq!(result.unwrap(), Some(Value::Int(4950)), "run {run}");
    }
    assert_eq!(jit.execute(&mut vm, &mut module, "main", &[]).unwrap(), Some(Value::Int(4950)));
    assert_eq!(jit.report().function("main").unwrap().limit_hit, None);
}

/// Hitting it is an error, never a partial answer, and the report names it as
/// the compiled tier's own limit — from the entry and from a callee.
#[test]
fn hitting_the_cap_is_an_error_and_a_reported_tier_limit() {
    let mut callee = sum_loop(100);
    callee.name = "work".into();
    let caller = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            ins("call", Some("r"), vec![v("work")], "i64"),
            ins("ret", None, vec![v("r")], "i64"),
        ],
    );
    for (mut module, looping) in [
        (module_of(vec![sum_loop(100)]), "main"),
        (module_of(vec![callee, caller]), "work"),
    ] {
        let (mut vm, mut jit) = engine_with_cap(50);
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert!(result.is_err(), "{result:?}");
        assert_eq!(
            jit.report().function(looping).unwrap().limit_hit,
            Some(TierLimit::BackwardJumps { cap: 50 })
        );
    }
}

// ---------------------------------------------------------------------------
// The compiled entry runs only where it agrees with the interpreter
// ---------------------------------------------------------------------------

/// `main(x: ty) -> ty`, returning `x`, or `x + 1` when `plus_one`.
fn unary(ty: &str, plus_one: bool) -> IIRFunction {
    let mut body = Vec::new();
    if plus_one {
        body.push(ins("add", Some("y"), vec![v("x"), Operand::Int(1)], ty));
    }
    let out = if plus_one { "y" } else { "x" };
    body.push(ins("ret", None, vec![v(out)], ty));
    let mut f = IIRFunction::new("main", vec![("x".into(), ty.into())], ty, body);
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

/// The same call on a plain VM and through the JIT, with the JIT's report.
fn both(
    new_vm: fn() -> VMCore,
    f: IIRFunction,
    args: &[Value],
) -> (String, String, jit_core::JitReport) {
    let show = |r: Result<Option<Value>, VMError>| format!("{r:?}");
    let mut module = module_of(vec![f]);
    let interpreted = show(new_vm().execute(&mut module.clone(), "main", args));
    let mut vm = new_vm();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    let compiled = show(jit.execute_with_jit(&mut vm, &mut module, "main", args));
    (interpreted, compiled, jit.report())
}

#[test]
fn arguments_the_signature_does_not_declare_run_interpreted() {
    let cases: Vec<(&str, IIRFunction, Vec<Value>)> = vec![
        ("no argument, x + 1", unary("i64", true), vec![]),
        ("no argument, x", unary("i64", false), vec![]),
        ("bool to i64", unary("i64", true), vec![Value::Bool(true)]),
        ("float to i64", unary("i64", true), vec![Value::Float(2.5)]),
        ("int to bool", unary("bool", false), vec![Value::Int(5)]),
        ("one too many", unary("i64", false), vec![Value::Int(1), Value::Int(2)]),
    ];
    for (name, f, args) in cases {
        let (interpreted, compiled, report) = both(VMCore::new, f, &args);
        assert_eq!(interpreted, compiled, "{name}");
        let main = report.function("main").unwrap();
        assert_eq!(main.entry_fallback, Some(RefusalReason::EntryArgumentsMismatch), "{name}");
        assert_eq!((main.compiled_entries, main.interpreted_after_compile), (0, 1), "{name}");
    }
}

#[test]
fn declared_arguments_still_run_compiled() {
    for (ty, arg) in [
        ("i64", Value::Int(41)),
        ("u8", Value::Int(200)),
        ("u8", Value::Int(300)),
        ("i8", Value::Int(127)),
        ("bool", Value::Bool(true)),
        ("f64", Value::Float(2.5)),
    ] {
        let (interpreted, compiled, report) = both(VMCore::new, unary(ty, false), std::slice::from_ref(&arg));
        assert_eq!(interpreted, compiled, "{ty} {arg:?}");
        assert_eq!(report.tier(), ExecutionTier::Compiled, "{ty} {arg:?}");
        assert_eq!(report.function("main").unwrap().entry_fallback, None);
    }
}

#[test]
fn a_function_that_can_fall_off_its_end_is_not_compiled() {
    let mut f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![ins("const", Some("v"), vec![Operand::Int(1)], "i64")],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    let (interpreted, compiled, report) = both(VMCore::new, f, &[]);
    assert_eq!(interpreted, "Ok(None)");
    assert_eq!(compiled, interpreted);
    let main = report.function("main").unwrap();
    assert_eq!(main.refusal, Some(RefusalReason::MayFallOffEnd));
}

/// `main(c: bool) -> i64` from a list of instructions.
fn branching(body: Vec<IIRInstr>) -> IIRFunction {
    let mut f = IIRFunction::new("main", vec![("c".into(), "bool".into())], "i64", body);
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

#[test]
fn an_end_that_nothing_reaches_does_not_refuse_the_function() {
    // Both arms of an `if` return, leaving the join label unreachable.
    let both_arms_return = branching(vec![
        ins("jmp_if_false", None, vec![v("c"), v("else")], "void"),
        ins("ret", None, vec![Operand::Int(1)], "i64"),
        ins("jmp", None, vec![v("join")], "void"),
        ins("label", None, vec![v("else")], "void"),
        ins("ret", None, vec![Operand::Int(2)], "i64"),
        ins("label", None, vec![v("join")], "void"),
    ]);
    // Statements after a `return`.
    let dead_code = branching(vec![
        ins("ret", None, vec![Operand::Int(1)], "i64"),
        ins("const", Some("d"), vec![Operand::Int(2)], "i64"),
    ]);
    for f in [both_arms_return, dead_code] {
        for c in [true, false] {
            let (interpreted, compiled, report) =
                both(VMCore::new, f.clone(), &[Value::Bool(c)]);
            assert_eq!(interpreted, compiled, "c = {c}");
            assert_eq!(report.tier(), ExecutionTier::Compiled, "c = {c}: {report:?}");
        }
    }
}

#[test]
fn an_end_that_some_branch_reaches_refuses_the_function() {
    // `if c { return 1 }` with nothing after it: `c = false` runs off the end.
    let no_else = branching(vec![
        ins("jmp_if_false", None, vec![v("c"), v("join")], "void"),
        ins("ret", None, vec![Operand::Int(1)], "i64"),
        ins("label", None, vec![v("join")], "void"),
    ]);
    // The same with a last instruction that looks final.
    let jump_to_the_end = branching(vec![
        ins("jmp_if_true", None, vec![v("c"), v("out")], "void"),
        ins("ret", None, vec![Operand::Int(1)], "i64"),
        ins("label", None, vec![v("back")], "void"),
        ins("ret", None, vec![Operand::Int(2)], "i64"),
        ins("label", None, vec![v("out")], "void"),
        ins("const", Some("d"), vec![Operand::Int(3)], "i64"),
    ]);
    for (f, falls_when) in [(no_else, false), (jump_to_the_end, true)] {
        let (interpreted, compiled, report) =
            both(VMCore::new, f, &[Value::Bool(falls_when)]);
        assert_eq!(interpreted, "Ok(None)");
        assert_eq!(compiled, interpreted);
        let main = report.function("main").unwrap();
        assert_eq!(main.refusal, Some(RefusalReason::MayFallOffEnd));
    }
}

/// `main() -> i64`: `jmp L; label L; ret 1; label L`, then `tail`.
fn repeated_label(tail: Option<i64>) -> IIRFunction {
    let mut body = vec![
        ins("jmp", None, vec![v("L")], "void"),
        ins("label", None, vec![v("L")], "void"),
        ins("ret", None, vec![Operand::Int(1)], "i64"),
        ins("label", None, vec![v("L")], "void"),
    ];
    body.extend(tail.map(|n| ins("ret", None, vec![Operand::Int(n)], "i64")));
    let mut f = IIRFunction::new("main", vec![], "i64", body);
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

#[test]
fn a_repeated_label_name_is_not_compiled() {
    for tail in [None, Some(2)] {
        let (interpreted, compiled, report) = both(VMCore::new, repeated_label(tail), &[]);
        assert_eq!(interpreted, "Ok(Some(Int(1)))", "tail = {tail:?}");
        assert_eq!(compiled, interpreted, "tail = {tail:?}");
        let main = report.function("main").unwrap();
        assert_eq!(
            main.refusal,
            Some(RefusalReason::DuplicateLabel { name: "L".into() }),
            "tail = {tail:?}"
        );
        assert_eq!(report.tier(), ExecutionTier::Interpreted, "tail = {tail:?}");
    }
}

/// Behind the refusal: the backend on its own jumps to the first label too.
#[test]
fn the_backend_alone_jumps_to_the_first_of_a_repeated_label() {
    for tail in [None, Some(2)] {
        let backend = GenericCirJit::new();
        let cir = specialise(&repeated_label(tail), 5);
        let binary = backend.compile(&cir).expect("compiles");
        assert_eq!(backend.run(&binary, &[]), Value::Int(1), "tail = {tail:?}");
    }
}

/// `main(c) -> i64`: `branch`, then `ret 1; label L; ret 2`, with `decoy`
/// (if any) before the `ret 1`. Only a `Var` names a label (`label_index`).
fn string_label(branch: IIRInstr, decoy: Option<IIRInstr>) -> IIRFunction {
    let mut body = vec![branch];
    body.extend(decoy);
    body.extend([
        ins("ret", None, vec![Operand::Int(1)], "i64"),
        ins("label", None, vec![v("L")], "void"),
        ins("ret", None, vec![Operand::Int(2)], "i64"),
    ]);
    branching(body)
}

fn text(name: &str) -> Operand {
    Operand::Str(name.into())
}

/// Run `f` both ways and check that they agree and the refusal is typed.
fn assert_malformed_label(f: IIRFunction, c: bool, op: &str, expected: &str) {
    let (interpreted, compiled, report) = both(VMCore::new, f, &[Value::Bool(c)]);
    assert_eq!(interpreted, expected, "c = {c}");
    assert_eq!(compiled, interpreted, "c = {c}");
    let main = report.function("main").unwrap();
    assert_eq!(
        main.refusal,
        Some(RefusalReason::MalformedLabel { op: op.into() }),
        "c = {c}"
    );
    assert_eq!(report.tier(), ExecutionTier::Interpreted, "c = {c}");
}

#[test]
fn a_string_label_defines_nothing_and_is_not_compiled() {
    let f = string_label(
        ins("jmp", None, vec![v("L")], "void"),
        Some(ins("label", None, vec![text("L")], "void")),
    );
    assert_malformed_label(f, true, "label", "Ok(Some(Int(2)))");
}

#[test]
fn a_string_jump_target_is_not_compiled() {
    let f = string_label(ins("jmp", None, vec![text("L")], "void"), None);
    assert_malformed_label(f, true, "jmp", "Err(Custom(\"jmp missing label\"))");
}

#[test]
fn a_string_conditional_target_is_not_compiled() {
    for op in ["jmp_if_true", "jmp_if_false"] {
        let f = string_label(ins(op, None, vec![v("c"), text("L")], "void"), None);
        // The interpreter fails whether or not the branch would be taken.
        for c in [true, false] {
            let expected = format!("Err(Custom(\"{op} missing label\"))");
            assert_malformed_label(f.clone(), c, op, &expected);
        }
    }
}

/// Run `f` both ways: the same ending, and the typed refusal naming the
/// operand.
fn assert_operand_mismatch(
    f: IIRFunction,
    args: &[Value],
    (op, index): (&str, usize),
    expected: &str,
) {
    let (interpreted, compiled, report) = both(VMCore::new, f, args);
    assert_eq!(interpreted, expected, "{op}");
    assert_eq!(compiled, interpreted, "{op}");
    assert_eq!(
        report.function("main").unwrap().refusal,
        Some(RefusalReason::OperandKindMismatch { op: op.into(), index }),
    );
    assert_eq!(report.tier(), ExecutionTier::Interpreted, "{op}");
}

/// `Str("c")` as a condition is the non-empty string, not the register `c`.
#[test]
fn a_string_condition_is_a_value_not_a_register() {
    let f = string_label(ins("jmp_if_true", None, vec![text("c"), v("L")], "void"), None);
    assert_operand_mismatch(f, &[Value::Bool(false)], ("jmp_if_true", 0), "Ok(Some(Int(2)))");
}

#[test]
fn a_string_in_a_value_operand_is_not_compiled() {
    let mut f = IIRFunction::new(
        "main",
        vec![("x".into(), "i64".into()), ("y".into(), "i64".into())],
        "bool",
        vec![
            ins("cmp_eq", Some("r"), vec![v("x"), text("y")], "i64"),
            ins("ret", None, vec![v("r")], "bool"),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    let args = [Value::Int(3), Value::Int(3)];
    assert_operand_mismatch(f, &args, ("cmp_eq", 1), "Ok(Some(Bool(false)))");
}

/// The interpreter finds no builtin name in a string; compiled code did, and
/// called it.
#[test]
fn a_string_builtin_name_calls_nothing() {
    let mut f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            ins("call_builtin", None, vec![text("note")], "void"),
            ins("ret_void", None, vec![], "void"),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    let mut module = module_of(vec![f]);
    let want = ending(VMCore::new().execute(&mut module.clone(), "main", &[]));
    assert_eq!(want, "Err(Custom(\"call_builtin missing name\"))");

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let backend = GenericCirJit::new();
    backend.register_builtin("note", move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
        Value::Null
    });
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    assert_eq!(ending(jit.execute_with_jit(&mut vm, &mut module, "main", &[])), want);
    assert_eq!(calls.load(Ordering::SeqCst), 0, "the builtin ran");
    let report = jit.report();
    assert_eq!(
        report.function("main").unwrap().refusal,
        Some(RefusalReason::OperandKindMismatch { op: "call_builtin".into(), index: 0 }),
    );
}

/// A `trap` kind is a string; a variable there is a malformed trap, not one.
#[test]
fn a_variable_trap_kind_is_not_a_trap() {
    let trap = |kind: Operand| {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "void",
            vec![ins("trap", None, vec![kind], "void")],
        );
        f.type_status = FunctionTypeStatus::FullyTyped;
        f
    };
    let expected = "Err(Custom(\"trap: srcs[0] must be a registered trap kind \
                    (Operand::Str), got Some(Var(\\\"Trap.Bounds\\\"))\"))";
    assert_operand_mismatch(trap(v("Trap.Bounds")), &[], ("trap", 0), expected);

    // The well-formed spelling still runs compiled.
    let (interpreted, compiled, report) = both(VMCore::new, trap(text("Trap.Bounds")), &[]);
    assert_eq!(compiled, interpreted);
    assert_eq!(report.tier(), ExecutionTier::Compiled);
}

/// Behind the refusal: the lowering does not turn a string into a label name,
/// so the backend on its own agrees too.
#[test]
fn the_backend_alone_takes_no_label_name_from_a_string() {
    let backend = GenericCirJit::new();
    let decoy = string_label(
        ins("jmp", None, vec![v("L")], "void"),
        Some(ins("label", None, vec![text("L")], "void")),
    );
    let binary = backend.compile(&specialise(&decoy, 5)).expect("compiles");
    assert_eq!(backend.run(&binary, &[]), Value::Int(2));

    for branch in [
        ins("jmp", None, vec![text("L")], "void"),
        ins("jmp_if_true", None, vec![v("c"), text("L")], "void"),
        ins("jmp_if_false", None, vec![v("c"), text("L")], "void"),
    ] {
        assert_backend_refuses_as_malformed(&backend, string_label(branch, None));
    }

    // Nor from a number or a boolean.
    for name in [Operand::Int(0), Operand::Bool(true)] {
        for branch in [
            ins("jmp", None, vec![name.clone()], "void"),
            ins("jmp_if_true", None, vec![v("c"), name.clone()], "void"),
            ins("jmp_if_false", None, vec![v("c"), name.clone()], "void"),
        ] {
            assert_backend_refuses_as_malformed(&backend, string_label(branch, None));
        }
        // A `label` of one is a no-op, as a string one is.
        let decoy = string_label(
            ins("jmp", None, vec![v("L")], "void"),
            Some(ins("label", None, vec![name], "void")),
        );
        let binary = backend.compile(&specialise(&decoy, 5)).expect("compiles");
        assert_eq!(backend.run(&binary, &[]), Value::Int(2));
    }
}

/// The backend's own typed refusal of a branch with no label name.
fn assert_backend_refuses_as_malformed(backend: &GenericCirJit, f: IIRFunction) {
    let cir = specialise(&f, 5);
    let ctx = FunctionContext { name: &f.name, params: &f.params, return_type: &f.return_type };
    let branch = &f.instructions[0].op;
    assert_eq!(
        backend.try_compile_function(&ctx, &cir).err(),
        Some(RefusalReason::MalformedInstruction { op: branch.clone() }),
        "{cir:?}"
    );
}

#[test]
fn a_u8_wrap_vm_runs_nothing_compiled() {
    let (interpreted, compiled, report) =
        both(VMCore::with_u8_wrap, unary("i64", true), &[Value::Int(299)]);
    assert_eq!(interpreted, "Ok(Some(Int(44)))");
    assert_eq!(compiled, interpreted);
    let main = report.function("main").unwrap();
    assert_eq!(main.refusal, Some(RefusalReason::VmModeNotSupportedByTier));
}

#[test]
fn a_lifted_limit_is_no_longer_the_reason() {
    let mut module = module_of(vec![partially_typed_sum_loop(5)]);
    let (mut vm, mut jit) = engine();
    vm.max_instructions = Some(1_000_000);
    jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    vm.max_instructions = None;
    jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
    let report = jit.report();
    let reason = &report.function("main").unwrap().refusal;
    assert!(matches!(reason, Some(RefusalReason::NotPromoted { .. })), "{reason:?}");
}

/// A `main() -> returns` that returns `value` (`five`, an integer, or `less`,
/// a comparison) through a `ret` hinted `hint`.
fn returning(returns: &str, value: &str, hint: &str) -> IIRFunction {
    let mut f = IIRFunction::new(
        "main",
        vec![],
        returns,
        vec![
            ins("const", Some("five"), vec![Operand::Int(5)], "i64"),
            ins("const", Some("six"), vec![Operand::Int(6)], "i64"),
            ins("cmp_lt", Some("less"), vec![v("five"), v("six")], "bool"),
            ins("ret", None, vec![v(value)], hint),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

#[test]
fn a_return_of_another_kind_is_not_compiled() {
    for (returns, value, hint) in [
        ("i64", "less", "i64"), // a comparison out of an integer function
        ("bool", "five", "bool"), // an integer out of a boolean function
        ("i64", "five", "bool"), // the hint alone would make it a Bool
    ] {
        let (interpreted, compiled, report) =
            both(VMCore::new, returning(returns, value, hint), &[]);
        assert_eq!(interpreted, compiled, "{returns} {value} {hint}");
        let main = report.function("main").unwrap();
        assert_eq!(main.refusal, Some(RefusalReason::ReturnKindMismatch), "{returns} {value}");
    }
}

#[test]
fn a_return_of_the_declared_kind_is_compiled() {
    for (returns, value) in [("i64", "five"), ("bool", "less")] {
        let (interpreted, compiled, report) =
            both(VMCore::new, returning(returns, value, returns), &[]);
        assert_eq!(interpreted, compiled, "{returns}");
        assert_eq!(report.tier(), ExecutionTier::Compiled, "{returns}");
    }
}

#[test]
fn invalidating_clears_why_the_entry_was_passed_over() {
    let mut module = module_of(vec![unary("i64", false)]);
    let (mut vm, mut jit) = engine();
    jit.execute_with_jit(&mut vm, &mut module, "main", &[Value::Bool(true)]).unwrap();
    assert!(jit.report().function("main").unwrap().entry_fallback.is_some());
    jit.invalidate(&mut vm, "main");
    assert_eq!(jit.report().function("main").unwrap().entry_fallback, None);
}

// ---------------------------------------------------------------------------
// Operand counts
// ---------------------------------------------------------------------------

/// `main() -> i64` from `body`, marked `FullyTyped`.
fn typed_main(body: Vec<IIRInstr>) -> IIRFunction {
    let mut f = IIRFunction::new("main", vec![], "i64", body);
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

fn int(d: &str, n: i64) -> IIRInstr {
    ins("const", Some(d), vec![Operand::Int(n)], "i64")
}

fn ret_of(value: Operand) -> IIRInstr {
    ins("ret", None, vec![value], "i64")
}

/// Run `f` both ways: the same ending, which is `expected`, on the
/// interpreter tier for the typed `reason`.
fn assert_refused(f: IIRFunction, args: &[Value], expected: &str, reason: RefusalReason) {
    let (interpreted, compiled, report) = both(VMCore::new, f, args);
    assert_eq!(interpreted, expected, "{reason:?}");
    assert_eq!(compiled, interpreted, "{reason:?}");
    assert_eq!(report.function("main").unwrap().refusal, Some(reason));
    assert_eq!(report.tier(), ExecutionTier::Interpreted);
}

/// Does `JITCore` accept `f` when the backend accepts anything?
fn jit_accepts(f: IIRFunction) -> (bool, Option<RefusalReason>) {
    let module = module_of(vec![f]);
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
    let ok = jit.compile(&mut vm, &module, "main").unwrap();
    (ok, jit.report().function("main").unwrap().refusal.clone())
}

fn count(op: &str, expected: usize, got: usize) -> RefusalReason {
    RefusalReason::OperandCountMismatch { op: op.into(), expected, got }
}

#[test]
fn a_const_with_no_operand_is_not_compiled_as_zero() {
    let f = typed_main(vec![ins("const", Some("x"), vec![], "i64"), ret_of(Operand::Int(0))]);
    assert_refused(f, &[], "Err(Custom(\"missing operand at index 0\"))", count("const", 1, 0));
}

/// Dead-code elimination would drop each of these before any backend saw it.
#[test]
fn a_dead_instruction_with_too_few_operands_is_not_dropped() {
    for (op, srcs, needs) in [
        ("add", vec![v("x")], 2),
        ("cmp_lt", vec![v("x")], 2),
        ("mov", vec![], 1),
        ("neg", vec![], 1),
        ("not", vec![], 1),
    ] {
        let got = srcs.len();
        let f = typed_main(vec![
            int("x", 1),
            ins(op, Some("t"), srcs, "i64"),
            ret_of(Operand::Int(0)),
        ]);
        let expected = format!("Err(Custom(\"missing operand at index {got}\"))");
        assert_refused(f, &[], &expected, count(op, needs, got));
    }
}

/// vm-core ignores a third operand; a backend that read it would not agree.
#[test]
fn an_operand_nothing_reads_is_refused() {
    let f = typed_main(vec![
        int("x", 1),
        ins("add", Some("t"), vec![v("x"), v("x"), v("x")], "i64"),
        ret_of(v("t")),
    ]);
    assert_refused(f, &[], "Ok(Some(Int(2)))", count("add", 2, 3));
}

/// `ret` with no operand returns `Null`, and compiles.
#[test]
fn a_ret_with_no_operand_still_compiles_and_agrees() {
    let mut f = IIRFunction::new("main", vec![], "void", vec![ins("ret", None, vec![], "void")]);
    f.type_status = FunctionTypeStatus::FullyTyped;
    let (interpreted, compiled, report) = both(VMCore::new, f, &[]);
    assert_eq!(interpreted, "Ok(Some(Null))");
    assert_eq!(compiled, interpreted);
    assert_eq!(report.tier(), ExecutionTier::Compiled);
}

/// `GenericCirJit` compiles none of these, so agreement is on the interpreter,
/// for the backend's reason; `JITCore` itself accepts each optional form.
fn assert_optional_operand(op: &str, srcs: Vec<Operand>, ty: &str, expected: &str) {
    let f = typed_main(vec![
        int("x", 5),
        ins(op, Some("t"), srcs, ty),
        ret_of(v("x")),
    ]);
    let (interpreted, compiled, report) = both(VMCore::new, f.clone(), &[]);
    assert_eq!(interpreted, expected, "{op}");
    assert_eq!(compiled, interpreted, "{op}");
    let refusal = report.function("main").unwrap().refusal.clone();
    assert!(
        matches!(refusal, Some(RefusalReason::UnsupportedOp { .. })),
        "{op}: {refusal:?}"
    );
    assert_eq!(jit_accepts(f), (true, None), "{op}");
}

#[test]
fn alloc_takes_no_operand() {
    assert_optional_operand("alloc", vec![], "ref<pair>", "Ok(Some(Int(5)))");
}

#[test]
fn gc_alloc_takes_no_operand() {
    assert_optional_operand("gc_alloc", vec![], "ref<pair>", "Ok(Some(Int(5)))");
}

#[test]
fn cast_takes_no_type_operand() {
    assert_optional_operand("cast", vec![v("x")], "i64", "Ok(Some(Int(5)))");
}

#[test]
fn type_assert_takes_no_type_operand() {
    // The type is then the hint; `x` is an `Int`, which spells itself "u8".
    assert_optional_operand("type_assert", vec![v("x")], "u8", "Ok(Some(Int(5)))");
}

// ---------------------------------------------------------------------------
// Reads of a variable that may not have been written
// ---------------------------------------------------------------------------

fn undefined(name: &str) -> RefusalReason {
    RefusalReason::MayReadUndefined { name: name.into() }
}

#[test]
fn a_read_of_a_name_nothing_assigns_is_not_compiled() {
    // Live, and dead (where dead-code elimination would delete the read).
    for result in [v("t"), Operand::Int(0)] {
        let f = typed_main(vec![
            ins("add", Some("t"), vec![v("nope"), Operand::Int(1)], "i64"),
            ret_of(result),
        ]);
        assert_refused(f, &[], "Err(UndefinedVariable(\"nope\"))", undefined("nope"));
    }
    // A `dest` on an op that assigns nothing defines nothing.
    let f = typed_main(vec![
        ins("jmp", Some("x"), vec![v("L")], "void"),
        ins("label", None, vec![v("L")], "void"),
        ret_of(v("x")),
    ]);
    assert_refused(f, &[], "Err(UndefinedVariable(\"x\"))", undefined("x"));
}

#[test]
fn a_read_that_some_path_reaches_first_is_not_compiled() {
    // Defined on one arm only.
    let one_arm = branching(vec![
        ins("jmp_if_false", None, vec![v("c"), v("L")], "void"),
        int("x", 1),
        ins("label", None, vec![v("L")], "void"),
        ret_of(v("x")),
    ]);
    for (c, expected) in [
        (true, "Ok(Some(Int(1)))"),
        (false, "Err(UndefinedVariable(\"x\"))"),
    ] {
        assert_refused(one_arm.clone(), &[Value::Bool(c)], expected, undefined("x"));
    }
    // Before its only definition, and read by the instruction that defines it.
    for first in [
        ins("mov", Some("y"), vec![v("x")], "i64"),
        ins("add", Some("x"), vec![v("x"), Operand::Int(1)], "i64"),
    ] {
        let f = typed_main(vec![first, int("x", 1), ret_of(Operand::Int(0))]);
        assert_refused(f, &[], "Err(UndefinedVariable(\"x\"))", undefined("x"));
    }
}

#[test]
fn a_variable_defined_on_every_path_still_compiles() {
    let f = branching(vec![
        ins("jmp_if_false", None, vec![v("c"), v("else")], "void"),
        int("x", 1),
        ins("jmp", None, vec![v("join")], "void"),
        ins("label", None, vec![v("else")], "void"),
        int("x", 2),
        ins("label", None, vec![v("join")], "void"),
        ret_of(v("x")),
    ]);
    for c in [true, false] {
        let (interpreted, compiled, report) = both(VMCore::new, f.clone(), &[Value::Bool(c)]);
        assert_eq!(interpreted, compiled);
        assert_eq!(report.tier(), ExecutionTier::Compiled, "{report:?}");
    }
}

// ---------------------------------------------------------------------------
// `call_builtin` the specialiser rewrites
// ---------------------------------------------------------------------------

/// `main(a, b) = a <name> b`, the builtin hinted `ty`.
fn builtin_call(name: &str, arity: usize, ty: &str, param: &str, returns: &str) -> IIRFunction {
    let params: Vec<(String, String)> =
        ["a", "b"][..arity].iter().map(|p| ((*p).into(), param.into())).collect();
    let mut srcs = vec![v(name)];
    srcs.extend(params.iter().map(|(p, _)| v(p)));
    let mut f = IIRFunction::new(
        "main",
        params,
        returns,
        vec![
            ins("call_builtin", Some("r"), srcs, ty),
            ins("ret", None, vec![v("r")], returns),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

fn rewritten(name: &str) -> RefusalReason {
    RefusalReason::BuiltinLoweringMismatch { name: name.into() }
}

#[test]
fn a_builtin_the_specialiser_would_rewrite_is_not_compiled() {
    let ints = [Value::Int(200), Value::Int(100)];
    // The builtin does not mask; `add_u8` would give 44.
    let add = builtin_call("+", 2, "u8", "u8", "u8");
    assert_refused(add, &ints, "Ok(Some(Int(300)))", rewritten("+"));
    // `/` is no builtin; `div_i64` would divide.
    let div = builtin_call("/", 2, "i64", "i64", "i64");
    let unknown = "Err(UnknownOpcode(\"builtin \\\"/\\\"\"))";
    assert_refused(div, &ints, unknown, rewritten("/"));
}

#[test]
fn a_rewritten_builtin_keeps_the_builtins_type_error() {
    let bools = [Value::Bool(true), Value::Bool(false)];
    for name in ["+", "<"] {
        let f = builtin_call(name, 2, "bool", "bool", "bool");
        let want = ending(VMCore::new().execute(&mut module_of(vec![f.clone()]), "main", &bools));
        assert!(want.starts_with("Err(TypeError"), "{want}");
        assert_refused(f, &bools, &want, rewritten(name));
    }
}

#[test]
fn every_rewritten_builtin_name_is_refused() {
    for name in ["+", "-", "*", "/", "=", "==", "!=", "<", "<=", ">", ">="] {
        let f = builtin_call(name, 2, "i64", "i64", "i64");
        assert_eq!(jit_accepts(f), (false, Some(rewritten(name))));
    }
    let f = builtin_call("_move", 1, "i64", "i64", "i64");
    assert_eq!(jit_accepts(f.clone()), (false, Some(rewritten("_move"))));
    // `_move` is no builtin of the VM's. (`GenericCirJit` has no `mov_<ty>`,
    // so it refuses the lowered form for its own reason first.)
    let (interpreted, compiled, report) = both(VMCore::new, f, &[Value::Int(1)]);
    assert_eq!(interpreted, "Err(UnknownOpcode(\"builtin \\\"_move\\\"\"))");
    assert_eq!(compiled, interpreted);
    assert_eq!(report.tier(), ExecutionTier::Interpreted);
}

/// A call the specialiser leaves a call still compiles. The builtin is one the
/// embedder gives to both engines, and each must call it once.
#[test]
fn a_builtin_left_as_a_call_still_compiles() {
    let mut f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            ins("call_builtin", None, vec![v("tick")], "void"),
            ins("ret_void", None, vec![], "void"),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    let mut module = module_of(vec![f]);
    let ticks = Arc::new(AtomicUsize::new(0));
    let tick = |ticks: &Arc<AtomicUsize>| {
        let ticks = Arc::clone(ticks);
        move || {
            ticks.fetch_add(1, Ordering::SeqCst);
            Value::Null
        }
    };
    let on_vm = |vm: &mut VMCore| {
        let call = tick(&ticks);
        vm.builtins_mut().register("tick", move |_| Ok(call()));
    };

    let mut reference = VMCore::new();
    on_vm(&mut reference);
    let interpreted = ending(reference.execute(&mut module.clone(), "main", &[]));
    assert_eq!((interpreted.as_str(), ticks.swap(0, Ordering::SeqCst)), ("Ok(Some(Null))", 1));

    let backend = GenericCirJit::new();
    let call = tick(&ticks);
    backend.register_builtin("tick", move |_| call());
    let mut vm = VMCore::new();
    on_vm(&mut vm);
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    let compiled = ending(jit.execute_with_jit(&mut vm, &mut module, "main", &[]));
    assert_eq!(compiled, interpreted);
    assert_eq!(ticks.load(Ordering::SeqCst), 1);
    assert_eq!(jit.report().tier(), ExecutionTier::Compiled);
}

// ---------------------------------------------------------------------------
// Opcodes a language registered on the VM
// ---------------------------------------------------------------------------

/// Replace `add` with a handler that always assigns 99.
fn override_add(vm: &mut VMCore) {
    vm.register_opcode(
        "add",
        Box::new(|ctx, _, instr| {
            if let Some(dest) = &instr.dest {
                ctx.frames.last_mut().unwrap().assign(dest, Value::Int(99))?;
            }
            Ok(None)
        }),
    );
}

fn overriding_vm() -> VMCore {
    let mut vm = VMCore::new();
    override_add(&mut vm);
    vm
}

fn one_plus_one() -> IIRFunction {
    typed_main(vec![
        int("x", 1),
        ins("add", Some("r"), vec![v("x"), v("x")], "i64"),
        ret_of(v("r")),
    ])
}

fn language_add() -> RefusalReason {
    RefusalReason::LanguageOpcode { op: "add".into() }
}

#[test]
fn a_function_using_an_overridden_op_is_not_compiled() {
    let (interpreted, compiled, report) = both(overriding_vm, one_plus_one(), &[]);
    assert_eq!(interpreted, "Ok(Some(Int(99)))");
    assert_eq!(compiled, interpreted);
    assert_eq!(report.function("main").unwrap().refusal, Some(language_add()));
    assert_eq!(report.tier(), ExecutionTier::Interpreted);
}

/// Code compiled before the handler was registered is withdrawn, for the
/// entry and for a callee's JIT handler alike.
#[test]
fn a_handler_registered_after_compiling_withdraws_the_code() {
    let mut callee = one_plus_one();
    callee.name = "work".into();
    let caller = typed_main(vec![ins("call", Some("r"), vec![v("work")], "i64"), ret_of(v("r"))]);
    for (mut module, adds) in [
        (module_of(vec![one_plus_one()]), "main"),
        (module_of(vec![callee, caller]), "work"),
    ] {
        let (mut vm, mut jit) = engine();
        let before = jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        assert_eq!(before, Some(Value::Int(2)));
        assert!(jit.is_compiled(adds));
        override_add(&mut vm);
        for result in [
            jit.execute_with_jit(&mut vm, &mut module, "main", &[]),
            jit.execute(&mut vm, &mut module, "main", &[]),
        ] {
            assert_eq!(result.unwrap(), Some(Value::Int(99)), "{adds}");
        }
        assert!(!jit.is_compiled(adds));
        assert_eq!(jit.report().function(adds).unwrap().refusal, Some(language_add()));
    }
}

// ---------------------------------------------------------------------------
// Ops the compiled tier does not have, and ops nobody has
// ---------------------------------------------------------------------------

fn assert_interpreted_as_unsupported(f: IIRFunction, expected: &str) {
    let (interpreted, compiled, report) = both(VMCore::new, f, &[]);
    assert_eq!(interpreted, expected);
    assert_eq!(compiled, interpreted);
    let refusal = report.function("main").unwrap().refusal.clone();
    assert!(matches!(refusal, Some(RefusalReason::UnsupportedOp { .. })), "{refusal:?}");
}

#[test]
fn cast_and_type_assert_agree_on_the_interpreter() {
    let cast = typed_main(vec![
        int("x", 300),
        ins("cast", Some("y"), vec![v("x"), v("u8")], "u8"),
        ret_of(v("y")),
    ]);
    assert_interpreted_as_unsupported(cast, "Ok(Some(Int(44)))");
    let failing = typed_main(vec![
        int("x", 1),
        ins("type_assert", None, vec![v("x"), v("str")], "void"),
        ret_of(v("x")),
    ]);
    let want = ending(VMCore::new().execute(&mut module_of(vec![failing.clone()]), "main", &[]));
    assert!(want.starts_with("Err(TypeError"), "{want}");
    assert_interpreted_as_unsupported(failing, &want);
}

#[test]
fn globals_agree_on_the_interpreter() {
    let f = typed_main(vec![
        ins("global_store", None, vec![text("g"), Operand::Int(7)], "void"),
        ins("global_load", Some("x"), vec![text("g")], "i64"),
        ret_of(v("x")),
    ]);
    assert_interpreted_as_unsupported(f, "Ok(Some(Int(7)))");
}

/// An op the VM has no handler for fails when reached. The dead one would be
/// dropped as pure, and a backend that knew the mnemonic would run it.
#[test]
fn an_unknown_op_is_not_compiled() {
    for op in ["no_such_op", "add_i64"] {
        for result in [v("t"), v("x")] {
            let f = typed_main(vec![
                int("x", 1),
                ins(op, Some("t"), vec![v("x"), v("x")], "i64"),
                ret_of(result),
            ]);
            let expected = format!("Err(UnknownOpcode(\"{op}\"))");
            assert_interpreted_as_unsupported(f.clone(), &expected);
            let reason = RefusalReason::UnsupportedOp { op: op.into() };
            assert_eq!(jit_accepts(f), (false, Some(reason)));
        }
    }
}

// ---------------------------------------------------------------------------
// What the optimiser and the `ret` lowering must not change
// ---------------------------------------------------------------------------

/// Each of these fails in the interpreter though nothing reads the result.
#[test]
fn a_dead_instruction_that_fails_is_not_dropped() {
    let zero_divisor = |op: &str| {
        typed_main(vec![
            int("a", 1),
            int("z", 0),
            ins(op, Some("t"), vec![v("a"), v("z")], "i64"),
            ret_of(Operand::Int(0)),
        ])
    };
    let float_and = typed_main(vec![
        ins("const", Some("x"), vec![Operand::Float(1.0)], "f64"),
        ins("and", Some("t"), vec![v("x"), v("x")], "i64"),
        ret_of(Operand::Int(0)),
    ]);
    for (f, expected) in [
        (zero_divisor("div"), "Err(DivisionByZero)"),
        (zero_divisor("mod"), "Err(DivisionByZero)"),
        (float_and, "Err(Custom(\"arithmetic on non-integer\"))"),
    ] {
        let (interpreted, compiled, _) = both(VMCore::new, f, &[]);
        assert_eq!(interpreted, expected);
        assert_eq!(compiled, interpreted);
    }
}

/// A negative value or amount: the fold and vm-core disagree, so it is left to
/// the backend, which has no shift.
#[test]
fn a_literal_shift_is_not_folded_to_another_value() {
    for (op, amount, expected) in [("shl", -1, "Ok(Some(Int(-8)))"), ("shr", 1, "Ok(Some(Int(-4)))")] {
        let f = typed_main(vec![
            int("a", -8),
            int("n", amount),
            ins(op, Some("t"), vec![v("a"), v("n")], "i64"),
            ret_of(v("t")),
        ]);
        assert_interpreted_as_unsupported(f, expected);
    }
}

/// `ret x` hinted `void` still returns `x` on the interpreter.
#[test]
fn a_void_hinted_ret_with_a_value_is_not_compiled() {
    let f = typed_main(vec![int("a", 7), ins("ret", None, vec![v("a")], "void")]);
    assert_refused(f, &[], "Ok(Some(Int(7)))", RefusalReason::ReturnKindMismatch);
}

/// Where the fold and vm-core agree, a literal shift still folds and compiles.
#[test]
fn a_literal_shift_the_two_agree_on_still_compiles() {
    for (op, expected) in [("shl", "Ok(Some(Int(16)))"), ("shr", "Ok(Some(Int(4)))")] {
        let f = typed_main(vec![
            int("a", 8),
            int("n", 1),
            ins(op, Some("t"), vec![v("a"), v("n")], "i64"),
            ret_of(v("t")),
        ]);
        let (interpreted, compiled, report) = both(VMCore::new, f, &[]);
        assert_eq!(interpreted, expected);
        assert_eq!(compiled, interpreted);
        assert_eq!(report.tier(), ExecutionTier::Compiled);
    }
}

/// Many variables are not a reason to refuse: here they are all written in the
/// straight-line prefix, and in a loop the walk follows each.
#[test]
fn a_function_with_many_variables_still_compiles() {
    let mut body = vec![int("v0", 0)];
    for n in 1..1500 {
        let (dest, last) = (format!("v{n}"), format!("v{}", n - 1));
        body.push(ins("add", Some(&dest), vec![v(&last), Operand::Int(1)], "i64"));
    }
    body.push(ret_of(v("v1499")));
    let (interpreted, compiled, report) = both(VMCore::new, typed_main(body), &[]);
    assert_eq!(interpreted, "Ok(Some(Int(1499)))");
    assert_eq!(compiled, interpreted);
    assert_eq!(report.tier(), ExecutionTier::Compiled, "{report:?}");
}

// ---------------------------------------------------------------------------
// A compiled callee, reached by `call`
// ---------------------------------------------------------------------------

/// A `FullyTyped` function of `i64` result.
fn typed(name: &str, params: &[(&str, &str)], body: Vec<IIRInstr>) -> IIRFunction {
    let params = params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
    let mut f = IIRFunction::new(name, params, "i64", body);
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

/// `work(x: ty) -> ty = x`.
fn identity(ty: &str) -> IIRFunction {
    let mut f = typed("work", &[("x", ty)], vec![ins("ret", None, vec![v("x")], ty)]);
    f.return_type = ty.into();
    f
}

/// `main() = work(args…)`. A `call` is not compiled, so `main` is interpreted.
fn calls_work(args: Vec<Operand>) -> IIRFunction {
    let mut srcs = vec![v("work")];
    srcs.extend(args);
    typed_main(vec![ins("call", Some("r"), srcs, "i64"), ret_of(v("r"))])
}

fn run(vm: &mut VMCore, module: &IIRModule) -> String {
    ending(vm.execute(&mut module.clone(), "main", &[]))
}

/// The module interpreted on a VM set up by `setup`.
fn interpreted(setup: fn(&mut VMCore), module: &IIRModule) -> String {
    let mut vm = VMCore::new();
    setup(&mut vm);
    run(&mut vm, module)
}

/// Compile `module` on a new VM by running it, then check it really compiled
/// `work`.
fn compiled_work(module: &IIRModule) -> (VMCore, JITCore) {
    let (mut vm, mut jit) = engine();
    let _ = jit.execute_with_jit(&mut vm, &mut module.clone(), "main", &[]);
    assert!(jit.is_compiled("work"), "{:?}", jit.report());
    (vm, jit)
}

fn compiled_entries(jit: &JITCore) -> u64 {
    jit.report().function("work").unwrap().compiled_entries
}

/// Arguments the callee's signature does not declare: the interpreter takes
/// them, so the handler declines and it does.
#[test]
fn a_callee_with_arguments_it_does_not_declare_runs_interpreted() {
    let cases: [(&str, Vec<Operand>, &str); 5] = [
        ("i64", vec![Operand::Bool(true)], "Ok(Some(Bool(true)))"),
        ("i64", vec![Operand::Float(1.5)], "Ok(Some(Float(1.5)))"),
        ("bool", vec![Operand::Int(3)], "Ok(Some(Int(3)))"),
        ("i64", vec![], "Ok(Some(Null))"),
        ("i64", vec![Operand::Int(1), Operand::Int(2)], "Ok(Some(Int(1)))"),
    ];
    for (ty, args, expected) in cases {
        let module = module_of(vec![identity(ty), calls_work(args)]);
        assert_eq!(interpreted(|_| {}, &module), expected);
        let (mut vm, mut jit) = engine();
        let first = jit.execute_with_jit(&mut vm, &mut module.clone(), "main", &[]);
        assert_eq!(ending(first), expected);
        assert!(jit.is_compiled("work"), "{:?}", jit.report());
        assert_eq!(run(&mut vm, &module), expected);
        assert_eq!(compiled_entries(&jit), 0, "{ty}");
        assert_eq!(vm.metrics_jit_hits(), 0, "{ty}");
    }
}

#[test]
fn a_callee_with_declared_arguments_runs_compiled() {
    for (ty, arg) in [("i64", Operand::Int(-5)), ("bool", Operand::Bool(true)),
        ("f64", Operand::Float(2.5)), ("u8", Operand::Int(300))]
    {
        let module = module_of(vec![identity(ty), calls_work(vec![arg])]);
        let (mut vm, jit) = compiled_work(&module);
        let before = compiled_entries(&jit);
        assert_eq!(run(&mut vm, &module), interpreted(|_| {}, &module), "{ty}");
        assert_eq!(compiled_entries(&jit), before + 1, "{ty}");
    }
}

/// `work(x) = x + 1`.
fn increment() -> IIRFunction {
    typed(
        "work",
        &[("x", "i64")],
        vec![
            int("one", 1),
            ins("add", Some("r"), vec![v("x"), v("one")], "i64"),
            ret_of(v("r")),
        ],
    )
}

fn increment_module() -> IIRModule {
    module_of(vec![increment(), calls_work(vec![Operand::Int(1)])])
}

/// `VMCore::register_opcode` itself withdraws compiled code: `VMCore::execute`
/// never passes through `JITCore`.
#[test]
fn a_handler_registered_after_compiling_withdraws_the_code_from_the_vm() {
    let module = increment_module();
    let (mut vm, jit) = compiled_work(&module);
    override_add(&mut vm);
    let before = compiled_entries(&jit);
    assert_eq!(run(&mut vm, &module), interpreted(override_add, &module));
    assert_eq!(run(&mut vm, &module), "Ok(Some(Int(99)))");
    assert_eq!(compiled_entries(&jit), before);
}

/// The handlers removed with it that are still right come back on the next
/// run through `JITCore`.
#[test]
fn code_that_does_not_use_the_new_opcode_is_registered_again() {
    let mut module = increment_module();
    let (mut vm, mut jit) = compiled_work(&module);
    vm.register_opcode("my.op", Box::new(|_, _, _| Ok(None)));
    let before = compiled_entries(&jit);
    let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
    assert_eq!(result.unwrap(), Some(Value::Int(2)));
    assert_eq!(compiled_entries(&jit), before + 1);
}

/// A module that does not define `work` does not get the compiled one, as a
/// callee or as the entry.
#[test]
fn code_compiled_from_another_module_does_not_supply_a_missing_function() {
    let (mut vm, mut jit) = compiled_work(&increment_module());
    let mut without = module_of(vec![calls_work(vec![Operand::Int(1)])]);
    let expected = interpreted(|_| {}, &without);
    assert_eq!(expected, "Err(UnknownOpcode(\"function \\\"work\\\"\"))");
    assert_eq!(run(&mut vm, &without), expected);
    let through_jit = jit.execute_with_jit(&mut vm, &mut without, "main", &[]);
    assert_eq!(ending(through_jit), expected);

    let entry = ending(VMCore::new().execute(&mut without.clone(), "work", &[Value::Int(1)]));
    assert!(entry.starts_with("Err(UnknownOpcode"), "{entry}");
    for result in [
        jit.execute(&mut vm, &mut without, "work", &[Value::Int(1)]),
        jit.execute_with_jit(&mut vm, &mut without, "work", &[Value::Int(1)]),
    ] {
        assert_eq!(ending(result), entry);
    }
}

/// A module with its own `work` gets its own, run directly on the VM.
#[test]
fn code_compiled_from_another_function_does_not_answer_for_this_one() {
    let (mut vm, jit) = compiled_work(&increment_module());
    let other = module_of(vec![identity("i64"), calls_work(vec![Operand::Int(1)])]);
    let before = compiled_entries(&jit);
    assert_eq!(run(&mut vm, &other), interpreted(|_| {}, &other));
    assert_eq!(run(&mut vm, &other), "Ok(Some(Int(1)))");
    assert_eq!(compiled_entries(&jit), before);
}

/// `main` calls `rec(depth)`, which calls itself down to 0 and then `work`:
/// `depth + 2` frames are live when `work` is called.
fn deep(depth: i64) -> IIRModule {
    let rec = typed(
        "rec",
        &[("n", "i64")],
        vec![
            int("zero", 0),
            int("one", 1),
            ins("cmp_eq", Some("leaf"), vec![v("n"), v("zero")], "bool"),
            ins("jmp_if_false", None, vec![v("leaf"), v("down")], "void"),
            ins("call", Some("r"), vec![v("work"), v("n")], "i64"),
            ret_of(v("r")),
            ins("label", None, vec![v("down")], "void"),
            ins("sub", Some("m"), vec![v("n"), v("one")], "i64"),
            ins("call", Some("r"), vec![v("rec"), v("m")], "i64"),
            ret_of(v("r")),
        ],
    );
    let main = typed_main(vec![
        ins("call", Some("r"), vec![v("rec"), Operand::Int(depth)], "i64"),
        ret_of(v("r")),
    ]);
    module_of(vec![increment(), rec, main])
}

/// Recursion reaches the frame limit at the same call, though the last callee
/// is compiled and pushes no frame. The limits are the VM's defaults, so
/// nothing else keeps it interpreted.
#[test]
fn a_compiled_callee_counts_against_the_frame_limit() {
    let max = VMCore::new().max_frames as i64;
    for (depth, overflows) in [(max - 3, false), (max - 2, true)] {
        let module = deep(depth);
        let expected = interpreted(|_| {}, &module);
        assert_eq!(expected.contains("FrameOverflow"), overflows, "{expected}");
        let (mut vm, mut jit) = engine();
        let result = jit.execute_with_jit(&mut vm, &mut module.clone(), "main", &[]);
        assert_eq!(ending(result), expected);
        assert!(jit.is_compiled("work"));
        assert_eq!(run(&mut vm, &module), expected);
    }
}

/// A limit or mode set after compiling, on a VM then driven directly.
#[test]
fn a_callee_does_not_escape_a_limit_or_mode_set_after_compiling() {
    let set: [fn(&mut VMCore); 6] = [
        |vm| vm.max_instructions = Some(3),
        |vm| vm.max_frames = 1,
        |vm| vm.max_register_slots = 2,
        |vm| vm.max_memory_entries = 1,
        |vm| vm.max_gc_heap_bytes = 1,
        |vm| vm.u8_wrap = true,
    ];
    let module = module_of(vec![increment(), calls_work(vec![Operand::Int(255)])]);
    for (case, tighten) in set.into_iter().enumerate() {
        let (mut vm, jit) = compiled_work(&module);
        tighten(&mut vm);
        let before = compiled_entries(&jit);
        // The reference VM has run the module once too: the instruction limit
        // in the error counts what the VM had already dispatched.
        let mut reference = VMCore::new();
        run(&mut reference, &module);
        reference.reset_metrics();
        vm.reset_metrics();
        tighten(&mut reference);
        assert_eq!(run(&mut vm, &module), run(&mut reference, &module), "case {case}");
        assert_eq!(compiled_entries(&jit), before, "case {case}");
    }
}

/// An interpreted `ret_void` leaves the call's destination as it was, and so
/// does the compiled callee: front ends (Nib) give every `call` one.
#[test]
fn a_void_callee_does_not_overwrite_the_callers_variable() {
    let mut work = typed("work", &[], vec![ins("ret_void", None, vec![], "void")]);
    work.return_type = "void".into();
    for (body, expected) in [
        (vec![int("r", 7)], "Ok(Some(Int(7)))"),
        // A `call` allocates its destination, so a fresh one reads as `Null`.
        (vec![], "Ok(Some(Null))"),
    ] {
        let mut body = body;
        body.extend([ins("call", Some("r"), vec![v("work")], "i64"), ret_of(v("r"))]);
        let module = module_of(vec![work.clone(), typed_main(body)]);
        assert_eq!(interpreted(|_| {}, &module), expected);
        let (mut vm, mut jit) = engine();
        let result = jit.execute_with_jit(&mut vm, &mut module.clone(), "main", &[]);
        assert_eq!(ending(result), expected);
        assert_eq!(compiled_entries(&jit), 1, "{:?}", jit.report());
        assert_eq!(run(&mut vm, &module), expected);
        assert_eq!(compiled_entries(&jit), 2);
    }
}

/// With both kinds of return, only the run knows whether the destination is
/// written, so a call that has one is interpreted.
#[test]
fn a_callee_with_both_returns_is_interpreted_where_the_result_is_named() {
    let mut work = typed(
        "work",
        &[("c", "bool")],
        vec![
            ins("jmp_if_false", None, vec![v("c"), v("out")], "void"),
            ins("ret", None, vec![], "void"),
            ins("label", None, vec![v("out")], "void"),
            ins("ret_void", None, vec![], "void"),
        ],
    );
    work.return_type = "void".into();
    for (c, expected) in [(true, "Ok(Some(Null))"), (false, "Ok(Some(Int(7)))")] {
        let module = module_of(vec![
            work.clone(),
            typed_main(vec![
                int("r", 7),
                ins("call", Some("r"), vec![v("work"), Operand::Bool(c)], "i64"),
                ret_of(v("r")),
            ]),
        ]);
        assert_eq!(interpreted(|_| {}, &module), expected);
        let (mut vm, mut jit) = engine();
        let result = jit.execute_with_jit(&mut vm, &mut module.clone(), "main", &[]);
        assert_eq!(ending(result), expected);
        assert!(jit.is_compiled("work"), "{:?}", jit.report());
        assert_eq!(run(&mut vm, &module), expected);
        assert_eq!(compiled_entries(&jit), 0);
    }
}

// ---------------------------------------------------------------------------
// Reads that a loop can reach before the write
// ---------------------------------------------------------------------------

fn undefined_x() -> RefusalReason {
    RefusalReason::MayReadUndefined { name: "x".into() }
}

fn taking_c(body: Vec<IIRInstr>) -> IIRFunction {
    typed("main", &[("c", "bool")], body)
}

/// The loop may run no times, leaving `x` unwritten.
#[test]
fn a_variable_written_only_in_a_loop_body_may_be_undefined_after_it() {
    let f = taking_c(vec![
        ins("label", None, vec![v("top")], "void"),
        ins("jmp_if_false", None, vec![v("c"), v("end")], "void"),
        int("x", 1),
        ins("jmp", None, vec![v("end")], "void"),
        ins("jmp", None, vec![v("top")], "void"),
        ins("label", None, vec![v("end")], "void"),
        ret_of(v("x")),
    ]);
    assert_refused(f, &[Value::Bool(false)], "Err(UndefinedVariable(\"x\"))", undefined_x());
}

/// The only unwritten path to the read ends in a back-edge to it.
#[test]
fn a_read_reached_only_by_a_back_edge_may_be_undefined() {
    let f = taking_c(vec![
        ins("jmp", None, vec![v("middle")], "void"),
        ins("label", None, vec![v("top")], "void"),
        ret_of(v("x")),
        ins("label", None, vec![v("middle")], "void"),
        ins("jmp_if_false", None, vec![v("c"), v("top")], "void"),
        int("x", 1),
        ins("jmp", None, vec![v("top")], "void"),
    ]);
    assert_refused(f, &[Value::Bool(false)], "Err(UndefinedVariable(\"x\"))", undefined_x());
}

/// Written inside a loop and read later in the same pass: every path to the
/// read writes first, back-edge included.
#[test]
fn a_variable_written_in_a_loop_before_it_is_read_still_compiles() {
    let f = typed_main(vec![
        int("i", 0),
        int("n", 3),
        int("one", 1),
        ins("label", None, vec![v("top")], "void"),
        ins("add", Some("x"), vec![v("i"), v("one")], "i64"),
        ins("add", Some("i"), vec![v("x"), Operand::Int(0)], "i64"),
        ins("cmp_lt", Some("more"), vec![v("i"), v("n")], "bool"),
        ins("jmp_if_true", None, vec![v("more"), v("top")], "void"),
        ret_of(v("x")),
    ]);
    let (interpreted, compiled, report) = both(VMCore::new, f, &[]);
    assert_eq!(interpreted, "Ok(Some(Int(3)))");
    assert_eq!(compiled, interpreted);
    assert_eq!(report.tier(), ExecutionTier::Compiled, "{report:?}");
}

/// Past 2^26 of names to follow times instructions, the check is not made and
/// the function is not compiled. The label ends the straight-line prefix, so
/// all 6000 names are to be followed, over 12002 instructions.
#[test]
fn a_function_too_large_to_check_for_undefined_reads_is_not_compiled() {
    let mut body = vec![ins("label", None, vec![v("top")], "void")];
    for n in 0..6000 {
        body.push(int(&format!("v{n}"), 1));
        body.push(ins("add", Some("t"), vec![v(&format!("v{n}")), Operand::Int(0)], "i64"));
    }
    body.push(ret_of(v("t")));
    let f = typed_main(body);
    let want = ending(VMCore::new().execute(&mut module_of(vec![f.clone()]), "main", &[]));
    assert_eq!(want, "Ok(Some(Int(1)))");
    assert_eq!(jit_accepts(f), (false, Some(RefusalReason::RegisterLimit)));
}

/// A message already in the shared slot, pre-filled by the embedder or left
/// by a direct `run`, is not this run's failure.
#[test]
fn a_stale_error_message_does_not_fail_the_next_run() {
    let mut module = module_of(vec![sum_loop(100)]);
    let backend = GenericCirJit::new();
    let slot = backend.error_handle();
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(backend));

    for run in 0..2 {
        *slot.lock().unwrap() = Some("left over".to_string());
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert_eq!(result.unwrap(), Some(Value::Int(4950)), "run {run}");
    }
    *slot.lock().unwrap() = Some("left over".to_string());
    assert_eq!(jit.execute(&mut vm, &mut module, "main", &[]).unwrap(), Some(Value::Int(4950)));
    assert_eq!(jit.report().tier(), ExecutionTier::Compiled);
}

/// The negative control: without `begin_run` the leftover is still there to
/// be taken, and `begin_run` is what removes it.
#[test]
fn begin_run_is_what_clears_a_stale_error() {
    let backend = GenericCirJit::new();
    let slot = backend.error_handle();

    *slot.lock().unwrap() = Some("left over".to_string());
    assert!(backend.take_error().is_some(), "nothing but begin_run discards it");

    *slot.lock().unwrap() = Some("left over".to_string());
    backend.begin_run();
    assert!(backend.take_error().is_none());
}
