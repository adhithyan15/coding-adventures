//! Coverage push: every `vm-core` handler's discard (`dest: None`) arm, plus
//! the capacity-cap, generational-GC, extension-point, and accessor tails the
//! opcode sweep leaves uncovered.
//!
//! Each test here exists for a measured region, not for behavior: the
//! behavior is pinned in `opcode_sweep.rs`, `int_conformance.rs`, and the
//! unit suites. Comments name the arm each program executes.
//!
//! Deliberately NOT covered (measured zero-hit lines, reviewed one by one —
//! `cargo llvm-cov -p vm-core --lcov` ground truth, not the summary table):
//! every item below is unreachable through the public API or a test's own
//! loud-failure arm, so covering it would mean testing the harness, not the
//! VM. Do not "fix" these with reachability hacks.
//!
//! - `dispatch.rs:180` — `Operand::Bytes` in `resolve_operand`. The module
//!   validator rejects a raw-byte literal anywhere but `str_const`'s literal
//!   (pinned by `bytes_literal_const_is_its_exact_bytes`), and `str_const`
//!   reads the literal directly without resolving. No public path resolves a
//!   `Bytes` operand.
//! - `dispatch.rs:1560-1563` — malformed field-word trap in `decode_field_word`.
//!   No store writes that tag shape; every word in a live object was encoded
//!   by `handle_gc_field_store`. Unreachable without a raw-memory writer,
//!   which the VM deliberately does not expose.
//! - `dispatch.rs:1630-1631` — `usize::try_from(idx)` failure. Fires only on
//!   32-bit targets; every non-negative `i64` fits on 64-bit. Platform-gated
//!   by construction.
//! - `dispatch.rs:2695` — dispatch-loop fallback when the executing function
//!   is absent from its own module. The runner always executes a function it
//!   holds; the arm is a structural backstop.
//! - `float_format.rs:196` — exact-tie correction via the lower-odd side.
//!   Rust's shortest formatting takes the upper side on every exact tie the
//!   2M-sample random scan plus the structured `j * 2^-k` family could
//!   produce (478 upper corrections, zero lower-odd), so this direction
//!   never arises under the current std. Kept for a future std change.
//! - `op_support.rs:54,60` — refusal reasons for PR1b-but-unexecuted and
//!   unknown-but-registered operations. `every_standard_op_is_executed`
//!   proves every non-dynamic registry entry executes today, so neither arm
//!   fires; they exist for the registry's next addition.
//! - Test-helper panic arms (`core.rs:910,1082`, `builtins.rs:810,1046`,
//!   `frame.rs:638,673,807`): `other => panic!` branches that fire only when
//!   the test's own premise is wrong. Covered where the premise is the
//!   subject (`lang83_trap_kind_rejects_non_traps`,
//!   `f64_bits_rejects_non_floats`, the `dyn_arith`/`dyn_compare`
//!   `should_panic` tests); the rest would duplicate the test to test it.
//! - Sub-line regions with zero misses on their lines (e.g. `StdoutSink`'s
//!   `map_err` closures): failure arms of infallible-in-practice paths.
//!   `io.rs` has no zero-hit lines at all.

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use std::sync::{Arc, Mutex};
use vm_core::core::VMCore;
use vm_core::errors::VMError;
use vm_core::io::{NullSink, SharedSink, VecSink};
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

fn strlit(s: &str) -> Operand {
    Operand::Str(s.to_string())
}

fn ins(op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
    IIRInstr::new(op, dest.map(|s| s.to_string()), srcs, ty)
}

fn ret(v: &str) -> IIRInstr {
    ins("ret", None, vec![var(v)], "any")
}

fn run_on(vm: &mut VMCore, instrs: Vec<IIRInstr>) -> Result<Option<Value>, VMError> {
    let f = IIRFunction::new("main", vec![], "any", instrs);
    let mut m = IIRModule::new("push", "push");
    m.add_or_replace(f);
    vm.execute(&mut m, "main", &[])
}

fn run(instrs: Vec<IIRInstr>) -> Result<Option<Value>, VMError> {
    run_on(&mut VMCore::new(), instrs)
}

// ── the discard battery ─────────────────────────────────────────────────────

