//! P0 #21476: a void call has no value, so it lowers to a dest-less
//! `call` — the same shape as `call_builtin` and `ret_void`.
//!
//! The tests check three things:
//!
//! 1. **Statement**: `g();` emits `call` with `dest: None` and the VM
//!    runs the program to the right answer.
//! 2. **Sub-expression**: using a void call as a value is refused by
//!    the type checker (E23), so the lowering's unbound-name fallback
//!    is never reached from checked source.
//! 3. **Static**: a void helper that writes a static lowers dest-less
//!    and the write is observed.
//!
//! The LLVM/WASM/CLR breakage (a named void instruction is invalid IR)
//! is covered by the `lang-aot` matrix rows; here we pin the IIR shape
//! all three backends consume.

use nib_iir_compiler::compile_source;
use vm_core::core::VMCore;

fn calls_of(src: &str, f: &str) -> Vec<(Option<String>, String)> {
    let m = compile_source(src, "voidcalls").expect("compiles");
    m.functions
        .iter()
        .find(|func| func.name == f)
        .unwrap_or_else(|| panic!("no function {f}"))
        .instructions
        .iter()
        .filter(|i| i.op == "call")
        .map(|i| (i.dest.clone(), i.type_hint.clone()))
        .collect()
}

fn run_main(src: &str) -> i64 {
    let mut m = compile_source(src, "voidcalls").expect("compiles");
    VMCore::new()
        .execute(&mut m, "main", &[])
        .unwrap()
        .and_then(|v| v.as_i64())
        .expect("an integer")
}

#[test]
fn void_call_as_statement_has_no_dest() {
    let src = "fn g() {} fn main() -> u8 { g(); return 5; }";
    assert_eq!(calls_of(src, "main"), vec![(None, "void".to_string())]);
    assert_eq!(run_main(src), 5);
}

#[test]
fn void_call_as_subexpression_is_refused() {
    let err = nib_iir_compiler::compile_source(
        "fn g() {} fn main() -> u8 { let x: u8 = g(); return x; }",
        "voidcalls",
    )
    .expect_err("a void call has no value");
    let messages = format!("{err:?}");
    assert!(messages.contains("E23"), "expected E23, got: {messages}");
}

#[test]
fn void_helper_writing_a_static_has_no_dest() {
    let src = "static c: u8 = 0; fn inc() { c = c + 1; } fn main() -> u8 { inc(); return c; }";
    assert_eq!(calls_of(src, "main"), vec![(None, "void".to_string())]);
    assert_eq!(run_main(src), 1);
}
