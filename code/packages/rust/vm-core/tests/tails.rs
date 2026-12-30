//! Tails: formatting, tracing, profiling, and dynamic builtins.
//!
//! The small, pure, eminently testable surfaces — error `Display` for every
//! variant, trace summaries, branch statistics, profiler observation, value
//! formatting edges, and the `dyn_*` builtins — each pinned by direct calls.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use vm_core::branch_stats::BranchStats;
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::profiler::VMProfiler;
use vm_core::value::Value;

fn var(name: &str) -> Operand {
    Operand::Var(name.to_string())
}

fn int(n: i64) -> Operand {
    Operand::Int(n)
}

#[test]
fn every_error_variant_formats_without_panicking() {
    let variants = vec![
        VMError::UnknownOpcode("x".into()),
        VMError::FrameOverflow {
            depth: 1,
            callee: "f".into(),
        },
        VMError::UndefinedVariable("v".into()),
        VMError::TypeError {
            expected: "i".into(),
            actual: "s".into(),
            context: "c".into(),
        },
        VMError::DivisionByZero,
        VMError::Trap {
            kind: "Trap.Overflow".into(),
        },
        VMError::UndefinedLabel {
            label: "l".into(),
            function: "f".into(),
        },
        VMError::RegisterLimitExceeded {
            function: "f".into(),
            registers: 1,
            limit: 2,
        },
        VMError::RegisterBudgetExceeded {
            function: "f".into(),
            slots: 1,
            budget: 2,
        },
        VMError::InvalidModule {
            errors: vec!["e".into()],
        },
        VMError::Custom("c".into()),
    ];
    for e in &variants {
        let s = e.to_string();
        assert!(!s.is_empty(), "{e:?} formats empty");
    }
    assert!(VMError::DivisionByZero.to_string().contains("division"));
    assert!(VMError::Trap { kind: "X".into() }.to_string().contains('X'));
}

#[test]
fn traced_execution_records_summaries_in_order() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            IIRInstr::new("const", Some("a".into()), vec![int(1)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![int(2)], "i64"),
            IIRInstr::new("add", Some("c".into()), vec![var("a"), var("b")], "i64"),
            IIRInstr::new("ret", None, vec![var("c")], "any"),
        ],
    );
    let mut m = IIRModule::new("tails", "tails");
    m.add_or_replace(f);
    let (out, trace) = VMCore::new().execute_traced(&mut m, "main", &[]).unwrap();
    assert_eq!(out, Some(Value::Int(3)));
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[0].fn_name, "main");
    assert_eq!(trace[0].frame_depth, 0);
    let s = trace[2].summary();
    assert!(s.contains("add"), "summary names the opcode: {s}");
    assert!(s.contains("main"), "summary names the function: {s}");
    // Before/after snapshots bracket the instruction.
    assert!(trace[2]
        .registers_before
        .iter()
        .any(|v| *v == Value::Int(1)));
    assert!(trace[2].registers_after.iter().any(|v| *v == Value::Int(3)));
}

#[test]
fn branch_stats_count_ratio_and_bias() {
    let mut b = BranchStats::new();
    assert_eq!(b.total(), 0);
    assert_eq!(b.taken_ratio(), 0.0);
    assert!(!b.is_biased_taken(0.85));
    assert!(!b.is_biased_not_taken(0.85));
    for _ in 0..9 {
        b.bump(true);
    }
    b.bump(false);
    assert_eq!(b.total(), 10);
    assert!((b.taken_ratio() - 0.9).abs() < 1e-9);
    assert!(b.is_biased_taken(0.85));
    assert!(!b.is_biased_not_taken(0.85));
    // A program's branches land in the VM's map.
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            IIRInstr::new("const", Some("f".into()), vec![int(1)], "i64"),
            IIRInstr::new("jmp_if_true", None, vec![var("f"), var("yes")], "any"),
            IIRInstr::new("const", Some("r".into()), vec![int(1)], "i64"),
            IIRInstr::new("jmp", None, vec![var("end")], "any"),
            IIRInstr::new("label", None, vec![var("yes")], "any"),
            IIRInstr::new("const", Some("r".into()), vec![int(2)], "i64"),
            IIRInstr::new("label", None, vec![var("end")], "any"),
            IIRInstr::new("ret", None, vec![var("r")], "any"),
        ],
    );
    let mut m = IIRModule::new("tails", "tails");
    m.add_or_replace(f);
    let mut vm = VMCore::new();
    vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    let total: u64 = vm
        .all_branch_stats()
        .values()
        .flat_map(|by_ip| by_ip.values())
        .map(|s| s.total())
        .sum();
    assert_eq!(total, 1);
}

