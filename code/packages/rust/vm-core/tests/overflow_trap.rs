//! LANG83 amendment A1 / LANG107 §3.5: integer overflow traps (#22826).
//!
//! Every plain integer op, at every width that is range-checked, is run at the
//! edges of its type. One past an edge must be the typed
//! `VMError::Trap { kind: "Trap.Overflow" }` in debug and release alike; the
//! edge itself must be a value. The operands go through `const` instructions so
//! the whole program is ordinary IIR.

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use vm_core::{Value, VMCore, VMError};

/// Run `r = op(srcs…)` at `ty` and return `r`.
fn run(op: &str, ty: &str, srcs: &[i64]) -> Result<Value, VMError> {
    let mut body: Vec<IIRInstr> = srcs
        .iter()
        .enumerate()
        .map(|(i, x)| IIRInstr::new("const", Some(format!("a{i}")), vec![Operand::Int(*x)], "i64"))
        .collect();
    let vars = (0..srcs.len()).map(|i| Operand::Var(format!("a{i}"))).collect();
    body.push(IIRInstr::new(op, Some("r".into()), vars, ty));
    body.push(IIRInstr::new("ret", None, vec![Operand::Var("r".into())], ty));
    let mut m = IIRModule::new("overflow", "test");
    m.add_or_replace(IIRFunction::new("main", vec![], ty, body));
    VMCore::new().execute(&mut m, "main", &[]).map(|v| v.expect("main returns a value"))
}

#[track_caller]
fn traps(op: &str, ty: &str, srcs: &[i64]) {
    match run(op, ty, srcs) {
        Err(VMError::Trap { kind }) => assert_eq!(kind, "Trap.Overflow", "{op} {ty} {srcs:?}"),
        other => panic!("{op} {ty} {srcs:?}: expected Trap.Overflow, got {other:?}"),
    }
}

#[track_caller]
fn gives(op: &str, ty: &str, srcs: &[i64], want: i64) {
    match run(op, ty, srcs) {
        Ok(v) => assert_eq!(v, Value::Int(want), "{op} {ty} {srcs:?}"),
        Err(e) => panic!("{op} {ty} {srcs:?}: expected {want}, got {e:?}"),
    }
}

/// `(hint, MIN, MAX, bits)` for every range-checked width. `any` and `u64`
/// are checked as `i64`.
const CHECKED: &[(&str, i64, i64, i64)] = &[
    ("i8", i8::MIN as i64, i8::MAX as i64, 8),
    ("i16", i16::MIN as i64, i16::MAX as i64, 16),
    ("i32", i32::MIN as i64, i32::MAX as i64, 32),
    ("i64", i64::MIN, i64::MAX, 64),
    ("any", i64::MIN, i64::MAX, 64),
    ("u64", i64::MIN, i64::MAX, 64),
];

#[test]
fn add_sub_mul_neg_trap_one_past_each_edge() {
    for &(ty, min, max, _) in CHECKED {
        gives("add", ty, &[max, 0], max);
        traps("add", ty, &[max, 1]);
        traps("add", ty, &[min, -1]);
        gives("sub", ty, &[min, 0], min);
        traps("sub", ty, &[min, 1]);
        traps("sub", ty, &[max, -1]);
        gives("mul", ty, &[max, 1], max);
        traps("mul", ty, &[max, 2]);
        traps("mul", ty, &[min, -1]);
        gives("neg", ty, &[max], min + 1);
        traps("neg", ty, &[min]);
    }
}

#[test]
fn div_and_mod_at_min_by_minus_one() {
    for &(ty, min, max, _) in CHECKED {
        traps("div", ty, &[min, -1]);
        gives("div", ty, &[max, -1], min + 1);
        gives("mod", ty, &[min, -1], 0);
        for op in ["div", "mod"] {
            assert!(matches!(run(op, ty, &[1, 0]), Err(VMError::DivisionByZero)), "{op} {ty}");
        }
    }
}

#[test]
fn shifts_trap_on_out_of_range_amounts_and_lost_bits() {
    for &(ty, min, _, bits) in CHECKED {
        gives("shl", ty, &[-1, bits - 1], min);
        traps("shl", ty, &[1, bits - 1]);
        traps("shl", ty, &[1, bits]);
        traps("shl", ty, &[1, -1]);
        gives("shr", ty, &[min, bits - 1], -1);
        traps("shr", ty, &[1, bits]);
        traps("shr", ty, &[1, -1]);
        traps("shr", ty, &[1, i64::MIN]);
    }
}

/// Transitional: the unsigned narrow hints still wrap until `int_*_wrap`
/// exists (see `vm_core::int_ops`). This pins that no program that relies on
/// the wrap started trapping, including a `u32` product that needs 64 bits
/// (it used to panic in a debug build).
#[test]
fn unsigned_narrow_hints_wrap() {
    gives("add", "u4", &[15, 1], 0);
    gives("add", "u8", &[200, 100], 44);
    gives("sub", "u16", &[0, 1], 0xFFFF);
    gives("mul", "u32", &[0xFFFF_FFFF, 0xFFFF_FFFF], 1);
    gives("neg", "u8", &[1], 0xFF);
    gives("shl", "u8", &[1, 8], 0);
}

/// A trapping op assigns nothing and the trap ends the run.
#[test]
fn a_trap_in_a_callee_ends_the_whole_run() {
    let callee = IIRFunction::new(
        "f",
        vec![("x".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new("add", Some("r".into()), vec![Operand::Var("x".into()), Operand::Int(1)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(i64::MAX)], "i64"),
            IIRInstr::new("call", Some("r".into()), vec![Operand::Var("f".into()), Operand::Var("a".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Int(0)], "i64"),
        ],
    );
    let mut m = IIRModule::new("overflow", "test");
    m.add_or_replace(callee);
    m.add_or_replace(main);
    let result = VMCore::new().execute(&mut m, "main", &[]);
    assert!(matches!(&result, Err(VMError::Trap { kind }) if kind == "Trap.Overflow"), "{result:?}");
}

/// A shift of something that is not an integer is a typed error; it used to
/// read the operand as 0.
#[test]
fn shifting_a_non_integer_is_a_type_error() {
    for op in ["shl", "shr"] {
        for operands in [["s", "n"], ["n", "s"]] {
            let body = vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("x".into())], "str"),
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new(
                    op,
                    Some("r".into()),
                    operands.iter().map(|n| Operand::Var((*n).into())).collect(),
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ];
            let mut m = IIRModule::new("shift", "test");
            m.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
            match VMCore::new().execute(&mut m, "main", &[]) {
                Err(VMError::TypeError { actual, context, .. }) => {
                    assert_eq!((actual.as_str(), context.as_str()), ("str", op));
                }
                other => panic!("{op}: expected TypeError, got {other:?}"),
            }
        }
    }
}