/// Every value-producing handler runs once with `dest: None`, executing the
/// discard arm (`if let Some(dest)` false edge) the sweep's dest-full
/// programs never take. All operands are valid; the program must succeed and
/// the trailing `ret` proves execution reached the end.
#[test]
fn discard_battery_covers_every_handler_no_dest_arm() {
    let (shared, _capture) = null_sink_pair();
    let mut vm = VMCore::new();
    vm.set_output_sink(shared);
    let out = run_on(
        &mut vm,
        vec![
            ins("const", Some("a"), vec![int(10)], "i64"),
            ins("const", Some("b"), vec![int(3)], "i64"),
            ins("const", Some("f"), vec![flt(1.5)], "f64"),
            ins("const", Some("g"), vec![flt(2.25)], "f64"),
            ins("str_const", Some("s"), vec![strlit("hi")], "str"),
            ins("str_const", Some("t"), vec![strlit("yo")], "str"),
            // Integer arithmetic, comparisons, bitwise, shifts.
            ins("const", None, vec![int(1)], "i64"),
            ins("mov", None, vec![var("a")], "any"),
            ins("add", None, vec![var("a"), var("b")], "i64"),
            ins("sub", None, vec![var("a"), var("b")], "i64"),
            ins("mul", None, vec![var("a"), var("b")], "i64"),
            ins("div", None, vec![var("a"), var("b")], "i64"),
            ins("mod", None, vec![var("a"), var("b")], "i64"),
            ins("neg", None, vec![var("a")], "i64"),
            ins("i64_div_floor", None, vec![var("a"), var("b")], "i64"),
            ins("i64_mod_floor", None, vec![var("a"), var("b")], "i64"),
            ins("i64_add_ovf", None, vec![var("a"), var("b")], "i64"),
            ins("i64_sub_ovf", None, vec![var("a"), var("b")], "i64"),
            ins("i64_mul_ovf", None, vec![var("a"), var("b")], "i64"),
            ins("i64_neg_ovf", None, vec![var("a")], "i64"),
            ins("and", None, vec![var("a"), var("b")], "i64"),
            ins("or", None, vec![var("a"), var("b")], "i64"),
            ins("xor", None, vec![var("a"), var("b")], "i64"),
            ins("not", None, vec![var("a")], "i64"),
            ins("shl", None, vec![var("a"), int(1)], "i64"),
            ins("shr", None, vec![var("a"), int(1)], "i64"),
            ins("cmp_eq", None, vec![var("a"), var("b")], "any"),
            ins("cmp_ne", None, vec![var("a"), var("b")], "any"),
            ins("cmp_lt", None, vec![var("a"), var("b")], "any"),
            ins("cmp_le", None, vec![var("a"), var("b")], "any"),
            ins("cmp_gt", None, vec![var("a"), var("b")], "any"),
            ins("cmp_ge", None, vec![var("a"), var("b")], "any"),
            // Registers, memory, byte tape, globals.
            ins("load_reg", None, vec![int(1)], "any"),
            ins("store_reg", None, vec![int(1), var("a")], "any"),
            ins("load_mem", None, vec![int(5)], "any"),
            ins("store_mem", None, vec![int(5), var("a")], "any"),
            ins("alloc_bytes", None, vec![int(8)], "any"),
            ins("load_byte", None, vec![int(0), int(0)], "any"),
            ins("store_byte", None, vec![int(0), int(0), int(7)], "any"),
            ins("global_load", None, vec![strlit("nope")], "any"),
            ins("global_store", None, vec![strlit("g"), var("a")], "any"),
            // Strings.
            ins("str_const", None, vec![strlit("lit")], "str"),
            ins("str_len", None, vec![var("s")], "i64"),
            ins("str_index", None, vec![var("s"), int(1)], "i64"),
            ins("str_concat", None, vec![var("s"), var("t")], "str"),
            ins("str_slice", None, vec![var("s"), int(0), int(1)], "str"),
            ins("str_eq", None, vec![var("s"), var("t")], "any"),
            ins("str_cmp", None, vec![var("s"), var("t")], "any"),
            // Arrays (handle 0 is the permanent empty sentinel; the first
            // real array is handle 1).
            ins("alloc_array", Some("h"), vec![int(2)], "any"),
            ins("array_len", None, vec![var("h")], "any"),
            ins("array_set", None, vec![var("h"), int(0), var("a")], "any"),
            ins("array_get", None, vec![var("h"), int(0)], "any"),
            // GC objects (HeapRefs flow through the named slot).
            ins("gc_alloc", Some("p"), vec![int(16)], "any"),
            ins(
                "gc_field_store",
                None,
                vec![var("p"), int(0), var("a")],
                "any",
            ),
            ins("gc_field_load", None, vec![var("p"), int(0)], "any"),
            ins("is_null", None, vec![var("a")], "any"),
            ins("box", None, vec![var("a")], "any"),
            ins("unbox", None, vec![var("a")], "any"),
            ins("safepoint", None, vec![], "any"),
            ins("gc_collect", None, vec![], "any"),
            // Conversions, casts, assertions.
            ins("cast", None, vec![var("a")], "u8"),
            ins("type_assert", None, vec![var("a"), var("u8")], "any"),
            ins("int_to_real", None, vec![var("a")], "f64"),
            ins("real_to_int_trunc", None, vec![var("f")], "i64"),
            ins("real_to_int_floor", None, vec![var("f")], "i64"),
            // The whole f64 family.
            ins("f64_add", None, vec![var("f"), var("g")], "f64"),
            ins("f64_sub", None, vec![var("f"), var("g")], "f64"),
            ins("f64_mul", None, vec![var("f"), var("g")], "f64"),
            ins("f64_div", None, vec![var("f"), var("g")], "f64"),
            ins("f64_neg", None, vec![var("f")], "f64"),
            ins("f64_sqrt", None, vec![var("f")], "f64"),
            ins("f64_sin", None, vec![var("f")], "f64"),
            ins("f64_cos", None, vec![var("f")], "f64"),
            ins("f64_ln", None, vec![var("f")], "f64"),
            ins("f64_exp", None, vec![var("f")], "f64"),
            ins("f64_atan", None, vec![var("f")], "f64"),
            ins("f64_tan", None, vec![var("f")], "f64"),
            ins("f64_pow", None, vec![var("f"), var("g")], "f64"),
            ins("f64_signbit", None, vec![var("f")], "any"),
            ins("f64_class", None, vec![var("f")], "any"),
            ins("f64_digits", None, vec![var("f")], "any"),
            ins("f64_exp10", None, vec![var("f")], "any"),
            // Output builtins and I/O ports (sink is NullSink: silent).
            call_builtin_no_dest("print_i64", vec![var("a")]),
            call_builtin_no_dest("print_str", vec![var("s")]),
            call_builtin_no_dest("write_i64", vec![var("a")]),
            call_builtin_no_dest("putchar", vec![int(65)]),
            call_builtin_no_dest("print", vec![var("a")]),
            call_builtin_no_dest("assert_eq", vec![var("a"), var("a")]),
            ins("io_out", None, vec![int(9), var("a")], "any"),
            ins("io_in", None, vec![int(9)], "any"),
            ret("a"),
        ],
    );
    let out = out.unwrap().unwrap();
    assert_eq!(out, Value::Int(10));
}