#[test]
fn profiler_observes_any_typed_values_and_counts() {
    let mut p = VMProfiler::new();
    assert_eq!(p.total_observations(), 0);
    // Typed hints are skipped: zero profiling cost for typed programs.
    let mut typed = IIRInstr::new("const", Some("a".into()), vec![int(1)], "i64");
    p.observe(&mut typed, &Value::Int(1));
    assert_eq!(p.total_observations(), 0);
    // `any` values are recorded through the custom mapper.
    let mut p = VMProfiler::with_mapper(|v| match v {
        Value::Int(_) => "int".to_string(),
        _ => "any".to_string(),
    });
    let mut any = IIRInstr::new("const", Some("a".into()), vec![int(1)], "any");
    p.observe(&mut any, &Value::Int(1));
    assert_eq!(p.total_observations(), 1);
    let debug = format!("{p:?}");
    assert!(debug.contains("VMProfiler"));
}

#[test]
fn value_formatting_edges() {
    // Non-bool as_bool is None.
    assert_eq!(Value::Int(1).as_bool(), None);
    assert_eq!(Value::Bool(true).as_bool(), Some(true));
    // Non-UTF8 bytes escape rather than lossy-convert.
    let raw = Value::Str(vec![0xFF, 0x41].into());
    let s = format!("{raw}");
    assert!(s.contains("\\xff"), "escapes non-UTF8: {s}");
    assert_eq!(format!("{}", Value::Null), "null");
    assert!(format!("{}", Value::Bool(false)).contains("false"));
}

#[test]
fn dyn_builtins_compute_compare_and_tag() {
    use vm_core::builtins::BuiltinRegistry;
    let reg = BuiltinRegistry::new();
    // Dynamic arithmetic over ints, wrapping like the tagged model.
    assert_eq!(
        reg.call("+", &[Value::Int(2), Value::Int(3)]).unwrap(),
        Value::Int(5)
    );
    assert_eq!(
        reg.call("*", &[Value::Int(i64::MAX), Value::Int(2)])
            .unwrap(),
        Value::Int(i64::MAX.wrapping_mul(2))
    );
    // Floats compute in f64; mixed kinds are a clean type error.
    assert_eq!(
        reg.call("+", &[Value::Float(0.5), Value::Float(1.0)])
            .unwrap(),
        Value::Float(1.5)
    );
    assert!(matches!(
        reg.call("+", &[Value::Float(0.5), Value::Int(1)]),
        Err(VMError::TypeError { .. })
    ));
    // Non-numerics are clean type errors.
    assert!(matches!(
        reg.call("+", &[Value::Int(1), Value::Null]),
        Err(VMError::TypeError { .. })
    ));
    // Dynamic comparisons.
    assert_eq!(
        reg.call("<", &[Value::Int(1), Value::Int(2)]).unwrap(),
        Value::Bool(true)
    );
    assert_eq!(
        reg.call(">=", &[Value::Int(1), Value::Int(2)]).unwrap(),
        Value::Bool(false)
    );
    assert!(matches!(
        reg.call("<", &[Value::Int(1), Value::Null]),
        Err(VMError::TypeError { .. })
    ));
    // Tags, nil, pair, symbol interning (same name, same id).
    assert_eq!(
        reg.call("dyn_tag", &[Value::Int(1)]).unwrap(),
        Value::Int(0)
    );
    assert_eq!(
        reg.call("dyn_is_nil", &[Value::Null]).unwrap(),
        Value::Bool(true)
    );
    assert_eq!(
        reg.call("dyn_is_nil", &[Value::Int(0)]).unwrap(),
        Value::Bool(false)
    );
    assert_eq!(reg.call("dyn_nil", &[]).unwrap(), Value::Null);
    let s1 = reg.call("dyn_symbol", &[Value::str("abc")]).unwrap();
    let s2 = reg.call("dyn_symbol", &[Value::str("abc")]).unwrap();
    assert_eq!(s1, s2);
    // Wrong arity and wrong types are typed errors, never panics.
    assert!(matches!(reg.call("dyn_tag", &[]), Err(VMError::Custom(_))));
    assert!(matches!(
        reg.call("dyn_symbol", &[Value::Int(1)]),
        Err(VMError::TypeError { .. })
    ));
    // Over-long names are refused before anything is stored.
    let big = "x".repeat(5000);
    assert!(matches!(
        reg.call("dyn_symbol", &[Value::str(&big)]),
        Err(VMError::Custom(_))
    ));
    // Equality and predicates.
    assert_eq!(
        reg.call("=", &[Value::Int(1), Value::Int(1)]).unwrap(),
        Value::Bool(true)
    );
    assert_eq!(
        reg.call("pair?", &[Value::Null]).unwrap(),
        Value::Bool(false)
    );
    assert_eq!(
        reg.call("string-length", &[Value::str("hey")]).unwrap(),
        Value::Int(3)
    );
    assert!(matches!(
        reg.call("string-length", &[Value::Int(1)]),
        Err(VMError::TypeError { .. })
    ));
}
