//! End-to-end JIT tests that exercise the REAL `BasicCirJit` backend
//! (not `NullBackend`).
//!
//! `tests/jit_smoke.rs` proves the IIR flows through the JIT chain even
//! with a no-op backend.  This file is the **real-JIT** counterpart:
//! we hand `JITCore` a `BasicCirJit` instance and assert that the
//! compiled bytecode produces the same observable output as the
//! interpreter path.
//!
//! ## What gets exercised
//!
//! - `BasicCirJit::compile` translates BASIC's specialised CIR
//!   (`const_i64`, `add_i64`, `cmp_*_i64`, `jmp`, `jmp_if_false`,
//!   `call_builtin "print_i64"`, `ret_void`) into a packed bytecode.
//! - `BasicCirJit::run` interprets that bytecode in a tight loop and
//!   pushes printed integers into the shared `Arc<Mutex<Vec<i64>>>`
//!   output buffer.
//! - `JITCore` invokes `compile` once (BASIC's main is FullyTyped, so
//!   the threshold-zero path fires before the first interpreted call)
//!   and routes subsequent dispatches through the compiled handler.
//!
//! ## Why a separate file?
//!
//! Keeping the real-JIT tests separate from the NullBackend smoke tests
//! lets us flip between the two backends without recompiling tests, and
//! makes it easy to compare bytecode-JIT-only output (this file) with
//! interpreter-only output (jit_smoke.rs).

use std::sync::{Arc, Mutex};

use dartmouth_basic_iir_compiler::{compile_source, BasicCirJit};
use jit_core::core::JITCore;
use vm_core::core::VMCore;

/// The one capability a test run is granted: a byte output that records.
struct Sink(Arc<Mutex<Vec<u8>>>);

impl vm_core::ByteOutput for Sink {
    fn write_byte(&mut self, byte: u8) -> Result<(), vm_core::HostError> {
        self.0.lock().unwrap().push(byte);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), vm_core::HostError> {
        Ok(())
    }
}

/// Run a BASIC source through the JIT chain backed by `BasicCirJit` and
/// return everything the program PRINTed.  Each `PRINT n` becomes one
/// entry in the returned vec.
fn run_with_real_jit(source: &str) -> String {
    let mut module = compile_source(source, "real_jit_demo")
        .expect("BASIC source must compile");

    // Sanity: the main function must be FullyTyped, otherwise jit-core
    // won't fire its threshold-zero compile path.
    let main = module.functions.iter()
        .find(|f| f.name == "main")
        .expect("BASIC module must have a `main` function");
    assert_eq!(
        main.type_status,
        interpreter_ir::function::FunctionTypeStatus::FullyTyped,
        "BASIC's main must be FullyTyped for the JIT threshold-zero \
         compile path to fire; got: {:?}", main.type_status,
    );

    // PRINT writes bytes. The lowered module's prelude calls are outside
    // `BasicCirJit`'s arithmetic vocabulary, so those functions run on the
    // interpreter, which writes through this sink.
    iir_builtin_lowering::lower_core_io(&mut module).expect("core I/O lowering");
    let chars: Arc<Mutex<Vec<u8>>> = Arc::default();
    let mut vm = VMCore::new();
    vm.set_byte_output(Sink(Arc::clone(&chars)));

    let steps: Arc<Mutex<u64>> = Arc::new(Mutex::new(0));
    let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let backend = BasicCirJit::new(Arc::clone(&steps), Arc::clone(&error), None);
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    jit.execute_with_jit(&mut vm, &mut module, "main", &[])
        .expect("JIT execution must succeed");

    // Surface any JIT-side error so test failures are diagnostic.
    if let Some(msg) = error.lock().unwrap().clone() {
        panic!("BasicCirJit reported runtime error: {msg}");
    }

    // Bind the cloned bytes to a local first so the `MutexGuard` temporary is
    // dropped here (before `chars` goes out of scope at the closing brace) —
    // a tail `chars.lock().unwrap().clone()` expression holds the guard until
    // the block ends, which older rustc rejects (E0597).
    let bytes = chars.lock().unwrap().clone();
    String::from_utf8(bytes).expect("BASIC PRINT output must be valid UTF-8")
}

