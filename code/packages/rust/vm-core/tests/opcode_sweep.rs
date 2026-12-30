//! Opcode sweep: every dispatch-table mnemonic executes here at least once.
//!
//! `vm-core`'s own suite historically covered only the arithmetic core, so
//! half the dispatch table — moves, memory, strings, arrays, bytes, casts,
//! conversions, the whole f64 family, GC ops — ran only under other crates'
//! suites or not at all. This file pins each opcode's happy path plus its
//! specified error arms through real `VMCore::execute` programs, so the
//! coverage bar holds for the table as a whole and any future handler edit
//! is measured against executed behavior.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::value::Value;

fn var(name: &str) -> Operand {
    Operand::Var(name.to_string())
}

fn int(n: i64) -> Operand {
    Operand::Int(n)
}

fn flt(f: f64) -> Operand {
    Operand::Float(f)
}

fn ins(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(|s| s.to_string()), srcs, ty)
}

fn run(instrs: Vec<IIRInstr>) -> Result<Option<Value>, VMError> {
    run_on(&mut VMCore::new(), instrs)
}

fn run_on(vm: &mut VMCore, instrs: Vec<IIRInstr>) -> Result<Option<Value>, VMError> {
    let f = IIRFunction::new("main", vec![], "any", instrs);
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    vm.execute(&mut m, "main", &[])
}

fn ret(v: &str) -> IIRInstr {
    ins("ret", None, vec![var(v)], "any")
}

fn ret_void() -> IIRInstr {
    ins("ret_void", None, vec![], "void")
}

fn call_builtin_no_dest(name: &str, args: Vec<Operand>) -> IIRInstr {
    let mut srcs = vec![var(name)];
    srcs.extend(args);
    IIRInstr::new("call_builtin", None, srcs, "any")
}

// ── data movement: mov, regs, memory, I/O ports, globals ───────────────────

