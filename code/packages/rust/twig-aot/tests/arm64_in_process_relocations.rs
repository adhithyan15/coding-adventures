//! #22944: byte compilation refuses linker work instead of executing it.
//!
//! These architecture-neutral controls inspect compiler results only. In
//! particular, none maps or calls the unresolved ARM64 code on any host.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use twig_aot::{compile_module_to_arm64_bytes, compile_typed_module_to_arm64_bytes};

fn module(instructions: Vec<IIRInstr>) -> IIRModule {
    let mut module = IIRModule::new("relocation-control", "twig");
    module.functions.push(IIRFunction::new("main", vec![], "i64", instructions));
    module
}

fn return_value(value: i64) -> Vec<IIRInstr> {
    vec![
        IIRInstr::new("const", Some("value".into()), vec![Operand::Int(value)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("value".into())], "i64"),
    ]
}

#[test]
fn untyped_twig_runtime_calls_are_refused_before_bytes_escape() {
    let module = twig_ir_compiler::compile_source(
        "(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 10)",
        "untyped-fib",
    ).expect("valid Twig source");
    assert!(compile_module_to_arm64_bytes(&module).is_err(),
        "runtime relocations must not be discarded by the byte API");
}

#[test]
fn external_io_is_refused_by_both_byte_apis() {
    let mut instructions = return_value(42);
    instructions.insert(1, IIRInstr::new("io_out", None,
        vec![Operand::Var("value".into())], "void"));
    let module = module(instructions);
    assert!(compile_module_to_arm64_bytes(&module).is_err());
    assert!(compile_typed_module_to_arm64_bytes(&module).is_err());
}

#[test]
fn global_addresses_are_refused_by_both_byte_apis() {
    let module = module(vec![
        IIRInstr::new("global_load", Some("value".into()), vec![Operand::Str("g".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("value".into())], "i64"),
    ]);
    assert!(compile_module_to_arm64_bytes(&module).is_err());
    assert!(compile_typed_module_to_arm64_bytes(&module).is_err());
}

#[test]
fn scalar_internal_calls_remain_compilable() {
    let mut module = module(vec![
        IIRInstr::new("call", Some("value".into()), vec![Operand::Var("helper".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("value".into())], "i64"),
    ]);
    module.functions.push(IIRFunction::new("helper", vec![], "i64", return_value(42)));
    for result in [compile_module_to_arm64_bytes(&module), compile_typed_module_to_arm64_bytes(&module)] {
        let (code, offsets) = result.expect("self-contained internal call");
        assert!(!code.is_empty());
        assert!(offsets.contains_key("main") && offsets.contains_key("helper"));
    }
}
