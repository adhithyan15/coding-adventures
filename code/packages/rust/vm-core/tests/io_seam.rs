//! The output seam: the composing program owns the sink, vm-core only
//! writes through the trait.
//!
//! These tests run real IIR programs with injected sinks and assert the
//! bytes, the ordering, the null default-absence behavior, and the typed
//! errors a failing sink produces. Nothing here touches the process stdout:
//! the whole point is that no test — and no target — needs it to exist.

use std::sync::{Arc, Mutex};
use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::io::{NullSink, OutputSink, SharedSink, VecSink};
use vm_core::value::Value;

fn var(name: &str) -> Operand {
    Operand::Var(name.to_string())
}

fn int(n: i64) -> Operand {
    Operand::Int(n)
}

fn call_builtin(dest: &str, name: &str, args: Vec<Operand>) -> IIRInstr {
    let mut srcs = vec![var(name)];
    srcs.extend(args);
    IIRInstr::new("call_builtin", Some(dest.to_string()), srcs, "any")
}

/// Run `main` on a fresh VM with `sink` installed, returning the sink for
/// reading plus the program outcome.
fn run_with_sink(
    sink: SharedSink,
    instrs: Vec<IIRInstr>,
) -> (SharedSink, Result<Option<Value>, VMError>) {
    let mut vm = VMCore::new();
    vm.set_output_sink(sink.clone());
    let f = IIRFunction::new("main", vec![], "any", instrs);
    let mut m = IIRModule::new("io", "io");
    m.add_or_replace(f);
    let out = vm.execute(&mut m, "main", &[]);
    (sink, out)
}

fn vec_sink() -> (SharedSink, VecSink) {
    let capture = VecSink::default();
    let shared: SharedSink = Arc::new(Mutex::new(capture.clone()));
    (shared, capture)
}

/// All five output builtins write to the installed sink, in program order,
/// sharing one ordered stream.
#[test]
fn output_goes_to_the_installed_sink_in_order() {
    let (shared, capture) = vec_sink();
    let instrs = vec![
        call_builtin("a", "print_i64", vec![int(1)]),
        call_builtin("b", "write_i64", vec![int(2)]),
        call_builtin("c", "putchar", vec![int(65)]),
        call_builtin("d", "print", vec![int(3)]),
        IIRInstr::new("ret", None, vec![var("d")], "any"),
    ];
    let (_, out) = run_with_sink(shared, instrs);
    out.unwrap().unwrap();
    // print_i64(1)="1\n", write_i64(2)="2", putchar(65)="A", print(3)="3\n".
    assert_eq!(capture.bytes(), b"1\n2A3\n");
}

/// Swapping the sink rebinds every builtin: later output lands only in the
/// new sink, never split across both.
#[test]
fn swapping_the_sink_rebinds_every_builtin() {
    let (first_shared, first) = vec_sink();
    let (second_shared, second) = vec_sink();
    let mut vm = VMCore::new();
    vm.set_output_sink(first_shared);
    let prog = || {
        let f = IIRFunction::new(
            "main",
            vec![],
            "any",
            vec![
                call_builtin("a", "print_i64", vec![int(7)]),
                call_builtin("b", "putchar", vec![int(66)]),
                IIRInstr::new("ret", None, vec![var("b")], "any"),
            ],
        );
        let mut m = IIRModule::new("io", "io");
        m.add_or_replace(f);
        m
    };
    let mut m1 = prog();
    vm.execute(&mut m1, "main", &[]).unwrap().unwrap();
    vm.set_output_sink(second_shared);
    let mut m2 = prog();
    vm.execute(&mut m2, "main", &[]).unwrap().unwrap();
    assert_eq!(first.bytes(), b"7\nB");
    assert_eq!(second.bytes(), b"7\nB");
}

/// A poisoned sink lock never becomes an output failure: the guard is
/// recovered and the program's bytes still land, in order.
#[test]
fn poisoned_sink_lock_still_delivers_output() {
    let (shared, capture) = vec_sink();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _held = shared.lock().unwrap();
        panic!("poison the shared sink");
    }));
    assert!(shared.is_poisoned());
    let instrs = vec![
        call_builtin("a", "print_i64", vec![int(9)]),
        IIRInstr::new("ret", None, vec![var("a")], "any"),
    ];
    let (_, out) = run_with_sink(shared, instrs);
    out.unwrap().unwrap();
    assert_eq!(capture.bytes(), b"9\n");
}

/// The null sink discards everything and never fails: the no-output target
/// (browser tab, bare metal without UART) runs output programs cleanly.
#[test]
fn null_sink_discards_output_and_never_fails() {
    let shared: SharedSink = Arc::new(Mutex::new(NullSink));
    let instrs = vec![
        call_builtin("a", "print_i64", vec![int(1)]),
        call_builtin("b", "print", vec![int(2)]),
        IIRInstr::new("ret", None, vec![var("b")], "any"),
    ];
    let (_, out) = run_with_sink(shared, instrs);
    out.unwrap().unwrap();
}

/// A sink whose writes fail: the failure surfaces as the builtin's typed
/// error — the fault-injection path for output. Nothing panics.
#[test]
fn failing_sink_write_surfaces_a_typed_error() {
    struct FailWrite;
    impl OutputSink for FailWrite {
        fn write_bytes(&mut self, _b: &[u8]) -> Result<(), String> {
            Err("boom".into())
        }
        fn flush(&mut self) -> Result<(), String> {
            Ok(())
        }
    }
    let shared: SharedSink = Arc::new(Mutex::new(FailWrite));
    let instrs = vec![
        call_builtin("a", "print_i64", vec![int(1)]),
        IIRInstr::new("ret", None, vec![var("a")], "any"),
    ];
    let (_, out) = run_with_sink(shared, instrs);
    assert!(
        matches!(&out, Err(VMError::Custom(msg)) if msg == "print_i64 write failed: boom"),
        "got {out:?}"
    );
}

/// A sink whose flush fails: same typed-error contract as a failed write.
#[test]
fn failing_sink_flush_surfaces_a_typed_error() {
    struct FailFlush;
    impl OutputSink for FailFlush {
        fn write_bytes(&mut self, _b: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn flush(&mut self) -> Result<(), String> {
            Err("stuck".into())
        }
    }
    let shared: SharedSink = Arc::new(Mutex::new(FailFlush));
    let instrs = vec![
        call_builtin("a", "putchar", vec![int(65)]),
        IIRInstr::new("ret", None, vec![var("a")], "any"),
    ];
    let (_, out) = run_with_sink(shared, instrs);
    assert!(
        matches!(&out, Err(VMError::Custom(msg)) if msg == "putchar write failed: stuck"),
        "got {out:?}"
    );
}
