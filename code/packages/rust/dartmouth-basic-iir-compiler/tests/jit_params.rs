//! `BasicCirJit` does not bind parameters (#22950).
//!
//! `run` ignores its `args`, so compiled code would read a parameter as 0.
//! The backend therefore leaves [`Backend::binds_params`] at `false`, and
//! `JITCore` keeps any function that has parameters on the interpreter.
//!
//! ```text
//! f(x: i64) = x + 1     f(2)
//!   interpreter            3
//!   compiled               1     (x read as 0)
//! ```
//!
//! The negative control wraps the real backend in one that claims to bind
//! parameters, and gets the 1.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use dartmouth_basic_iir_compiler::BasicCirJit;
use interpreter_ir::function::{FunctionTypeStatus, IIRFunction};
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::CIRInstr;
use jit_core::core::JITCore;
use jit_core::RefusalReason;
use vm_core::core::VMCore;
use vm_core::value::Value;

fn basic_jit() -> BasicCirJit {
    BasicCirJit::new(
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(Mutex::new(VecDeque::new())),
        Arc::new(Mutex::new(0)),
        Arc::new(Mutex::new(None)),
        None,
        None,
    )
}

/// The negative control: `BasicCirJit` with the one false claim added.
struct ClaimsToBindParams(BasicCirJit);

impl Backend for ClaimsToBindParams {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn compile(&self, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        self.0.compile(ir)
    }

    fn compile_function(&self, ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        self.0.compile_function(ctx, ir)
    }

    fn run(&self, binary: &[u8], args: &[Value]) -> Value {
        self.0.run(binary, args)
    }

    fn binds_params(&self) -> bool {
        true
    }
}

fn ins(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(str::to_string), srcs, ty)
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

/// `f(x) = x + 1`
fn add_one() -> IIRModule {
    let mut f = IIRFunction::new(
        "f",
        vec![("x".into(), "i64".into())],
        "i64",
        vec![
            ins("const", Some("one"), vec![Operand::Int(1)], "i64"),
            ins("add", Some("y"), vec![var("x"), var("one")], "i64"),
            ins("ret", None, vec![var("y")], "i64"),
        ],
    );
    f.type_status = FunctionTypeStatus::FullyTyped;
    let mut module = IIRModule::new("params", "basic");
    module.add_or_replace(f);
    module
}

/// Run `f(2)` as the entry: the result, whether `f` was compiled, and why not.
fn run(backend: Box<dyn Backend>) -> (Option<Value>, bool, Option<RefusalReason>) {
    let mut module = add_one();
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, backend);
    let result = jit
        .execute_with_jit(&mut vm, &mut module, "f", &[Value::Int(2)])
        .expect("f(2) runs");
    let report = jit.report();
    let f = report.function("f").expect("in the report");
    (result, f.compiled, f.refusal.clone())
}

#[test]
fn a_function_with_a_parameter_is_refused_and_agrees_with_the_interpreter() {
    let interpreted = VMCore::new()
        .execute(&mut add_one(), "f", &[Value::Int(2)])
        .expect("f(2) interprets");
    assert_eq!(interpreted, Some(Value::Int(3)));
    assert_eq!(
        run(Box::new(basic_jit())),
        (interpreted, false, Some(RefusalReason::ParamsNotBoundByTier))
    );
}

#[test]
fn without_the_refusal_the_parameter_reads_zero() {
    assert_eq!(
        run(Box::new(ClaimsToBindParams(basic_jit()))),
        (Some(Value::Int(1)), true, None)
    );
}