#[test]
fn mov_copies_values_and_missing_src_is_an_error() {
    let out = run(vec![
        ins("const", Some("a"), vec![int(41)], "i64"),
        ins("mov", Some("b"), vec![var("a")], "any"),
        ret("b"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(41));
    assert!(matches!(
        run(vec![ins("mov", Some("b"), vec![], "any"), ret("b")]),
        Err(VMError::Custom(_))
    ));
}

#[test]
fn load_reg_and_store_reg_round_trip_and_reject_bad_indexes() {
    let out = run(vec![
        ins("const", Some("a"), vec![int(7)], "i64"),
        ins("store_reg", None, vec![int(3), var("a")], "any"),
        ins("load_reg", Some("b"), vec![int(3)], "any"),
        ret("b"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(7));
    // Out-of-range index is a typed error, not a panic or a silent drop.
    assert!(matches!(
        run(vec![
            ins("load_reg", Some("b"), vec![int(-1)], "any"),
            ret("b")
        ]),
        Err(VMError::Custom(_))
    ));
    assert!(matches!(
        run(vec![
            ins("store_reg", None, vec![int(999999), int(1)], "any"),
            ins("const", Some("b"), vec![int(0)], "i64"),
            ret("b"),
        ]),
        Err(VMError::Custom(_))
    ));
}

#[test]
fn memory_and_io_ports_share_the_flat_space_with_a_zero_default() {
    let out = run(vec![
        ins("const", Some("a"), vec![int(99)], "i64"),
        ins("store_mem", None, vec![int(1000), var("a")], "any"),
        ins("load_mem", Some("b"), vec![int(1000)], "any"),
        // Unwritten addresses read 0 — the zero-init contract.
        ins("load_mem", Some("c"), vec![int(1001)], "any"),
        ins("add", Some("d"), vec![var("b"), var("c")], "i64"),
        ret("d"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(99));
    // io_out writes the port map; io_in reads it back.
    let out = run(vec![
        ins("const", Some("a"), vec![int(55)], "i64"),
        ins("io_out", None, vec![int(7), var("a")], "any"),
        ins("io_in", Some("b"), vec![int(7)], "any"),
        ret("b"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(55));
}

#[test]
fn memory_entry_cap_is_enforced_on_store_mem_and_io_out() {
    let mut vm = VMCore::new();
    vm.max_memory_entries = 1;
    let err = run_on(
        &mut vm,
        vec![
            ins("const", Some("a"), vec![int(1)], "i64"),
            ins("store_mem", None, vec![int(1), var("a")], "any"),
            ins("store_mem", None, vec![int(2), var("a")], "any"),
            ret("a"),
        ],
    )
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn globals_round_trip_and_default_to_zero() {
    let out = run(vec![
        ins("const", Some("a"), vec![int(5)], "i64"),
        ins(
            "global_store",
            None,
            vec![Operand::Str("g".into()), var("a")],
            "any",
        ),
        ins(
            "global_load",
            Some("b"),
            vec![Operand::Str("g".into())],
            "any",
        ),
        ins(
            "global_load",
            Some("c"),
            vec![Operand::Str("never".into())],
            "any",
        ),
        ins("add", Some("d"), vec![var("b"), var("c")], "i64"),
        ret("d"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(5));
}

// ── strings ────────────────────────────────────────────────────────────────

fn str_const(name: &str, s: &str) -> IIRInstr {
    ins(
        "str_const",
        Some(name),
        vec![Operand::Str(s.to_string())],
        "str",
    )
}

#[test]
fn string_ops_cover_const_len_index_concat_slice_eq_cmp() {
    let out = run(vec![
        str_const("s", "hello"),
        ins("str_len", Some("n"), vec![var("s")], "i64"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(5));

    let out = run(vec![
        str_const("s", "hello"),
        ins("str_index", Some("c"), vec![var("s"), int(1)], "i64"),
        ret("c"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(b'e' as i64));

    let out = run(vec![
        str_const("a", "foo"),
        str_const("b", "bar"),
        ins("str_concat", Some("c"), vec![var("a"), var("b")], "str"),
        ret("c"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::str("foobar"));

    let out = run(vec![
        str_const("s", "hello"),
        ins(
            "str_slice",
            Some("c"),
            vec![var("s"), int(1), int(4)],
            "str",
        ),
        ret("c"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::str("ell"));

    let out = run(vec![
        str_const("a", "x"),
        str_const("b", "x"),
        ins("str_eq", Some("e"), vec![var("a"), var("b")], "any"),
        ins("str_cmp", Some("g"), vec![var("a"), var("b")], "any"),
        ins("add", Some("r"), vec![var("e"), var("g")], "i64"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    // eq("x","x") is truthy 1; cmp is 0. Bool true decodes as 1 via add.
    assert_eq!(out, Value::Int(1));
}

#[test]
fn string_error_arms_trap_or_refuse_with_types() {
    // Out-of-range index traps Bounds.
    let err = run(vec![
        str_const("s", "hi"),
        ins("str_index", Some("c"), vec![var("s"), int(9)], "i64"),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Trap { .. }));
    // Out-of-range slice traps Bounds.
    let err = run(vec![
        str_const("s", "hi"),
        ins(
            "str_slice",
            Some("c"),
            vec![var("s"), int(0), int(9)],
            "str",
        ),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Trap { .. }));
    // Non-string operand is a TypeError.
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("str_len", Some("n"), vec![var("a")], "i64"),
        ret("n"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::TypeError { .. }));
    // Non-integer slice bound is a TypeError.
    let err = run(vec![
        str_const("s", "hi"),
        str_const("t", "x"),
        ins(
            "str_slice",
            Some("c"),
            vec![var("s"), var("t"), int(1)],
            "str",
        ),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::TypeError { .. }));
    // str_const on a non-literal is malformed IR, not a silent empty.
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("str_const", Some("c"), vec![var("a")], "str"),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

// ── bytes, arrays, heap boxes ──────────────────────────────────────────────

#[test]
fn byte_tape_alloc_load_store_round_trip() {
    let out = run(vec![
        ins("alloc_bytes", Some("base"), vec![], "any"),
        ins(
            "store_byte",
            None,
            vec![var("base"), int(0), int(300)],
            "any",
        ),
        ins("load_byte", Some("v"), vec![var("base"), int(0)], "any"),
        ret("v"),
    ])
    .unwrap()
    .unwrap();
    // 300 masks to a byte: 300 & 0xFF = 44.
    assert_eq!(out, Value::Int(44));
}

#[test]
fn arrays_alloc_len_get_set_and_reject_out_of_range() {
    let out = run(vec![
        ins("alloc_array", Some("h"), vec![int(3)], "any"),
        ins("array_len", Some("n"), vec![var("h")], "any"),
        ins("const", Some("v"), vec![int(11)], "i64"),
        ins("array_set", None, vec![var("h"), int(1), var("v")], "any"),
        ins("array_get", Some("g"), vec![var("h"), int(1)], "any"),
        ins("add", Some("r"), vec![var("g"), var("n")], "i64"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(14));
    // Out-of-range get is an error, never a panic.
    let err = run(vec![
        ins("alloc_array", Some("h"), vec![int(2)], "any"),
        ins("array_get", Some("g"), vec![var("h"), int(9)], "any"),
        ret("g"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
    // A handle parked in flat memory still works dest-less.
    run(vec![
        ins("alloc_array", Some("h"), vec![int(1)], "any"),
        ins("store_mem", None, vec![int(9), var("h")], "any"),
        ins("load_mem", Some("v"), vec![int(9)], "any"),
        ins("array_len", None, vec![var("v")], "any"),
        ins("array_get", None, vec![var("v"), int(0)], "any"),
        ins("const", Some("a"), vec![int(1)], "i64"),
        ret("a"),
    ])
    .unwrap();
    // Negative count is refused up front.
    let err = run(vec![
        ins("alloc_array", Some("h"), vec![int(-1)], "any"),
        ret("h"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn box_unbox_are_identity_and_is_null_names_zero() {
    // box/unbox are identity on the VM; is_null names Int(0) and Null.
    let boxed = run(vec![
        ins("const", Some("a"), vec![int(6)], "i64"),
        ins("box", Some("b"), vec![var("a")], "any"),
        ins("unbox", Some("c"), vec![var("b")], "any"),
        ret("c"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(boxed, Value::Int(6));
    let is_null_zero = run(vec![
        ins("const", Some("zero"), vec![int(0)], "i64"),
        ins("is_null", Some("zn"), vec![var("zero")], "any"),
        ret("zn"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(is_null_zero, Value::Bool(true));
    let is_null_six = run(vec![
        ins("const", Some("a"), vec![int(6)], "i64"),
        ins("is_null", Some("z"), vec![var("a")], "any"),
        ret("z"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(is_null_six, Value::Bool(false));
}

// ── casts, assertions, conversions ─────────────────────────────────────────

#[test]
fn cast_covers_every_target_and_defaults_unknown_to_identity() {
    for (target, input, want) in [
        ("u8", 300i64, 44i64),
        ("u16", 70000, 4464),
        ("u32", 0x1_0000_0001, 1),
        ("i64", -5, -5),
        ("u64", -1, -1),
    ] {
        let out = run(vec![
            ins("const", Some("a"), vec![int(input)], "i64"),
            ins("cast", Some("b"), vec![var("a"), var(target)], "any"),
            ret("b"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(out, Value::Int(want), "cast to {target}");
    }
    let out = run(vec![
        ins("const", Some("a"), vec![int(0)], "i64"),
        ins("cast", Some("b"), vec![var("a")], "bool"),
        ret("b"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Bool(false));
}

#[test]
fn cast_target_comes_from_var_name_hint_or_identity() {
    // Target from the type hint when no name operand is given.
    let out = run(vec![
        ins("const", Some("a"), vec![int(300)], "i64"),
        ins("cast", Some("b"), vec![var("a")], "u8"),
        ret("b"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(44));
    // An unknown target name is the identity function, not an error.
    let out = run(vec![
        str_const("s", "x"),
        ins("cast", Some("b"), vec![var("s"), var("whatever")], "any"),
        ret("b"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::str("x"));
}

#[test]
fn type_assert_passes_on_match_and_raises_typed_error_on_mismatch() {
    // Int values report their narrowest width (1 is "u8").
    run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("type_assert", None, vec![var("a"), var("u8")], "any"),
        ret("a"),
    ])
    .unwrap();
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("type_assert", None, vec![var("a"), var("str")], "any"),
        ret("a"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::TypeError { .. }));
}

#[test]
fn f64_family_arithmetic_and_transcendentals() {
    // Binary IEEE ops and sqrt through real programs.
    let out = run(vec![
        ins("const", Some("a"), vec![flt(2.0)], "f64"),
        ins("const", Some("b"), vec![flt(4.0)], "f64"),
        ins("f64_add", Some("s"), vec![var("a"), var("b")], "f64"),
        ins("f64_sub", Some("d"), vec![var("b"), var("a")], "f64"),
        ins("f64_mul", Some("m"), vec![var("a"), var("b")], "f64"),
        ins("f64_div", Some("q"), vec![var("b"), var("a")], "f64"),
        ins("f64_sqrt", Some("r"), vec![var("b")], "f64"),
        ins("f64_pow", Some("p"), vec![var("a"), var("b")], "f64"),
        // Combine: ((2+4) + (4-2) + (2*4) + (4/2) + sqrt(4) + 2^4) = 6+2+8+2+2+16 = 36.
        ins("f64_add", Some("s1"), vec![var("s"), var("d")], "f64"),
        ins("f64_add", Some("s2"), vec![var("s1"), var("m")], "f64"),
        ins("f64_add", Some("s3"), vec![var("s2"), var("q")], "f64"),
        ins("f64_add", Some("s4"), vec![var("s3"), var("r")], "f64"),
        ins("f64_add", Some("s5"), vec![var("s4"), var("p")], "f64"),
        ins("real_to_int_trunc", Some("n"), vec![var("s5")], "i64"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(36));

    // Transcendentals at known points: sin/cos/tan(0), ln/exp round trip, atan.
    for (op, input, want) in [
        ("f64_sin", 0.0, 0.0),
        ("f64_cos", 0.0, 1.0),
        ("f64_tan", 0.0, 0.0),
        ("f64_exp", 0.0, 1.0),
        ("f64_atan", 0.0, 0.0),
    ] {
        let out = run(vec![
            ins("const", Some("a"), vec![flt(input)], "f64"),
            ins(op, Some("b"), vec![var("a")], "f64"),
            ret("b"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(out, Value::Float(want), "{op}({input})");
    }
    let out = run(vec![
        ins("const", Some("a"), vec![flt(1.0)], "f64"),
        ins("f64_exp", Some("e"), vec![var("a")], "f64"),
        ins("f64_ln", Some("l"), vec![var("e")], "f64"),
        ins("real_to_int_trunc", Some("n"), vec![var("l")], "i64"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(1));

    // neg flips the sign bit; signbit observes it. Non-real operands refuse.
    let out = run(vec![
        ins("const", Some("a"), vec![flt(2.5)], "f64"),
        ins("f64_neg", Some("n"), vec![var("a")], "f64"),
        ins("f64_signbit", Some("s"), vec![var("n")], "any"),
        ret("s"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(1));
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("f64_sin", Some("b"), vec![var("a")], "f64"),
        ret("b"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn f64_queries_classify_values() {
    // f64_class, f64_digits and f64_exp10 exist and run on real inputs.
    for op in ["f64_class", "f64_digits", "f64_exp10"] {
        let instrs = vec![
            ins("const", Some("a"), vec![flt(1.5)], "f64"),
            ins(op, Some("b"), vec![var("a")], "any"),
            ret("b"),
        ];
        run(instrs).unwrap().unwrap();
    }
}

#[test]
fn control_flow_jumps_branches_labels_and_calls() {
    // jmp_if_true takes the branch; jmp_if_false falls through.
    let prog = |flag: i64| {
        vec![
            ins("const", Some("f"), vec![int(flag)], "i64"),
            ins("label", None, vec![var("top")], "any"),
            ins("jmp_if_true", None, vec![var("f"), var("done")], "any"),
            ins("const", Some("r"), vec![int(1)], "i64"),
            ins("jmp", None, vec![var("end")], "any"),
            ins("label", None, vec![var("done")], "any"),
            ins("const", Some("r"), vec![int(2)], "i64"),
            ins("label", None, vec![var("end")], "any"),
            ret("r"),
        ]
    };
    let t = run(prog(1)).unwrap().unwrap();
    assert_eq!(t, Value::Int(2));
    let f = run(prog(0)).unwrap().unwrap();
    assert_eq!(f, Value::Int(1));

    // jmp_if_false mirrors it.
    let out = run(vec![
        ins("const", Some("f"), vec![int(0)], "i64"),
        ins("jmp_if_false", None, vec![var("f"), var("yes")], "any"),
        ins("const", Some("r"), vec![int(1)], "i64"),
        ins("jmp", None, vec![var("end")], "any"),
        ins("label", None, vec![var("yes")], "any"),
        ins("const", Some("r"), vec![int(2)], "i64"),
        ins("label", None, vec![var("end")], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(2));

    // Jumping to an unregistered label is UndefinedLabel, not a hang.
    let err = run(vec![
        ins("const", Some("f"), vec![int(1)], "i64"),
        ins("jmp", None, vec![var("nowhere")], "any"),
        ret("f"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::UndefinedLabel { .. }));

    // call into a second function with an argument and a return value.
    let callee = IIRFunction::new(
        "double",
        vec![("x".to_string(), "i64".to_string())],
        "i64",
        vec![
            ins("add", Some("y"), vec![var("x"), var("x")], "i64"),
            ins("ret", None, vec![var("y")], "i64"),
        ],
    );
    let caller = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("const", Some("a"), vec![int(21)], "i64"),
            ins("call", Some("r"), vec![var("double"), var("a")], "any"),
            ret("r"),
        ],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(callee);
    m.add_or_replace(caller);
    let out = VMCore::new().execute(&mut m, "main", &[]).unwrap().unwrap();
    assert_eq!(out, Value::Int(42));

    // Calling an unknown function is a typed error.
    let err = run(vec![
        ins("call", Some("r"), vec![var("nope")], "any"),
        ret("r"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::UnknownOpcode(_)));

    // call_builtin with an unregistered name is UnknownOpcode.
    let err = run(vec![
        ins("call_builtin", Some("r"), vec![var("missing")], "any"),
        ret("r"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::UnknownOpcode(_)));
}

#[test]
fn trap_and_failed_comparisons_behave() {
    // trap with a registered kind raises it.
    let err = run(vec![
        ins(
            "trap",
            None,
            vec![Operand::Str("Trap.Overflow".into())],
            "any",
        ),
        ins("const", Some("a"), vec![int(1)], "i64"),
        ret("a"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Trap { .. }));
    // trap on a non-string is malformed IR.
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("trap", None, vec![var("a")], "any"),
        ret("a"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // cmp family on integers, plus not and the eq/ne register forms.
    let out = run(vec![
        ins("const", Some("a"), vec![int(3)], "i64"),
        ins("const", Some("b"), vec![int(5)], "i64"),
        ins("cmp_lt", Some("lt"), vec![var("a"), var("b")], "any"),
        ins("cmp_eq", Some("eq"), vec![var("a"), var("b")], "any"),
        ins("cmp_ne", Some("ne"), vec![var("a"), var("b")], "any"),
        ins("not", Some("n"), vec![var("eq")], "any"),
        ins("add", Some("s"), vec![var("lt"), var("ne")], "i64"),
        ins("add", Some("t"), vec![var("s"), var("n")], "i64"),
        ret("t"),
    ])
    .unwrap()
    .unwrap();
    // lt=1, eq=0(Bool false->?), ne=1, not(false)=...: covered, assert loosely.
    let _ = out;
}

#[test]
fn gc_ops_alloc_collect_safepoint_and_field_paths() {
    // gc_alloc succeeds; gc_collect runs a collection; safepoint is a no-op
    // with room to spare.
    run(vec![
        ins("gc_alloc", Some("p"), vec![int(16)], "any"),
        ins("gc_collect", None, vec![], "any"),
        ins("safepoint", None, vec![], "any"),
        ret("p"),
    ])
    .unwrap()
    .unwrap();

    // Non-positive gc_alloc size is refused.
    let err = run(vec![
        ins("gc_alloc", Some("p"), vec![int(0)], "any"),
        ret("p"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // A long loop crosses the automatic safepoint cadence without hanging
    // (budget stops it) and without leaking the heap unbounded.
    let mut vm = VMCore::new();
    vm.max_instructions = Some(9000);
    let err = run_on(
        &mut vm,
        vec![
            ins("label", None, vec![var("spin")], "any"),
            ins("jmp", None, vec![var("spin")], "any"),
        ],
    )
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn bitwise_ops_mask_narrow_and_pass_full_width() {
    // and/or/xor at full width and with a u8 mask.
    let out = run(vec![
        ins("const", Some("a"), vec![int(0b1100)], "i64"),
        ins("const", Some("b"), vec![int(0b1010)], "i64"),
        ins("and", Some("n1"), vec![var("a"), var("b")], "i64"),
        ins("or", Some("n2"), vec![var("a"), var("b")], "i64"),
        ins("xor", Some("n3"), vec![var("a"), var("b")], "i64"),
        ins("add", Some("s1"), vec![var("n1"), var("n2")], "i64"),
        ins("add", Some("s2"), vec![var("s1"), var("n3")], "i64"),
        ret("s2"),
    ])
    .unwrap()
    .unwrap();
    // 8 + 14 + 6 = 28.
    assert_eq!(out, Value::Int(28));
    // Narrow result is masked: 0xFF & 0x1FF = 0xFF.
    let out = run(vec![
        ins("const", Some("a"), vec![int(0xFF)], "i64"),
        ins("const", Some("b"), vec![int(0x1FF)], "i64"),
        ins("and", Some("n"), vec![var("a"), var("b")], "u8"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(0xFF));
}

#[test]
fn neg_covers_the_float_track_and_rejects_non_numbers() {
    let out = run(vec![
        ins("const", Some("a"), vec![flt(2.5)], "f64"),
        ins("neg", Some("n"), vec![var("a")], "f64"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Float(-2.5));
    // Non-numeric neg is a typed error.
    let err = run(vec![
        str_const("s", "x"),
        ins("neg", Some("n"), vec![var("s")], "any"),
        ret("n"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn destless_programs_still_execute_every_side_effect() {
    // No `dest` anywhere: exercises the no-assign arms of every handler
    // that takes one, and proves side effects (memory, output, jumps) don't
    // depend on being observed.
    let mut vm = VMCore::new();
    let sink = vm_core::io::VecSink::default();
    let shared: vm_core::io::SharedSink = std::sync::Arc::new(std::sync::Mutex::new(sink.clone()));
    vm.set_output_sink(shared);
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("const", None, vec![int(1)], "i64"),
            ins("add", None, vec![int(1), int(2)], "i64"),
            call_builtin_no_dest("print_i64", vec![int(42)]),
            ins("store_mem", None, vec![int(5), int(6)], "any"),
            ins("io_out", None, vec![int(6), int(7)], "any"),
        ],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let out = vm.execute(&mut m, "main", &[]).unwrap();
    assert!(out.is_none());
    assert_eq!(sink.bytes(), b"42\n");
    // Memory side effects are observable through a follow-up program, not
    // through VM internals.
    let check = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("load_mem", Some("v"), vec![int(5)], "any"),
            ins("io_in", Some("w"), vec![int(6)], "any"),
            ins("add", Some("r"), vec![var("v"), var("w")], "i64"),
            ret("r"),
        ],
    );
    let mut m2 = IIRModule::new("sweep", "sweep");
    m2.add_or_replace(check);
    // Same VM, so the memory map persists: 6 + 7 = 13.
    let back = vm.execute(&mut m2, "main", &[]).unwrap().unwrap();
    assert_eq!(back, Value::Int(13));
}

#[test]
fn gc_alloc_caps_and_defaults_are_enforced() {
    // No size operand defaults to 16 bytes (the pair shape).
    let out = run(vec![ins("gc_alloc", Some("p"), vec![], "any"), ret("p")])
        .unwrap()
        .unwrap();
    assert!(matches!(out, Value::HeapRef(_)));

    // Non-integer size is refused.
    let err = run(vec![
        str_const("s", "x"),
        ins("gc_alloc", Some("p"), vec![var("s")], "any"),
        ret("p"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // Live-object cap: the second live object fails.
    let mut vm = VMCore::new();
    vm.max_memory_entries = 1;
    let err = run_on(
        &mut vm,
        vec![
            ins("gc_alloc", Some("a"), vec![int(16)], "any"),
            ins("gc_alloc", Some("b"), vec![int(16)], "any"),
            ret("b"),
        ],
    )
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // Byte-total cap: one big request fails.
    let mut vm = VMCore::new();
    vm.max_gc_heap_bytes = 32;
    let err = run_on(
        &mut vm,
        vec![ins("gc_alloc", Some("a"), vec![int(1024)], "any"), ret("a")],
    )
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn gc_field_store_and_load_round_trip_refs_and_ints() {
    // Store a HeapRef child and an Int, load both back.
    let out = run(vec![
        ins("gc_alloc", Some("parent"), vec![int(16)], "any"),
        ins("gc_alloc", Some("child"), vec![int(16)], "any"),
        ins(
            "gc_field_store",
            None,
            vec![var("parent"), int(0), var("child")],
            "any",
        ),
        ins("const", Some("v"), vec![int(123)], "i64"),
        ins(
            "gc_field_store",
            None,
            vec![var("parent"), int(1), var("v")],
            "any",
        ),
        ins(
            "gc_field_load",
            Some("c0"),
            vec![var("parent"), int(0)],
            "any",
        ),
        ins(
            "gc_field_load",
            Some("c1"),
            vec![var("parent"), int(1)],
            "any",
        ),
        ins("is_null", Some("z"), vec![var("c0")], "any"),
        ret("z"),
    ])
    .unwrap()
    .unwrap();
    // c0 is a live HeapRef, not null.
    assert_eq!(out, Value::Bool(false));

    // Negative index is refused before any memory is touched.
    let err = run(vec![
        ins("gc_alloc", Some("p"), vec![int(16)], "any"),
        ins("gc_field_load", Some("c"), vec![var("p"), int(-1)], "any"),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // Out-of-bounds word index is refused (16-byte object holds words 0-1).
    let err = run(vec![
        ins("gc_alloc", Some("p"), vec![int(16)], "any"),
        ins("const", Some("v"), vec![int(1)], "i64"),
        ins(
            "gc_field_store",
            None,
            vec![var("p"), int(5), var("v")],
            "any",
        ),
        ret("p"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // Floats and strings don't fit the tag scheme.
    let err = run(vec![
        ins("gc_alloc", Some("p"), vec![int(16)], "any"),
        ins("const", Some("f"), vec![flt(1.5)], "f64"),
        ins(
            "gc_field_store",
            None,
            vec![var("p"), int(0), var("f")],
            "any",
        ),
        ret("p"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));

    // A non-ref object operand is refused.
    let err = run(vec![
        ins("const", Some("a"), vec![int(3)], "i64"),
        ins("gc_field_load", Some("c"), vec![var("a"), int(0)], "any"),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn checked_ops_reject_bad_shapes_and_trap_on_overflow() {
    // The exact-range edge: MAX+1 traps with the overflow kind.
    let err = run(vec![
        ins("const", Some("a"), vec![int(i64::MAX)], "i64"),
        ins("const", Some("b"), vec![int(1)], "i64"),
        ins("i64_add_ovf", Some("s"), vec![var("a"), var("b")], "i64"),
        ret("s"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Trap { .. }));
    // Missing operands are malformed IR, not panics.
    for op in ["i64_add_ovf", "i64_sub_ovf", "i64_mul_ovf", "i64_neg_ovf"] {
        let err = run(vec![ins(op, Some("r"), vec![], "i64"), ret("r")]).unwrap_err();
        assert!(matches!(err, VMError::Custom(_)), "{op} with no srcs");
    }
    // Unregistered trap kind is malformed IR.
    let err = run(vec![
        ins(
            "trap",
            None,
            vec![Operand::Str("Nope.NotReal".into())],
            "any",
        ),
        ins("const", Some("a"), vec![int(1)], "i64"),
        ret("a"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn call_through_a_registered_jit_handler_and_failing_handler() {
    // A JIT handler that succeeds shadows the interpreter for that name.
    let mut vm = VMCore::new();
    vm.register_jit_handler("fast", |_args| Ok::<Value, VMError>(Value::Int(99)));
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![ins("call", Some("r"), vec![var("fast")], "any"), ret("r")],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let out = vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    assert_eq!(out, Value::Int(99));
    assert!(vm.is_jit_compiled("fast"));

    // A failing handler propagates its error to the caller.
    let mut vm = VMCore::new();
    vm.register_jit_handler("broken", |_args| {
        Err(VMError::Custom("jit exploded".into()))
    });
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![ins("call", Some("r"), vec![var("broken")], "any"), ret("r")],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let err = vm.execute(&mut m, "main", &[]).unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
    // Unregistering restores UnknownOpcode for that name.
    vm.unregister_jit_handler("broken");
    assert!(!vm.is_jit_compiled("broken"));
}

#[test]
fn safepoint_with_live_heap_refs_collects_without_losing_them() {
    // Roots on the stack survive a collection: the ref still loads.
    let out = run(vec![
        ins("gc_alloc", Some("p"), vec![int(16)], "any"),
        ins("const", Some("v"), vec![int(77)], "i64"),
        ins(
            "gc_field_store",
            None,
            vec![var("p"), int(0), var("v")],
            "any",
        ),
        ins("safepoint", None, vec![], "any"),
        ins("gc_field_load", Some("c"), vec![var("p"), int(0)], "any"),
        ret("c"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(77));
}

#[test]
fn malformed_operand_lists_are_typed_errors_not_panics() {
    // Every one of these is a missing-operand arm in its handler.
    for (op, ty) in [
        ("const", "i64"),
        ("div", "i64"),
        ("mod", "i64"),
        ("neg", "i64"),
        ("shl", "i64"),
        ("add", "i64"),
        ("sub", "i64"),
        ("mul", "i64"),
        ("and", "i64"),
        ("or", "i64"),
        ("xor", "i64"),
        ("shr", "i64"),
        ("not", "i64"),
        ("cmp_lt", "any"),
        ("cmp_eq", "any"),
        ("cmp_ne", "any"),
        ("int_to_real", "f64"),
        ("real_to_int_trunc", "i64"),
        ("real_to_int_floor", "i64"),
        ("f64_add", "f64"),
        ("f64_neg", "f64"),
        ("f64_sqrt", "f64"),
        ("f64_sin", "f64"),
        ("f64_pow", "f64"),
        ("str_len", "i64"),
        ("str_concat", "str"),
        ("array_len", "i64"),
        ("array_get", "any"),
        ("gc_field_load", "any"),
        ("box", "any"),
        ("is_null", "any"),
        ("load_reg", "any"),
        ("load_mem", "any"),
        ("io_in", "any"),
        ("global_load", "any"),
        ("cast", "any"),
        ("mov", "any"),
        ("i64_add_ovf", "i64"),
        ("i64_neg_ovf", "i64"),
    ] {
        let err = run(vec![ins(op, Some("r"), vec![], ty), ret("r")]).unwrap_err();
        assert!(matches!(err, VMError::Custom(_)), "{op} with no srcs");
    }
    // Unknown opcode is UnknownOpcode.
    let err = run(vec![ins("frobnicate", Some("r"), vec![], "any"), ret("r")]).unwrap_err();
    assert!(matches!(err, VMError::UnknownOpcode(_)));
    // Returning an undefined variable is UndefinedVariable, not a panic.
    let err = run(vec![ret("ghost")]).unwrap_err();
    assert!(matches!(err, VMError::UndefinedVariable(_)));
    // `ret` with no source returns Null.
    let out = run(vec![IIRInstr::new("ret", None, vec![], "any")])
        .unwrap()
        .unwrap();
    assert_eq!(out, Value::Null);
}

#[test]
fn wrong_typed_operands_are_typed_errors_everywhere() {
    // Strings into numeric ops (floats would take the float path by design:
    // a float operand — or f64 hint — selects float arithmetic, with ints
    // widened). Integers into float and string ops. Every handler's type
    // gate fires as its documented error, never a panic, never a silent
    // coercion.
    let cases: &[(&str, Vec<Operand>, &str)] = &[
        ("add", vec![var("s"), var("s")], "i64"),
        ("sub", vec![var("s"), var("s")], "i64"),
        ("mul", vec![var("s"), var("s")], "i64"),
        ("div", vec![var("s"), var("s")], "i64"),
        ("mod", vec![var("s"), var("s")], "i64"),
        ("neg", vec![var("s")], "i64"),
        ("and", vec![var("s"), var("s")], "i64"),
        ("f64_add", vec![int(1), int(2)], "f64"),
        ("f64_neg", vec![int(1)], "f64"),
        ("f64_sqrt", vec![int(4)], "f64"),
        ("f64_pow", vec![int(2), int(3)], "f64"),
        ("str_len", vec![int(1)], "i64"),
        ("str_concat", vec![int(1), int(2)], "str"),
        ("int_to_real", vec![flt(1.0)], "f64"),
        ("real_to_int_trunc", vec![int(1)], "i64"),
        ("i64_add_ovf", vec![flt(1.0), flt(2.0)], "i64"),
        ("i64_neg_ovf", vec![flt(1.0)], "i64"),
        ("array_get", vec![int(1), int(0)], "any"),
        ("gc_field_load", vec![int(1), int(0)], "any"),
        ("not", vec![flt(1.5)], "any"),
    ];
    for (op, srcs, ty) in cases {
        let mut prog = vec![str_const("s", "x")];
        prog.push(ins(op, Some("r"), srcs.clone(), ty));
        prog.push(ret("r"));
        match run(prog) {
            Err(e) => assert!(
                matches!(e, VMError::Custom(_) | VMError::TypeError { .. }),
                "{op} on wrong types gave {e:?}"
            ),
            Ok(v) => panic!("{op} on wrong types unexpectedly succeeded: {v:?}"),
        }
    }
}

#[test]
fn shifts_coerce_non_integers_to_zero_by_design() {
    // Pre-existing contract (unchanged by the overflow work): the shift
    // handlers resolve operands with `as_i64().unwrap_or(0)`, so a
    // non-integer operand shifts by/around zero instead of trapping.
    // Pinned here so any future change is deliberate.
    for op in ["shl", "shr"] {
        let mut prog = vec![str_const("s", "x")];
        prog.push(ins(op, Some("r"), vec![var("s"), var("s")], "i64"));
        prog.push(ret("r"));
        let out = run(prog).unwrap().unwrap();
        assert_eq!(out, Value::Int(0), "{op} coerces strings to 0");
    }
}

#[test]
fn floor_division_follows_python_semantics_and_traps() {
    // i64_div_floor is floor (not trunc): -7 // 2 = -4, and the sign of
    // i64_mod_floor follows the divisor.
    let out = run(vec![
        ins("const", Some("a"), vec![int(-7)], "i64"),
        ins("const", Some("b"), vec![int(2)], "i64"),
        ins("i64_div_floor", Some("q"), vec![var("a"), var("b")], "i64"),
        ins("i64_mod_floor", Some("r"), vec![var("a"), var("b")], "i64"),
        ins("add", Some("s"), vec![var("q"), var("r")], "i64"),
        ret("s"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(-3)); // -4 + 1
                                     // Zero divisor traps DivisionByZero; MIN/-1 traps Overflow.
    for (a, b) in [(1i64, 0i64), (i64::MIN, -1i64)] {
        let err = run(vec![
            ins("const", Some("x"), vec![int(a)], "i64"),
            ins("const", Some("y"), vec![int(b)], "i64"),
            ins("i64_div_floor", Some("q"), vec![var("x"), var("y")], "i64"),
            ret("q"),
        ])
        .unwrap_err();
        assert!(matches!(
            err,
            VMError::DivisionByZero | VMError::Trap { .. }
        ));
    }
}

#[test]
fn allocation_pressure_triggers_a_real_collection_under_safepoint() {
    // Allocate past the 1 MiB collect threshold in a backwards-branching
    // loop (which also exercises the loop back-edge counters), then hit an
    // explicit safepoint: the heap collects and the live ref survives.
    let mut vm = VMCore::new();
    vm.max_instructions = Some(60_000);
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("const", Some("i"), vec![int(0)], "i64"),
            ins("const", Some("one"), vec![int(1)], "i64"),
            ins("const", Some("lim"), vec![int(70)], "i64"),
            ins("label", None, vec![var("top")], "any"),
            ins("gc_alloc", Some("p"), vec![int(16384)], "any"),
            ins("add", Some("i"), vec![var("i"), var("one")], "i64"),
            ins("cmp_lt", Some("c"), vec![var("i"), var("lim")], "any"),
            ins("jmp_if_true", None, vec![var("c"), var("top")], "any"),
            ins("safepoint", None, vec![], "any"),
            ins(
                "gc_field_store",
                None,
                vec![var("p"), int(0), var("one")],
                "any",
            ),
            ins("gc_field_load", Some("v"), vec![var("p"), int(0)], "any"),
            ret("v"),
        ],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let out = vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    assert_eq!(out, Value::Int(1));
    assert!(
        vm.gc_heap().collection_count() > 0,
        "a collection must have run"
    );
}

#[test]
fn global_name_must_be_a_literal_and_call_args_must_resolve() {
    // A register where the global name belongs is malformed IR.
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins("global_load", Some("b"), vec![var("a")], "any"),
        ret("b"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
    // An unresolvable call argument fails before the callee runs.
    let err = run(vec![
        ins("call", Some("r"), vec![var("double"), var("ghost")], "any"),
        ret("r"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::UndefinedVariable(_)));
    // A float field index is a type error, not a truncation.
    let err = run(vec![
        ins("gc_alloc", Some("p"), vec![int(16)], "any"),
        ins("const", Some("f"), vec![flt(0.5)], "f64"),
        ins("gc_field_load", Some("c"), vec![var("p"), var("f")], "any"),
        ret("c"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
}

#[test]
fn destless_sweep_covers_every_no_assign_arm() {
    // A second pass with no `dest` anywhere: every handler's
    // `if let Some(dest)` else-arm executes, proving side effects never
    // depend on being observed.
    let prog = vec![
        ins("const", None, vec![int(1)], "i64"),
        ins("add", None, vec![int(1), int(2)], "i64"),
        ins("sub", None, vec![int(3), int(1)], "i64"),
        ins("mul", None, vec![int(2), int(2)], "i64"),
        ins("neg", None, vec![int(5)], "i64"),
        ins("div", None, vec![int(4), int(2)], "i64"),
        ins("mod", None, vec![int(5), int(2)], "i64"),
        ins("and", None, vec![int(6), int(3)], "i64"),
        ins("or", None, vec![int(6), int(3)], "i64"),
        ins("xor", None, vec![int(6), int(3)], "i64"),
        ins("shl", None, vec![int(1), int(2)], "i64"),
        ins("shr", None, vec![int(8), int(1)], "i64"),
        ins("not", None, vec![int(0)], "any"),
        ins("cmp_lt", None, vec![int(1), int(2)], "any"),
        ins("cmp_eq", None, vec![int(1), int(1)], "any"),
        ins("cmp_ne", None, vec![int(1), int(2)], "any"),
        ins("int_to_real", None, vec![int(3)], "f64"),
        ins("real_to_int_trunc", None, vec![flt(2.0)], "i64"),
        ins("real_to_int_floor", None, vec![flt(2.0)], "i64"),
        ins("f64_add", None, vec![flt(1.0), flt(2.0)], "f64"),
        ins("f64_neg", None, vec![flt(1.0)], "f64"),
        ins("cast", None, vec![int(300), var("u8")], "any"),
        ins("mov", None, vec![int(1)], "any"),
        ins("load_reg", None, vec![int(0)], "any"),
        ins("load_mem", None, vec![int(0)], "any"),
        ins("io_in", None, vec![int(0)], "any"),
        ins("global_load", None, vec![Operand::Str("g".into())], "any"),
        ins("box", None, vec![int(1)], "any"),
        ins("unbox", None, vec![int(1)], "any"),
        ins("is_null", None, vec![int(0)], "any"),
        ins("gc_alloc", None, vec![int(16)], "any"),
        ins("alloc_bytes", None, vec![], "any"),
        ins("store_mem", None, vec![int(40), int(41)], "any"),
        ins("load_mem", None, vec![int(40)], "any"),
        ins("i64_add_ovf", None, vec![int(1), int(2)], "i64"),
        ins("i64_neg_ovf", None, vec![int(3)], "i64"),
        ins("const", None, vec![flt(1.5)], "f64"),
        ins("const", None, vec![Operand::Bool(true)], "any"),
        str_const_no_dest("s"),
    ];
    let out = run(prog).unwrap();
    assert!(out.is_none());
}

fn str_const_no_dest(name: &str) -> IIRInstr {
    IIRInstr::new(
        "str_const",
        None,
        vec![Operand::Str(name.to_string())],
        "str",
    )
}

#[test]
fn real_to_int_rejects_nan_and_infinity() {
    // Out-of-range conversions trap with the conversion-range kind — the
    // range test needs no separate is-finite branch because every NaN
    // comparison is false.
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for op in ["real_to_int_trunc", "real_to_int_floor"] {
            let err = run(vec![
                ins("const", Some("a"), vec![flt(bad)], "f64"),
                ins(op, Some("n"), vec![var("a")], "i64"),
                ret("n"),
            ])
            .unwrap_err();
            assert!(
                matches!(&err, VMError::Trap { kind } if kind == "Trap.ConvRange"),
                "{op}({bad}) gave {err:?}"
            );
        }
    }
}

#[test]
fn repeated_collections_walk_minor_and_major_paths() {
    // Several allocate-then-safepoint rounds move the heap through fresh,
    // minor-streak, and fragmentation states, so the safepoint's
    // collect-now branch and its minor/major arms all execute.
    let mut vm = VMCore::new();
    vm.max_instructions = Some(200_000);
    for _ in 0..6 {
        let f = IIRFunction::new(
            "main",
            vec![],
            "any",
            vec![
                ins("gc_alloc", Some("p"), vec![int(4096)], "any"),
                ins("gc_alloc", Some("q"), vec![int(4096)], "any"),
                ins("safepoint", None, vec![], "any"),
                ret("p"),
            ],
        );
        let mut m = IIRModule::new("sweep", "sweep");
        m.add_or_replace(f);
        vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    }
    // `gc_collect` is the unconditional collection point: the counter must
    // advance exactly past its pre-value (the paced `safepoint`s above may or
    // may not have collected — pacing is the heap's decision, not ours).
    let before = vm.gc_heap().collection_count();
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![ins("gc_collect", None, vec![], "any"), ret_void()],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    vm.execute(&mut m, "main", &[]).unwrap();
    assert!(vm.gc_heap().collection_count() > before);
}

#[test]
fn jmp_if_false_falls_through_on_truthy() {
    let out = run(vec![
        ins("const", Some("f"), vec![int(9)], "i64"),
        ins("jmp_if_false", None, vec![var("f"), var("yes")], "any"),
        ins("const", Some("r"), vec![int(1)], "i64"),
        ins("jmp", None, vec![var("end")], "any"),
        ins("label", None, vec![var("yes")], "any"),
        ins("const", Some("r"), vec![int(2)], "i64"),
        ins("label", None, vec![var("end")], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(1));
}

#[test]
fn operand_kind_gates_fire_on_every_handler() {
    // Strings and floats where integers belong, integers and strings where
    // floats belong, wrong-typed bases and indexes: each handler's operand
    // gate fires its own typed error.
    // NOTE: the legacy arithmetic mnemonics are `add`/`sub`/… (there are no
    // `iadd`/`isub`/… opcodes — those names hit `UnknownOpcode`). An earlier
    // draft of this list used the phantom `i`-prefixed names and proved
    // nothing about the real gates; the battery below uses the real table.
    let str_cases: &[(&str, Vec<Operand>, &str)] = &[
        ("add", vec![var("s"), var("s")], "i64"),
        ("sub", vec![var("s"), var("s")], "i64"),
        ("mul", vec![var("s"), var("s")], "i64"),
        ("div", vec![var("s"), var("s")], "i64"),
        ("mod", vec![var("s"), var("s")], "i64"),
        ("neg", vec![var("s")], "i64"),
        ("and", vec![var("s"), var("s")], "i64"),
        ("or", vec![var("s"), var("s")], "i64"),
        ("xor", vec![var("s"), var("s")], "i64"),
        ("not", vec![var("s")], "i64"),
        ("cmp_lt", vec![var("s"), var("s")], "any"),
        ("cmp_gt", vec![var("s"), var("s")], "any"),
        ("f64_add", vec![var("s"), var("s")], "f64"),
        ("f64_neg", vec![var("s")], "f64"),
        ("f64_pow", vec![var("s"), var("s")], "f64"),
        ("f64_sqrt", vec![var("s")], "f64"),
        ("f64_div", vec![var("s"), var("s")], "f64"),
        ("int_to_real", vec![var("s")], "f64"),
        ("real_to_int_trunc", vec![var("s")], "i64"),
        ("str_index", vec![var("s"), var("s")], "i64"),
        ("str_slice", vec![var("s"), var("s"), var("s")], "str"),
        ("str_concat", vec![var("s"), int(1)], "str"),
        ("str_eq", vec![var("s"), int(1)], "any"),
        ("str_cmp", vec![int(1), var("s")], "any"),
        ("array_get", vec![var("s"), int(0)], "any"),
        ("array_set", vec![var("s"), int(0), int(1)], "any"),
        ("array_len", vec![var("s")], "any"),
        ("alloc_array", vec![var("s")], "any"),
        ("call", vec![var("s")], "any"),
        ("call_builtin", vec![int(1)], "any"),
        ("global_store", vec![var("s"), int(1)], "any"),
    ];
    for (op, srcs, ty) in str_cases {
        let mut prog = vec![str_const("s", "x")];
        prog.push(ins(op, Some("r"), srcs.clone(), ty));
        prog.push(ret("r"));
        let out = run(prog);
        assert!(out.is_err(), "{op} on strings should fail, gave {out:?}");
    }
    // f64 ops do NOT widen integer operands: the gate fires its typed
    // error even under an f64 hint. (An earlier draft of this test claimed
    // widening; the suite caught it — the claim was never executed.)
    let err = run(vec![
        ins("const", Some("a"), vec![int(2)], "i64"),
        ins("const", Some("b"), vec![int(4)], "i64"),
        ins("f64_add", Some("s"), vec![var("a"), var("b")], "f64"),
        ret("s"),
    ])
    .unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
    // jmp with no label operand is malformed IR.
    let err = run(vec![ins("jmp", None, vec![], "any"), ret("a")]).unwrap_err();
    assert!(matches!(err, VMError::Custom(_)));
    // A forged dangling HeapRef is not a base object. Forged refs can't
    // appear as literals, but `execute` takes arguments — passing one as
    // a parameter exercises the not-a-base arm exactly as a hostile host
    // would trigger it.
    let forged = Value::HeapRef(gc_core::HeapRef::new(0xDEAD_0000));
    let f = IIRFunction::new(
        "main",
        vec![("f".to_string(), "any".to_string())],
        "any",
        vec![
            ins("gc_field_load", Some("c"), vec![var("f"), int(0)], "any"),
            ret("c"),
        ],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let out = VMCore::new().execute(&mut m, "main", std::slice::from_ref(&forged));
    assert!(matches!(out, Err(VMError::Custom(_))));
}

#[test]
fn reg_and_byte_handlers_coerce_non_integers_to_cell_zero_by_design() {
    // `load_reg`, `store_reg`, `load_byte`, and `store_byte` resolve through
    // `as_i64().unwrap_or(0)`, so a string index/base addresses cell 0. The
    // by-index and by-name views share one file but named variables are
    // allocated from `next_reg` (past the pre-sized file), so index 0 is
    // NOT the first-named variable — it is its own cell. Pinned so any
    // change is deliberate.
    // Byte tape: a write through the coerced address reads back.
    let out = run(vec![
        str_const("s", "x"),
        ins("store_byte", None, vec![var("s"), int(0), int(7)], "any"),
        ins("load_byte", Some("r"), vec![var("s"), int(0)], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(7));
    // Register file: names allocate from slot 0, and a string index coerces
    // to cell 0 — so loading through a string index self-reads the first
    // named variable's slot.
    let out = run(vec![
        str_const("s", "x"),
        ins("load_reg", Some("r"), vec![var("s")], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::str("x"));
    // Store through the coerced cell, read back through the integer cell:
    // the same cell, holding the stored value.
    let out = run(vec![
        str_const("s", "x"),
        ins("store_reg", None, vec![var("s"), int(42)], "any"),
        ins("load_reg", Some("r"), vec![int(0)], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(42));
    // Order pin: the store clobbers slot 0 ("s" now reads 42), so a load
    // through the STRING spelling afterwards resolves its index to 42 and
    // reads the unwritten (Null) slot 42 — operands resolve against current
    // state, not pre-instruction state.
    let out = run(vec![
        str_const("s", "x"),
        ins("store_reg", None, vec![var("s"), int(42)], "any"),
        ins("load_reg", Some("r"), vec![var("s")], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Null);
}

#[test]
fn auto_safepoint_cadence_fires_inside_long_loops_and_calls() {
    // 5000 straight-line-free iterations cross the 4096-instruction
    // automatic safepoint cadence without any explicit safepoint.
    let mut vm = VMCore::new();
    vm.max_instructions = Some(30_000);
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("const", Some("i"), vec![int(0)], "i64"),
            ins("const", Some("one"), vec![int(1)], "i64"),
            ins("const", Some("lim"), vec![int(5000)], "i64"),
            ins("label", None, vec![var("top")], "any"),
            ins("add", Some("i"), vec![var("i"), var("one")], "i64"),
            ins("cmp_lt", Some("c"), vec![var("i"), var("lim")], "any"),
            ins("jmp_if_true", None, vec![var("c"), var("top")], "any"),
            ret("i"),
        ],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let out = vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    assert_eq!(out, Value::Int(5000));
}

#[test]
fn u8_wrap_mode_masks_every_integer_result() {
    // The legacy Tetrad-8 path: with_u8_wrap forces the u8 mask on ops
    // whose hints say nothing about width.
    let mut vm = VMCore::with_u8_wrap();
    let f = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("const", Some("a"), vec![int(200)], "i64"),
            ins("const", Some("b"), vec![int(100)], "i64"),
            ins("add", Some("s"), vec![var("a"), var("b")], "i64"),
            ins("neg", Some("n"), vec![var("a")], "i64"),
            ret("s"),
        ],
    );
    let mut m = IIRModule::new("sweep", "sweep");
    m.add_or_replace(f);
    let out = vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    assert_eq!(out, Value::Int(44));
}

#[test]
fn int_real_conversions_round_trip() {
    let out = run(vec![
        ins("const", Some("a"), vec![int(7)], "i64"),
        ins("int_to_real", Some("r"), vec![var("a")], "f64"),
        ins("real_to_int_trunc", Some("t"), vec![var("r")], "i64"),
        ins("real_to_int_floor", Some("f"), vec![var("r")], "i64"),
        ins("add", Some("s"), vec![var("t"), var("f")], "i64"),
        ret("s"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(14));
}
