//! Integer overflow traps identically on the interpreter and the compiled
//! tier (#22826), and the CIR optimizer in front of the compiled tier neither
//! folds nor deletes a trapping op (#22868).
//!
//! # The differential
//!
//! Each case runs one `r = op(a, b)` twice: interpreted by `vm-core`, and
//! compiled by `JITCore` + `GenericCirJit`. The two results, value or trap,
//! must be equal. It is run in two shapes:
//!
//! | shape | operands | what it exercises |
//! |-------|----------|-------------------|
//! | parameters | unknown at compile time | the compiled opcodes |
//! | literals | `const` in the same function | the optimizer's constant fold |
//!
//! The expected column is written by hand, so two engines that are wrong in
//! the same way still fail.

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use jit_core::core::JITCore;
use jit_core::generic_jit::GenericCirJit;
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::value::Value;

/// What a run did: a value, or how it ended.
#[derive(Debug, PartialEq)]
enum Outcome {
    Value(i64),
    Trap(String),
    DivByZero,
}

fn outcome(result: Result<Option<Value>, VMError>) -> Outcome {
    match result {
        Ok(Some(v)) => Outcome::Value(v.as_i64().expect("an integer result")),
        Err(VMError::Trap { kind }) => Outcome::Trap(kind),
        Err(VMError::DivisionByZero) => Outcome::DivByZero,
        other => panic!("unexpected result {other:?}"),
    }
}

fn overflow() -> Outcome {
    Outcome::Trap("Trap.Overflow".to_string())
}

fn var(n: &str) -> Operand {
    Operand::Var(n.into())
}

/// `f(a, b)` (or `f()` with `a`, `b` as constants) computing `op` at `ty`.
/// `used` says whether the result is returned; if not, the op is dead code.
fn module(op: &str, ty: &str, operands: &[i64], literal: bool, used: bool) -> IIRModule {
    let names = ["a", "b"];
    let names = &names[..operands.len()];
    let mut body: Vec<IIRInstr> = Vec::new();
    let mut params = Vec::new();
    for (name, x) in names.iter().zip(operands) {
        if literal {
            body.push(IIRInstr::new("const", Some(name.to_string()), vec![Operand::Int(*x)], ty));
        } else {
            params.push((name.to_string(), ty.to_string()));
        }
    }
    body.push(IIRInstr::new(op, Some("r".into()), names.iter().map(|n| var(n)).collect(), ty));
    if !used {
        body.push(IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], ty));
    }
    body.push(IIRInstr::new("ret", None, vec![var("r")], ty));
    let mut m = IIRModule::new("overflow", "test");
    m.add_or_replace(IIRFunction::new("f", params, ty, body));
    m
}

fn args(operands: &[i64], literal: bool) -> Vec<Value> {
    if literal { vec![] } else { operands.iter().map(|x| Value::Int(*x)).collect() }
}

fn interpreted(mut m: IIRModule, args: &[Value]) -> Outcome {
    outcome(VMCore::new().execute(&mut m, "f", args))
}

/// Compile `f` and run the compiled code. Panics if `f` did not compile, so a
/// case can never pass by falling back to the interpreter.
fn compiled(mut m: IIRModule, args: &[Value]) -> Outcome {
    let mut vm = VMCore::new();
    let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
    assert!(jit.compile(&mut vm, &m, "f").expect("compile"), "f must compile");
    outcome(jit.execute(&mut vm, &mut m, "f", args))
}

/// Run one case on both engines, in both shapes, used and unused.
#[track_caller]
fn check(op: &str, ty: &str, operands: &[i64], want: Outcome) {
    for literal in [false, true] {
        for used in [true, false] {
            let a = args(operands, literal);
            // A dead op still traps; a dead op that succeeds leaves 0.
            let want = match (&want, used) {
                (Outcome::Value(_), false) => Outcome::Value(0),
                (Outcome::Value(v), true) => Outcome::Value(*v),
                (Outcome::Trap(k), _) => Outcome::Trap(k.clone()),
                (Outcome::DivByZero, _) => Outcome::DivByZero,
            };
            let at = format!("{op} {ty} {operands:?} literal={literal} used={used}");
            assert_eq!(interpreted(module(op, ty, operands, literal, used), &a), want, "vm: {at}");
            assert_eq!(compiled(module(op, ty, operands, literal, used), &a), want, "jit: {at}");
        }
    }
}

const CHECKED: &[(&str, i64, i64)] = &[
    ("i8", i8::MIN as i64, i8::MAX as i64),
    ("i16", i16::MIN as i64, i16::MAX as i64),
    ("i32", i32::MIN as i64, i32::MAX as i64),
    ("i64", i64::MIN, i64::MAX),
    ("u64", i64::MIN, i64::MAX),
];

#[test]
fn add_at_the_edges() {
    for &(ty, min, max) in CHECKED {
        check("add", ty, &[max, 0], Outcome::Value(max));
        check("add", ty, &[max, 1], overflow());
        check("add", ty, &[min, -1], overflow());
    }
}

#[test]
fn sub_at_the_edges() {
    for &(ty, min, max) in CHECKED {
        check("sub", ty, &[min, 0], Outcome::Value(min));
        check("sub", ty, &[min, 1], overflow());
        check("sub", ty, &[max, -1], overflow());
    }
}

#[test]
fn mul_at_the_edges() {
    for &(ty, min, max) in CHECKED {
        check("mul", ty, &[max, 1], Outcome::Value(max));
        check("mul", ty, &[max, 2], overflow());
        check("mul", ty, &[min, -1], overflow());
    }
}

