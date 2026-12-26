//! Resumable compiled functions (`vm_core::compiled`): a compiled frame is an
//! ordinary VM frame. The activations here are written by hand, so these
//! tests are about the VM's side of the contract only.

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use vm_core::dispatch::CompiledContext;
use vm_core::{Activation, CompiledStep, VMCore, VMError, Value};

/// `down(n)`: if `n <= 0` return `n`, else return `down(n - 1)`. Three
/// "instructions" a level, counted like the interpreter's.
#[derive(Debug)]
struct Down {
    n: i64,
    waiting: bool,
}

impl Activation for Down {
    fn resume(
        &mut self,
        cx: &mut CompiledContext<'_>,
        returned: Option<Value>,
    ) -> Result<CompiledStep, VMError> {
        if self.waiting {
            let value = returned.expect("the callee returned a value");
            cx.step(None)?;
            return Ok(CompiledStep::Return(value));
        }
        cx.step(Some("t"))?;
        if self.n <= 0 {
            cx.step(None)?;
            return Ok(CompiledStep::Return(Value::Int(self.n)));
        }
        self.waiting = true;
        Ok(CompiledStep::Call {
            callee: "down".into(),
            args: vec![Value::Int(self.n - 1)],
            dest: Some("r".into()),
        })
    }
}

fn module() -> IIRModule {
    let var = |n: &str| Operand::Var(n.into());
    let body = vec![
        IIRInstr::new("cmp_le", Some("t".into()), vec![var("n"), Operand::Int(0)], "bool"),
        IIRInstr::new("jmp_if_false", None, vec![var("t"), var("more")], "void"),
        IIRInstr::new("ret", None, vec![var("n")], "i64"),
        IIRInstr::new("label", None, vec![var("more")], "void"),
        IIRInstr::new("sub", Some("m".into()), vec![var("n"), Operand::Int(1)], "i64"),
        IIRInstr::new("call", Some("r".into()), vec![var("down"), var("m")], "i64"),
        IIRInstr::new("ret", None, vec![var("r")], "i64"),
    ];
    let mut module = IIRModule::new("m", "test");
    module.add_or_replace(IIRFunction::new("down", vec![("n".into(), "i64".into())], "i64", body));
    module
}

fn compiled_vm(declines_below: i64) -> VMCore {
    let mut vm = VMCore::new();
    vm.register_compiled_function("down", move |args, _globals| match args {
        [Value::Int(n)] if *n >= declines_below => {
            Some(Box::new(Down { n: *n, waiting: false }) as Box<dyn Activation>)
        }
        _ => None,
    });
    vm
}

#[test]
fn a_compiled_entry_and_its_calls_run_in_vm_frames() {
    let mut vm = compiled_vm(0);
    let result = vm.execute(&mut module(), "down", &[Value::Int(40)]).unwrap();
    assert_eq!(result, Some(Value::Int(0)));
    assert_eq!(vm.metrics_jit_hits(), 41);
}

/// A declined activation is interpreted in the frame it would have had, and
/// the interpreter's callees can be compiled again.
#[test]
fn a_declined_call_is_interpreted_and_its_result_reaches_the_compiled_caller() {
    let mut vm = compiled_vm(5);
    let result = vm.execute(&mut module(), "down", &[Value::Int(40)]).unwrap();
    assert_eq!(result, Some(Value::Int(0)));
    assert_eq!(vm.metrics_jit_hits(), 36);
}

/// Unbounded recursion ends in the VM's own error at its own depth, without
/// a native stack frame per level (the test thread's stack is small).
#[test]
fn compiled_recursion_stops_at_max_frames() {
    let deep = |vm: &mut VMCore| vm.execute(&mut module(), "down", &[Value::Int(i64::MAX)]);
    let compiled = deep(&mut compiled_vm(0)).unwrap_err().to_string();
    let interpreted = deep(&mut VMCore::new()).unwrap_err().to_string();
    assert_eq!(compiled, interpreted);
    assert_eq!(compiled, r#"call stack depth 512 exceeded calling "down""#);
}