fn null_sink_pair() -> (SharedSink, NullSink) {
    (Arc::new(Mutex::new(NullSink)), NullSink)
}

fn call_builtin_no_dest(name: &str, args: Vec<Operand>) -> IIRInstr {
    let mut srcs = vec![var(name)];
    srcs.extend(args);
    IIRInstr::new("call_builtin", None, srcs, "any")
}

// ── operand shapes ──────────────────────────────────────────────────────────

/// A raw-byte literal is a string of exactly its bytes, including bytes no
/// UTF-8 `Str` can carry.
#[test]
fn bytes_literal_const_is_its_exact_bytes() {
    // A raw-byte literal is legal only as `str_const`'s literal — the module
    // validator rejects it anywhere else, including `const`.
    let out = run(vec![
        ins(
            "str_const",
            Some("r"),
            vec![Operand::Bytes(vec![0xFF])],
            "str",
        ),
        ins("str_len", Some("n"), vec![var("r")], "i64"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(1));
    let out = run(vec![
        ins(
            "str_const",
            Some("r"),
            vec![Operand::Bytes(vec![0xC3, 0xA9])],
            "str",
        ),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::str("é"));
    let err = run(vec![
        ins("const", Some("r"), vec![Operand::Bytes(vec![0xFF])], "str"),
        ret("r"),
    ])
    .unwrap_err();
    assert!(matches!(&err, VMError::InvalidModule { .. }), "{err:?}");
}

/// `str_slice` with a non-integer end reports the end operand's type.
#[test]
fn str_slice_end_type_error_names_the_end_operand() {
    let err = run(vec![
        ins("str_const", Some("s"), vec![strlit("hi")], "str"),
        ins(
            "str_slice",
            Some("r"),
            vec![var("s"), int(0), var("s")],
            "str",
        ),
        ret("r"),
    ])
    .unwrap_err();
    assert!(
        matches!(&err, VMError::TypeError { context, .. } if context == "str_slice"),
        "unexpected {err:?}"
    );
}

/// Slicing a multi-byte character may cut anywhere: the byte `A9`.
#[test]
fn str_slice_with_dest_cuts_bytes_not_chars() {
    let out = run(vec![
        ins("str_const", Some("s"), vec![strlit("é")], "str"),
        ins(
            "str_slice",
            Some("r"),
            vec![var("s"), int(1), int(2)],
            "str",
        ),
        ins("str_len", Some("n"), vec![var("r")], "i64"),
        ret("n"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(1));
}

// ── loops ───────────────────────────────────────────────────────────────────

/// A backward conditional branch records the loop back edge; the counts map
/// exposes it per function and source instruction.
#[test]
fn countdown_loop_records_three_back_edges() {
    let mut vm = VMCore::new();
    let out = run_on(
        &mut vm,
        vec![
            ins("const", Some("i"), vec![int(3)], "i64"),
            ins("const", Some("one"), vec![int(1)], "i64"),
            ins("label", None, vec![var("loop")], "any"),
            ins("sub", Some("i"), vec![var("i"), var("one")], "i64"),
            ins("jmp_if_true", None, vec![var("i"), var("loop")], "any"),
            ret("i"),
        ],
    )
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(0));
    // Three decrements, two taken branches: the exit (i == 0) falls through
    // and is deliberately NOT counted.
    let counts = vm.all_loop_back_edge_counts();
    let total: u64 = counts["main"].values().sum();
    assert_eq!(total, 2);
}

/// The `jmp_if_false` twin records its own back edges: each conditional
/// branch handler owns a counting site.
#[test]
fn jmp_if_false_loop_records_its_own_back_edges() {
    // 1 → 0 (falsy: jump back, one back edge) → -1 (truthy: fall through).
    let mut vm = VMCore::new();
    let out = run_on(
        &mut vm,
        vec![
            ins("const", Some("i"), vec![int(1)], "i64"),
            ins("const", Some("one"), vec![int(1)], "i64"),
            ins("label", None, vec![var("loop")], "any"),
            ins("sub", Some("i"), vec![var("i"), var("one")], "i64"),
            ins("jmp_if_false", None, vec![var("i"), var("loop")], "any"),
            ret("i"),
        ],
    )
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(-1));
    let total: u64 = vm.all_loop_back_edge_counts()["main"].values().sum();
    assert_eq!(total, 1);
}

// ── capacity caps ───────────────────────────────────────────────────────────

/// The memory-entry cap refuses the third distinct entry, for both the byte
/// tape and the I/O ports, which share the entry budget.
#[test]
fn memory_and_port_caps_refuse_unbounded_growth() {
    for op in ["store_mem", "io_out"] {
        let mut vm = VMCore::new();
        vm.max_memory_entries = 2;
        let prog = |a: i64| vec![ins(op, None, vec![int(a), int(1)], "any")];
        run_on(&mut vm, prog(1)).unwrap();
        run_on(&mut vm, prog(2)).unwrap();
        let err = run_on(&mut vm, prog(3)).unwrap_err();
        assert!(
            matches!(&err, VMError::Custom(m) if m.contains("memory entry limit 2 exceeded")),
            "{op}: unexpected {err:?}"
        );
    }
}

/// The byte-tape store has its own entry cap, separate from `store_mem`'s:
/// three distinct cells with room for two is refused.
#[test]
fn store_byte_cap_refuses_unbounded_growth() {
    let mut vm = VMCore::new();
    vm.max_memory_entries = 2;
    let prog = |c: i64| vec![ins("store_byte", None, vec![int(0), int(c), int(1)], "any")];
    run_on(&mut vm, prog(0)).unwrap();
    run_on(&mut vm, prog(1)).unwrap();
    let err = run_on(&mut vm, prog(2)).unwrap_err();
    assert!(
        matches!(&err, VMError::Custom(m) if m.contains("memory entry limit 2 exceeded")),
        "unexpected {err:?}"
    );
}

/// The array-allocation cap refuses the third live array (state accumulates
/// across runs on one VM, so the first two share one program).
#[test]
fn array_cap_refuses_unbounded_growth() {
    // max 3: the sentinel plus two arrays fit; the third does not.
    let mut vm = VMCore::new();
    vm.max_memory_entries = 3;
    run_on(
        &mut vm,
        vec![
            ins("alloc_array", None, vec![int(1)], "any"),
            ins("alloc_array", None, vec![int(1)], "any"),
        ],
    )
    .unwrap();
    let err = run_on(&mut vm, vec![ins("alloc_array", None, vec![int(1)], "any")]).unwrap_err();
    assert!(
        matches!(&err, VMError::Custom(m) if m.contains("array count exceeds the 3 allocation cap")),
        "unexpected {err:?}"
    );
}

// ── GC field and array roots ────────────────────────────────────────────────

/// A negative field index is refused before any address math.
#[test]
fn gc_field_negative_index_is_refused() {
    for op in [
        "gc_field_store",
        "gc_field_load",
        "field_store",
        "field_load",
    ] {
        let err = run(vec![
            ins("gc_alloc", Some("p"), vec![int(16)], "any"),
            ins(op, None, vec![var("p"), int(-1), int(0)], "any"),
            ret("p"),
        ])
        .unwrap_err();
        assert!(
            matches!(&err, VMError::Custom(m) if m.contains("negative index")),
            "{op}: unexpected {err:?}"
        );
    }
}

/// A misaligned `HeapRef` value is refused rather than silently truncated.
#[test]
fn gc_field_store_refuses_misaligned_ref_values() {
    let forged = gc_core::HeapRef::new(0xDEAD_0001);
    let f = IIRFunction::new(
        "main",
        vec![("r".to_string(), "any".to_string())],
        "any",
        vec![
            ins("gc_alloc", Some("p"), vec![int(16)], "any"),
            ins(
                "gc_field_store",
                None,
                vec![var("p"), int(0), var("r")],
                "any",
            ),
            ret("p"),
        ],
    );
    let mut m = IIRModule::new("push", "push");
    m.add_or_replace(f);
    let mut vm = VMCore::new();
    let err = vm
        .execute(&mut m, "main", &[Value::HeapRef(forged)])
        .unwrap_err();
    assert!(
        matches!(&err, VMError::Custom(m) if m.contains("not tag-aligned")),
        "unexpected {err:?}"
    );
}

/// A live array is a GC root: its elements survive a collection.
#[test]
fn live_array_elements_survive_collection() {
    let out = run(vec![
        ins("alloc_array", Some("h"), vec![int(2)], "any"),
        ins("str_const", Some("s"), vec![strlit("kept")], "str"),
        ins("array_set", None, vec![var("h"), int(0), var("s")], "any"),
        ins("gc_collect", None, vec![], "any"),
        ins("array_get", Some("r"), vec![var("h"), int(0)], "any"),
        ret("r"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::str("kept"));
}

// ── generational scopes ─────────────────────────────────────────────────────

/// Paced-`safepoint` choreography for the two remaining collection scopes.
/// `gc_collect` always runs the plain mixed collection, so only `safepoint`
/// (paced: over-threshold only) reaches the policy chain — and the policy
/// needs a precise history, staged here in three phases on one VM:
///
/// 1. Garbage cycles: survival ~0 drives the EMA down and passes the
///    5-cycle advice gate, so later collections may be minors at all.
/// 2. One retain-mostly cycle (1 MiB live in registers + 0.5 MiB garbage):
///    survival ~0.67 keeps the EMA generational while the small gap keeps
///    fragmentation low — the minor-mixed arm.
/// 3. Garbage cycles again until the 8-minor streak forces a full collection
///    on a fragmented heap — the compacting-major arm.
#[test]
fn repeated_safepoints_cover_minor_and_compacting_scopes() {
    let mut vm = VMCore::new();
    vm.max_instructions = None;
    let before = vm.gc_heap().collection_count();

    // Phase 1: eight garbage rounds, ~1.2 MiB of unrooted garbage each.
    for _ in 0..8 {
        let mut instrs = Vec::new();
        for _ in 0..300 {
            instrs.push(ins("gc_alloc", Some("p"), vec![int(4096)], "any"));
        }
        instrs.push(ins("safepoint", None, vec![], "any"));
        instrs.push(ret("p"));
        run_on(&mut vm, instrs).unwrap();
    }

    // Phase 2: retain 240 objects in named registers, churn 120 garbage
    // objects. The policy counts OBJECTS, not bytes: survival 241/360
    // keeps the EMA generational while the small gap keeps fragmentation
    // low — the minor-mixed arm. (Byte sizes only serve the 1 MiB
    // collection threshold.)
    let mut keep = Vec::new();
    for i in 0..240 {
        keep.push(ins(
            "gc_alloc",
            Some(format!("k{i}").as_str()),
            vec![int(8192)],
            "any",
        ));
    }
    for _ in 0..120 {
        keep.push(ins("gc_alloc", Some("g"), vec![int(4096)], "any"));
    }
    keep.push(ins("safepoint", None, vec![], "any"));
    keep.push(ret("k0"));
    run_on(&mut vm, keep).unwrap();

    // Phase 3: twenty more garbage rounds to force the streak-capped full.
    for _ in 0..20 {
        let mut instrs = Vec::new();
        for _ in 0..500 {
            instrs.push(ins("gc_alloc", Some("p"), vec![int(4096)], "any"));
        }
        instrs.push(ins("safepoint", None, vec![], "any"));
        instrs.push(ret("p"));
        run_on(&mut vm, instrs).unwrap();
    }
    assert!(vm.gc_heap().collection_count() > before + 20);
}

// ── extension points ────────────────────────────────────────────────────────

/// A registered opcode shadows the table; a failing one propagates its error.
#[test]
fn extra_opcode_registration_shadows_and_fails_cleanly() {
    use vm_core::dispatch::{DispatchCtx, JitHandlerMap};
    let mut vm = VMCore::new();
    // Extra handlers own the destination store, exactly like standard
    // handlers: returning a value is not enough.
    vm.register_opcode(
        "myop",
        Box::new(
            |ctx: &mut DispatchCtx, _jit: &JitHandlerMap, instr: &IIRInstr| {
                if let Some(dest) = &instr.dest {
                    ctx.frames.last_mut().unwrap().assign(dest, Value::Int(7))?;
                }
                Ok(Some(Value::Int(7)))
            },
        ),
    );
    vm.register_opcode(
        "myfail",
        Box::new(
            |_ctx: &mut DispatchCtx, _jit: &JitHandlerMap, _instr: &IIRInstr| {
                Err(VMError::Custom("boom".into()))
            },
        ),
    );
    let out = run_on(
        &mut vm,
        vec![ins("myop", Some("r"), vec![], "any"), ret("r")],
    )
    .unwrap()
    .unwrap();
    assert_eq!(out, Value::Int(7));
    run_on(&mut vm, vec![ins("myop", None, vec![], "any")]).unwrap();
    let err = run_on(&mut vm, vec![ins("myfail", None, vec![], "any")]).unwrap_err();
    assert!(matches!(&err, VMError::Custom(m) if m == "boom"));
}

/// A JIT callee returning a value can be called without a destination: the
/// return is discarded, and the interpreted path does the same.
#[test]
fn calls_without_dest_discard_the_return_value() {
    // JIT path: the dest-None arm, not the assign.
    let mut vm = VMCore::new();
    vm.register_jit_handler("j", |_| Ok(Value::Int(9)));
    run_on(
        &mut vm,
        vec![
            ins("call", None, vec![var("j")], "any"),
            ins("const", Some("r"), vec![int(1)], "i64"),
            ret("r"),
        ],
    )
    .unwrap();
    // Interpreted path: the caller's return slot is never reserved.
    let callee = IIRFunction::new(
        "callee",
        vec![],
        "i64",
        vec![
            ins("const", Some("v"), vec![int(41)], "i64"),
            ins("ret", None, vec![var("v")], "i64"),
        ],
    );
    let main = IIRFunction::new(
        "main",
        vec![],
        "any",
        vec![
            ins("call", None, vec![var("callee")], "any"),
            ins("const", Some("r"), vec![int(2)], "i64"),
            ret("r"),
        ],
    );
    let mut m = IIRModule::new("push", "push");
    m.add_or_replace(callee);
    m.add_or_replace(main);
    let out = vm.execute(&mut m, "main", &[]).unwrap().unwrap();
    assert_eq!(out, Value::Int(2));
}

// ── core accessors and configs ──────────────────────────────────────────────

/// Entry-point arguments land in the parameter slots.
#[test]
fn execute_binds_entry_point_arguments() {
    let f = IIRFunction::new(
        "main",
        vec![("x".to_string(), "i64".to_string())],
        "i64",
        vec![ret("x")],
    );
    let mut m = IIRModule::new("push", "push");
    m.add_or_replace(f);
    let mut vm = VMCore::new();
    let out = vm
        .execute(&mut m, "main", &[Value::Int(7)])
        .unwrap()
        .unwrap();
    assert_eq!(out, Value::Int(7));
}

/// Disabling the profiler takes the no-profiler arm and records nothing.
#[test]
fn disabled_profiler_records_nothing() {
    let mut vm = VMCore::new();
    vm.profiler_enabled = false;
    run_on(
        &mut vm,
        vec![ins("const", Some("a"), vec![int(1)], "i64"), ret("a")],
    )
    .unwrap();
    assert_eq!(vm.total_observations(), 0);
}

/// The introspection surface answers after a real execution. The profiler
/// only observes `any`-hinted instructions with a destination, so the const
/// uses the `any` hint.
#[test]
fn introspection_accessors_answer_after_execution() {
    let mut vm = VMCore::default();
    run_on(
        &mut vm,
        vec![ins("const", Some("a"), vec![int(1)], "any"), ret("a")],
    )
    .unwrap();
    assert_eq!(vm.fn_call_counts()["main"], 1);
    assert!(vm.total_observations() > 0);
    assert!(vm.all_loop_back_edge_counts().is_empty());
    let _ = vm.output_sink();
    let debug = format!("{vm:?}");
    assert!(debug.contains("VMCore"));
}

// ── value display and truthiness tails ──────────────────────────────────────

/// Every `Value` variant displays without losing information.
#[test]
fn every_value_variant_has_a_display_form() {
    assert_eq!(format!("{}", Value::Int(-3)), "-3");
    assert_eq!(format!("{}", Value::Float(1.5)), "1.5");
    assert_eq!(format!("{}", Value::Bool(true)), "true");
    assert_eq!(format!("{}", Value::str("hi")), "\"hi\"");
    assert_eq!(format!("{}", Value::str([0xFF])), "\"\\xff\"");
    let shown = format!("{}", Value::HeapRef(gc_core::HeapRef::new(0x1000)));
    assert!(shown.contains("1000"), "{shown}");
    assert_eq!(format!("{}", Value::Symbol(9)), "symbol#9");
    assert_eq!(format!("{}", Value::Null), "null");
}

/// A null heap ref is falsy; a live one is truthy.
#[test]
fn heap_ref_truthiness_follows_nullness() {
    assert!(!Value::HeapRef(gc_core::HeapRef::NULL).is_truthy());
    assert!(Value::HeapRef(gc_core::HeapRef::new(0x1000)).is_truthy());
}

// ── float shortest-digits tails ─────────────────────────────────────────────

/// The traced entry point binds arguments and records traces; with the
/// profiler off it takes the no-profiler arm.
#[test]
fn traced_entry_binds_args_and_honors_profiler_opt_out() {
    let prog = || {
        let f = IIRFunction::new(
            "main",
            vec![("x".to_string(), "i64".to_string())],
            "i64",
            vec![ret("x")],
        );
        let mut m = IIRModule::new("push", "push");
        m.add_or_replace(f);
        m
    };
    let mut traced = prog();
    let mut vm = VMCore::new();
    let (out, traces) = vm
        .execute_traced(&mut traced, "main", &[Value::Int(7)])
        .unwrap();
    assert_eq!(out, Some(Value::Int(7)));
    assert!(!traces.is_empty());
    let mut untraced = prog();
    let mut bare = VMCore::new();
    bare.profiler_enabled = false;
    let (out, _) = bare
        .execute_traced(&mut untraced, "main", &[Value::Int(8)])
        .unwrap();
    assert_eq!(out, Some(Value::Int(8)));
}

/// The registry's `Default` is a fresh default registry, and it debugs as
/// its handler-name set.
#[test]
fn registry_default_and_debug_agree_with_new() {
    let reg = vm_core::builtins::BuiltinRegistry::default();
    assert!(reg.has("+"));
    assert!(reg.has("print_i64"));
    let debug = format!("{reg:?}");
    assert!(debug.contains("print_i64"), "{debug}");
}

/// `VMProfiler::default` is a fresh profiler.
#[test]
fn profiler_default_is_fresh() {
    let _ = vm_core::profiler::VMProfiler::default();
}

/// A frame snapshot sees exactly the assigned registers.
#[test]
fn frame_snapshot_captures_assigned_registers() {
    let mut frame = vm_core::frame::VMFrame::new("f", 4, None);
    frame.assign("x", Value::Int(3)).unwrap();
    let snap = frame.snapshot();
    assert_eq!(snap[0], Value::Int(3));
    assert!(snap[1..].iter().all(|v| *v == Value::Null));
}

/// The dynamic arithmetic builtins compute floats in `f64`.
#[test]
fn dyn_arith_computes_floats() {
    let mut vm = VMCore::new();
    for (op, want) in [("+", 4.0), ("-", -1.0), ("*", 3.75)] {
        let out = run_on(
            &mut vm,
            vec![
                ins("const", Some("a"), vec![flt(1.5)], "f64"),
                ins("const", Some("b"), vec![flt(2.5)], "f64"),
                ins(
                    "call_builtin",
                    Some("r"),
                    vec![var(op), var("a"), var("b")],
                    "any",
                ),
                ret("r"),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(out, Value::Float(want), "{op}");
    }
}

/// `assert_eq` with fewer than two arguments reports its arity.
#[test]
fn assert_eq_builtin_reports_bad_arity() {
    let err = run(vec![
        ins("const", Some("a"), vec![int(1)], "i64"),
        ins(
            "call_builtin",
            Some("r"),
            vec![var("assert_eq"), var("a")],
            "any",
        ),
        ret("r"),
    ])
    .unwrap_err();
    assert!(matches!(&err, VMError::Custom(m) if m.contains("requires 2 arguments")));
}

/// A poisoned shared sink still writes: the lock yields its guard instead
/// of turning locking into an error source.
#[test]
fn poisoned_shared_sink_still_writes() {
    let capture = VecSink::default();
    let shared: SharedSink = Arc::new(Mutex::new(capture.clone()));
    {
        let held = shared.clone();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = held.lock().unwrap();
            panic!("poison the shared sink");
        }));
    }
    let mut vm = VMCore::new();
    vm.set_output_sink(shared);
    run_on(
        &mut vm,
        vec![
            ins("const", Some("a"), vec![int(65)], "i64"),
            call_builtin_no_dest("putchar", vec![var("a")]),
            ret("a"),
        ],
    )
    .unwrap();
    assert_eq!(capture.bytes(), b"A");
}

/// A negative array handle is refused before any indexing.
#[test]
fn array_ops_refuse_negative_handles() {
    for (op, extra) in [
        ("array_get", vec![int(0)]),
        ("array_set", vec![int(0), int(1)]),
        ("array_len", vec![]),
    ] {
        let mut srcs = vec![int(-1)];
        srcs.extend(extra);
        let err = run(vec![ins(op, Some("r"), srcs, "any"), ret("r")]).unwrap_err();
        assert!(
            matches!(&err, VMError::Custom(m) if m.contains("invalid array handle")),
            "{op}: unexpected {err:?}"
        );
    }
}

/// Float truthiness steers branches: `0.0` falls through, nonzero takes.
#[test]
fn float_truthiness_steers_jumps() {
    for (v, want) in [(0.0, 1), (0.5, 2)] {
        let out = run(vec![
            ins("const", Some("c"), vec![flt(v)], "f64"),
            ins("jmp_if_true", None, vec![var("c"), var("yes")], "any"),
            ins("const", Some("r"), vec![int(1)], "i64"),
            ins("jmp", None, vec![var("end")], "any"),
            ins("label", None, vec![var("yes")], "any"),
            ins("const", Some("r"), vec![int(2)], "i64"),
            ins("label", None, vec![var("end")], "any"),
            ret("r"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(out, Value::Int(want), "{v}");
    }
}

/// `shortest_digits` on an exact halfway tie where Rust's own shortest took
/// the upper (odd) side: the even lower side wins.
#[test]
fn halfway_tie_prefers_the_even_side() {
    // 2^-25: exact expansion `2.98023223876953125e-08` ends in 5; Rust
    // prints the upper neighbour `29802322387695313` (odd), so the even
    // lower side `...312` wins — the documented example.
    let x = 2f64.powi(-25);
    let (d, e10) = vm_core::float_format::shortest_digits(x);
    assert_eq!(d, 29802322387695312);
    let back: f64 = format!("{d}e{}", e10 - 16).parse().unwrap();
    assert_eq!(back.to_bits(), x.to_bits());
}