#[test]
fn neg_at_the_edges() {
    for &(ty, min, max) in CHECKED {
        check("neg", ty, &[max], Outcome::Value(min + 1));
        check("neg", ty, &[min], overflow());
    }
}

#[test]
fn div_at_the_edges() {
    for &(ty, min, max) in CHECKED {
        check("div", ty, &[max, -1], Outcome::Value(min + 1));
        check("div", ty, &[min, -1], overflow());
        check("div", ty, &[min, 0], Outcome::DivByZero);
    }
}

#[test]
fn unsigned_narrow_widths_wrap_on_both_engines() {
    // (`u4` parameters are not compiled: `register_param_type` has no `u4`.)
    check("add", "u16", &[0xFFFF, 3], Outcome::Value(2));
    check("add", "u8", &[200, 100], Outcome::Value(44));
    check("sub", "u16", &[0, 1], Outcome::Value(0xFFFF));
    check("mul", "u32", &[0xFFFF_FFFF, 0xFFFF_FFFF], Outcome::Value(1));
    check("neg", "u8", &[5], Outcome::Value(251));
    check("div", "u8", &[1, 0], Outcome::DivByZero);
}

/// `shl`, `shr` and `mod` are not compiled by `GenericCirJit`: the function
/// stays on the interpreter. What must hold is that the optimizer in front of
/// the compiler did not fold a trapping one away, which `JITCore::execute`
/// would show as a value.
#[test]
fn ops_the_jit_leaves_to_the_interpreter_still_trap() {
    for (op, operands, want) in [
        ("shl", [1, 64], overflow()),
        ("shl", [1, 63], overflow()),
        ("shr", [1, -1], overflow()),
        ("mod", [1, 0], Outcome::DivByZero),
    ] {
        for literal in [false, true] {
            let mut m = module(op, "i64", &operands, literal, false);
            let mut vm = VMCore::new();
            let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
            let a = args(&operands, literal);
            assert_eq!(outcome(jit.execute_with_jit(&mut vm, &mut m, "f", &a)), want, "{op}");
        }
    }
}

/// The deprecated `i64_*_ovf` aliases are never folded and never deleted.
#[test]
fn overflow_aliases_trap_on_both_engines() {
    check("i64_add_ovf", "i64", &[i64::MAX, 1], overflow());
    check("i64_sub_ovf", "i64", &[i64::MIN, 1], overflow());
    check("i64_mul_ovf", "i64", &[i64::MAX, 2], overflow());
    check("i64_neg_ovf", "i64", &[i64::MIN], overflow());
}

/// A call to the `+` builtin on small values may be profiled as `u8`; the
/// compiled tier must still compute on i64 (no wrap at 256, no early trap) and
/// trap where the builtin does.
#[test]
fn operator_builtin_lowering_is_i64_whatever_was_observed() {
    let build = || {
        let mut call = IIRInstr::new(
            "call_builtin",
            Some("r".into()),
            vec![var("+"), var("a"), var("b")],
            "any",
        );
        for _ in 0..10 {
            call.record_observation("u8");
        }
        let mut m = IIRModule::new("overflow", "test");
        m.add_or_replace(IIRFunction::new(
            "f",
            vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
            "i64",
            vec![call, IIRInstr::new("ret", None, vec![var("r")], "i64")],
        ));
        m
    };
    for (a, b, want) in [(200, 100, Outcome::Value(300)), (i64::MAX, 1, overflow())] {
        let a = [Value::Int(a), Value::Int(b)];
        assert_eq!(interpreted(build(), &a), want, "vm");
        assert_eq!(compiled(build(), &a), want, "jit");
    }
}

/// `VMCore::with_u8_wrap` reduces every result modulo 256, which
/// `GenericCirJit` does not model, so enabling the JIT must change nothing.
#[test]
fn a_u8_wrap_vm_gives_the_same_result_with_the_jit_enabled() {
    for (ty, operands, want) in [
        ("i64", [200, 100], 44),
        ("i64", [i64::MAX, 1], 0),
        ("i8", [100, 100], 200),
    ] {
        for literal in [false, true] {
            let at = format!("add {ty} {operands:?} literal={literal}");
            let a = args(&operands, literal);
            let m = || module("add", ty, &operands, literal, true);

            let interpreted = outcome(VMCore::with_u8_wrap().execute(&mut m(), "f", &a));
            assert_eq!(interpreted, Outcome::Value(want), "vm: {at}");

            let mut vm = VMCore::with_u8_wrap();
            let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
            let mut program = m();
            assert_eq!(outcome(jit.execute_with_jit(&mut vm, &mut program, "f", &a)), Outcome::Value(want), "eager: {at}");
            assert!(!jit.compile(&mut vm, &program, "f").expect("compile"), "{at}");
            assert_eq!(outcome(jit.execute(&mut vm, &mut program, "f", &a)), Outcome::Value(want), "jit: {at}");

            // Code compiled for a full-width VM is not run for a wrapping one.
            let mut full = VMCore::new();
            let mut jit = JITCore::new(&mut full, Box::new(GenericCirJit::new()));
            assert!(jit.compile(&mut full, &program, "f").expect("compile"), "{at}");
            let mut wrapping = VMCore::with_u8_wrap();
            assert_eq!(outcome(jit.execute(&mut wrapping, &mut program, "f", &a)), Outcome::Value(want), "cached: {at}");
        }
    }
}