/// Smallest possible PRINT test through the real JIT.
#[test]
fn real_jit_basic_print_42() {
    let got = run_with_real_jit("10 PRINT 42\n20 END\n");
    assert_eq!(got, "42\n",
        "BasicCirJit should print `42` + newline, got {got:?}");
}

#[test]
fn real_jit_basic_print_string_literal_falls_back_to_vm() {
    let mut module = compile_source("10 PRINT \"HELLO\"\n20 END\n", "real_jit_string")
        .expect("BASIC source must compile");
    let chars: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let mut vm = VMCore::new();
    iir_builtin_lowering::lower_core_io(&mut module).expect("core I/O lowering");
    vm.set_byte_output(Sink(Arc::clone(&chars)));
    let backend = BasicCirJit::new(Arc::default(), Arc::default(), None);
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    jit.execute_with_jit(&mut vm, &mut module, "main", &[])
        .expect("string PRINT should run through interpreter fallback");

    assert!(
        !jit.is_compiled("main"),
        "BasicCirJit is i64-only; string PRINT should not install a bytecode handler"
    );
    let got = String::from_utf8(chars.lock().unwrap().clone()).unwrap();
    assert_eq!(got, "HELLO\n");
}

/// LET + arithmetic + PRINT through the real JIT.
#[test]
fn real_jit_basic_let_arithmetic_print() {
    let src = "10 LET A = 30\n\
               20 LET B = 12\n\
               30 PRINT A + B\n\
               40 END\n";
    let got = run_with_real_jit(src);
    assert_eq!(got, "42\n",
        "BasicCirJit should print `42` from 30 + 12, got {got:?}");
}

/// FOR / NEXT through the real JIT — exercises `jmp` / `jmp_if_false` /
/// `add_i64` / `cmp_le_i64` in the bytecode interpreter.
#[test]
fn real_jit_basic_for_loop_prints_1_2_3() {
    let src = "10 FOR I = 1 TO 3\n\
               20 PRINT I\n\
               30 NEXT I\n\
               40 END\n";
    let got = run_with_real_jit(src);
    assert_eq!(got, "1\n2\n3\n",
        "BasicCirJit should print 1,2,3 (each on its own line) from FOR I = 1 TO 3, got {got:?}");
}

/// IF / GOTO through the real JIT — exercises `cmp_gt_i64` +
/// `jmp_if_true` + forward jmp.
#[test]
fn real_jit_basic_if_then_goto() {
    let src = "10 LET A = 7\n\
               20 IF A > 5 THEN 100\n\
               30 PRINT 0\n\
               40 END\n\
               100 PRINT A\n\
               110 END\n";
    let got = run_with_real_jit(src);
    assert_eq!(got, "7\n",
        "BasicCirJit should print `7` from IF A > 5 THEN 100, got {got:?}");
}

/// Multiplication via PRINT.  Exercises `mul_i64`.
#[test]
fn real_jit_basic_multiplication() {
    let src = "10 LET A = 6\n\
               20 LET B = 7\n\
               30 PRINT A * B\n\
               40 END\n";
    let got = run_with_real_jit(src);
    assert_eq!(got, "42\n",
        "BasicCirJit should print `42` from 6 * 7, got {got:?}");
}

/// Two-iteration FOR with arithmetic in the body — proves the
/// backward jump and step counter work over multiple iterations.
#[test]
fn real_jit_basic_for_loop_accumulator() {
    let src = "10 LET S = 0\n\
               20 FOR I = 1 TO 5\n\
               30 LET S = S + I\n\
               40 NEXT I\n\
               50 PRINT S\n\
               60 END\n";
    let got = run_with_real_jit(src);
    // 1 + 2 + 3 + 4 + 5 = 15
    assert_eq!(got, "15\n",
        "BasicCirJit should compute 1+2+3+4+5 = 15, got {got:?}");
}
