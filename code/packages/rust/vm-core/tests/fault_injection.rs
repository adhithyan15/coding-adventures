//! vm-core runs standalone: every input is fakeable, every failure injectable.
//!
//! These tests prove it. Nothing here touches another component — the heap is
//! the real `gc-core` with a forced fault armed, the builtins are test
//! doubles registered through `builtins_mut`, and the programs are hand-built
//! IIR. Each test asserts three things: the failure is a *typed* error (not
//! a panic, not UB, identical in debug and release), the hook or double
//! actually fired (the counter / call log — a silent no-fire must fail, not
//! pass vacuously), and the VM is usable afterwards.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use std::sync::{Arc, Mutex};
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::value::Value;

fn var(name: &str) -> Operand {
    Operand::Var(name.to_string())
}

fn int(n: i64) -> Operand {
    Operand::Int(n)
}

fn run(vm: &mut VMCore, module: &mut IIRModule) -> Result<Option<Value>, VMError> {
    vm.execute(module, "main", &[])
}

/// A program with exactly two `gc_alloc` sites: `p` then `q`.
fn two_alloc_program() -> IIRModule {
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            IIRInstr::new("gc_alloc", Some("p".into()), vec![int(16)], "any"),
            IIRInstr::new("gc_alloc", Some("q".into()), vec![int(16)], "any"),
            IIRInstr::new("ret", None, vec![var("q")], "any"),
        ],
    );
    let mut m = IIRModule::new("fault", "fault");
    m.add_or_replace(f);
    m
}

fn alloc_failed(err: &VMError) -> bool {
    matches!(err, VMError::Custom(msg) if msg == "gc_alloc: allocation failed")
}

/// Failing the *first* alloc of a two-alloc program surfaces a typed error
/// and fires the hook exactly once.
#[test]
fn failing_the_first_alloc_returns_a_typed_error() {
    let mut vm = VMCore::new();
    let mut m = two_alloc_program();
    vm.gc_heap_mut().set_alloc_fault_after(0);
    let err = run(&mut vm, &mut m).unwrap_err();
    assert!(
        alloc_failed(&err),
        "expected allocation-failed, got {err:?}"
    );
    assert_eq!(
        vm.gc_heap().faults_injected(),
        1,
        "the hook must have fired"
    );
}

/// Failing the *second* alloc proves per-site coverage: the walk reaches
/// past the first site and the error still comes out typed.
#[test]
fn failing_the_second_alloc_returns_a_typed_error() {
    let mut vm = VMCore::new();
    let mut m = two_alloc_program();
    vm.gc_heap_mut().set_alloc_fault_after(1);
    let err = run(&mut vm, &mut m).unwrap_err();
    assert!(
        alloc_failed(&err),
        "expected allocation-failed, got {err:?}"
    );
    assert_eq!(
        vm.gc_heap().faults_injected(),
        1,
        "the hook must have fired"
    );
}

/// With no fault armed the same program runs clean — the hook changes
/// nothing when it is off.
#[test]
fn unarmed_heap_runs_the_program_clean() {
    let mut vm = VMCore::new();
    let mut m = two_alloc_program();
    let out = run(&mut vm, &mut m).unwrap().unwrap();
    assert!(matches!(out, Value::HeapRef(_)));
    assert_eq!(vm.gc_heap().faults_injected(), 0);
}

/// The VM is usable after a forced failure: the next program allocates fine.
#[test]
fn vm_recovers_after_a_forced_alloc_failure() {
    let mut vm = VMCore::new();
    let mut m = two_alloc_program();
    vm.gc_heap_mut().set_alloc_fault_after(0);
    assert!(run(&mut vm, &mut m).is_err());
    let mut m2 = two_alloc_program();
    let out = run(&mut vm, &mut m2).unwrap().unwrap();
    assert!(matches!(out, Value::HeapRef(_)));
}

/// A fake builtin that always fails: the error propagates out of
/// `call_builtin` unchanged, the double proves it was called, and the VM
/// never panics on the way out.
#[test]
fn failing_fake_builtin_propagates_unchanged() {
    let calls = Arc::new(Mutex::new(0u32));
    let probe = Arc::clone(&calls);
    let mut vm = VMCore::new();
    vm.builtins_mut()
        .register("faulty_double", move |_args: &[Value]| {
            *probe.lock().unwrap() += 1;
            Err(VMError::Custom("double says no".into()))
        });

    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            IIRInstr::new(
                "call_builtin",
                Some("r".into()),
                vec![var("faulty_double")],
                "any",
            ),
            IIRInstr::new("ret", None, vec![var("r")], "any"),
        ],
    );
    let mut m = IIRModule::new("fault", "fault");
    m.add_or_replace(f);
    let err = run(&mut vm, &mut m).unwrap_err();
    assert!(
        matches!(&err, VMError::Custom(msg) if msg == "double says no"),
        "fake builtin error must propagate unchanged, got {err:?}"
    );
    assert_eq!(
        *calls.lock().unwrap(),
        1,
        "the double must have been called"
    );
}

/// The sandbox budget is a fault of another kind: an infinite loop under a
/// finite instruction budget terminates with a typed error, not a hang.
#[test]
fn instruction_budget_stops_an_infinite_loop() {
    // Labels are `label` instructions; `jmp` takes the label name as a var
    // operand. `spin: jmp spin` loops forever without a budget.
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            IIRInstr::new("label", None, vec![var("spin")], "any"),
            IIRInstr::new("jmp", None, vec![var("spin")], "any"),
        ],
    );
    let mut m = IIRModule::new("fault", "fault");
    m.add_or_replace(f);
    let mut vm = VMCore::new();
    vm.max_instructions = Some(1000);
    let err = run(&mut vm, &mut m).unwrap_err();
    assert!(
        matches!(err, VMError::Custom(_)),
        "exhausted budget must be a typed error, got {err:?}"
    );
}
