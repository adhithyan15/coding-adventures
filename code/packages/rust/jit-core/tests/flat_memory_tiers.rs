//! `load_mem` / `store_mem` give the same answer on both tiers (#22978).
//!
//! The interpreter has one flat memory: it lives as long as the VM, so a
//! store made in one function is read by the next, and it keeps the whole
//! value stored.  A compiled tier with a tape of its own would differ on both
//! counts.  Each program below is run by the interpreter alone and by
//! [`JITCore`] with a [`GenericCirJit`] that has a tape configured; the two
//! results must be equal.  The JIT may get there by refusing the function or
//! by agreeing with the interpreter — the test does not care which.

use interpreter_ir::function::FunctionTypeStatus;
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use jit_core::core::JITCore;
use jit_core::generic_jit::GenericCirJit;
use vm_core::core::VMCore;
use vm_core::dispatch::FLAT_MEMORY_BYTES;
use vm_core::value::Value;

fn ins(op: &str, dest: Option<&str>, srcs: &[Operand], ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(str::to_string), srcs.to_vec(), ty)
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

/// `%a = 0; %v = 300; store_mem %a, %v` — 300 does not fit in a byte.
fn store_300() -> Vec<IIRInstr> {
    vec![
        ins("const", Some("a"), &[Operand::Int(0)], "i64"),
        ins("const", Some("v"), &[Operand::Int(300)], "i64"),
        ins("store_mem", None, &[var("a"), var("v")], "void"),
    ]
}

/// `%b = 0; %got = load_mem %b; ret %got`
fn load_and_return() -> Vec<IIRInstr> {
    vec![
        ins("const", Some("b"), &[Operand::Int(0)], "i64"),
        ins("load_mem", Some("got"), &[var("b")], "i64"),
        ins("ret", None, &[var("got")], "i64"),
    ]
}

/// A function with no parameters, marked fully typed so that `JITCore` tries
/// to compile it before the first call.  Without the mark a `store_mem` (which
/// has no result to type) leaves the function waiting to become hot, and a
/// program that calls it once never leaves the interpreter.
fn function(name: &str, body: Vec<IIRInstr>) -> IIRFunction {
    let mut f = IIRFunction::new(name, vec![], "i64", body);
    f.type_status = FunctionTypeStatus::FullyTyped;
    f
}

fn assert_tiers_agree(functions: Vec<IIRFunction>) {
    let mut module = IIRModule::new("tiers", "test");
    for f in functions {
        module.add_or_replace(f);
    }

    let interpreted = VMCore::new()
        .execute(&mut module.clone(), "main", &[])
        .expect("interpreter");

    let mut vm = VMCore::new();
    let backend = GenericCirJit::new().with_linear_memory(FLAT_MEMORY_BYTES as usize);
    let mut jit = JITCore::new(&mut vm, Box::new(backend));
    let jitted = jit
        .execute_with_jit(&mut vm, &mut module, "main", &[])
        .expect("jit");

    assert_eq!(interpreted, Some(Value::Int(300)));
    assert_eq!(jitted, interpreted);
}

/// `main() = f()`.  The store and load sit in a callee because only a called
/// function runs compiled code; the entry function is always interpreted.
#[test]
fn a_stored_value_reads_back_the_same_on_both_tiers() {
    let mut body = store_300();
    body.extend(load_and_return());
    let main = vec![
        ins("call", Some("r"), &[var("f")], "i64"),
        ins("ret", None, &[var("r")], "i64"),
    ];
    assert_tiers_agree(vec![function("f", body), function("main", main)]);
}

#[test]
fn a_store_in_one_function_is_read_by_the_next_on_both_tiers() {
    let mut write = store_300();
    write.push(ins("ret", None, &[var("a")], "i64"));
    let main = vec![
        ins("call", Some("w"), &[var("write")], "i64"),
        ins("call", Some("r"), &[var("read")], "i64"),
        ins("ret", None, &[var("r")], "i64"),
    ];
    assert_tiers_agree(vec![
        function("write", write),
        function("read", load_and_return()),
        function("main", main),
    ]);
}
