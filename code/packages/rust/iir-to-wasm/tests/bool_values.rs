//! #21478: `bool` values at function and global boundaries execute on a real
//! wasm runtime.
//!
//! ## The shape that broke
//!
//! WASM models a `bool` as an `i32` 0/1 — in a signature, a parameter, a local.
//! A *comparison* over `i64`-modelled operands (which is what Nib emits: every
//! integer is `i64`, and the comparison's `type_hint` names its operands) leaves
//! its 0/1 widened in an `i64` local.  Three boundaries then met the wrong
//! width, and each is a validation failure ("expected I32, found I64"):
//!
//! ```text
//!   ret   <i64 local>            ; the function's result is i32
//!   call  f(<i64 local>)         ; f's parameter is i32
//!   global_store g, <i32 local>  ; every non-str/f32/f64 global is i64
//! ```
//!
//! Each test below drives one boundary end to end: lower, encode, run, check
//! the returned value.

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use iir_to_wasm::{encode_module, lower_iir_to_wasm, IIRWasmConfig};
use wasm_runtime::WasmRuntime;

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn run(functions: Vec<IIRFunction>) -> i64 {
    let m = IIRModule {
        name: "bool_values".into(),
        functions,
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let wasm = lower_iir_to_wasm(&m, &IIRWasmConfig::default()).expect("lowering failed");
    let bytes = encode_module(&wasm).expect("encoding failed");
    WasmRuntime::new()
        .load_and_run(&bytes, "main", &[])
        .expect("wasm run failed (a bool boundary must validate)")
        .first()
        .copied()
        .expect("main returns a value")
}

/// `fn gt(a, b) -> bool { return a > b; }` — the issue's reproducer.
fn gt() -> IIRFunction {
    IIRFunction::new(
        "gt",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "bool",
        vec![
            IIRInstr::new("cmp_gt", Some("c".into()), vec![var("a"), var("b")], "i64"),
            IIRInstr::new("ret", None, vec![var("c")], "bool"),
        ],
    )
}

/// `main` that calls `callee(<args>)` and branches on the `bool` result,
/// returning 7 when true and 9 when false.
fn main_branching_on_call(callee: &str, args: &[i64]) -> IIRFunction {
    let mut instrs = Vec::new();
    let mut call_srcs = vec![var(callee)];
    for (i, a) in args.iter().enumerate() {
        let name = format!("x{i}");
        instrs.push(IIRInstr::new("const", Some(name.clone()), vec![Operand::Int(*a)], "i64"));
        call_srcs.push(Operand::Var(name));
    }
    instrs.extend([
        IIRInstr::new("call", Some("r".into()), call_srcs, "bool"),
        IIRInstr::new("jmp_if_false", None, vec![var("r"), var("no")], "bool"),
        IIRInstr::new("const", Some("yes".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("ret", None, vec![var("yes")], "i64"),
        IIRInstr::new("label", None, vec![var("no")], "void"),
        IIRInstr::new("const", Some("nope".into()), vec![Operand::Int(9)], "i64"),
        IIRInstr::new("ret", None, vec![var("nope")], "i64"),
    ]);
    IIRFunction::new("main", vec![], "i64", instrs)
}

#[test]
fn bool_return_of_an_i64_comparison_runs() {
    assert_eq!(run(vec![gt(), main_branching_on_call("gt", &[200, 100])]), 7);
    assert_eq!(run(vec![gt(), main_branching_on_call("gt", &[100, 200])]), 9);
}

#[test]
fn bool_parameter_accepts_an_i64_comparison_argument() {
    // fn pick(b: bool) -> i64 { if b { return 7; } return 9; }
    let pick = IIRFunction::new("pick", vec![("b".into(), "bool".into())], "i64", vec![
        IIRInstr::new("jmp_if_false", None, vec![var("b"), var("no")], "bool"),
        IIRInstr::new("const", Some("yes".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("ret", None, vec![var("yes")], "i64"),
        IIRInstr::new("label", None, vec![var("no")], "void"),
        IIRInstr::new("const", Some("nope".into()), vec![Operand::Int(9)], "i64"),
        IIRInstr::new("ret", None, vec![var("nope")], "i64"),
    ]);
    let main = |a: i64, b: i64| {
        IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(b)], "i64"),
            // The comparison result sits in an i64 local; `pick` wants an i32.
            IIRInstr::new("cmp_gt", Some("c".into()), vec![var("a"), var("b")], "i64"),
            IIRInstr::new("call", Some("r".into()), vec![var("pick"), var("c")], "i64"),
            IIRInstr::new("ret", None, vec![var("r")], "i64"),
        ])
    };
    assert_eq!(run(vec![pick.clone(), main(200, 100)]), 7);
    assert_eq!(run(vec![pick, main(1, 2)]), 9);
}

#[test]
fn bool_static_round_trips_a_literal_and_a_comparison() {
    // static f: bool = <const>; if f { return 7; } return 9;
    let literal = |v: i64| {
        IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("t".into()), vec![Operand::Int(v)], "bool"),
            IIRInstr::new("global_store", None, vec![Operand::Str("f".into()), var("t")], "bool"),
            IIRInstr::new("global_load", Some("g".into()), vec![Operand::Str("f".into())], "bool"),
            IIRInstr::new("jmp_if_false", None, vec![var("g"), var("no")], "bool"),
            IIRInstr::new("const", Some("yes".into()), vec![Operand::Int(7)], "i64"),
            IIRInstr::new("ret", None, vec![var("yes")], "i64"),
            IIRInstr::new("label", None, vec![var("no")], "void"),
            IIRInstr::new("const", Some("nope".into()), vec![Operand::Int(9)], "i64"),
            IIRInstr::new("ret", None, vec![var("nope")], "i64"),
        ])
    };
    assert_eq!(run(vec![literal(1)]), 7);
    assert_eq!(run(vec![literal(0)]), 9);

    // f = 1 < 2;  (the stored value is an i64 comparison result)
    let compared = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("const", Some("y".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("cmp_lt", Some("c".into()), vec![var("x"), var("y")], "i64"),
        IIRInstr::new("global_store", None, vec![Operand::Str("f".into()), var("c")], "bool"),
        IIRInstr::new("global_load", Some("g".into()), vec![Operand::Str("f".into())], "bool"),
        IIRInstr::new("jmp_if_false", None, vec![var("g"), var("no")], "bool"),
        IIRInstr::new("const", Some("yes".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("ret", None, vec![var("yes")], "i64"),
        IIRInstr::new("label", None, vec![var("no")], "void"),
        IIRInstr::new("const", Some("nope".into()), vec![Operand::Int(9)], "i64"),
        IIRInstr::new("ret", None, vec![var("nope")], "i64"),
    ]);
    assert_eq!(run(vec![compared]), 7);
}

#[test]
fn word_width_mov_of_a_bool_call_result_runs() {
    // `r = mov gt(a, b)` as a short-circuit `&&` emits it: a word-width slot
    // receives an `i32` bool call result.
    let main = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(200)], "i64"),
        IIRInstr::new("const", Some("y".into()), vec![Operand::Int(100)], "i64"),
        IIRInstr::new("call", Some("b".into()), vec![var("gt"), var("x"), var("y")], "bool"),
        IIRInstr::new("mov", Some("r".into()), vec![var("b")], "i64"),
        IIRInstr::new("ret", None, vec![var("r")], "i64"),
    ]);
    assert_eq!(run(vec![gt(), main]), 1);
}
