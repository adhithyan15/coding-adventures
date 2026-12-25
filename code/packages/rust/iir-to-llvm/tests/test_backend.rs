//! Integration tests for `iir-to-llvm`.
//!
//! Test groups (grow with each release):
//!
//! 1. Validator behaviour (LLVM01 + LLVM02 rules)
//! 2. Header output shape (LLVM01)
//! 3. Function signatures (LLVM02)
//! 4. ret_void / ret lowering (LLVM02)
//! 5. const / mov lowering (LLVM02)
//! 6. Config defaults
//! 7. Error display

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use iir_to_llvm::{lower_iir_to_llvm, validate_for_llvm, IIRLlvmConfig, IIRLlvmError};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn empty_module() -> IIRModule {
    IIRModule {
        name: "demo".into(),
        functions: vec![],
        entry_point: None,
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

fn module_with(func: IIRFunction) -> IIRModule {
    let entry = func.name.clone();
    IIRModule {
        name: "test".into(),
        functions: vec![func],
        entry_point: Some(entry),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

fn lower(module: &IIRModule) -> String {
    lower_iir_to_llvm(module, &IIRLlvmConfig::default()).expect("lowering should succeed")
}

// ===========================================================================
// 1. Validator behaviour
// ===========================================================================

#[test]
fn validate_returns_empty_for_empty_module() {
    assert!(validate_for_llvm(&empty_module()).is_empty());
}

/// A function with only supported ops/types validates clean.
#[test]
fn validate_accepts_supported_ret_void_function() {
    let f = IIRFunction::new("main", vec![], "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")]);
    assert!(validate_for_llvm(&module_with(f)).is_empty());
}

/// Unsupported op (e.g. `safepoint`, still outside the LLVM03 whitelist) is flagged.
#[test]
fn validate_rejects_unsupported_op() {
    let f = IIRFunction::new("main", vec![], "void",
        vec![
            IIRInstr::new("safepoint", None, vec![], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let errors = validate_for_llvm(&module_with(f));
    assert!(errors.iter().any(|e| e.contains("UnsupportedOp")),
        "expected UnsupportedOp for `safepoint`; got: {errors:?}");
}

/// Unsupported type (e.g. `ref<X>`) is flagged.
#[test]
fn validate_rejects_unsupported_type() {
    let f = IIRFunction::new("main", vec![], "ref<Foo>",
        vec![IIRInstr::new("ret_void", None, vec![], "void")]);
    let errors = validate_for_llvm(&module_with(f));
    assert!(errors.iter().any(|e| e.contains("UnsupportedType")),
        "expected UnsupportedType for ret-type ref<Foo>; got: {errors:?}");
}

/// Unsupported param type is flagged.
#[test]
fn validate_rejects_unsupported_param_type() {
    // A non-Lispy `ref<…>` has no LLVM value model and is still rejected.
    let f = IIRFunction::new(
        "f",
        vec![("p".into(), "ref<Foo>".into())],
        "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")],
    );
    let errors = validate_for_llvm(&module_with(f));
    assert!(errors.iter().any(|e| e.contains("UnsupportedType") && e.contains("ref<Foo>")),
        "expected UnsupportedType for param `ref<Foo>`; got: {errors:?}");
}

/// E4-dyn (E4d-2b): a `str` parameter / return type is now accepted — a string
/// is carried as an i64 handle across function boundaries, so an ALGOL
/// `string procedure` (which returns a runtime string) lowers cleanly.
#[test]
fn validate_accepts_str_param_and_return() {
    let f = IIRFunction::new(
        "f",
        vec![("p".into(), "str".into())],
        "str",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("p".into())], "str")],
    );
    let errors = validate_for_llvm(&module_with(f));
    assert!(errors.is_empty(), "str param/return should be valid; got: {errors:?}");
}

// ===========================================================================
// 2. Header output shape (LLVM01 — kept green)
// ===========================================================================

#[test]
fn output_contains_module_id_comment() {
    let cfg = IIRLlvmConfig::new("hello_module");
    let ll = lower_iir_to_llvm(&empty_module(), &cfg).expect("lower");
    assert!(ll.contains("; ModuleID = 'hello_module'"));
}

#[test]
fn output_contains_target_triple() {
    let cfg = IIRLlvmConfig::default().with_target("riscv32-unknown-elf");
    let ll = lower_iir_to_llvm(&empty_module(), &cfg).expect("lower");
    assert!(ll.contains("target triple = \"riscv32-unknown-elf\""));
}

/// LLVM01 acceptance criterion: first non-blank line starts with `;` or `target`.
#[test]
fn output_starts_with_comment_or_target() {
    let ll = lower(&empty_module());
    let first = ll.lines().map(str::trim).find(|l| !l.is_empty()).unwrap();
    assert!(first.starts_with(';') || first.starts_with("target"),
        "first non-blank line: {first:?}");
}

// ===========================================================================
// 3. Function signatures (LLVM02)
// ===========================================================================

/// Void function with no params: `define void @main() {`.
#[test]
fn signature_void_no_params() {
    let f = IIRFunction::new("main", vec![], "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("define void @main()"),
        "expected `define void @main()` in:\n{ll}");
}

/// Signed-int return + two i32 params: param types use LLVM's signless `i32`.
#[test]
fn signature_i32_with_two_params() {
    let f = IIRFunction::new(
        "add",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i32")],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("define i32 @add(i32 %a, i32 %b)"),
        "expected `define i32 @add(i32 %a, i32 %b)` in:\n{ll}");
}

/// f64 maps to LLVM `double`, f32 to `float`.
#[test]
fn signature_float_types_map_correctly() {
    let f = IIRFunction::new(
        "f",
        vec![("x".into(), "f32".into()), ("y".into(), "f64".into())],
        "f64",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("y".into())], "f64")],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("define double @f(float %x, double %y)"),
        "expected float→`float`, f64→`double` in:\n{ll}");
}

/// u32 and i32 both map to LLVM `i32` (signless).
#[test]
fn signature_u32_and_i32_both_map_to_llvm_i32() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "u32".into()), ("b".into(), "i32".into())],
        "u32",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "u32")],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("define i32 @f(i32 %a, i32 %b)"),
        "expected both u32 and i32 → LLVM i32 in:\n{ll}");
}

// ===========================================================================
// 4. ret_void / ret lowering
// ===========================================================================

#[test]
fn ret_void_emits_ret_void_line() {
    let f = IIRFunction::new("main", vec![], "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("  ret void"),
        "expected `  ret void` in:\n{ll}");
}

#[test]
fn ret_with_const_inlines_literal() {
    let f = IIRFunction::new("answer", vec![], "i64",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "i64"),
            IIRInstr::new("ret",   None,             vec![Operand::Var("v".into())], "i64"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("ret i64 42"),
        "expected `ret i64 42` (const inlined); got:\n{ll}");
    // And we must NOT have emitted a useless SSA assignment for the const.
    assert!(!ll.contains("= add i64 0, 42"),
        "const should not have produced an `add 0, x` no-op; got:\n{ll}");
}

#[test]
fn ret_with_param_uses_param_register() {
    let f = IIRFunction::new(
        "identity",
        vec![("x".into(), "i32".into())],
        "i32",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i32")],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("ret i32 %x"),
        "expected `ret i32 %x`; got:\n{ll}");
}

#[test]
fn ret_with_undefined_var_is_error() {
    let f = IIRFunction::new("oops", vec![], "i32",
        vec![IIRInstr::new("ret", None,
            vec![Operand::Var("nonexistent".into())], "i32")]);
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default())
        .expect_err("undefined var should fail lowering");
    match err {
        IIRLlvmError::UndefinedVariable { name, .. } => assert_eq!(name, "nonexistent"),
        other => panic!("expected UndefinedVariable, got: {other:?}"),
    }
}

// ===========================================================================
// 5. const / mov lowering
// ===========================================================================

#[test]
fn const_does_not_emit_an_llvm_line() {
    let f = IIRFunction::new("only_const", vec![], "i64",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("ret",   None,             vec![Operand::Var("v".into())], "i64"),
        ]);
    let ll = lower(&module_with(f));
    // The whole function body should be exactly one `ret` line.
    let body: Vec<&str> = ll.lines()
        .skip_while(|l| !l.starts_with("define"))
        .skip(1)  // skip the `define` line
        .take_while(|l| !l.starts_with('}'))
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert_eq!(body.len(), 1,
        "expected exactly 1 body line (the ret); got {body:?} in:\n{ll}");
    assert!(body[0].trim().starts_with("ret "),
        "expected the single body line to be `ret …`; got {:?}", body[0]);
}

#[test]
fn mov_chains_through_constants() {
    // const v = 7 ; mov w v ; mov x w ; ret x
    let f = IIRFunction::new("chain", vec![], "i32",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("mov",   Some("w".into()), vec![Operand::Var("v".into())], "i32"),
            IIRInstr::new("mov",   Some("x".into()), vec![Operand::Var("w".into())], "i32"),
            IIRInstr::new("ret",   None,             vec![Operand::Var("x".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("ret i32 7"),
        "mov chain should resolve `x` back to literal 7; got:\n{ll}");
}

#[test]
fn mov_aliases_a_param() {
    // fn f(p: i32) -> i32 { mov q p ; ret q }
    let f = IIRFunction::new(
        "f",
        vec![("p".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("mov", Some("q".into()), vec![Operand::Var("p".into())], "i32"),
            IIRInstr::new("ret", None,             vec![Operand::Var("q".into())], "i32"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("ret i32 %p"),
        "mov of a param should resolve to `%p`; got:\n{ll}");
}

// ===========================================================================
// 6. Config defaults
// ===========================================================================

#[test]
fn default_config_has_nonempty_triple() {
    let cfg = IIRLlvmConfig::default();
    assert!(!cfg.target_triple.is_empty());
    assert!(!cfg.module_name.is_empty());
}

#[test]
fn new_sets_module_name_keeps_default_triple() {
    let cfg = IIRLlvmConfig::new("custom");
    assert_eq!(cfg.module_name, "custom");
    assert_eq!(cfg.target_triple, IIRLlvmConfig::default().target_triple);
}

// ===========================================================================
// 7. Error display
// ===========================================================================

// ===========================================================================
// 8. LLVM03 — arithmetic
// ===========================================================================
//
// IIR's `add`/`sub`/`mul`/`div`/`rem` lower to LLVM `add`/`sub`/`mul` for
// signedness-agnostic ops, and to `sdiv`/`udiv`/`srem`/`urem` for the
// signedness-sensitive ones.  Floats use `fadd`/`fsub`/`fmul`/`fdiv`/`frem`.
//
// Signedness comes from the IIR type_hint prefix: `i*` → signed, `u*` →
// unsigned.

#[test]
fn arith_add_i32_emits_add() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("add", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%v = add i32 %a, %b"),
        "expected `%v = add i32 %a, %b` in:\n{ll}");
}

#[test]
fn arith_add_f64_emits_fadd_double() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "f64".into()), ("b".into(), "f64".into())],
        "f64",
        vec![
            IIRInstr::new("add", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "f64"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%v = fadd double %a, %b"),
        "expected `%v = fadd double %a, %b` in:\n{ll}");
}

#[test]
fn arith_div_signed_emits_sdiv() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("div", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%v = sdiv i32 %a, %b"),
        "expected sdiv for i32; got:\n{ll}");
}

#[test]
fn arith_div_unsigned_emits_udiv() {
    // A `u32` divide. Every IIR value flows through an i64 slot in this backend
    // (frontends widen params/returns to i64 and carry the narrow width only on
    // the operation's type_hint — exactly this shape), so the unsigned divide
    // computes at i64 (`udiv`, NOT `sdiv`) and then masks the result to 32 bits
    // (E2 register width & wrap). Operand width stays i64; only the value wraps.
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new("div", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "u32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("udiv i64 %a, %b"),
        "expected unsigned udiv at i64 width; got:\n{ll}");
    assert!(ll.contains(", 4294967295"),
        "expected the u32 wrap mask (0xFFFFFFFF); got:\n{ll}");
}

// ── E2 — register width & wrap (narrow unsigned arithmetic) ──────────────────

/// Build `f(a: i64, b: i64) -> i64 { v = <op>(a, b) : <hint>; ret v }` — the
/// shape every frontend produces for a narrow-typed binary op (i64 slots, the
/// narrow width carried only on the op's type_hint).
fn narrow_binop_fn(op: &str, hint: &str) -> IIRFunction {
    IIRFunction::new(
        "f",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new(op, Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], hint),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    )
}

/// Bitwise NOT — LLVM has no `not` instruction, so it is `xor x, -1`. For a
/// narrow unsigned width the E2 mask brings it into range (`~0u8 = 255`).
/// Unlocks Nib N3-`~` / Oct O2-`~`. (Verified end-to-end on real `clang`:
/// `not 0 : u8` returns exit `255`.)
#[test]
fn not_u8_is_xor_minus1_then_masked() {
    let f = IIRFunction::new("f", vec![("a".into(), "i64".into())], "i64", vec![
        IIRInstr::new("not", Some("v".into()), vec![Operand::Var("a".into())], "u8"),
        IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
    ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("xor i64 %a, -1"), "u8 not is `xor i64 a, -1`; got:\n{ll}");
    assert!(ll.contains(", 255"), "u8 not masks with 0xFF (so ~0u8 = 255); got:\n{ll}");
}

#[test]
fn not_i64_is_plain_xor_no_mask() {
    let f = IIRFunction::new("f", vec![("a".into(), "i64".into())], "i64", vec![
        IIRInstr::new("not", Some("v".into()), vec![Operand::Var("a".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
    ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("xor i64 %a, -1"), "i64 not is `xor i64 a, -1`; got:\n{ll}");
    assert!(!ll.contains(", 255") && !ll.contains(", 4294967295"),
        "full-width i64 not gets no mask; got:\n{ll}");
}

// ---------------------------------------------------------------------------
// Logical shifts — `shl` / `shr` with the NIB00 N4 count rule (#21477)
// ---------------------------------------------------------------------------
//
//   a << n  = (a * 2^n) mod 2^N   when n < N,  0 when n >= N
//   a >> n  = floor(a / 2^n)      when n < N,  0 when n >= N
//
// N is the type's width (u4 -> 4, u8 -> 8); the count is never reduced mod N.

fn shift_fn(op: &str, ty: &str) -> IIRFunction {
    IIRFunction::new(
        "f",
        vec![("a".into(), "i64".into()), ("n".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new(op, Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("n".into())], ty),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    )
}

#[test]
fn shifts_validate_and_lower_with_count_guard_and_mask() {
    for (op, ty, width, mask, llvm_op) in [
        ("shl", "u8", 8, 255, "shl"),
        ("shr", "u8", 8, 255, "lshr"),
        ("shl", "u4", 4, 15, "shl"),
        ("shr", "u4", 4, 15, "lshr"),
    ] {
        let m = module_with(shift_fn(op, ty));
        assert!(validate_for_llvm(&m).is_empty(), "{op} {ty} must validate");
        let ll = lower(&m);
        assert!(ll.contains(&format!("icmp uge i64 %n, {width}")),
            "{op} {ty}: count >= {width} must be detected; got:\n{ll}");
        assert!(ll.contains(&format!("{llvm_op} i64 %a,")), "{op} {ty}: {llvm_op}; got:\n{ll}");
        assert!(ll.contains(&format!(", {mask}")),
            "{op} {ty}: result masked to {mask}; got:\n{ll}");
        assert!(ll.contains("select i1"), "{op} {ty}: out-of-range count selects 0; got:\n{ll}");
    }
}

#[test]
fn shift_on_a_signed_or_unsupported_type_is_refused_not_guessed() {
    // NIB00 N4 defines shifts for unsigned widths only; backends disagree on
    // signed shifts, so `i64` (and anything else) must be refused for both ops.
    for op in ["shl", "shr"] {
        for ty in ["i64", "f64", "bool"] {
            let m = module_with(shift_fn(op, ty));
            let err = lower_iir_to_llvm(&m, &IIRLlvmConfig::default())
                .expect_err(&format!("{op} {ty} must be refused"));
            let msg = err.to_string();
            assert!(msg.contains("signed shift semantics differ"), "{op} {ty}: {msg}");
        }
        // `u64` is unsigned and shifts at N = 64 with no mask.
        let ll = lower(&module_with(shift_fn(op, "u64")));
        assert!(ll.contains("icmp uge i64 %n, 64"), "{op} u64; got:\n{ll}");
    }
}

/// End-to-end on real `clang`: every row is `(op, type, a, n, expected)`, run as
/// a `main` over constants, the exit status being the result (all fit in 8 bits).
/// Covers the issue's reproducer (`255u8 << 4 = 240`), u4 masking
/// (`9u4 << 1 = 2`), `>>`, and the count-at-or-above-width rule (N4).
/// Skipped if `clang` is absent.
#[test]
fn shifts_run_on_real_clang_with_nib00_semantics() {
    use std::process::Command;
    if Command::new("clang").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("clang not available — skipping shifts_run_on_real_clang_with_nib00_semantics");
        return;
    }
    let rows: &[(&str, &str, i64, i64, i32)] = &[
        ("shl", "u8", 255, 4, 240),  // issue #21477 reproducer
        ("shl", "u8", 1, 7, 128),
        ("shl", "u8", 1, 8, 0),      // count == width: 0, not 1 << 0
        ("shl", "u8", 1, 200, 0),    // far past the width
        ("shl", "u8", 255, 0, 255),
        ("shl", "u4", 9, 1, 2),      // 18 mod 16: masking
        ("shl", "u4", 9, 4, 0),      // count == width
        ("shl", "u4", 9, 15, 0),     // largest writable u4 count
        ("shr", "u8", 0xF0, 4, 15),
        ("shr", "u8", 255, 7, 1),
        ("shr", "u8", 255, 8, 0),    // count == width
        ("shr", "u8", 255, 200, 0),
        ("shr", "u4", 12, 2, 3),
        ("shr", "u4", 15, 4, 0),     // count == width
        ("shr", "u4", 15, 15, 0),
    ];
    let dir = std::env::temp_dir().join(format!("shift_llvm_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    for (i, (op, ty, a, n, want)) in rows.iter().enumerate() {
        let main = IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(*a)], "i64"),
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(*n)], "i64"),
            IIRInstr::new(*op, Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("n".into())], *ty),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ]);
        let ll = lower(&module_with(main));
        let ll_path = dir.join(format!("p{i}.ll"));
        let exe = dir.join(format!("p{i}"));
        std::fs::write(&ll_path, &ll).expect("write .ll");
        let built = Command::new("clang").arg("-x").arg("ir").arg(&ll_path)
            .arg("-o").arg(&exe).output().expect("run clang");
        assert!(built.status.success(), "clang failed for {op} {ty} {a} {n}:\n{}\n{ll}",
            String::from_utf8_lossy(&built.stderr));
        let code = Command::new(&exe).status().expect("run exe").code();
        assert_eq!(code, Some(*want), "{ty}: {a} {op} {n}\n{ll}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn e2_u8_add_computes_at_i64_then_masks() {
    // `200u8 + 100u8 = 44`: add at i64 (operands are i64 slots), then `and` to
    // 8 bits. Typing the add `i8` over i64 SSA operands would be invalid IR —
    // this is why the wrap is a mask, not a narrow-typed op.
    let ll = lower(&module_with(narrow_binop_fn("add", "u8")));
    assert!(ll.contains("add i64 %a, %b"), "u8 add computes at i64; got:\n{ll}");
    assert!(ll.contains(", 255"), "u8 add masks with 0xFF; got:\n{ll}");
}

#[test]
fn e2_u16_and_u4_masks_match_width() {
    let ll16 = lower(&module_with(narrow_binop_fn("mul", "u16")));
    assert!(ll16.contains("mul i64 %a, %b") && ll16.contains(", 65535"),
        "u16 mul → mul i64 + mask 0xFFFF; got:\n{ll16}");
    let ll4 = lower(&module_with(narrow_binop_fn("sub", "u4")));
    assert!(ll4.contains("sub i64 %a, %b") && ll4.contains(", 15"),
        "u4 sub → sub i64 + mask 0xF; got:\n{ll4}");
}

#[test]
fn e2_bitwise_u8_xor_masks() {
    let ll = lower(&module_with(narrow_binop_fn("xor", "u8")));
    assert!(ll.contains("xor i64 %a, %b") && ll.contains(", 255"),
        "u8 xor → xor i64 + mask 0xFF; got:\n{ll}");
}

#[test]
fn e2_wide_widths_emit_no_mask() {
    // i64/u64 are full-word; signed narrow (i8/i16/i32) are out of E2 scope —
    // none of them gets a width mask, so the op is a plain single instruction.
    for hint in ["i64", "u64"] {
        let ll = lower(&module_with(narrow_binop_fn("add", hint)));
        assert!(ll.contains("add i64 %a, %b"), "{hint} add at i64; got:\n{ll}");
        assert!(!ll.contains(", 255") && !ll.contains(", 4294967295"),
            "{hint} add must NOT mask; got:\n{ll}");
    }
}

#[test]
fn arith_rem_signed_emits_srem_unsigned_urem() {
    // Both functions in one module to confirm sign-discrimination.
    let signed = IIRFunction::new(
        "s",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new("rem", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ]);
    let unsigned = IIRFunction::new(
        "u",
        vec![("a".into(), "u64".into()), ("b".into(), "u64".into())],
        "u64",
        vec![
            IIRInstr::new("rem", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "u64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u64"),
        ]);
    let module = IIRModule {
        name: "two".into(),
        functions: vec![signed, unsigned],
        entry_point: None,
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("srem i64"), "expected srem for i64; got:\n{ll}");
    assert!(ll.contains("urem i64"), "expected urem for u64; got:\n{ll}");
}

#[test]
fn arith_inlines_const_operand() {
    // const c = 5 ; add v, a, c ; ret v
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("const", Some("c".into()), vec![Operand::Int(5)], "i32"),
            IIRInstr::new("add",   Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("c".into())], "i32"),
            IIRInstr::new("ret",   None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%v = add i32 %a, 5"),
        "const operand should inline literally; got:\n{ll}");
}

#[test]
fn bitwise_bool_ops_lower_as_i1_logic() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "bool".into()), ("b".into(), "bool".into())],
        "bool",
        vec![
            IIRInstr::new("and", Some("both".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "bool"),
            IIRInstr::new("or", Some("either".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "bool"),
            IIRInstr::new("xor", Some("v".into()),
                vec![Operand::Var("both".into()), Operand::Var("either".into())], "bool"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "bool"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%both = and i1 %a, %b"),
        "expected i1 and; got:\n{ll}");
    assert!(ll.contains("%either = or i1 %a, %b"),
        "expected i1 or; got:\n{ll}");
    assert!(ll.contains("%v = xor i1 %both, %either"),
        "expected i1 xor; got:\n{ll}");
}

// ===========================================================================
// 9. LLVM03 — comparison
// ===========================================================================
//
// Cmps emit `icmp <pred>` (or `fcmp <pred>`) and produce an i1; if the IIR
// type_hint is wider than i1 we zext to that width.  Signedness predicates:
//
// | IIR op | i32 | u32 | f64 |
// |--------|-----|-----|-----|
// | eq     | eq  | eq  | oeq |
// | ne     | ne  | ne  | one |
// | lt     | slt | ult | olt |
// | gt     | sgt | ugt | ogt |

#[test]
fn cmp_eq_i32_emits_icmp_eq_and_zext_i32() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("eq", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%v.i1 = icmp eq i32 %a, %b"),
        "expected icmp eq i32; got:\n{ll}");
    assert!(ll.contains("%v = zext i1 %v.i1 to i32"),
        "expected zext to i32; got:\n{ll}");
}

#[test]
fn cmp_lt_unsigned_emits_ult() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "u32".into()), ("b".into(), "u32".into())],
        "i32",
        vec![
            IIRInstr::new("lt", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "u32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("icmp ult i32"),
        "expected ult for u32 operand; got:\n{ll}");
}

#[test]
fn cmp_lt_float_emits_fcmp_olt() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "f64".into()), ("b".into(), "f64".into())],
        "i32",
        vec![
            IIRInstr::new("lt", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("fcmp olt double"),
        "expected fcmp olt double for f64; got:\n{ll}");
}

#[test]
fn cmp_prefixed_aliases_accepted() {
    // G1 compat: `cmp_eq` should lower the same as `eq`.
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("cmp_eq", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("icmp eq i32 %a, %b"),
        "`cmp_eq` should lower like `eq`; got:\n{ll}");
}

#[test]
fn cmp_to_i1_avoids_zext() {
    // When the cmp's type_hint is "i1", we should NOT emit a zext.
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i1",
        vec![
            IIRInstr::new("eq", Some("v".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i1"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i1"),
        ]);
    let ll = lower(&module_with(f));
    // Note: this emits `icmp eq i1 ...` because type_hint drives the
    // operand type as well; whether that matches IIR semantics is a higher-
    // level question.  What matters here: NO zext was emitted.
    assert!(!ll.contains("zext"),
        "type_hint=i1 should skip the zext step; got:\n{ll}");
}

// ===========================================================================
// 10. LLVM03 — control flow
// ===========================================================================

#[test]
fn label_emits_basic_block_header() {
    let f = IIRFunction::new(
        "f",
        vec![],
        "void",
        vec![
            IIRInstr::new("jmp", None, vec![Operand::Var("L1".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("L1".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("\nL1:\n"), "expected `L1:` block header; got:\n{ll}");
}

#[test]
fn jmp_emits_unconditional_br() {
    let f = IIRFunction::new(
        "f",
        vec![],
        "void",
        vec![
            IIRInstr::new("jmp", None, vec![Operand::Var("done".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("done".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("br label %done"),
        "expected `br label %done`; got:\n{ll}");
}

#[test]
fn jmp_if_true_emits_br_with_fallthrough_block() {
    // Function: compare two i32s, branch to taken label if equal.
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "void",
        vec![
            IIRInstr::new("eq", Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("jmp_if_true", None,
                vec![Operand::Var("c".into()), Operand::Var("taken".into())], "i32"),
            IIRInstr::new("ret_void", None, vec![], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("taken".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let ll = lower(&module_with(f));
    // The conditional br uses the i1 form (no trunc round-trip), and the
    // false arm is a synthesized fallthrough block.
    assert!(ll.contains("br i1 %c.i1, label %taken, label %__fall"),
        "expected `br i1 %c.i1, label %taken, label %__fall…` (with i1 form, no trunc); got:\n{ll}");
    assert!(ll.contains("\n__fall"),
        "expected a synthesized `__fall…:` fallthrough block; got:\n{ll}");
}

#[test]
fn jmp_if_false_swaps_arms() {
    let f = IIRFunction::new(
        "f",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "void",
        vec![
            IIRInstr::new("eq", Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i32"),
            IIRInstr::new("jmp_if_false", None,
                vec![Operand::Var("c".into()), Operand::Var("not_taken".into())], "i32"),
            IIRInstr::new("ret_void", None, vec![], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("not_taken".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let ll = lower(&module_with(f));
    // jmp_if_false: TRUE arm is the synthesized fallthrough, FALSE arm is `not_taken`.
    let needle = "br i1 %c.i1, label %__fall";
    assert!(ll.contains(needle),
        "expected jmp_if_false to put fallthrough in the TRUE arm; got:\n{ll}");
    assert!(ll.contains(", label %not_taken"),
        "expected `not_taken` in the FALSE arm; got:\n{ll}");
}

// ===========================================================================
// 11. LLVM04 — call / call_builtin print_i64
// ===========================================================================
//
// `call` lowers user-defined function calls.  Per-arg LLVM types come from
// the callee's signature, which `lower_iir_to_llvm` pre-scans into a side
// map.  `call_builtin "print_i64"` lowers to `call void @__print_i64(i64 …)`
// + a module-top `declare void @__print_i64(i64)`.

#[test]
fn call_user_fn_non_void_emits_typed_call() {
    // square(x) { ret x*x }
    // f() -> i32 { v = const 5 : i32; r = call square(v) : i32; ret r }
    let square = IIRFunction::new(
        "square",
        vec![("x".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new("mul", Some("r".into()),
                vec![Operand::Var("x".into()), Operand::Var("x".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ]);
    let f = IIRFunction::new(
        "f",
        vec![],
        "i32",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(5)], "i32"),
            IIRInstr::new("call",  Some("r".into()),
                vec![Operand::Var("square".into()), Operand::Var("v".into())], "i32"),
            IIRInstr::new("ret",   None, vec![Operand::Var("r".into())], "i32"),
        ]);
    let module = IIRModule {
        name: "test".into(),
        functions: vec![square, f],
        entry_point: Some("f".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("%r = call i32 @square(i32 5)"),
        "expected `%r = call i32 @square(i32 5)`; got:\n{ll}");
}

#[test]
fn boolean_call_result_stays_i1_for_logical_ops_and_branches() {
    let id = IIRFunction::new(
        "id",
        vec![("p".into(), "bool".into())],
        "bool",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("p".into())], "bool")],
    );
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("f".into()), vec![Operand::Bool(false)], "bool"),
            IIRInstr::new(
                "call",
                Some("called".into()),
                vec![Operand::Var("id".into()), Operand::Var("f".into())],
                "bool",
            ),
            IIRInstr::new("not", Some("inverted".into()), vec![Operand::Var("called".into())], "bool"),
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var("inverted".into()), Operand::Var("no".into())],
                "bool",
            ),
            IIRInstr::new("ret", None, vec![Operand::Int(42)], "i64"),
            IIRInstr::new("label", None, vec![Operand::Var("no".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Int(0)], "i64"),
        ],
    );
    let module = IIRModule {
        name: "bool_call".into(),
        functions: vec![id, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };

    let ll = lower(&module);
    assert!(ll.contains("%called = call i1 @id(i1 0)"), "expected bool call; got:\n{ll}");
    assert!(ll.contains("%inverted = xor i1 %called, -1"), "expected i1 not; got:\n{ll}");
    assert!(ll.contains("br i1 %inverted"), "expected i1 branch; got:\n{ll}");
    assert!(!ll.contains("trunc i64 %called to i1"), "must not widen and truncate a bool call; got:\n{ll}");
}

#[test]
fn call_void_return_omits_lhs() {
    // sink(x) { ret_void }
    // f() { v = const 7; call sink(v); ret_void }
    let sink = IIRFunction::new(
        "sink",
        vec![("x".into(), "i32".into())],
        "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")]);
    let f = IIRFunction::new(
        "f",
        vec![],
        "void",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("call",  None,
                vec![Operand::Var("sink".into()), Operand::Var("v".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let module = IIRModule {
        name: "test".into(),
        functions: vec![sink, f],
        entry_point: Some("f".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("  call void @sink(i32 7)"),
        "expected `  call void @sink(i32 7)`; got:\n{ll}");
    // Must NOT contain `%??? = call void` — LLVM rejects void on the LHS.
    assert!(!ll.contains("= call void"),
        "void call must not appear on LHS of `=`; got:\n{ll}");
}

#[test]
fn call_unknown_callee_is_error() {
    let f = IIRFunction::new(
        "f",
        vec![],
        "i32",
        vec![
            IIRInstr::new("call", Some("r".into()),
                vec![Operand::Var("ghost".into())], "i32"),
            IIRInstr::new("ret",  None, vec![Operand::Var("r".into())], "i32"),
        ]);
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default())
        .expect_err("unknown callee should fail lowering");
    match err {
        IIRLlvmError::UndefinedVariable { name, .. } => {
            assert!(name.contains("ghost"),
                "expected error mentioning \"ghost\"; got: {name}");
        }
        other => panic!("expected UndefinedVariable, got: {other:?}"),
    }
}

#[test]
fn call_arg_count_mismatch_is_error() {
    let callee = IIRFunction::new(
        "g",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i32")]);
    let f = IIRFunction::new(
        "f",
        vec![],
        "i32",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new("call",  Some("r".into()),
                vec![Operand::Var("g".into()), Operand::Var("v".into())], "i32"), // only 1 arg, g wants 2
            IIRInstr::new("ret",   None, vec![Operand::Var("r".into())], "i32"),
        ]);
    let module = IIRModule {
        name: "test".into(),
        functions: vec![callee, f],
        entry_point: Some("f".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let err = lower_iir_to_llvm(&module, &IIRLlvmConfig::default())
        .expect_err("arg-count mismatch should fail");
    match err {
        IIRLlvmError::InvalidOperand { detail, .. } => {
            assert!(detail.contains("arg-count"), "expected arg-count error; got: {detail}");
        }
        other => panic!("expected InvalidOperand, got: {other:?}"),
    }
}

#[test]
fn call_builtin_print_i64_emits_extern_call_and_declare() {
    // f() { v = const 42 : i64; call_builtin print_i64(v); ret_void }
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "i64"),
            IIRInstr::new("call_builtin", None,
                vec![Operand::Var("print_i64".into()), Operand::Var("v".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("declare void @__print_i64(i64)"),
        "expected extern declare for @__print_i64; got:\n{ll}");
    assert!(ll.contains("call void @__print_i64(i64 42)"),
        "expected call site for @__print_i64; got:\n{ll}");
}

#[test]
fn declare_for_print_i64_is_emitted_exactly_once_per_module() {
    // Two functions both use print_i64 → only ONE declare line.
    let f1 = IIRFunction::new(
        "a",
        vec![],
        "void",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("call_builtin", None,
                vec![Operand::Var("print_i64".into()), Operand::Var("v".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let f2 = IIRFunction::new(
        "b",
        vec![],
        "void",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("call_builtin", None,
                vec![Operand::Var("print_i64".into()), Operand::Var("v".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let module = IIRModule {
        name: "two".into(),
        functions: vec![f1, f2],
        entry_point: Some("a".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert_eq!(
        ll.matches("declare void @__print_i64(i64)").count(),
        1,
        "expected exactly one `declare` for @__print_i64; got:\n{ll}"
    );
}

#[test]
fn declare_omitted_when_print_i64_unused() {
    let f = IIRFunction::new(
        "main", vec![], "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")]);
    let ll = lower(&module_with(f));
    assert!(!ll.contains("@__print_i64"),
        "no print_i64 use → no extern; got:\n{ll}");
}

/// AOT00-T8 follow-up: `gc_set_auto_minor(on)` (no dest) — the attestation seam
/// `gc_collect_minor_precise` requires before it will collect anything (see that
/// builtin's own test and `SUPPORTED_BUILTINS`'s doc).
#[test]
fn call_builtin_gc_set_auto_minor_emits_extern_call_and_declare() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new(
                "call_builtin",
                None,
                vec![Operand::Var("gc_set_auto_minor".into()), Operand::Int(1)],
                "void",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("declare void @__twig_gc_set_auto_minor(i64)"),
        "expected extern declare for @__twig_gc_set_auto_minor; got:\n{ll}"
    );
    assert!(
        ll.contains("call void @__twig_gc_set_auto_minor(i64 1)"),
        "expected call site passing the attestation flag through; got:\n{ll}"
    );
}

/// AOT00-T8 follow-up: `gc_collect_minor_precise()` (no args) → the *direct*
/// minor-collection test seam — gated on `gc_set_auto_minor`'s attestation, same as
/// the automatic `should_collect_minor`/`auto_minor` policy path (see
/// `SUPPORTED_BUILTINS`'s own doc).
#[test]
fn call_builtin_gc_collect_minor_precise_emits_extern_call_and_declare() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new(
                "call_builtin",
                Some("freed".into()),
                vec![Operand::Var("gc_collect_minor_precise".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("freed".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("declare i64 @__twig_gc_collect_minor_precise()"),
        "expected extern declare for @__twig_gc_collect_minor_precise; got:\n{ll}"
    );
    assert!(
        ll.contains("%freed = call i64 @__twig_gc_collect_minor_precise()"),
        "expected call site assigning the freed count to the dest; got:\n{ll}"
    );
}

/// AOT00-T8 follow-up: `gc_kind_of(ptr)` — the deterministic per-object survival
/// signal an end-to-end write-barrier test needs (see `SUPPORTED_BUILTINS`'s own doc
/// for why `freed`/live-bytes aren't reliable enough).
#[test]
fn call_builtin_gc_kind_of_emits_extern_call_and_declare() {
    let f = IIRFunction::new(
        "main",
        vec![("p".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new(
                "call_builtin",
                Some("k".into()),
                vec![Operand::Var("gc_kind_of".into()), Operand::Var("p".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("k".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("declare i64 @__twig_gc_kind_of(i64)"),
        "expected extern declare for @__twig_gc_kind_of; got:\n{ll}"
    );
    assert!(
        ll.contains("call i64 @__twig_gc_kind_of(i64 %p)"),
        "expected call site passing the pointer argument through; got:\n{ll}"
    );
}

#[test]
fn call_builtin_unknown_name_is_unsupported_op() {
    let f = IIRFunction::new(
        "main", vec![], "void",
        vec![
            IIRInstr::new("call_builtin", None,
                vec![Operand::Var("definitely_unknown".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default())
        .expect_err("unknown builtin should fail lowering");
    match err {
        IIRLlvmError::UnsupportedOp { op, .. } => {
            assert!(op.contains("definitely_unknown"),
                "expected error to mention the unknown builtin; got: {op}");
        }
        other => panic!("expected UnsupportedOp, got: {other:?}"),
    }
}

// ===========================================================================
// LANG-FULL E4 — string literal output foothold
// ===========================================================================

#[test]
fn e4_string_literal_print_emits_headered_constant_and_runtime_call() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HELLO".into())], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string print should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("declare void @__print_str(ptr, i64)"),
        "missing __print_str declaration:\n{ll}"
    );
    assert!(
        ll.contains("@__twig_str_0 = private unnamed_addr constant { i64, [5 x i8] } { i64 5, [5 x i8] c\"\\48\\45\\4C\\4C\\4F\" }, align 8"),
        "missing length-prefixed string literal:\n{ll}"
    );
    assert!(
        ll.contains("getelementptr inbounds i8, ptr @__twig_str_0, i64 8"),
        "print_str should pass the payload pointer, not the header:\n{ll}"
    );
    assert!(
        ll.contains("call void @__print_str(ptr %__str1, i64 5)"),
        "missing print_str runtime call:\n{ll}"
    );
}

#[test]
fn e4_string_literal_len_folds_to_integer_return() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HELLO".into())], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string len should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("ret i64 5"),
        "str_len over a literal should materialise the byte count:\n{ll}"
    );
    assert!(
        !ll.contains("@__print_str"),
        "str_len alone should not pull in the string print runtime:\n{ll}"
    );
}

#[test]
fn e4_string_literal_eq_folds_to_integer_return() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("HELLO".into())], "str"),
            IIRInstr::new("str_const", Some("b".into()), vec![Operand::Str("HELLO".into())], "str"),
            IIRInstr::new("str_eq", Some("ok".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("ok".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string eq should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("ret i64 1"),
        "str_eq over equal literals should materialise true as 1:\n{ll}"
    );
    assert!(
        !ll.contains("@__print_str"),
        "str_eq alone should not pull in the string print runtime:\n{ll}"
    );
}

#[test]
fn e4_string_literal_concat_len_folds_to_integer_return() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("AB".into())], "str"),
            IIRInstr::new("str_const", Some("b".into()), vec![Operand::Str("CDE".into())], "str"),
            IIRInstr::new("str_concat", Some("s".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string concat len should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("ret i64 5"),
        "str_len over a literal concat should materialise the byte count:\n{ll}"
    );
    assert!(
        !ll.contains("@__print_str"),
        "str_concat + str_len alone should not pull in the string print runtime:\n{ll}"
    );
}

#[test]
fn e4_string_literal_concat_print_emits_derived_constant_and_runtime_call() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("O".into())], "str"),
            IIRInstr::new("str_const", Some("b".into()), vec![Operand::Str("K".into())], "str"),
            IIRInstr::new("str_concat", Some("s".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string concat print should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("@__twig_str_2 = private unnamed_addr constant { i64, [2 x i8] } { i64 2, [2 x i8] c\"\\4F\\4B\" }, align 8"),
        "concat should materialise a derived length-prefixed string constant:\n{ll}"
    );
    assert!(
        ll.contains("getelementptr inbounds i8, ptr @__twig_str_2, i64 8"),
        "print_str should use the derived concat storage:\n{ll}"
    );
    assert!(
        ll.contains("call void @__print_str(ptr %__str1, i64 2)"),
        "concat print should call the string runtime with the derived byte length:\n{ll}"
    );
}

#[test]
fn e4_string_literal_slice_index_folds_to_integer_return() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new(
                "str_const",
                Some("s".into()),
                vec![Operand::Str("ABCDE".into())],
                "str",
            ),
            IIRInstr::new("const", Some("start".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("const", Some("end".into()), vec![Operand::Int(4)], "i64"),
            IIRInstr::new(
                "str_slice",
                Some("sub".into()),
                vec![
                    Operand::Var("s".into()),
                    Operand::Var("start".into()),
                    Operand::Var("end".into()),
                ],
                "str",
            ),
            IIRInstr::new("const", Some("i".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "str_index",
                Some("b".into()),
                vec![Operand::Var("sub".into()), Operand::Var("i".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(
        validate_for_llvm(&module).is_empty(),
        "literal string slice/index should validate"
    );
    let ll = lower(&module);

    assert!(
        ll.contains("@__twig_str_1 = private unnamed_addr constant { i64, [3 x i8] } { i64 3, [3 x i8] c\"\\42\\43\\44\" }, align 8"),
        "str_slice should materialise BCD metadata:\n{ll}"
    );
    assert!(
        ll.contains("ret i64 67"),
        "str_slice feeding str_index should materialise byte 67:\n{ll}"
    );
}

#[test]
fn e4_string_literal_index_folds_to_integer_return() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("ABC".into())], "str"),
            IIRInstr::new("const", Some("i".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("str_index", Some("b".into()), vec![
                Operand::Var("s".into()),
                Operand::Var("i".into()),
            ], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string index should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("ret i64 66"),
        "str_index over a literal should materialise byte 66:\n{ll}"
    );
    assert!(
        !ll.contains("@__print_str"),
        "str_index alone should not pull in the string print runtime:\n{ll}"
    );
}

#[test]
fn e4_string_literal_index_accepts_computed_len_index() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("ABCDE".into())], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
            IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("sub", Some("i".into()), vec![
                Operand::Var("n".into()),
                Operand::Var("one".into()),
            ], "i64"),
            IIRInstr::new("str_index", Some("b".into()), vec![
                Operand::Var("s".into()),
                Operand::Var("i".into()),
            ], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "computed string index should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("ret i64 69"),
        "str_len + typed sub should compute byte index 4 for E in ABCDE:\n{ll}"
    );
    assert!(
        !ll.contains("@__print_str"),
        "computed string index alone should not pull in the string print runtime:\n{ll}"
    );
}

#[test]
fn e4_string_literal_index_out_of_bounds_traps() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("ABC".into())], "str"),
            IIRInstr::new("const", Some("i".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("str_index", Some("b".into()), vec![
                Operand::Var("s".into()),
                Operand::Var("i".into()),
            ], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(
        validate_for_llvm(&module).is_empty(),
        "literal OOB string index should validate and trap at runtime"
    );
    let ll = lower(&module);

    // LANG83 PR5a: the registered `Trap.Bounds` through the module's own
    // `@__iir_trap` (which flushes stdout first), not `@llvm.trap`.
    assert!(
        ll.contains("call void @__iir_trap(ptr @__iir_trap_msg.1, i64 18)"),
        "str_index OOB should raise Trap.Bounds:\n{ll}"
    );
    assert!(ll.contains("@__iir_trap_msg.1 = "), "the Trap.Bounds message is defined:\n{ll}");
    assert!(!ll.contains("call void @llvm.trap()"), "no bare llvm.trap:\n{ll}");
}

/// LANG83 PR5a: a folded out-of-range `str_slice` raises `Trap.Bounds` too.
#[test]
fn e4_string_literal_slice_out_of_bounds_traps_bounds() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("ABC".into())], "str"),
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("str_slice", Some("t".into()), vec![
                Operand::Var("s".into()), Operand::Var("a".into()), Operand::Var("b".into()),
            ], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("t".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("call void @__iir_trap(ptr @__iir_trap_msg.1, i64 18)"), "{ll}");
    assert!(!ll.contains("call void @llvm.trap()"), "{ll}");
}

/// `"01234567" ++ "01234567"`, then that `++ "x"`, under `ceiling`.
fn concat_to_17(ceiling: Option<u32>) -> IIRModule {
    let f = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("01234567".into())], "str"),
        IIRInstr::new("str_concat", Some("b".into()), vec![Operand::Var("a".into()), Operand::Var("a".into())], "str"),
        IIRInstr::new("str_const", Some("x".into()), vec![Operand::Str("x".into())], "str"),
        IIRInstr::new("str_concat", Some("c".into()), vec![Operand::Var("b".into()), Operand::Var("x".into())], "str"),
        IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("c".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
    ]);
    let mut m = module_with(f);
    m.str_max_bytes = ceiling;
    m
}

/// LANG83 PR5a: a literal concat folds only up to the module's ceiling. Past
/// it the concat calls the runtime helper with the ceiling, which traps
/// `Trap.Overflow`; the registry ceiling folds both.
#[test]
fn a_literal_concat_past_the_ceiling_is_a_runtime_call_with_the_ceiling() {
    let ll = lower(&concat_to_17(None));
    assert!(!ll.contains("call i64 @__twig_str_concat"), "both concats fold:\n{ll}");
    let ll = lower(&concat_to_17(Some(16)));
    assert_eq!(ll.matches("call i64 @__twig_str_concat(").count(), 1, "only the 17-byte concat:\n{ll}");
    assert!(ll.contains(", i64 16)\n"), "the ceiling is the third argument:\n{ll}");
}

/// #18800 item 4: the literal pre-pass (`collect_string_literals`) stops at
/// the ceiling too. It used to intern every join, so the 17-byte value the
/// lowering refused to fold was still emitted as a `[17 x i8]` constant, and a
/// chain of `d = d ++ d` doubled in the compiler: twenty doublings of 8 bytes
/// emitted about 16 MiB of constants for a program that traps at the second
/// concat.
#[test]
fn a_literal_join_past_the_ceiling_is_not_interned() {
    let ll = lower(&concat_to_17(Some(16)));
    assert!(ll.contains("[16 x i8]"), "the 16-byte join still folds:\n{ll}");
    assert!(!ll.contains("[17 x i8]"), "the 17-byte join was interned:\n{ll}");
    // Under the registry ceiling it is folded and interned, as before.
    assert!(lower(&concat_to_17(None)).contains("[17 x i8]"));

    let mut body = vec![IIRInstr::new("str_const", Some("d0".into()), vec![Operand::Str("01234567".into())], "str")];
    for k in 0..20 {
        let (src, dst) = (format!("d{k}"), format!("d{}", k + 1));
        body.push(IIRInstr::new("str_concat", Some(dst), vec![Operand::Var(src.clone()), Operand::Var(src)], "str"));
    }
    body.push(IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("d20".into())], "i64"));
    body.push(IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"));
    let mut m = module_with(IIRFunction::new("main", vec![], "i64", body));
    m.str_max_bytes = Some(16);
    let ll = lower(&m);
    assert!(ll.len() < 64 * 1024, "{} bytes of LLVM IR", ll.len());
    // d1 folds; d2..d20 are run-time concats, each passed the ceiling.
    assert_eq!(ll.matches("call i64 @__twig_str_concat(").count(), 19, "{ll}");
}

/// #18800 item 1: `validate_for_llvm` (and so `lower_iir_to_llvm`) refuses a
/// literal longer than the module's ceiling, and a ceiling above the
/// registry's. Before, both lowered.
#[test]
fn a_literal_past_the_module_ceiling_is_refused_at_compile_time() {
    let literal = |len: usize, ceiling: Option<u32>| {
        let mut m = module_with(IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("z".repeat(len))], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ]));
        m.str_max_bytes = ceiling;
        m
    };
    let refused = |m: &IIRModule| match lower_iir_to_llvm(m, &IIRLlvmConfig::default()) {
        Err(IIRLlvmError::ValidationFailed(errors)) => errors,
        other => panic!("expected a validation failure, got {other:?}"),
    };
    assert!(refused(&literal(17, Some(16))).iter().any(|e| e.starts_with("StrTooLong")));
    assert!(refused(&literal(0, Some(interpreter_ir::STR_MAX_BYTES + 1))).iter().any(|e| e.starts_with("StrMaxBytes")));
    assert!(validate_for_llvm(&literal(16, Some(16))).is_empty());
    lower(&literal(16, Some(16)));
}

#[test]
fn e4_string_literal_cmp_folds_to_integer_return() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("ALPHA".into())], "str"),
            IIRInstr::new("str_const", Some("b".into()), vec![Operand::Str("BETA".into())], "str"),
            IIRInstr::new("str_cmp", Some("ord".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("ord".into())], "i64"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty(), "literal string cmp should validate");
    let ll = lower(&module);

    assert!(
        ll.contains("ret i64 -1"),
        "str_cmp over ordered literals should materialise -1:\n{ll}"
    );
    assert!(
        !ll.contains("@__print_str"),
        "str_cmp alone should not pull in the string print runtime:\n{ll}"
    );
}

/// LANG83 PR5b: a literal is bytes. A non-ASCII `Str` literal (this test
/// pinned its refusal before PR5b) and a raw-byte `Bytes` literal both
/// validate, and each is one `c"\XX…"` constant of exactly its bytes.
#[test]
fn e4_str_const_emits_any_literal_byte_exactly() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("hé".into())], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
            IIRInstr::new("str_const", Some("t".into()), vec![Operand::Bytes(vec![0x00, 0x0A, 0xFF])], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("t".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let module = module_with(f);
    let errors = validate_for_llvm(&module);
    assert!(errors.is_empty(), "any literal validates; got {errors:?}");
    let ll = lower(&module);
    assert!(ll.contains(r#"[3 x i8] c"\68\C3\A9""#), "\"hé\" is its three UTF-8 bytes:\n{ll}");
    assert!(ll.contains(r#"[3 x i8] c"\00\0A\FF""#), "the raw bytes, exactly:\n{ll}");
}

/// LANG83 PR5b: a literal `str_slice` that splits a UTF-8 character folds to
/// the lone byte (`"é"[1..2]` is `A9`). The pre-pass skipped it and the
/// lowering then refused to compile it ("does not preserve UTF-8").
#[test]
fn e4_literal_str_slice_may_split_a_utf8_character() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("é".into())], "str"),
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("str_slice", Some("t".into()), vec![
                Operand::Var("s".into()), Operand::Var("a".into()), Operand::Var("b".into()),
            ], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("t".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let module = module_with(f);
    assert!(validate_for_llvm(&module).is_empty());
    let ll = lower(&module);
    assert!(ll.contains(r#"[1 x i8] c"\A9""#), "the slice is the byte A9:\n{ll}");
}

// ===========================================================================
// 12. Error display (kept green from LLVM02)
// ===========================================================================

#[test]
fn errors_display_without_panic() {
    let _ = format!("{}", IIRLlvmError::ValidationFailed(vec!["x".into()]));
    let _ = format!("{}", IIRLlvmError::UnsupportedOp { function: "f".into(), op: "weird".into() });
    let _ = format!("{}", IIRLlvmError::UnsupportedType { function: "f".into(), type_hint: "weird".into() });
    let _ = format!("{}", IIRLlvmError::InvalidOperand { function: "f".into(), detail: "bad".into() });
    let _ = format!("{}", IIRLlvmError::UndefinedVariable { function: "f".into(), name: "nope".into() });
}

/// McCarthy W12b: a tagged-word lisp builtin (`call_builtin "dyn_pair_new"`) lowers
/// to a `call i64 @__dyn_pair_new(i64, i64)` and emits exactly one matching
/// `declare`. A lisp heap reference type (`ref<LispyPair>`) is accepted (carried
/// as a tagged `i64`); a non-lisp `ref<Foo>` is still rejected (see
/// `validate_rejects_unsupported_type`).
#[test]
fn dyn_pair_new_lowers_to_runtime_call() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(56)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(72)], "i64"),
            IIRInstr::new(
                "call_builtin",
                Some("p".into()),
                vec![
                    Operand::Var("dyn_pair_new".into()),
                    Operand::Var("a".into()),
                    Operand::Var("b".into()),
                ],
                "ref<LispyPair>",
            ),
            IIRInstr::new(
                "call_builtin",
                Some("h".into()),
                vec![Operand::Var("dyn_pair_first".into()), Operand::Var("p".into())],
                "any",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("h".into())], "any"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("declare i64 @__dyn_pair_new(i64, i64)"), "cons declare; got:\n{ll}");
    assert!(ll.contains("declare i64 @__dyn_pair_first(i64)"), "car declare; got:\n{ll}");
    assert!(ll.contains("= call i64 @__dyn_pair_new(i64 "), "cons call site; got:\n{ll}");
    assert!(ll.contains("= call i64 @__dyn_pair_first(i64 "), "car call site; got:\n{ll}");
    // Exactly one declare per used builtin (no duplicates from two call sites).
    assert_eq!(ll.matches("declare i64 @__dyn_pair_new").count(), 1, "one cons declare");
}

/// An unknown `dyn_*`-shaped builtin that is NOT in `DYN_BUILTINS` is rejected.
#[test]
fn unknown_builtin_still_rejected() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new(
                "call_builtin",
                Some("x".into()),
                vec![Operand::Var("dyn_bogus".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64"),
        ],
    );
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default())
        .expect_err("unknown builtin must be rejected");
    assert!(matches!(err, IIRLlvmError::UnsupportedOp { .. }), "got: {err:?}");
}

/// McCarthy W12b-3: a variable assigned in 2+ instructions (here `m`, written in
/// two blocks like a `COND` result) is promoted to a stack slot — an entry
/// `alloca`, a `store` per assignment, and a `load` per read. A clause block with
/// no emitted instructions still gets an explicit fallthrough `br` (no two labels
/// back-to-back), and `ret` reads the merged value through a `load`.
#[test]
fn multi_assigned_var_is_promoted_to_alloca() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            // if cond goto L_else
            IIRInstr::new("const", Some("c".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("jmp_if_false", None,
                vec![Operand::Var("c".into()), Operand::Var("L_else".into())], "void"),
            IIRInstr::new("const", Some("m".into()), vec![Operand::Int(11)], "i64"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L_end".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("L_else".into())], "void"),
            IIRInstr::new("const", Some("m".into()), vec![Operand::Int(22)], "i64"),
            IIRInstr::new("label", None, vec![Operand::Var("L_end".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("m".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("%m.slot = alloca i64"), "entry alloca for the merge var; got:\n{ll}");
    assert!(ll.contains("store i64 11, ptr %m.slot"), "store of the then-value; got:\n{ll}");
    assert!(ll.contains("store i64 22, ptr %m.slot"), "store of the else-value; got:\n{ll}");
    assert!(ll.contains("= load i64, ptr %m.slot"), "load before ret; got:\n{ll}");
    // The `c == 0` clause test (i64 truthy) compares against zero, not `trunc void`.
    assert!(ll.contains("icmp ne i64"), "void-typed jmp_if compares against zero; got:\n{ll}");
    assert!(!ll.contains("trunc void"), "must never emit `trunc void`; got:\n{ll}");
}

#[test]
fn comparison_moves_store_i1_into_boolean_merge_slot() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "bool",
        vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "cmp_eq",
                Some("cond".into()),
                vec![Operand::Var("x".into()), Operand::Int(1)],
                "i64",
            ),
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var("cond".into()), Operand::Var("else".into())],
                "void",
            ),
            IIRInstr::new(
                "cmp_lt",
                Some("then_cmp".into()),
                vec![Operand::Var("x".into()), Operand::Int(2)],
                "i64",
            ),
            IIRInstr::new(
                "mov",
                Some("merged".into()),
                vec![Operand::Var("then_cmp".into())],
                "bool",
            ),
            IIRInstr::new("jmp", None, vec![Operand::Var("end".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("else".into())], "void"),
            IIRInstr::new(
                "cmp_lt",
                Some("else_cmp".into()),
                vec![Operand::Var("x".into()), Operand::Int(0)],
                "i64",
            ),
            IIRInstr::new(
                "mov",
                Some("merged".into()),
                vec![Operand::Var("else_cmp".into())],
                "bool",
            ),
            IIRInstr::new("label", None, vec![Operand::Var("end".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("merged".into())], "bool"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("%merged.slot = alloca i1"), "expected boolean merge slot:\n{ll}");
    assert!(
        ll.contains("store i1 %then_cmp.i1, ptr %merged.slot")
            && ll.contains("store i1 %else_cmp.i1, ptr %merged.slot"),
        "comparison moves must store their i1 sidecars:\n{ll}"
    );
    assert!(!ll.contains("store i1 %then_cmp, ptr %merged.slot"), "must not store widened i64:\n{ll}");
}

#[test]
fn boolean_literal_moves_store_into_boolean_merge_slot() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "bool",
        vec![
            IIRInstr::new("const", Some("cond".into()), vec![Operand::Bool(false)], "bool"),
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var("cond".into()), Operand::Var("else".into())],
                "void",
            ),
            IIRInstr::new("const", Some("then_value".into()), vec![Operand::Bool(true)], "bool"),
            IIRInstr::new(
                "mov",
                Some("merged".into()),
                vec![Operand::Var("then_value".into())],
                "bool",
            ),
            IIRInstr::new("jmp", None, vec![Operand::Var("end".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("else".into())], "void"),
            IIRInstr::new("const", Some("else_value".into()), vec![Operand::Bool(true)], "bool"),
            IIRInstr::new(
                "mov",
                Some("merged".into()),
                vec![Operand::Var("else_value".into())],
                "bool",
            ),
            IIRInstr::new("label", None, vec![Operand::Var("end".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("merged".into())], "bool"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("%merged.slot = alloca i1"), "expected boolean merge slot:\n{ll}");
    assert_eq!(
        ll.matches("store i1 1, ptr %merged.slot").count(),
        2,
        "both literal branches must store into the merge slot:\n{ll}"
    );
}

/// A purely straight-line function (no var assigned twice) takes the fast path:
/// no `alloca`/`store`/`load` is emitted — the `const`/`mov` side-map still wins.
#[test]
fn single_assignment_stays_on_the_side_map() {
    let f = IIRFunction::new(
        "answer",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(!ll.contains("alloca"), "no slot for a single-assignment var; got:\n{ll}");
    assert!(ll.contains("ret i64 42"), "const folds straight into ret; got:\n{ll}");
}

/// McCarthy W13 (F6): a `symbol`-typed value (an interned tagged immediate) maps
/// to an `i64` and validates — it is a tagged 64-bit word like `any`/`ref<Lispy…>`.
#[test]
fn symbol_typed_const_validates_and_lowers() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("s".into()), vec![Operand::Int(2)], "symbol"),
            IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "i64"),
        ],
    );
    assert!(validate_for_llvm(&module_with(f.clone())).is_empty(), "symbol const must validate");
    let ll = lower(&module_with(f));
    assert!(ll.contains("ret i64 2"), "symbol immediate flows as i64; got:\n{ll}");
}

// ===========================================================================
// 8. LLVM05 — byte-tape memory + Brainfuck I/O (LANG-MATRIX LM-L Brainfuck)
// ===========================================================================

/// `alloc_bytes dest <- size` lowers to a zero-filling, GC-tracked
/// `@__twig_alloc_bytes` call (Twig GC completion round — no longer the raw,
/// never-freed `@calloc` this used to emit) and declares it.
#[test]
fn alloc_bytes_emits_twig_alloc_bytes_and_declare() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(30_000)], "i64"),
            IIRInstr::new("alloc_bytes", Some("t".into()), vec![Operand::Var("n".into())], "i64"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("declare i64 @__twig_alloc_bytes(i64)"),
        "__twig_alloc_bytes declared once; got:\n{ll}"
    );
    assert!(!ll.contains("@calloc"), "calloc must no longer be called; got:\n{ll}");
    assert!(
        ll.contains("call i64 @__twig_alloc_bytes(i64 30000)"),
        "alloc_bytes → GC-tracked __twig_alloc_bytes; got:\n{ll}"
    );
    assert!(
        ll.contains("%t = inttoptr i64 ") && ll.contains(" to ptr"),
        "the i64 handle must be recovered as a ptr for load_byte/store_byte; got:\n{ll}"
    );
}

/// `load_byte`/`store_byte` index the tape at byte width: zero-extend on load,
/// truncate on store — the "byte width only at the tape boundary" contract.
#[test]
fn load_and_store_byte_zext_and_trunc_at_boundary() {
    // A single-assignment `base` + `idx` keep the snippet slot-free so the
    // gep/zext/trunc shapes are easy to eyeball.
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(8)], "i64"),
            IIRInstr::new("alloc_bytes", Some("base".into()), vec![Operand::Var("n".into())], "i64"),
            IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("const", Some("val".into()), vec![Operand::Int(65)], "i64"),
            IIRInstr::new(
                "store_byte",
                None,
                vec![Operand::Var("base".into()), Operand::Var("idx".into()), Operand::Var("val".into())],
                "i64",
            ),
            IIRInstr::new(
                "load_byte",
                Some("got".into()),
                vec![Operand::Var("base".into()), Operand::Var("idx".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("got".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("getelementptr i8, ptr %base, i64 0"), "byte-indexed gep; got:\n{ll}");
    assert!(ll.contains("trunc i64 65 to i8"), "store truncates to the cell; got:\n{ll}");
    assert!(ll.contains("store i8"), "store writes one byte; got:\n{ll}");
    assert!(ll.contains("load i8, ptr"), "load reads one byte; got:\n{ll}");
    assert!(ll.contains("zext i8"), "load zero-extends to i64; got:\n{ll}");
}

/// `store_byte` with a `dest` is rejected — it produces no value.
#[test]
fn store_byte_with_dest_is_rejected() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(8)], "i64"),
            IIRInstr::new("alloc_bytes", Some("base".into()), vec![Operand::Var("n".into())], "i64"),
            IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("const", Some("val".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "store_byte",
                Some("oops".into()),
                vec![Operand::Var("base".into()), Operand::Var("idx".into()), Operand::Var("val".into())],
                "i64",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default());
    assert!(err.is_err(), "store_byte must not carry a dest");
}

/// Brainfuck `.` → libc `putchar`: the i64 cell is truncated to the `int` arg.
#[test]
fn putchar_truncs_to_i32_and_declares_libc() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(65)], "i64"),
            IIRInstr::new(
                "call_builtin",
                None,
                vec![Operand::Var("putchar".into()), Operand::Var("v".into())],
                "void",
            ),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("declare i32 @putchar(i32)"), "putchar declared; got:\n{ll}");
    assert!(ll.contains("trunc i64 65 to i32"), "cell truncated to int; got:\n{ll}");
    assert!(ll.contains("call i32 @putchar(i32"), "calls libc putchar; got:\n{ll}");
}

/// Brainfuck `,` → libc `getchar`: the returned `int` is sign-extended to the
/// i64 cell register (EOF -1 → 0xFF after a later store_byte truncation).
#[test]
fn getchar_calls_libc_and_sexts_to_i64() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new(
                "call_builtin",
                Some("v".into()),
                vec![Operand::Var("getchar".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("declare i32 @getchar()"), "getchar declared; got:\n{ll}");
    assert!(ll.contains("call i32 @getchar()"), "calls libc getchar; got:\n{ll}");
    assert!(ll.contains("sext i32"), "result sign-extended to i64; got:\n{ll}");
}

/// Regression: a stack-slot variable written by a real op 2+ times must NOT
/// emit `%v = …` twice (LLVM rejects "multiple definition of local value").
/// The slot wrapper renames each assignment to a fresh SSA name and stores it
/// into the slot. Before LM-L-Brainfuck this round-tripped only for `const`/
/// `mov` slot-dests (which emit no `%v =` line); Brainfuck's `add`-into-slot
/// was the first real trigger.
#[test]
fn slot_var_assigned_twice_by_arith_has_unique_ssa_names() {
    // `v` is the dest of two `add`s → a 2-assignment slot var.
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("const", Some("k".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "add",
                Some("v".into()),
                vec![Operand::Var("v".into()), Operand::Var("k".into())],
                "i64",
            ),
            IIRInstr::new(
                "add",
                Some("v".into()),
                vec![Operand::Var("v".into()), Operand::Var("k".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    // `v` is promoted to a slot…
    assert!(ll.contains("%v.slot = alloca i64"), "v promoted to a slot; got:\n{ll}");
    // …and the bare `%v = ` SSA name is never (re)defined.
    assert!(
        !ll.contains("%v = "),
        "slot dest must use fresh SSA names, not a reused %v; got:\n{ll}"
    );
    // Each add result is stored back to the slot.
    assert!(ll.matches("store i64").count() >= 3, "each assignment stores to the slot; got:\n{ll}");
}

// ── Reassigned-parameter promotion (LANG-FULL — LLVM first-class) ──────────────
//
// A parameter reassigned in the body is the `dest` of only one instruction, but
// its incoming argument binding is an implicit first assignment. Without
// promoting it to a stack slot, a reassignment across a loop back-edge is
// silently dropped by the straight-line const/mov side-map. These tests pin the
// fix: reassigned params get an i64 slot initialised from the argument.

#[test]
fn reassigned_parameter_is_promoted_to_a_stack_slot() {
    let f = IIRFunction::new(
        "run",
        vec![("acc".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new("const", Some("c6".into()), vec![Operand::Int(6)], "i64"),
            IIRInstr::new("add", Some("t".into()),
                vec![Operand::Var("acc".into()), Operand::Var("c6".into())], "i64"),
            // Reassign the parameter — this is the second effective assignment.
            IIRInstr::new("mov", Some("acc".into()), vec![Operand::Var("t".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("acc".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("%acc.slot = alloca i64"),
        "reassigned param must get a stack slot; got:\n{ll}");
    assert!(ll.contains("store i64 %acc, ptr %acc.slot"),
        "param slot must be initialised from the incoming argument; got:\n{ll}");
    assert!(ll.contains("load i64, ptr %acc.slot"),
        "param reads must load from the slot, not the stale SSA arg; got:\n{ll}");
}

#[test]
fn narrow_reassigned_parameter_is_zero_extended_into_its_slot() {
    let f = IIRFunction::new(
        "f",
        vec![("x".into(), "u8".into())],
        "i64",
        vec![
            IIRInstr::new("const", Some("c1".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("add", Some("t".into()),
                vec![Operand::Var("x".into()), Operand::Var("c1".into())], "i64"),
            IIRInstr::new("mov", Some("x".into()), vec![Operand::Var("t".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    // The u8 param is `i8` in LLVM; the slot is i64, so the init must widen.
    assert!(ll.contains("zext i8 %x to i64"),
        "narrow param must widen to the i64 slot; got:\n{ll}");
    assert!(ll.contains("store i64 %x.init, ptr %x.slot"),
        "widened param must be stored into its slot; got:\n{ll}");
}

#[test]
fn non_reassigned_parameter_stays_pure_ssa() {
    let f = IIRFunction::new(
        "id",
        vec![("x".into(), "i64".into())],
        "i64",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64")],
    );
    let ll = lower(&module_with(f));
    assert!(!ll.contains("%x.slot"),
        "a parameter that is never reassigned must NOT be slotted; got:\n{ll}");
}

// ===========================================================================
// f64 variable slots (LANG-FULL enabler E3)
// ===========================================================================

/// A `real` local — seeded with an `f64` const then reassigned the result of
/// an `f64` op — is promoted to a slot, which must be a **`double`** slot:
/// `alloca double` + `store double` + `load double`. The old uniform-`i64`
/// slot produced `store i64 <double>`, invalid IR that clang rejected.
#[test]
fn f64_local_gets_a_double_slot() {
    // r := 2.5; r := r * 2.0; ret r   (two writes to `r` → slotted)
    let f = IIRFunction::new(
        "main",
        vec![],
        "f64",
        vec![
            IIRInstr::new("const", Some("r".into()), vec![Operand::Float(2.5)], "f64"),
            IIRInstr::new("const", Some("two".into()), vec![Operand::Float(2.0)], "f64"),
            IIRInstr::new("mul", Some("r".into()),
                vec![Operand::Var("r".into()), Operand::Var("two".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("%r.slot = alloca double"),
        "f64 local must get a double slot; got:\n{ll}");
    assert!(ll.contains("store double"),
        "f64 slot stores must be `store double`; got:\n{ll}");
    assert!(ll.contains("load double, ptr %r.slot"),
        "f64 slot reads must be `load double`; got:\n{ll}");
    // The float slot must never be accessed as i64 (the old bug).
    assert!(!ll.contains("i64, ptr %r.slot"),
        "float slot must not be load/store'd as i64; got:\n{ll}");
}

/// An `f64` const literal is rendered as LLVM's exact hexadecimal double form
/// (`0x...`), never Rust's `2e0`/`0e0` scientific notation (which lacks a
/// decimal point and is rejected by LLVM's assembler).
#[test]
fn f64_constants_use_hex_double_form() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "f64",
        vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Float(2.0)], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "f64"),
        ],
    );
    let ll = lower(&module_with(f));
    // 2.0 → IEEE-754 bits 0x4000000000000000
    assert!(ll.contains("0x4000000000000000"),
        "f64 literal must use the exact hex double form; got:\n{ll}");
    assert!(!ll.contains("2e0"),
        "must not emit decimal-point-less scientific notation; got:\n{ll}");
}

/// A **float comparison** result is a boolean — it must `zext i1` to an integer
/// (`i64`), never to the float operand width (`zext i1 to double` is invalid IR).
#[test]
fn float_comparison_result_zexts_to_integer() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Float(5.0)], "f64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Float(5.0)], "f64"),
            IIRInstr::new("cmp_eq", Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("fcmp oeq double"),
        "float compare must use fcmp; got:\n{ll}");
    assert!(ll.contains("zext i1") && ll.contains("to i64"),
        "float-compare bool result must zext to i64; got:\n{ll}");
    assert!(!ll.contains("zext i1 %c.i1 to double"),
        "must NOT zext a bool to double (invalid IR); got:\n{ll}");
}

/// Integer programs are completely unaffected — an i64 local still gets an
/// `i64` slot (no float typing leaks into the common path).
#[test]
fn integer_local_still_gets_i64_slot() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("add", Some("x".into()),
                vec![Operand::Var("x".into()), Operand::Var("x".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("%x.slot = alloca i64"),
        "i64 local must keep its i64 slot; got:\n{ll}");
    assert!(!ll.contains("alloca double"),
        "no double slot should appear for an integer program; got:\n{ll}");
}

// ===========================================================================
// LANG-FULL E5 — bounds-checked arrays (static length-prefixed model)
// ===========================================================================

/// `alloc_array`/`array_set`/`array_get`/`array_len` lower to a
/// length-prefixed block with an explicit `icmp uge`/`llvm.trap` bounds
/// check and a typed `getelementptr`+`load`/`store`. A genuinely scalar
/// element type (`i64` here) allocates via the plain no-ref
/// `@__twig_alloc_bytes` — no longer the raw, never-freed `@calloc` this
/// used to emit, but also NOT the reference-tracing
/// `@__twig_alloc_ref_array_bytes` allocator, since a scalar array holds no
/// GC handles for the collector to trace. (See
/// `array_of_str_elements_emits_twig_alloc_ref_array_bytes` below for the
/// reference-typed-element case, and `lower_alloc_array`'s doc comment /
/// `AOT00-T7-array-reference-tracing.md` for why the two must stay
/// distinct — applying the reference-tracing allocator unconditionally was
/// found by security review to risk silently corrupting a scalar array's
/// contents during compaction.)
#[test]
fn array_ops_emit_twig_alloc_bytes_trap_and_gep() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<i64>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "i64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "i64"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "i64"),
            IIRInstr::new("array_len", Some("m".into()), vec![Operand::Var("a".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    // Allocation: length-prefixed, GC-tracked, but the plain no-ref
    // allocator — this instantiation's element type is scalar i64.
    assert!(
        ll.contains("declare i64 @__twig_alloc_bytes(i64)"),
        "__twig_alloc_bytes declared; got:\n{ll}"
    );
    assert!(!ll.contains("@calloc"), "calloc must no longer be called; got:\n{ll}");
    assert!(
        ll.contains("call i64 @__twig_alloc_bytes(i64"),
        "alloc_array of a scalar element uses __twig_alloc_bytes"
    );
    assert!(
        !ll.contains("call i64 @__twig_alloc_ref_array_bytes"),
        "a scalar-element array must NOT use the reference-tracing allocator; got:\n{ll}"
    );
    assert!(
        ll.contains("inttoptr i64 ") && ll.contains(" to ptr"),
        "the i64 handle must be recovered as a ptr for the length store/element GEPs"
    );
    // Trap infra + explicit unsigned bounds check (catches negative + >= len).
    assert!(ll.contains("declare void @llvm.trap()"), "llvm.trap declared");
    assert!(ll.contains("icmp uge i64"), "explicit bounds compare");
    assert!(ll.contains("call void @llvm.trap()") && ll.contains("unreachable"),
        "OOB branches to a trap block");
    // Typed element access + length header read.
    assert!(ll.contains("getelementptr i64, ptr"), "typed element GEP");
    assert!(ll.contains("store i64"), "array_set stores the element");
}

/// A `str`-element array (`array<str>`) carries a GC reference in every
/// element slot, so `alloc_array` must instead allocate via the
/// reference-tracing `@__twig_alloc_ref_array_bytes` (registers under
/// `__gc_register_ref_array_kind`, tracing every element slot as a possible
/// reference) — the precise counterpart to the scalar case proven above.
#[test]
fn array_of_str_elements_emits_twig_alloc_ref_array_bytes() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<str>"),
            IIRInstr::new("array_len", Some("m".into()), vec![Operand::Var("a".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("m".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("declare i64 @__twig_alloc_ref_array_bytes(i64)"),
        "__twig_alloc_ref_array_bytes declared; got:\n{ll}"
    );
    assert!(
        ll.contains("call i64 @__twig_alloc_ref_array_bytes(i64"),
        "alloc_array of a str element uses __twig_alloc_ref_array_bytes; got:\n{ll}"
    );
}

/// An `f64` array uses `double` element GEPs / loads / stores.
#[test]
fn f64_array_uses_double_element() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "f64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<f64>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("const", Some("v".into()), vec![Operand::Float(2.5)], "f64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "f64"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("getelementptr double, ptr"), "double element GEP; got:\n{ll}");
    assert!(ll.contains("store double"), "array_set stores a double");
    assert!(ll.contains("load double"), "array_get loads a double");
}

/// E4d-BA-arr: a folded `str` literal stored into an `array<str>` element must be
/// converted from its global-pointer form to an i64 handle with `ptrtoint` before
/// the `store i64` — otherwise the emitted IR is `store i64 @__twig_str_N` (a `ptr`
/// constant in an i64 slot, which clang rejects). The str element is an i64 handle.
#[test]
fn str_array_set_ptrtoints_the_literal_handle() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<str>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HI".into())], "str"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("s".into())], "str"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "str"),
            IIRInstr::new("array_len", Some("m".into()), vec![Operand::Var("a".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("m".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("getelementptr i64, ptr"), "str element GEP is i64; got:\n{ll}");
    assert!(ll.contains("ptrtoint ptr @__twig_str"),
        "array_set must ptrtoint the str literal to an i64 handle; got:\n{ll}");
    assert!(!ll.contains("store i64 @__twig_str"),
        "must not store a ptr constant into an i64 slot; got:\n{ll}");
}

/// AOT00-T8 follow-up: `array_set` also calls the generational write barrier,
/// unconditionally — mirrors `field_store_calls_the_generational_write_barrier`
/// and `lower_array_set`'s own doc for why no reference/non-reference
/// discrimination is attempted.
///
/// Unlike `field_store` (whose `ptr` operand already IS the GC object's true
/// base), `array_set`'s `handle` (`%a`) is `raw_payload + 8` — see
/// `lower_alloc_array` — so the barrier's `parent` argument must be recovered
/// via `getelementptr i8, ptr %a, i64 -8` + `ptrtoint`, not `%a` itself
/// (passing `%a` directly would make `write_barrier`'s `parent - HEADER_SIZE`
/// read 24 bytes into the array's own payload instead of its real header —
/// this test's `-8` assertion is the regression guard for exactly that bug).
#[test]
fn array_set_calls_the_generational_write_barrier() {
    // `v` is a function PARAMETER, not a `const` — so it lowers as an SSA
    // reference (`%v`) instead of folding to an immediate, letting the
    // assertion below name it directly (mirrors `heap_ops_module`'s own
    // parameter-not-const setup for the identical field_store proof).
    let f = IIRFunction::new(
        "main",
        vec![("v".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<i64>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("i0".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("declare void @__twig_gc_write_barrier(i64, i64)"),
        "the barrier must be declared whenever any array_set is lowered: {ll}"
    );
    assert!(
        ll.contains("getelementptr i8, ptr %a, i64 -8"),
        "the barrier's parent must be recovered as the array's true base \
         (handle - 8), not the handle itself: {ll}"
    );
    let barrier_line = ll.lines().find(|l| l.contains("call void @__twig_gc_write_barrier"))
        .unwrap_or_else(|| panic!("no write-barrier call emitted: {ll}"));
    assert!(
        !barrier_line.contains("i64 %a,"),
        "the barrier's parent must NOT be the raw array handle %a (an interior \
         pointer 8 bytes past the true base) — got: {barrier_line}"
    );
    assert!(
        barrier_line.trim_end().ends_with("%v)"),
        "the barrier's child argument must be the stored word %v: {barrier_line}"
    );
}

/// Two `array_set`s in the same function must each get their own barrier call —
/// proving the relocation isn't accidentally deduplicated (mirrors the same
/// property proven for the aarch64/x86_64 backends' identical fix).
#[test]
fn array_set_write_barrier_is_emitted_per_store_not_deduplicated() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<i64>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("const", Some("i1".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "i64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "i64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i1".into()), Operand::Var("v".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("i0".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    let count = ll.matches("call void @__twig_gc_write_barrier").count();
    assert_eq!(count, 2, "two array_sets must emit two write-barrier calls, got {count} in:\n{ll}");
}

/// A `double`-element `array_set` must still call the barrier — `child` can't be
/// passed as a `double` (the barrier's C ABI is `(i64, i64)`), so the stored bits
/// must be `bitcast` to `i64` first, not truncated or numerically converted.
#[test]
fn f64_array_set_bitcasts_child_to_i64_for_the_write_barrier() {
    // `v` is a function PARAMETER (see `array_set_calls_the_generational_write_barrier`'s
    // own comment for why) so the bitcast's operand names it directly.
    let f = IIRFunction::new(
        "main",
        vec![("v".into(), "f64".into())],
        "f64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<f64>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "f64"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("bitcast double %v to i64"),
        "the double element must be bitcast (not converted) to i64 before the barrier call: {ll}"
    );
    assert!(
        ll.contains("call void @__twig_gc_write_barrier"),
        "the barrier must still fire for a double-element array_set: {ll}"
    );
}

/// `array<T>` validates (its element type is checked, not the wrapper).
#[test]
fn array_type_hint_validates() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], "array<i64>"),
            IIRInstr::new("array_len", Some("m".into()), vec![Operand::Var("a".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("m".into())], "i64"),
        ],
    );
    assert!(validate_for_llvm(&module_with(f)).is_empty(),
        "array<T> ops must validate clean");
}

// ===========================================================================
// LANG-FULL E6 (layer 1) — typed module globals
// ===========================================================================

/// `bump`: `g := g + 1; return g`. Reads + writes the global `g`.
fn e6_bump() -> IIRFunction {
    IIRFunction::new(
        "bump",
        vec![],
        "i64",
        vec![
            IIRInstr::new("global_load", Some("cur".into()), vec![Operand::Str("g".into())], "i64"),
            IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("add", Some("nxt".into()), vec![Operand::Var("cur".into()), Operand::Var("one".into())], "i64"),
            IIRInstr::new("global_store", None, vec![Operand::Str("g".into()), Operand::Var("nxt".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("nxt".into())], "i64"),
        ],
    )
}

/// `main`: `g := 41; return bump()` ⇒ 42.
fn e6_main() -> IIRFunction {
    IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("seed".into()), vec![Operand::Int(41)], "i64"),
            IIRInstr::new("global_store", None, vec![Operand::Str("g".into()), Operand::Var("seed".into())], "void"),
            IIRInstr::new("call", Some("res".into()), vec![Operand::Var("bump".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("res".into())], "i64"),
        ],
    )
}

fn e6_module() -> IIRModule {
    let mut m = IIRModule::new("e6", "e6");
    m.add_or_replace(e6_main());
    m.add_or_replace(e6_bump());
    m
}

#[test]
fn e6_global_emits_internal_global_and_load_store() {
    let ll = lower_iir_to_llvm(&e6_module(), &IIRLlvmConfig::default()).expect("lower");
    // One module-level zero-initialised global for `g`.
    assert!(ll.contains("@__twig_global_0 = internal global i64 0"), "missing global def:\n{ll}");
    // `bump` reads it and writes it back.
    assert!(ll.contains("load i64, ptr @__twig_global_0"), "missing load:\n{ll}");
    assert!(ll.contains("store i64"), "missing store:\n{ll}");
    assert!(ll.contains("ptr @__twig_global_0"), "store/load should target the global:\n{ll}");
    // And the op is now accepted by the validator (no rejection messages).
    assert!(validate_for_llvm(&e6_module()).is_empty(), "global ops should validate");
}

#[test]
fn e6_real_global_uses_a_valid_floating_initializer() {
    let main = IIRFunction::new(
        "main",
        vec![],
        "f64",
        vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Float(2.25)], "f64"),
            IIRInstr::new(
                "global_store",
                None,
                vec![Operand::Str("real_capture".into()), Operand::Var("x".into())],
                "void",
            ),
            IIRInstr::new(
                "global_load",
                Some("result".into()),
                vec![Operand::Str("real_capture".into())],
                "f64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "f64"),
        ],
    );
    let mut module = IIRModule::new("real_global", "test");
    module.add_or_replace(main);

    let ll = lower_iir_to_llvm(&module, &IIRLlvmConfig::default()).expect("lower");
    assert!(
        ll.contains("@__twig_global_0 = internal global double 0.000000e+00"),
        "real globals need LLVM floating-point zero syntax:\n{ll}"
    );
}

/// End-to-end: compile the global program with real `clang` and run it — the
/// cross-function global must yield exit code 42. Skipped if clang is absent.
#[test]
fn e6_global_runs_on_real_clang() {
    use std::process::Command;
    if Command::new("clang").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("clang not available — skipping e6_global_runs_on_real_clang");
        return;
    }
    let ll = lower_iir_to_llvm(&e6_module(), &IIRLlvmConfig::default()).expect("lower");
    let dir = std::env::temp_dir().join(format!("e6_llvm_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let ll_path = dir.join("prog.ll");
    let exe = dir.join("prog");
    std::fs::write(&ll_path, &ll).expect("write .ll");
    let built = Command::new("clang")
        .arg("-x").arg("ir").arg(&ll_path)
        .arg("-o").arg(&exe)
        .output().expect("run clang");
    assert!(built.status.success(),
        "clang failed:\n{}\n--- .ll ---\n{ll}", String::from_utf8_lossy(&built.stderr));
    let run = Command::new(&exe).status().expect("run exe");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.code(), Some(42), "global program should exit 42");
}

// ===========================================================================
// LANG-FULL E8 — numeric conversions (integer ↔ real)
// ===========================================================================

/// `int_to_real` lowers to `sitofp i64 … to double`.
#[test]
fn int_to_real_emits_sitofp() {
    let f = IIRFunction::new(
        "f",
        vec![("x".into(), "i64".into())],
        "f64",
        vec![
            IIRInstr::new("int_to_real", Some("r".into()), vec![Operand::Var("x".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("%r = sitofp i64 %x to double"),
        "expected sitofp; got:\n{ll}");
}

/// `real_to_int_floor` rounds with `@llvm.floor.f64`, range-checks (trap), then
/// `fptosi … to i64`. `real_to_int_trunc` uses `@llvm.trunc.f64` instead.
#[test]
fn real_to_int_emits_round_check_and_fptosi() {
    let floor_fn = IIRFunction::new(
        "f",
        vec![("x".into(), "f64".into())],
        "i64",
        vec![
            IIRInstr::new("real_to_int_floor", Some("r".into()), vec![Operand::Var("x".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ]);
    let ll = lower(&module_with(floor_fn));
    assert!(ll.contains("call double @llvm.floor.f64(double %x)"), "expected floor intrinsic:\n{ll}");
    assert!(ll.contains("fcmp oge double") && ll.contains("fcmp olt double"),
        "expected ordered range comparisons:\n{ll}");
    // LANG83: out of range is the typed `Trap.ConvRange` (id 4) through the
    // shared `@__iir_trap`, which flushes stdout and names the kind.
    assert!(ll.contains("call void @__iir_trap(ptr @__iir_trap_msg.4,"), "expected Trap.ConvRange on out-of-range:\n{ll}");
    assert!(ll.contains("fptosi double") && ll.contains("to i64"), "expected fptosi to i64:\n{ll}");
    assert!(ll.contains("declare double @llvm.floor.f64(double)"), "expected floor declare:\n{ll}");

    let trunc_fn = IIRFunction::new(
        "f",
        vec![("x".into(), "f64".into())],
        "i64",
        vec![
            IIRInstr::new("real_to_int_trunc", Some("r".into()), vec![Operand::Var("x".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ]);
    let llt = lower(&module_with(trunc_fn));
    assert!(llt.contains("call double @llvm.trunc.f64(double %x)"), "expected trunc intrinsic:\n{llt}");
}

/// End-to-end on real `clang`: an integer→real→integer round trip through both
/// conversion directions plus an f64 subtraction. `floor(45.0 − 2.7)` =
/// `floor(42.3)` = 42 ⇒ exit code 42. Skipped if clang is absent.
#[test]
fn conversions_round_trip_runs_on_real_clang() {
    use std::process::Command;
    if Command::new("clang").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("clang not available — skipping conversions_round_trip_runs_on_real_clang");
        return;
    }
    // main() -> i64 { return floor(int_to_real(45) - 2.7); }  = floor(42.3) = 42
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("i".into()), vec![Operand::Int(45)], "i64"),
            IIRInstr::new("int_to_real", Some("fi".into()), vec![Operand::Var("i".into())], "f64"),
            IIRInstr::new("const", Some("d".into()), vec![Operand::Float(2.7)], "f64"),
            IIRInstr::new("sub", Some("diff".into()),
                vec![Operand::Var("fi".into()), Operand::Var("d".into())], "f64"),
            IIRInstr::new("real_to_int_floor", Some("r".into()), vec![Operand::Var("diff".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ]);
    let ll = lower(&module_with(main));
    let dir = std::env::temp_dir().join(format!("e8_llvm_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let ll_path = dir.join("prog.ll");
    let exe = dir.join(format!("prog{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&ll_path, &ll).expect("write .ll");
    // `-lm`: at `-O0` (the default for `clang -x ir`) `@llvm.floor.f64` lowers to
    // a libm `floor` call, which on Linux must be linked explicitly with `-lm`
    // (on macOS libm lives in libSystem, so it is harmless there). Windows
    // provides `floor` through the CRT; asking its linker for `m.lib` fails.
    // A real entier-using program links through the same platform contract.
    let mut clang = Command::new("clang");
    clang.arg("-x").arg("ir").arg(&ll_path);
    #[cfg(not(target_os = "windows"))]
    clang.arg("-lm");
    let built = clang.arg("-o").arg(&exe).output().expect("run clang");
    assert!(built.status.success(),
        "clang failed:\n{}\n--- .ll ---\n{ll}", String::from_utf8_lossy(&built.stderr));
    let run = Command::new(&exe).status().expect("run exe");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.code(), Some(42), "floor(45.0 - 2.7) should exit 42");
}

// ===========================================================================
// LANG-FULL E4-dyn — runtime (branch-selected) string on LLVM
// ===========================================================================

/// A `str` variable assigned in **two basic blocks** (a value chosen by control
/// flow) is promoted to an `i64`-**handle** slot: each `str_const` stores the
/// literal global's *address* (`ptrtoint`), and `print_str` reads the length
/// from the block header at run time (`inttoptr` + `load i64`) rather than from a
/// compile-time constant. This is the E4-dyn runtime-string path (E4d-2); a
/// single-assignment string keeps the folded literal fast path (covered
/// elsewhere).
#[test]
fn e4dyn_branch_selected_string_uses_runtime_handle() {
    // A := "HI" (block 0) ; jmp L1 ; L1: A := "LO" (block 2) ; print A ; ret.
    // A is assigned in two blocks, so it becomes a runtime handle slot.
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("str_const", Some("A".into()), vec![Operand::Str("HI".into())], "str"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L1".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("L1".into())], "void"),
            IIRInstr::new("str_const", Some("A".into()), vec![Operand::Str("LO".into())], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("A".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let ll = lower(&module_with(f));

    // A is a slot (alloca) carrying an i64 handle.
    assert!(ll.contains("%A.slot = alloca i64"),
        "branch-assigned str `A` should be an i64 handle slot in:\n{ll}");
    // Each str_const stores the literal global's ADDRESS as the handle.
    assert!(ll.contains("ptrtoint ptr @") && ll.contains(" to i64"),
        "str_const into a slot should ptrtoint the literal global in:\n{ll}");
    // print_str recovers the pointer and loads the length from the header at run time.
    assert!(ll.contains("inttoptr i64"),
        "runtime print_str should inttoptr the handle in:\n{ll}");
    assert!(ll.contains("load i64, ptr %__strp"),
        "runtime print_str should load the length from the block header in:\n{ll}");
    assert!(ll.contains("getelementptr inbounds i8, ptr %__strp"),
        "runtime print_str should gep past the 8-byte header in:\n{ll}");
    assert!(ll.contains("call void @__print_str(ptr %__strb"),
        "runtime print_str should call @__print_str with the byte pointer in:\n{ll}");
}

/// A **single-assignment** string is unchanged: it keeps the folded literal fast
/// path (compile-time length, no `inttoptr`/runtime load).
#[test]
fn e4dyn_single_assignment_string_keeps_literal_fast_path() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HI".into())], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(!ll.contains("%s.slot"),
        "single-assignment str should NOT be a slot in:\n{ll}");
    assert!(!ll.contains("inttoptr"),
        "single-assignment str print should use the literal fast path (no inttoptr) in:\n{ll}");
    assert!(ll.contains("call void @__print_str"),
        "literal print_str still calls @__print_str in:\n{ll}");
}

// ===========================================================================
// E4-dyn (E4d-2b): a runtime string as a function RETURN VALUE / call result
// ===========================================================================

/// An ALGOL `string procedure` lowers to a function returning `str` — carried
/// as an i64 **handle** — that the caller prints. This exercises the E4d-2b
/// runtime path: `str` maps to `i64` at the function boundary, and `print_str`
/// of a *call result* (which has no compile-time length) reads the length from
/// the block header at run time.
#[test]
fn e4dyn_string_procedure_return_and_call_result_print() {
    // pick(n) -> str : if n > 0 then "HI" else "LO"  (branch-selected → slot)
    let pick = IIRFunction::new(
        "pick",
        vec![("n".into(), "i64".into())],
        "str",
        vec![
            IIRInstr::new("str_const", Some("pick".into()), vec![Operand::Str(String::new())], "str"),
            IIRInstr::new("const", Some("c0".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("cmp_gt", Some("t".into()),
                vec![Operand::Var("n".into()), Operand::Var("c0".into())], "i64"),
            IIRInstr::new("jmp_if_false", None,
                vec![Operand::Var("t".into()), Operand::Var("Lelse".into())], "void"),
            IIRInstr::new("str_const", Some("pick".into()), vec![Operand::Str("HI".into())], "str"),
            IIRInstr::new("jmp", None, vec![Operand::Var("Ldone".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("Lelse".into())], "void"),
            IIRInstr::new("str_const", Some("pick".into()), vec![Operand::Str("LO".into())], "str"),
            IIRInstr::new("label", None, vec![Operand::Var("Ldone".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("pick".into())], "str"),
        ],
    );
    // main() : print(pick(1))
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("call", Some("r".into()),
                vec![Operand::Var("pick".into()), Operand::Var("one".into())], "str"),
            IIRInstr::new("print_str", None, vec![Operand::Var("r".into())], "void"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
        ],
    );
    let module = IIRModule {
        name: "strproc".into(),
        functions: vec![pick, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);

    // `str` return type + call result map to i64 (the handle).
    // (`internal`: a non-entry function of a module with an entry point, #18416.)
    assert!(ll.contains("define internal i64 @pick(i64 %n)"),
        "string procedure must lower to `define internal i64 @pick(i64 %n)`:\n{ll}");
    assert!(ll.contains("= call i64 @pick(i64"),
        "the call result must be typed i64 (a runtime handle):\n{ll}");
    assert!(ll.contains("ret i64 "),
        "pick must return an i64 handle:\n{ll}");
    // The call result is printed via the runtime path: recover the pointer,
    // read the length header, then call @__print_str.
    assert!(ll.contains("inttoptr i64"),
        "print of a call-result runtime string must inttoptr the handle:\n{ll}");
    assert!(ll.contains("load i64, ptr %__strp"),
        "print of a call-result runtime string must read the length header:\n{ll}");
    assert!(ll.contains("call void @__print_str(ptr %__strb"),
        "print of a call-result runtime string must call @__print_str with the bytes ptr:\n{ll}");
}

/// `str_len` of a runtime string (a call result / param) reads the length from
/// the block header at run time (`inttoptr` + `load i64`) instead of folding a
/// compile-time constant.
#[test]
fn e4dyn_str_len_of_runtime_string_reads_header() {
    // id(s) -> str : ret s     (s is a runtime str handle param)
    let id = IIRFunction::new(
        "id",
        vec![("s".into(), "str".into())],
        "str",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "str")],
    );
    // main(p: str) : n = str_len(p); ret n   (p is a runtime handle param)
    let main = IIRFunction::new(
        "main",
        vec![("p".into(), "str".into())],
        "i64",
        vec![
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("p".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    let module = IIRModule {
        name: "strlen_rt".into(),
        functions: vec![id, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("inttoptr i64") && ll.contains("load i64, ptr %__slp"),
        "str_len of a runtime string must read the length header at run time:\n{ll}");
}

/// E4-dyn: BASIC string `INPUT A$` lowers `call_builtin "input_str"` to a call
/// to the AOT runtime helper `@__twig_input_str()`, which returns an i64 handle
/// to a `[i64 len][bytes]` heap block. The extern must be declared, and the
/// `str`-typed result must not be rejected by the validator.
#[test]
fn input_str_lowers_to_twig_input_str_call() {
    let f = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("t".into()),
            vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
    ]);
    assert!(validate_for_llvm(&module_with(f.clone())).is_empty(),
        "str-typed input_str call_builtin must validate");
    let ll = lower(&module_with(f));
    assert!(ll.contains("call i64 @__twig_input_str()"),
        "input_str must call the runtime helper; got:\n{ll}");
    assert!(ll.contains("declare i64 @__twig_input_str()"),
        "the @__twig_input_str extern must be declared; got:\n{ll}");
}

/// E4-dyn: `str_concat` over two RUNTIME string operands (here two `input_str`
/// handles — neither is a compile-time literal) lowers to a call to the AOT helper
/// `@__twig_str_concat(i64, i64, i64)` (the third argument is the module's string
/// ceiling, LANG83 PR5a), which reads both `[i64 len][bytes]` headers and
/// returns a handle to a fresh joined block. The extern must be declared, and the
/// runtime result must feed a runtime `str_len` (header read) without folding.
#[test]
fn runtime_str_concat_lowers_to_twig_str_concat_call() {
    let f = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("a".into()),
            vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("call_builtin", Some("b".into()),
            vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("str_concat", Some("s".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "str"),
        IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
    ]);
    assert!(validate_for_llvm(&module_with(f.clone())).is_empty(),
        "runtime str_concat must validate");
    let ll = lower(&module_with(f));
    assert!(ll.contains("call i64 @__twig_str_concat(i64 "),
        "runtime str_concat must call the runtime helper; got:\n{ll}");
    // LANG83 PR5a: the third parameter is the module's string ceiling.
    assert!(ll.contains("declare i64 @__twig_str_concat(i64, i64, i64)"),
        "the @__twig_str_concat extern must be declared; got:\n{ll}");
    assert!(ll.contains(&format!(", i64 {})", interpreter_ir::STR_MAX_BYTES)),
        "the registry ceiling is passed; got:\n{ll}");
}

/// A runtime string copy is represented as a concat with the empty literal suffix.
/// The literal global must be converted to an i64 handle before the helper call.
#[test]
fn runtime_str_concat_ptrtoints_a_mixed_literal_operand() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new(
                "call_builtin",
                Some("runtime".into()),
                vec![Operand::Var("input_str".into())],
                "str",
            ),
            IIRInstr::new(
                "str_const",
                Some("empty".into()),
                vec![Operand::Str(String::new())],
                "str",
            ),
            IIRInstr::new(
                "str_concat",
                Some("copy".into()),
                vec![Operand::Var("runtime".into()), Operand::Var("empty".into())],
                "str",
            ),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("copy".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("ptrtoint ptr @__twig_str_0 to i64"),
        "a mixed literal concat operand must become an i64 handle; got:\n{ll}"
    );
    assert!(
        ll.contains("call i64 @__twig_str_concat(i64 %runtime, i64 %__scch"),
        "the runtime concat must receive the converted literal handle; got:\n{ll}"
    );
}

/// LANG-FULL tail — a string LITERAL passed across a function boundary must be
/// converted from its global-pointer form to an i64 handle with `ptrtoint` before
/// the call. Otherwise `call i64 @strlen(i64 @__twig_str_0)` puts a `ptr` constant
/// in an `i64` argument slot — invalid IR clang rejects. Regression for the
/// Twig/lisp cell `(define (strlen (s : str)) (string-length s)) (strlen "HELLO")`.
#[test]
fn str_literal_call_arg_is_ptrtoint_to_i64() {
    // fn strlen(s: str) -> i64 { str_len s }
    let strlen = IIRFunction::new(
        "strlen",
        vec![("s".into(), "str".into())],
        "i64",
        vec![
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    // fn main() -> i64 { let s1 = "HELLO"; strlen(s1) }
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s1".into()), vec![Operand::Str("HELLO".into())], "str"),
            IIRInstr::new("call", Some("r".into()),
                vec![Operand::Var("strlen".into()), Operand::Var("s1".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let module = IIRModule {
        name: "t".into(),
        functions: vec![strlen, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("ptrtoint ptr @__twig_str"),
        "a str literal passed as a call arg must be ptrtoint'd to i64; got:\n{ll}");
    assert!(!ll.contains("@strlen(i64 @__twig_str"),
        "the global pointer must NOT be passed directly in an i64 arg slot; got:\n{ll}");
}

/// LANG-FULL tail — `str_eq` over runtime string PARAMETERS lowers to a call to the
/// archive helper `@__twig_str_eq(i64, i64)` (not a compile-time fold). Regression for
/// the Twig cell `(define (same a b) (if (string=? a b) 42 0)) (same "OK" (...))`,
/// where `lower_str_eq` previously errored on the params `a`/`b` (not literals).
#[test]
fn str_eq_over_params_calls_twig_str_eq() {
    let same = IIRFunction::new(
        "same",
        vec![("a".into(), "str".into()), ("b".into(), "str".into())],
        "i64",
        vec![
            IIRInstr::new("str_eq", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(same));
    assert!(ll.contains("call i64 @__twig_str_eq(i64 %a, i64 %b)"),
        "str_eq over params must call the runtime helper; got:\n{ll}");
    assert!(ll.contains("declare i64 @__twig_str_eq(i64, i64)"),
        "the @__twig_str_eq extern must be declared; got:\n{ll}");
}

/// LANG-FULL tail — runtime lexical string ordering has the same handle path as
/// equality, but preserves the shared -1/0/1 contract for a downstream numeric branch.
#[test]
fn str_cmp_over_params_calls_twig_str_cmp() {
    let compare = IIRFunction::new(
        "compare",
        vec![("a".into(), "str".into()), ("b".into(), "str".into())],
        "i64",
        vec![
            IIRInstr::new(
                "str_cmp",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(compare));
    assert!(
        ll.contains("call i64 @__twig_str_cmp(i64 %a, i64 %b)"),
        "str_cmp over params must call the runtime helper; got:\n{ll}"
    );
    assert!(
        ll.contains("declare i64 @__twig_str_cmp(i64, i64)"),
        "the @__twig_str_cmp extern must be declared; got:\n{ll}"
    );
}

// ===========================================================================
// 8. E6d-6-LLVM — structural heap ops (alloc / field_store / field_load /
//    is_null) + special-char function-name quoting.
//
//    These give the LLVM column the same word-granular heap model the native
//    backend uses, so Twig records (and, once the tagged-world int→any
//    coercion lands, unions) run on LLVM. A heap object is a `__twig_gc_alloc`'d
//    block; the handle + every field are raw 64-bit words, so a field lives at
//    byte offset `idx*8` — one `getelementptr i64, ptr, i64 <idx>`.
// ===========================================================================

/// A one-function module that exercises all four heap ops, threading a param
/// `v` into a freshly-allocated object and reading it back.
fn heap_ops_module() -> IIRModule {
    let f = IIRFunction::new(
        "main",
        vec![("v".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new("alloc", Some("c".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new(
                "field_store",
                None,
                vec![Operand::Var("c".into()), Operand::Int(0), Operand::Var("v".into())],
                "void",
            ),
            IIRInstr::new(
                "field_load",
                Some("r".into()),
                vec![Operand::Var("c".into()), Operand::Int(1)],
                "ref<any>",
            ),
            IIRInstr::new("is_null", Some("n".into()), vec![Operand::Var("c".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    module_with(f)
}

/// AOT00-T1y: the default/no-operand `alloc` — every record/union/cons/
/// closure constructor site — allocates under the MOVABLE `__twig_gc_alloc_pair`
/// kind, matching `aarch64-backend`/`x86_64-backend`'s identical branch, not
/// the conservative kind-0 `__twig_gc_alloc`.
#[test]
fn alloc_default_size_calls_gc_alloc_pair_and_declares_extern() {
    let ll = lower(&heap_ops_module());
    assert!(ll.contains("call i64 @__twig_gc_alloc_pair()"), "{ll}");
    // The extern must be declared exactly once when a default-size `alloc` is used.
    assert_eq!(ll.matches("declare i64 @__twig_gc_alloc_pair()").count(), 1, "{ll}");
    // The conservative allocator must NOT be declared when nothing needs it.
    assert!(!ll.contains("@__twig_gc_alloc("), "{ll}");
    assert!(!ll.contains("declare i64 @__twig_gc_alloc(i64)"), "{ll}");
}

/// AOT00-T1y: an explicit `16` operand is the same shape as the default and
/// must take the identical movable-pair branch.
#[test]
fn alloc_explicit_16_calls_gc_alloc_pair() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("alloc", Some("c".into()), vec![Operand::Int(16)], "ref<LispyPair>"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("call i64 @__twig_gc_alloc_pair()"), "{ll}");
}

/// AOT00-T1y: any OTHER explicit size still falls back to the conservative,
/// kind-0 `__twig_gc_alloc` — its layout isn't the known `{0,8}` pair shape,
/// so a precise ref-map would be unsound. Unchanged behavior from before
/// this fix.
#[test]
fn alloc_non_pair_size_still_calls_conservative_gc_alloc() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("alloc", Some("c".into()), vec![Operand::Int(24)], "ref<LispyPair>"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("call i64 @__twig_gc_alloc(i64 24)"), "{ll}");
    assert_eq!(ll.matches("declare i64 @__twig_gc_alloc(i64)").count(), 1, "{ll}");
    // The pair allocator must NOT be declared when nothing needs it.
    assert!(!ll.contains("__twig_gc_alloc_pair"), "{ll}");
}

/// AOT00-T1y: a module using BOTH shapes (default pair + a non-pair explicit
/// size) declares both externs exactly once each — no cross-contamination
/// between the two `used_gc_alloc*` flags.
#[test]
fn alloc_mixed_sizes_declare_both_externs_once_each() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("alloc", Some("a".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new("alloc", Some("b".into()), vec![Operand::Int(32)], "ref<LispyPair>"),
            IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(ll.contains("call i64 @__twig_gc_alloc_pair()"), "{ll}");
    assert!(ll.contains("call i64 @__twig_gc_alloc(i64 32)"), "{ll}");
    assert_eq!(ll.matches("declare i64 @__twig_gc_alloc_pair()").count(), 1, "{ll}");
    assert_eq!(ll.matches("declare i64 @__twig_gc_alloc(i64)").count(), 1, "{ll}");
}

#[test]
fn field_store_writes_word_at_scaled_offset() {
    let ll = lower(&heap_ops_module());
    // inttoptr the i64 handle, GEP by the field index (i64-scaled → *8), store the word.
    assert!(ll.contains("inttoptr i64 %c to ptr"), "{ll}");
    assert!(ll.contains("getelementptr i64, ptr"), "{ll}");
    assert!(ll.contains("store i64 %v, ptr"), "{ll}");
}

/// AOT00-T8 follow-up: `field_store` also calls the generational write barrier,
/// unconditionally — see `lower_field_store`'s own doc for why no reference/
/// non-reference discrimination is attempted. Named parameters (`%c` the object
/// handle, `%v` the stored word) prove it's `(parent, value)`, not swapped.
#[test]
fn field_store_calls_the_generational_write_barrier() {
    let ll = lower(&heap_ops_module());
    assert!(
        ll.contains("declare void @__twig_gc_write_barrier(i64, i64)"),
        "the barrier must be declared whenever any field_store is lowered: {ll}"
    );
    assert!(
        ll.contains("call void @__twig_gc_write_barrier(i64 %c, i64 %v)"),
        "the barrier call must name the object handle as parent and the stored word as child: {ll}"
    );
}

#[test]
fn field_load_reads_word_at_scaled_offset() {
    let ll = lower(&heap_ops_module());
    // field_load[1] → GEP index 1 then load an i64 into the dest.
    assert!(ll.contains("getelementptr i64, ptr %flp") || ll.contains("getelementptr i64, ptr"), "{ll}");
    assert!(ll.contains("%r = load i64, ptr"), "{ll}");
}

#[test]
fn is_null_compares_handle_to_zero_and_zexts() {
    let ll = lower(&heap_ops_module());
    assert!(ll.contains("icmp eq i64 %c, 0"), "{ll}");
    assert!(ll.contains("zext i1 %n.i1 to i64"), "{ll}");
}

#[test]
fn field_store_must_not_have_dest() {
    let f = IIRFunction::new(
        "main",
        vec![("v".into(), "i64".into())],
        "void",
        vec![
            IIRInstr::new("alloc", Some("c".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new(
                "field_store",
                Some("bad".into()),
                vec![Operand::Var("c".into()), Operand::Int(0), Operand::Var("v".into())],
                "void",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default()).unwrap_err();
    assert!(matches!(err, IIRLlvmError::InvalidOperand { .. }), "{err:?}");
}

#[test]
fn field_index_must_be_non_negative_int() {
    let f = IIRFunction::new(
        "main",
        vec![("v".into(), "i64".into())],
        "void",
        vec![
            IIRInstr::new("alloc", Some("c".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new(
                "field_store",
                None,
                // srcs[1] is a Var, not an Int field index → rejected.
                vec![Operand::Var("c".into()), Operand::Var("v".into()), Operand::Var("v".into())],
                "void",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let err = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default()).unwrap_err();
    assert!(matches!(err, IIRLlvmError::InvalidOperand { .. }), "{err:?}");
}

/// A function whose name needs LLVM quoting (`?`), called from `main`. Both the
/// `define` and the `call` must use the SAME quoted spelling so the reference
/// resolves — an unquoted `@Some?` is a hard LLVM parse error.
#[test]
fn special_char_function_names_are_quoted_at_define_and_call() {
    let predicate = IIRFunction::new(
        "Some?",
        vec![("v".into(), "i64".into())],
        "i64",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64")],
    );
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("k".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "call",
                Some("r".into()),
                vec![Operand::Var("Some?".into()), Operand::Var("k".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let module = IIRModule {
        name: "t".into(),
        functions: vec![predicate, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains(r#"define internal i64 @"Some?"("#), "define not quoted:\n{ll}");
    assert!(ll.contains(r#"call i64 @"Some?"("#), "call not quoted:\n{ll}");
    // A hyphenated name (Twig record accessor `point-x`) also needs quoting; a
    // plain identifier must stay UNQUOTED (quoting is conservative but the common
    // case must not regress to noisy output).
    assert!(!ll.contains(r#"@"main""#), "plain name should stay unquoted:\n{ll}");
}

/// A variable that held a string LITERAL and is then reassigned a RUNTIME string
/// must lose its compile-time facts.
///
/// `str_lens` / `str_values` mean "this variable holds this exact literal", and
/// every consumer keys off them to pick between two incompatible
/// representations: a literal is a `ptr` to a global, a runtime string is an
/// `i64` handle needing `inttoptr`. Not *inserting* a new entry on the runtime
/// path is not enough when a stale one is already there.
///
/// This is exactly ALGOL's `s := pick(1)` — declaring `string s` emits
/// `str_const "" → s`, and the assignment lowers to `str_concat(call_result, "")
/// → s`. The stale zero-length entry sent `print_str s` down the literal path
/// with an i64 in hand, and clang rejected the module outright:
///
/// ```text
/// error: '%__scc3' defined with type 'i64' but expected 'ptr'
/// ```
#[test]
fn a_literal_reassigned_from_a_runtime_string_loses_its_compile_time_length() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            // `string s;` — s starts life as a literal.
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str(String::new())], "str"),
            // A runtime string from a call.
            IIRInstr::new("call_builtin", Some("r".into()), vec![Operand::Var("input_str".into())], "str"),
            // `s := r` — lowered as a concat with the empty literal.
            IIRInstr::new("str_const", Some("e".into()), vec![Operand::Str(String::new())], "str"),
            IIRInstr::new(
                "str_concat",
                Some("s".into()),
                vec![Operand::Var("r".into()), Operand::Var("e".into())],
                "str",
            ),
            // The consumer that picked the wrong representation.
            IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    // The runtime handle must be converted before it is used as a pointer.
    assert!(
        ll.contains("inttoptr i64 %__scc"),
        "the reassigned handle must be inttoptr'd before the payload GEP; got:\n{ll}"
    );
    // …and must never be fed to a GEP directly, which is what clang rejected.
    assert!(
        !ll.contains("getelementptr inbounds i8, ptr %__scc"),
        "a runtime handle must not be used as a ptr operand; got:\n{ll}"
    );
}

/// Every runtime-string producer must invalidate the destination's literal
/// facts, not just `str_concat`.
///
/// The first fix for this bug patched one producer. Security review enumerated
/// the rest and reproduced the identical defect at five more: `input_str`, a
/// `call` returning `str`, `mov`, `array_get` and `global_load`. Invalidating
/// once at dispatch is what makes this hold for producers nobody has written
/// yet.
#[test]
fn every_runtime_string_producer_invalidates_stale_literal_facts() {
    // (op-shape label, the instruction that stores a runtime string into `s`)
    let producers: Vec<(&str, Vec<IIRInstr>)> = vec![
        (
            "input_str",
            vec![IIRInstr::new(
                "call_builtin",
                Some("s".into()),
                vec![Operand::Var("input_str".into())],
                "str",
            )],
        ),
        (
            "mov-from-runtime",
            vec![
                IIRInstr::new(
                    "call_builtin",
                    Some("t".into()),
                    vec![Operand::Var("input_str".into())],
                    "str",
                ),
                IIRInstr::new("mov", Some("s".into()), vec![Operand::Var("t".into())], "str"),
            ],
        ),
    ];

    for (label, producer) in producers {
        let mut body = vec![
            // `s` starts as a literal — this is what plants the stale facts.
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str(String::new())], "str"),
        ];
        body.extend(producer);
        body.push(IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"));
        body.push(IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"));
        body.push(IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"));

        let ll = lower(&module_with(IIRFunction::new("main", vec![], "i64", body)));
        assert!(
            !ll.contains("getelementptr inbounds i8, ptr %s"),
            "{label}: a runtime handle must not be used as a ptr operand; got:\n{ll}"
        );
    }
}

/// The SILENT variant, which matters more than the loud one.
///
/// A stale `str_lens` makes clang refuse the module — annoying, but it tells
/// you. A stale `str_values` instead drives the constant-FOLDING paths:
/// `str_len` folds against a literal the variable no longer holds, and the
/// module compiles clean and computes the wrong answer, with the runtime input
/// read and then ignored. No error, no failing test — only wrong output.
#[test]
fn a_runtime_string_is_not_constant_folded_against_its_stale_literal() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str(String::new())], "str"),
            IIRInstr::new(
                "call_builtin",
                Some("s".into()),
                vec![Operand::Var("input_str".into())],
                "str",
            ),
            // If the stale zero-length literal survives, this folds to `0`.
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    assert!(
        ll.contains("inttoptr") && ll.contains("load i64"),
        "str_len over a reassigned runtime string must read the length header at \
         run time, not fold the stale literal's 0; got:\n{ll}"
    );
}

/// A global's storage type comes from the instruction's type hint, not from the
/// width of whatever value happens to be stored into it.
///
/// Nib and Oct both declare `static counter: u8` and lower it as an `i64` slot:
/// the `global_load` and `global_store` hints both say `i64`, while the value
/// being stored is the `u8`-typed result of the addition. Deriving the slot type
/// from the value gave the load `i64` and the store `i8`, and the backend
/// refused the module:
///
/// ```text
/// global "counter" has incompatible LLVM storage types i64 and i8
/// ```
///
/// A `global_store` produces no value, so a frontend may legitimately type it
/// `void` — that names no storage, and only then does the stored value decide.
#[test]
fn a_narrower_stored_value_does_not_change_a_globals_storage_type() {
    let f = IIRFunction::new(
        "bump",
        vec![],
        "i64",
        vec![
            IIRInstr::new("global_load", Some("cur".into()), vec![Operand::Str("counter".into())], "i64"),
            IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
            // The sum is typed by the source declaration (`u8`), narrower than
            // the slot it is written back into.
            IIRInstr::new(
                "add",
                Some("next".into()),
                vec![Operand::Var("cur".into()), Operand::Var("one".into())],
                "u8",
            ),
            IIRInstr::new(
                "global_store",
                None,
                vec![Operand::Str("counter".into()), Operand::Var("next".into())],
                "i64",
            ),
            IIRInstr::new("global_load", Some("out".into()), vec![Operand::Str("counter".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("out".into())], "i64"),
        ],
    );
    let mut m = module_with(f);
    m.entry_point = Some("bump".into());
    // The point of the test: this must lower at all.
    let ll = lower(&m);
    // Globals are name-mangled, so assert on the storage type and the access
    // widths rather than the symbol: one `i64` slot, loaded and stored as `i64`,
    // with the `u8` wrap applied as a mask on the value rather than by narrowing
    // the slot.
    assert!(
        ll.contains("internal global i64"),
        "the global keeps its declared i64 storage; got:\n{ll}"
    );
    assert!(ll.contains("store i64"), "stored at slot width; got:\n{ll}");
    assert!(ll.contains("load i64"), "loaded at slot width; got:\n{ll}");
    assert!(
        ll.contains("and i64") && ll.contains("255"),
        "the u8 wrap is a mask on the value, not a narrower slot; got:\n{ll}"
    );
}

#[test]
fn runtime_slice_reassignment_discards_literal_length() {
        let f = IIRFunction::new(
            "slice", vec![("source".into(), "str".into()), ("start".into(), "i64".into()),
                          ("end".into(), "i64".into())], "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("stale".into())], "str"),
                IIRInstr::new("str_slice", Some("s".into()), vec![Operand::Var("source".into()),
                    Operand::Var("start".into()), Operand::Var("end".into())], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
    let ll = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default()).unwrap();
    assert!(ll.contains("declare i64 @__twig_str_slice(i64, i64, i64)"));
    assert!(ll.contains("call i64 @__twig_str_slice(i64 %source, i64 %start, i64 %end)"));
    assert!(ll.contains("load i64"), "length must read the runtime header: {ll}");
    assert!(!ll.contains("ret i64 5"), "stale literal length must not survive");
}

#[test]
fn runtime_string_index_calls_checked_helper() {
    let f = IIRFunction::new("read", vec![("source".into(), "str".into()),
        ("index".into(), "i64".into())], "i64", vec![
        IIRInstr::new("str_index", Some("c".into()), vec![Operand::Var("source".into()),
            Operand::Var("index".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
    ]);
    let ll = lower_iir_to_llvm(&module_with(f), &IIRLlvmConfig::default()).unwrap();
    assert!(ll.contains("declare i64 @__twig_str_index(i64, i64)"));
    assert!(ll.contains("call i64 @__twig_str_index(i64 %source, i64 %index)"));
}

// ===========================================================================
// LANG83 PR1b — floor division, `trap`, `write_i64`
// ===========================================================================

fn v(name: &str) -> Operand {
    Operand::Var(name.into())
}

/// `floor(a, b) -> i64 { return <op>(a, b) }` plus a `main` that prints
/// `<op>(x, y)` with `write_i64` for each pair, separated by spaces, then
/// returns 0. The operands arrive as parameters, so nothing is constant-folded.
fn floor_program(op: &str, pairs: &[(i64, i64)]) -> IIRModule {
    let floor = IIRFunction::new(
        "floor",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "i64",
        vec![
            IIRInstr::new(op, Some("q".into()), vec![v("a"), v("b")], "i64"),
            IIRInstr::new("ret", None, vec![v("q")], "i64"),
        ],
    );
    let mut body = vec![IIRInstr::new("const", Some("sp".into()), vec![Operand::Int(32)], "i64")];
    for (i, (a, b)) in pairs.iter().enumerate() {
        let (x, y, r) = (format!("x{i}"), format!("y{i}"), format!("r{i}"));
        body.push(IIRInstr::new("const", Some(x.clone()), vec![Operand::Int(*a)], "i64"));
        body.push(IIRInstr::new("const", Some(y.clone()), vec![Operand::Int(*b)], "i64"));
        body.push(IIRInstr::new("call", Some(r.clone()), vec![v("floor"), v(&x), v(&y)], "i64"));
        body.push(IIRInstr::new("call_builtin", None, vec![v("write_i64"), v(&r)], "void"));
        body.push(IIRInstr::new("call_builtin", None, vec![v("putchar"), v("sp")], "void"));
    }
    body.push(IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"));
    body.push(IIRInstr::new("ret", None, vec![v("z")], "i64"));
    let main = IIRFunction::new("main", vec![], "i64", body);
    IIRModule {
        name: "floor".into(),
        functions: vec![floor, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

#[test]
fn i64_div_floor_checks_both_edges_before_sdiv() {
    let ll = lower(&floor_program("i64_div_floor", &[(7, 2)]));
    let zero = ll.find("icmp eq i64 %b, 0").expect("zero check");
    let min = ll.find("icmp eq i64 %a, -9223372036854775808").expect("MIN check");
    let sdiv = ll.find("= sdiv i64 %a, %b").expect("sdiv");
    assert!(zero < min && min < sdiv, "both edges are tested before the divide:\n{ll}");
    assert!(ll.contains("call void @__iir_trap(ptr @__iir_trap_msg.3, i64 19)"), "{ll}");
    assert!(ll.contains("call void @__iir_trap(ptr @__iir_trap_msg.5, i64 20)"), "{ll}");
    assert!(ll.contains("= srem i64 %a, %b"));
    assert!(ll.contains("%q = select i1 "), "floor fix-up selects the quotient:\n{ll}");
}

#[test]
fn i64_mod_floor_divides_by_one_instead_of_minus_one() {
    let ll = lower(&floor_program("i64_mod_floor", &[(7, 2)]));
    assert!(ll.contains("select i1 %__fm1"), "b == -1 → divisor 1:\n{ll}");
    assert!(!ll.contains("@__iir_trap_msg.5"), "MIN mod -1 is 0, never Trap.Overflow:\n{ll}");
    assert!(ll.contains("@__iir_trap_msg.3"));
}

#[test]
fn lang83_runtime_is_self_contained_and_flushes_before_abort() {
    let ll = lower(&floor_program("i64_div_floor", &[(7, 2)]));
    assert!(ll.contains("define linkonce_odr void @__iir_write_i64(i64 %x)"), "{ll}");
    assert!(ll.contains("define linkonce_odr void @__iir_trap(ptr %msg, i64 %len) noreturn"), "{ll}");
    let flush = ll.find("call i32 @fflush(ptr null)").expect("fflush(NULL)");
    let write = ll.find("call i64 @write(i32 2,").expect("stderr write");
    let abort = ll.find("call void @abort()").expect("abort");
    assert!(flush < write && write < abort, "flush, then report, then abort");
    let msg: String = b"trap: Trap.DivZero\n".iter().map(|b| format!("\\{b:02X}")).collect();
    assert!(ll.contains(&format!("@__iir_trap_msg.3 = linkonce_odr unnamed_addr constant [19 x i8] c\"{msg}\"")), "{ll}");
    assert!(!ll.contains("@__print_i64"), "write_i64 needs no harness runtime");
}

#[test]
fn trap_terminates_its_block_and_validates_its_kind() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("trap", None, vec![Operand::Str("Trap.User".into())], "void"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("ret", None, vec![v("z")], "i64"),
        ],
    );
    let ll = lower(&module_with(f));
    let call = ll.find("call void @__iir_trap(ptr @__iir_trap_msg.6, i64 16)").expect("trap call");
    let after = ll[call..].find("unreachable\n__after_trap").expect("unreachable, then a fresh block");
    assert!(ll[call + after..].contains("ret i64 0"));
    let bad = module_with(IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![IIRInstr::new("trap", None, vec![Operand::Str("Nope".into())], "void")],
    ));
    assert!(validate_for_llvm(&bad).iter().any(|e| e.contains("trap requires")), "{:?}", validate_for_llvm(&bad));
}

/// A `trap` that is the function's last instruction leaves no code after it,
/// so the fresh `__after_trapN:` block must be closed with `unreachable` —
/// an empty block with no terminator is invalid IR (security-review note on
/// LANG83 PR1b). Checked textually here and, when clang is present, by real
/// compilation in `trailing_trap_compiles_and_traps_on_real_clang`.
#[test]
fn trailing_trap_closes_its_after_block() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![IIRInstr::new("trap", None, vec![Operand::Str("Trap.User".into())], "void")],
    );
    let ll = lower(&module_with(f));
    let body = &ll[ll.find("define void @main").or_else(|| ll.find("@main(")).expect("main defined")..];
    let after = body.find("__after_trap").expect("after-trap block");
    let tail = &body[after..body.find("\n}\n").expect("function end")];
    assert!(tail.trim_end().ends_with("unreachable"), "after-trap block must be terminated:\n{tail}");
}

#[test]
fn trailing_trap_compiles_and_traps_on_real_clang() {
    let f = IIRFunction::new(
        "main",
        vec![],
        "void",
        vec![IIRInstr::new("trap", None, vec![Operand::Str("Trap.User".into())], "void")],
    );
    let Some(out) = run_on_clang(&module_with(f), "trailing_trap") else { return };
    assert!(!out.status.success(), "a trap exits non-zero");
    assert!(String::from_utf8_lossy(&out.stderr).contains("trap: Trap.User"));
}

/// Compile with real `clang` and run; `None` when clang is absent.
fn run_on_clang(module: &IIRModule, tag: &str) -> Option<std::process::Output> {
    use std::process::Command;
    if Command::new("clang").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("clang not available — skipping {tag}");
        return None;
    }
    let ll = lower_iir_to_llvm(module, &IIRLlvmConfig::default()).expect("lower");
    let dir = std::env::temp_dir().join(format!("lang83_llvm_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let ll_path = dir.join("prog.ll");
    let exe = dir.join("prog");
    std::fs::write(&ll_path, &ll).expect("write .ll");
    let built = Command::new("clang").arg("-x").arg("ir").arg(&ll_path).arg("-o").arg(&exe).output().expect("clang");
    assert!(built.status.success(), "clang failed:\n{}\n--- .ll ---\n{ll}", String::from_utf8_lossy(&built.stderr));
    let out = Command::new(&exe).output().expect("run exe");
    let _ = std::fs::remove_dir_all(&dir);
    Some(out)
}

#[test]
fn floor_ops_and_write_i64_run_on_real_clang() {
    let pairs = [(7, 2), (-7, 2), (7, -2), (-7, -2), (i64::MIN, 1)];
    let Some(out) = run_on_clang(&floor_program("i64_div_floor", &pairs), "div") else { return };
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3 -4 -4 3 -9223372036854775808 ");
    let mod_pairs = [(7, 2), (-7, 2), (7, -2), (-7, -2), (i64::MIN, -1)];
    let out = run_on_clang(&floor_program("i64_mod_floor", &mod_pairs), "mod").expect("clang present");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1 1 -1 -1 0 ");
}

/// The flush-before-trap proof: the first quotients are written (buffered —
/// stdout is a pipe here), then `MIN // -1` traps. The bytes must survive.
#[test]
fn trap_on_real_clang_flushes_stdout_then_names_its_kind() {
    let Some(out) = run_on_clang(&floor_program("i64_div_floor", &[(-7, 2), (i64::MIN, -1)]), "ovf") else { return };
    assert!(!out.status.success(), "a trap exits non-zero");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "-4 ", "output before the trap is flushed");
    assert!(String::from_utf8_lossy(&out.stderr).contains("trap: Trap.Overflow"));
    let out = run_on_clang(&floor_program("i64_mod_floor", &[(5, 3), (1, 0)]), "zero").expect("clang present");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "2 ");
    assert!(String::from_utf8_lossy(&out.stderr).contains("trap: Trap.DivZero"));
}

// ===========================================================================
// LANG83 PR4 — overflow-checked arithmetic
// ===========================================================================

/// `floor_program`, but for a checked op; `i64_neg_ovf` ignores `b`. The name
/// of the helper function stays `floor` (it is only a callee name).
fn checked_program(op: &str, pairs: &[(i64, i64)]) -> IIRModule {
    let mut module = floor_program("i64_div_floor", pairs);
    let srcs = if op == "i64_neg_ovf" { vec![v("a")] } else { vec![v("a"), v("b")] };
    module.functions[0].instructions[0] = IIRInstr::new(op, Some("q".into()), srcs, "i64");
    module
}

#[test]
fn checked_ops_call_the_overflow_intrinsic_and_branch_to_the_trap() {
    for (op, call) in [
        ("i64_add_ovf", "call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 %a, i64 %b)"),
        ("i64_sub_ovf", "call { i64, i1 } @llvm.ssub.with.overflow.i64(i64 %a, i64 %b)"),
        ("i64_mul_ovf", "call { i64, i1 } @llvm.smul.with.overflow.i64(i64 %a, i64 %b)"),
        ("i64_neg_ovf", "call { i64, i1 } @llvm.ssub.with.overflow.i64(i64 0, i64 %a)"),
    ] {
        let ll = lower(&checked_program(op, &[(1, 2)]));
        let at = ll.find(call).unwrap_or_else(|| panic!("{op}: {call}\n{ll}"));
        let flag = ll[at..].find("extractvalue { i64, i1 }").expect("flag extracted");
        let trap = ll[at..].find("call void @__iir_trap(ptr @__iir_trap_msg.5, i64 20)").expect("Trap.Overflow");
        let value = ll[at..].find("%q = extractvalue { i64, i1 }").expect("dest is the value half");
        assert!(flag < trap && trap < value, "{op}: the value is defined only after the trap branch:\n{ll}");
        let name = call.split('@').nth(1).unwrap().split('(').next().unwrap();
        assert_eq!(ll.matches(&format!("declare {{ i64, i1 }} @{name}(i64, i64)")).count(), 1, "{op}: declared once");
        // Only Trap.Overflow is possible.
        assert!(!ll.contains("@__iir_trap_msg.3"), "{op} never divides by zero");
    }
    assert!(validate_for_llvm(&checked_program("i64_mul_ovf", &[(1, 2)])).is_empty());
}

#[test]
fn checked_ops_run_on_real_clang_at_the_range_edges() {
    const MAX: i64 = i64::MAX;
    const MIN: i64 = i64::MIN;
    let Some(out) = run_on_clang(&checked_program("i64_add_ovf", &[(MAX - 1, 1), (MIN, MAX), (-5, 3)]), "add") else {
        return;
    };
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "9223372036854775807 -1 -2 ");
    let out = run_on_clang(&checked_program("i64_sub_ovf", &[(MIN + 1, 1), (-1, MAX)]), "sub").expect("clang");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "-9223372036854775808 -9223372036854775808 ");
    let out = run_on_clang(&checked_program("i64_mul_ovf", &[(-(1 << 32), 1 << 31), (3_037_000_499, 3_037_000_499)]), "mul")
        .expect("clang");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "-9223372036854775808 9223372030926249001 ");
    let out = run_on_clang(&checked_program("i64_neg_ovf", &[(MAX, 0), (0, 0)]), "neg").expect("clang");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "-9223372036854775807 0 ");
}

/// Print-then-trap for every checked op: the earlier result is flushed, the
/// overflowing call traps `Trap.Overflow`, and nothing after it prints.
#[test]
fn checked_ops_on_real_clang_flush_then_trap_overflow() {
    for (op, ok, bad, printed) in [
        ("i64_add_ovf", (2, 3), (i64::MAX, 1), "5 "),
        ("i64_sub_ovf", (2, 3), (i64::MIN, 1), "-1 "),
        ("i64_mul_ovf", (2, 3), (i64::MIN, -1), "6 "),
        ("i64_neg_ovf", (2, 0), (i64::MIN, 0), "-2 "),
    ] {
        let Some(out) = run_on_clang(&checked_program(op, &[ok, bad, ok]), op) else { return };
        assert!(!out.status.success(), "{op}: a trap exits non-zero");
        assert_eq!(String::from_utf8_lossy(&out.stdout), printed, "{op}: output before the trap is flushed");
        assert!(String::from_utf8_lossy(&out.stderr).contains("trap: Trap.Overflow"), "{op}");
    }
}

// ===========================================================================
// LANG83 PR6a / PR7e — float output is the compiler's, not the backend's
// ===========================================================================

/// `main` writes each value with `builtin`, a space after each, and also uses
/// `putchar` itself — so the module needs `@putchar` for two reasons and must
/// still declare it exactly once.
fn float_program(builtin: &str, values: &[f64]) -> IIRModule {
    let mut body = vec![IIRInstr::new("const", Some("sp".into()), vec![Operand::Int(32)], "i64")];
    for (i, x) in values.iter().enumerate() {
        let name = format!("x{i}");
        body.push(IIRInstr::new("const", Some(name.clone()), vec![Operand::Float(*x)], "f64"));
        body.push(IIRInstr::new("call_builtin", None, vec![v(builtin), v(&name)], "void"));
        body.push(IIRInstr::new("call_builtin", None, vec![v("putchar"), v("sp")], "void"));
    }
    body.push(IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"));
    body.push(IIRInstr::new("ret", None, vec![v("z")], "i64"));
    IIRModule {
        name: "floats".into(),
        functions: vec![IIRFunction::new("main", vec![], "i64", body)],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

/// LANG83 PR7e: PR6a's `write_f64_py` / `write_f64_js` (the module-local
/// `@__iir_write_f64`) are gone. A module that still calls one is refused
/// at lowering, never compiled into a call nothing defines. (The layout
/// moved into the compilers' own helpers; `lang-aot`'s `op_conformance`
/// runs them over the PR6a table on this column.)
#[test]
fn retired_float_writers_are_refused() {
    for name in ["write_f64_py", "write_f64_js"] {
        let err = lower_iir_to_llvm(&float_program(name, &[1.5]), &IIRLlvmConfig::default())
            .expect_err(name);
        assert!(format!("{err:?}").contains(name), "{name}: {err:?}");
    }
}

// ===========================================================================
// LANG83 PR7b — f64_class / f64_digits / f64_exp10
// ===========================================================================

/// `main` writes `f64_class`, `f64_digits` and `f64_exp10` of each value with
/// `write_i64`, a space after each (and, when `with_putchar` is false, no
/// separator at all, so the module uses no `putchar`).
fn digit_program(values: &[f64], with_putchar: bool) -> IIRModule {
    let mut m = float_program("write_i64", &[]);
    let ret = m.functions[0].instructions.split_off(1);
    let body = &mut m.functions[0].instructions;
    for (i, x) in values.iter().enumerate() {
        let c = format!("c{i}");
        body.push(IIRInstr::new("const", Some(c.clone()), vec![Operand::Float(*x)], "f64"));
        for op in ["f64_class", "f64_digits", "f64_exp10"] {
            let r = format!("{op}{i}");
            body.push(IIRInstr::new(op, Some(r.clone()), vec![v(&c)], "i64"));
            body.push(IIRInstr::new("call_builtin", None, vec![v("write_i64"), v(&r)], "void"));
            if with_putchar {
                body.push(IIRInstr::new("call_builtin", None, vec![v("putchar"), v("sp")], "void"));
            }
        }
    }
    body.extend(ret);
    m
}

#[test]
fn digit_ops_emit_the_core_and_wrappers_but_not_the_writer() {
    let ll = lower(&digit_program(&[1.5], false));
    // f64_class: reinterpret, mask the sign, three unsigned compares summed.
    assert!(ll.contains("bitcast double 0x3FF8000000000000 to i64"), "{ll}");
    assert!(ll.contains("and i64 %__clsbits"), "{ll}");
    for cmp in ["icmp ne i64 %__clsmag", "icmp uge i64 %__clsmag", "icmp ugt i64 %__clsmag"] {
        assert!(ll.contains(cmp), "missing `{cmp}`:\n{ll}");
    }
    assert!(ll.contains("= call i64 @__iir_f64_shortest_digits(double 0x3FF8000000000000)"), "{ll}");
    assert!(ll.contains("= call i64 @__iir_f64_shortest_exp10(double 0x3FF8000000000000)"), "{ll}");
    assert_eq!(ll.matches("define internal i32 @__iir_f64_digits(").count(), 1);
    assert_eq!(ll.matches("define internal i64 @__iir_f64_shortest_digits(").count(), 1);
    // No layout code, and nothing that writes a byte: the digits are pure.
    assert!(!ll.contains("@__iir_write_f64") && !ll.contains("@putchar"), "{ll}");
    // Self-contained: no harness runtime and no libc formatter.
    assert!(!ll.contains("@__twig_") && !ll.contains("@snprintf"), "{ll}");
    // With separators, `putchar` is declared once, and there is still one core.
    let ll = lower(&digit_program(&[1.5, 2.5], true));
    assert_eq!(ll.matches("define internal i32 @__iir_f64_digits(").count(), 1, "{ll}");
    assert_eq!(ll.matches("declare i32 @putchar(i32)").count(), 1);
    assert!(validate_for_llvm(&digit_program(&[1.5], true)).is_empty());
    // A module that asks for no digits carries none of it.
    assert!(!lower(&floor_program("i64_div_floor", &[(7, 2)])).contains("__iir_f64_digits"));
    // The reserved namespace is refused for the digit ops too.
    let mut clash = digit_program(&[1.0], false);
    clash.functions.push(IIRFunction::new("__iir_f64_shortest_digits", vec![], "void", vec![IIRInstr::new("ret_void", None, vec![], "void")]));
    assert!(lower_iir_to_llvm(&clash, &IIRLlvmConfig::default()).is_err());
}

#[test]
fn digit_ops_match_python_repr_on_real_clang() {
    // (value, class, digits, exp10) — the digits are host python3's repr.
    let rows: &[(f64, &str)] = &[
        (1.5, "1 15 0"),
        (-1.5, "1 15 0"),
        (100.0, "1 1 2"),
        (0.1, "1 1 -1"),
        (123.456, "1 123456 2"),
        (1e21, "1 1 21"),
        (1e-7, "1 1 -7"),
        (5e-324, "1 5 -324"),
        (2.2250738585072014e-308, "1 22250738585072014 -308"),
        (1.7976931348623157e308, "1 17976931348623157 308"),
        (2.9802322387695312e-08, "1 29802322387695312 -8"),
        (1072012167405248.2, "1 10720121674052482 15"),
        (0.0, "0 0 0"),
        (-0.0, "0 0 0"),
        (f64::INFINITY, "2 0 0"),
        (f64::NEG_INFINITY, "2 0 0"),
        (f64::NAN, "3 0 0"),
    ];
    let values: Vec<f64> = rows.iter().map(|(x, _)| *x).collect();
    let Some(out) = run_on_clang(&digit_program(&values, true), "f64_digits") else { return };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let want: String = rows.iter().map(|(_, w)| format!("{w} ")).collect();
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
}

// ===========================================================================
// LANG83 PR6c — non-trapping IEEE f64 arithmetic and f64_signbit
// ===========================================================================

/// `main` runs each `(op, operands)` on float constants and writes the
/// result's `f64_class`, `f64_digits`, `f64_exp10` and `f64_signbit` with
/// `write_i64`, a space after each. Those four identify every value (PR6a
/// observed it through `write_f64_js`, removed in PR7e).
fn ieee_program(cases: &[(&str, &[f64])]) -> IIRModule {
    let mut m = float_program("write_i64", &[]);
    let ret = m.functions[0].instructions.split_off(1);
    let body = &mut m.functions[0].instructions;
    for (i, (op, xs)) in cases.iter().enumerate() {
        let mut srcs = vec![];
        for (k, x) in xs.iter().enumerate() {
            let name = format!("c{i}_{k}");
            body.push(IIRInstr::new("const", Some(name.clone()), vec![Operand::Float(*x)], "f64"));
            srcs.push(v(&name));
        }
        let (r, s) = (format!("r{i}"), format!("s{i}"));
        body.push(IIRInstr::new(*op, Some(r.clone()), srcs, "f64"));
        for query in ["f64_class", "f64_digits", "f64_exp10"] {
            let q = format!("{query}{i}");
            body.push(IIRInstr::new(query, Some(q.clone()), vec![v(&r)], "i64"));
            body.push(IIRInstr::new("call_builtin", None, vec![v("write_i64"), v(&q)], "void"));
            body.push(IIRInstr::new("call_builtin", None, vec![v("putchar"), v("sp")], "void"));
        }
        body.push(IIRInstr::new("f64_signbit", Some(s.clone()), vec![v(&r)], "i64"));
        body.push(IIRInstr::new("call_builtin", None, vec![v("write_i64"), v(&s)], "void"));
        body.push(IIRInstr::new("call_builtin", None, vec![v("putchar"), v("sp")], "void"));
    }
    body.extend(ret);
    m
}

#[test]
fn ieee_ops_lower_to_plain_llvm_float_instructions() {
    let ll = lower(&ieee_program(&[
        ("f64_add", &[1.0, 2.0]),
        ("f64_sub", &[1.0, 2.0]),
        ("f64_mul", &[1.0, 2.0]),
        ("f64_div", &[1.0, 0.0]),
        ("f64_neg", &[0.0]),
    ]));
    // Float constants are inlined as exact hexadecimal doubles.
    for line in [
        "%r0 = fadd double 0x3FF0000000000000, 0x4000000000000000",
        "%r1 = fsub double",
        "%r2 = fmul double",
        "%r3 = fdiv double 0x3FF0000000000000, 0x0000000000000000",
        "%r4 = fneg double 0x0000000000000000",
    ] {
        assert!(ll.contains(line), "missing `{line}`:\n{ll}");
    }
    // The sign bit: reinterpret, then a LOGICAL shift (0 or 1, never -1).
    assert!(ll.contains("bitcast double %r0 to i64"), "{ll}");
    assert!(ll.contains("%s0 = lshr i64 %__sgnbits"), "{ll}");
    // Nothing traps: no trap call, no fast-math flags.
    assert!(!ll.contains("@__iir_trap(") && !ll.contains("@llvm.trap"), "{ll}");
    for flag in [" nnan ", " ninf ", " nsz ", " fast "] {
        assert!(!ll.contains(flag), "fast-math flag {flag:?} would break the IEEE contract");
    }
    assert!(validate_for_llvm(&ieee_program(&[("f64_neg", &[1.0])])).is_empty());
}

#[test]
fn ieee_ops_follow_the_edge_table_on_real_clang() {
    let inf = f64::INFINITY;
    let program = ieee_program(&[
        ("f64_div", &[1.0, 0.0]),
        ("f64_div", &[-1.0, 0.0]),
        ("f64_div", &[0.0, 0.0]),
        ("f64_mul", &[-1.0, 0.0]),
        ("f64_mul", &[1e308, 10.0]),
        ("f64_add", &[0.1, 0.2]),
        ("f64_sub", &[-0.0, 0.0]),
        ("f64_sub", &[inf, inf]),
        ("f64_neg", &[0.0]),
        ("f64_neg", &[-inf]),
    ]);
    let Some(out) = run_on_clang(&program, "ieee") else { return };
    assert!(out.status.success(), "nothing traps: {}", String::from_utf8_lossy(&out.stderr));
    // Each row is `class digits exp10 signbit`: class 2 is ±Infinity, 3 NaN,
    // 0 a zero (whose sign the signbit tells). A NaN's sign bit is
    // unspecified, so it is checked only for being 0 or 1.
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let words: Vec<&str> = text.split_whitespace().collect();
    let want = [
        "2", "0", "0", "0", // 1/0 = Infinity
        "2", "0", "0", "1", // -1/0 = -Infinity
        "3", "0", "0", "?", // 0/0 = NaN
        "0", "0", "0", "1", // -1 × 0 = -0
        "2", "0", "0", "0", // 1e308 × 10 = Infinity
        "1", "30000000000000004", "-1", "0", // 0.1 + 0.2
        "0", "0", "0", "1", // -0 - 0 = -0
        "3", "0", "0", "?", // Infinity - Infinity = NaN
        "0", "0", "0", "1", // -(0) = -0
        "2", "0", "0", "0", // -(-Infinity) = Infinity
    ];
    assert_eq!(words.len(), want.len(), "{text}");
    for (got, want) in words.iter().zip(want) {
        if want == "?" {
            assert!(*got == "0" || *got == "1", "{text}");
        } else {
            assert_eq!(*got, want, "{text}");
        }
    }
}

/// #18416: in a module with an entry point, only the entry keeps external
/// linkage; every other function is `internal`, so a program function named
/// `abort` / `malloc` / … cannot replace the libc function the linked C
/// runtime calls. A module without an entry point is a library and keeps
/// every function external.
#[test]
fn only_the_entry_point_has_external_linkage() {
    let ret_param = |name: &str| {
        IIRFunction::new(
            name,
            vec![("x".into(), "i64".into())],
            "i64",
            vec![IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64")],
        )
    };
    let main = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("k".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("call", Some("r".into()), vec![Operand::Var("abort".into()), Operand::Var("k".into())], "i64"),
            IIRInstr::new("call", Some("s".into()), vec![Operand::Var("malloc".into()), Operand::Var("r".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "i64"),
        ],
    );
    let module = |entry: Option<&str>| IIRModule {
        name: "t".into(),
        functions: vec![ret_param("abort"), ret_param("malloc"), main.clone()],
        entry_point: entry.map(str::to_string),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };

    let ll = lower(&module(Some("main")));
    assert!(ll.contains("define i64 @main()"), "the entry stays external:\n{ll}");
    assert!(ll.contains("define internal i64 @abort(i64 %x)"), "abort must be internal:\n{ll}");
    assert!(ll.contains("define internal i64 @malloc(i64 %x)"), "malloc must be internal:\n{ll}");
    // Calls inside the module still reach the program's own functions.
    assert!(ll.contains("call i64 @abort(i64"), "{ll}");

    let lib = lower(&module(None));
    assert!(!lib.contains("define internal"), "a library module keeps external linkage:\n{lib}");
}

/// #18800 security review, the WASM fail-open's reproducer on LLVM:
/// `d = str_const "x" [bool]`, then `d = a ++ a` past a ceiling of 8, then
/// `str_len d`. The concat must be the run-time call (which traps), and the
/// length must be read from `d`'s header at run time, never folded from the
/// stale "x" (1) or from the 16-byte join. (LLVM's validator already refuses a
/// `str_const` whose hint is not `"str"`, so only that spelling reaches the
/// lowering; the others are pinned as refusals.)
#[test]
fn a_rewritten_string_variable_never_reads_its_stale_literal() {
    for hint in ["bool", "void", "str"] {
        let mut m = module_with(IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("str_const", Some("d".into()), vec![Operand::Str("x".into())], hint),
            IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("abcdefgh".into())], "str"),
            IIRInstr::new("str_concat", Some("d".into()), vec![Operand::Var("a".into()), Operand::Var("a".into())], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("d".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ]));
        m.str_max_bytes = Some(8);
        if hint != "str" {
            assert!(matches!(lower_iir_to_llvm(&m, &IIRLlvmConfig::default()), Err(IIRLlvmError::ValidationFailed(_))));
            continue;
        }
        let ll = lower(&m);
        assert!(ll.contains("call i64 @__twig_str_concat("), "{hint}: the concat is a run-time call:\n{ll}");
        assert!(!ll.contains("ret i64 1\n") && !ll.contains("ret i64 16\n"), "{hint}: a folded length:\n{ll}");
    }
}

// ===========================================================================
// bool values at function / global boundaries (#21478)
// ===========================================================================
//
// A comparison keeps two shapes in this backend: a word-width `i64` 0/1 (the
// `zext`) and its `i1` twin.  A `bool` return, `bool` parameter or `bool`
// global is an `i1`, so each boundary must be handed the twin, never the
// `i64` — clang says "value doesn't match function result type 'i1'" otherwise.

fn two_fn_module(callee: IIRFunction, main: IIRFunction) -> IIRModule {
    IIRModule {
        name: "test".into(),
        functions: vec![callee, main],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

fn gt_returning_bool() -> IIRFunction {
    IIRFunction::new(
        "gt",
        vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
        "bool",
        vec![
            // `type_hint` of a comparison names its operands (i64), as Nib emits it.
            IIRInstr::new("cmp_gt", Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "bool"),
        ],
    )
}

#[test]
fn bool_return_of_a_comparison_returns_the_i1_form() {
    let ll = lower(&module_with(gt_returning_bool()));
    assert!(ll.contains("define i1 @gt(i64 %a, i64 %b)"), "{ll}");
    assert!(ll.contains("ret i1 %c.i1"), "ret must use the i1 twin:\n{ll}");
    assert!(!ll.contains("ret i1 %c\n"), "ret i1 of the i64 zext is invalid IR:\n{ll}");
}

#[test]
fn bool_return_of_a_plain_i64_value_is_compared_against_zero() {
    let f = IIRFunction::new("f", vec![("x".into(), "i64".into())], "bool", vec![
        IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "bool"),
    ]);
    let ll = lower(&module_with(f));
    assert!(ll.contains("icmp ne i64 %x, 0"), "{ll}");
    assert!(ll.contains("ret i1 %__tobool"), "{ll}");
}

#[test]
fn bool_parameter_receives_the_i1_form_of_a_comparison_argument() {
    let callee = IIRFunction::new("pick", vec![("b".into(), "bool".into())], "i64", vec![
        IIRInstr::new("jmp_if_false", None,
            vec![Operand::Var("b".into()), Operand::Var("no".into())], "bool"),
        IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("one".into())], "i64"),
        IIRInstr::new("label", None, vec![Operand::Var("no".into())], "void"),
        IIRInstr::new("const", Some("zero".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("zero".into())], "i64"),
    ]);
    let main = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(200)], "i64"),
        IIRInstr::new("const", Some("y".into()), vec![Operand::Int(100)], "i64"),
        IIRInstr::new("cmp_gt", Some("c".into()),
            vec![Operand::Var("x".into()), Operand::Var("y".into())], "i64"),
        IIRInstr::new("call", Some("r".into()),
            vec![Operand::Var("pick".into()), Operand::Var("c".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    let ll = lower(&two_fn_module(callee, main));
    assert!(ll.contains("define internal i64 @pick(i1 %b)"), "{ll}");
    assert!(ll.contains("call i64 @pick(i1 %c.i1)"), "argument must be the i1 twin:\n{ll}");
}

#[test]
fn bool_global_is_loaded_and_stored_as_i1() {
    let main = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("const", Some("y".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("cmp_lt", Some("c".into()),
            vec![Operand::Var("x".into()), Operand::Var("y".into())], "i64"),
        IIRInstr::new("global_store", None,
            vec![Operand::Str("f".into()), Operand::Var("c".into())], "bool"),
        IIRInstr::new("global_load", Some("g".into()), vec![Operand::Str("f".into())], "bool"),
        IIRInstr::new("jmp_if_false", None,
            vec![Operand::Var("g".into()), Operand::Var("no".into())], "void"),
        IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("one".into())], "i64"),
        IIRInstr::new("label", None, vec![Operand::Var("no".into())], "void"),
        IIRInstr::new("const", Some("zero".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("zero".into())], "i64"),
    ]);
    let ll = lower(&module_with(main));
    assert!(ll.contains("store i1 %c.i1, ptr @__twig_global_0"), "store the i1 twin:\n{ll}");
    assert!(ll.contains("%g = load i1, ptr @__twig_global_0"), "{ll}");
    assert!(ll.contains("br i1 %g,"), "branch on the loaded bit directly:\n{ll}");
    assert!(!ll.contains("icmp ne i64 %g"), "an i1 must not be compared as i64:\n{ll}");
}

#[test]
fn word_width_mov_of_a_bool_call_result_widens_the_i1() {
    // `r = mov big(x)` as a short-circuit `&&` emits it: the destination is
    // word-width, the source a bare `i1` call result.
    let main = IIRFunction::new("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(200)], "i64"),
        IIRInstr::new("call", Some("b".into()), vec![Operand::Var("gt".into()), Operand::Var("x".into()), Operand::Var("x".into())], "bool"),
        IIRInstr::new("mov", Some("r".into()), vec![Operand::Var("b".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    let ll = lower(&two_fn_module(gt_returning_bool(), main));
    assert!(ll.contains("zext i1 %b to i64"), "{ll}");
    assert!(ll.contains("ret i64 %__bwide"), "{ll}");
}

// ===========================================================================
// The C entry `main` extends a narrow result to a C `int` exit status
// ===========================================================================
//
// The C start-up code reads all 32 bits of `main`'s result as the exit status.
// x86-64 does not make a callee extend an `i1`/`i8`/`i16` result, so
// `ret i1 true` is `movb $1, %al` and Windows reported an exit status of
// 1827912449 for `fn main() -> bool { return true; }` (Linux keeps only the
// low 8 bits, so it passed there by luck). A `zeroext` return attribute is not
// enough: off Darwin LLVM widens such a result only to 8 bits. So the body is
// emitted as an internal `@__iir_c_entry_main` and the exported `main` is an
// `i32` wrapper that widens the result in IR.

/// `main` returning `ret_type`, with the constant `value` as its result.
fn narrow_main(name: &str, ret_type: &str, value: Operand) -> IIRFunction {
    IIRFunction::new(
        name,
        vec![],
        ret_type,
        vec![
            IIRInstr::new("const", Some("v".into()), vec![value], ret_type),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], ret_type),
        ],
    )
}

/// The wrapper `define i32 @main()` that calls the body and widens with `ext`.
fn wrapper(ret_ty: &str, ext: &str) -> String {
    format!(
        "define i32 @main() {{\n  %.cmain.r = call {ret_ty} @__iir_c_entry_main()\n  %.cmain.w = {ext} {ret_ty} %.cmain.r to i32\n  ret i32 %.cmain.w\n}}\n"
    )
}

#[test]
fn c_entry_main_zero_extends_a_bool_or_unsigned_result() {
    for (ty, value, llvm) in [
        ("bool", Operand::Bool(true), "i1"),
        ("u8", Operand::Int(200), "i8"),
        ("u4", Operand::Int(9), "i8"),
        ("u16", Operand::Int(60000), "i16"),
    ] {
        let ll = lower(&module_with(narrow_main("main", ty, value)));
        let body = format!("define internal {llvm} @__iir_c_entry_main()");
        assert!(ll.contains(&body), "{ty}: expected `{body}` in:\n{ll}");
        assert!(ll.contains(&wrapper(llvm, "zext")), "{ty}: expected the zext wrapper in:\n{ll}");
        assert!(!ll.contains(&format!("define {llvm} @main(")), "{ty}: no narrow exported main:\n{ll}");
        assert!(!ll.contains("zeroext") && !ll.contains("signext"), "{ty}: no return attribute:\n{ll}");
    }
}

#[test]
fn c_entry_main_sign_extends_a_signed_narrow_result() {
    for (ty, llvm) in [("i8", "i8"), ("i16", "i16")] {
        let ll = lower(&module_with(narrow_main("main", ty, Operand::Int(-3))));
        assert!(ll.contains(&format!("define internal {llvm} @__iir_c_entry_main()")), "{ty}:\n{ll}");
        assert!(ll.contains(&wrapper(llvm, "sext")), "{ty}: expected the sext wrapper in:\n{ll}");
    }
}

#[test]
fn c_entry_main_of_c_int_width_or_wider_is_not_wrapped() {
    for (ty, want) in [("i32", "define i32 @main()"), ("u32", "define i32 @main()"), ("i64", "define i64 @main()")] {
        let ll = lower(&module_with(narrow_main("main", ty, Operand::Int(7))));
        assert!(ll.contains(want), "{ty}: expected `{want}` in:\n{ll}");
        assert!(!ll.contains("__iir_c_entry_main"), "{ty}: no wrapper:\n{ll}");
    }
}

/// A call to `main` from inside the program goes to the body, so it still sees
/// the narrow value (and the IR stays well typed).
#[test]
fn a_call_to_a_wrapped_main_targets_the_body() {
    let caller = IIRFunction::new(
        "helper",
        vec![],
        "bool",
        vec![
            IIRInstr::new("call", Some("x".into()), vec![Operand::Var("main".into())], "bool"),
            IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "bool"),
        ],
    );
    let module = IIRModule {
        name: "test".into(),
        functions: vec![narrow_main("main", "bool", Operand::Bool(true)), caller],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("call i1 @__iir_c_entry_main()"), "helper calls the body:\n{ll}");
    assert!(!ll.contains("call i1 @main("), "nothing calls the i32 wrapper as i1:\n{ll}");
}

/// The bug this guards against is in the generated machine code, so check it
/// there: compiled for Windows, the exported `main` must widen to all of `eax`.
/// Skipped if `llc` is absent.
#[test]
fn wrapped_main_widens_eax_in_windows_machine_code() {
    use std::process::Command;
    if Command::new("llc").arg("--version").output().map(|o| !o.status.success()).unwrap_or(true) {
        eprintln!("llc not available — skipping wrapped_main_widens_eax_in_windows_machine_code");
        return;
    }
    // A fresh directory of our own: `create_dir` refuses one that already
    // exists (or a planted symlink), and the guard removes it even if an
    // assertion below fails.
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("iir-llvm-cmain-{}-{nanos}", std::process::id()));
    std::fs::create_dir(&dir).expect("create a fresh temp dir");
    let _cleanup = Cleanup(dir.clone());
    for (ty, value, want) in [
        ("bool", Operand::Bool(true), "movzbl"),
        ("u16", Operand::Int(60000), "movzwl"),
        ("i8", Operand::Int(-3), "movsbl"),
    ] {
        let cfg = IIRLlvmConfig { target_triple: "x86_64-pc-windows-msvc".into(), ..IIRLlvmConfig::default() };
        let ll = lower_iir_to_llvm(&module_with(narrow_main("main", ty, value)), &cfg).expect("lower");
        let ll_path = dir.join(format!("{ty}.ll"));
        std::fs::write(&ll_path, &ll).expect("write .ll");
        let out = Command::new("llc").arg("-O0").arg("-o").arg("-").arg(&ll_path).output().expect("run llc");
        assert!(out.status.success(), "llc failed for {ty}:\n{}\n{ll}", String::from_utf8_lossy(&out.stderr));
        let asm = String::from_utf8_lossy(&out.stdout);
        let main_asm = asm.split("\nmain:").nth(1).unwrap_or_else(|| panic!("{ty}: no `main:` in\n{asm}"));
        let main_asm = main_asm.split("retq").next().unwrap_or("");
        assert!(main_asm.contains(want), "{ty}: expected `{want}` in exported main:\n{main_asm}");
    }
}

/// Only the C entry is wrapped: an entry under another name is not what the
/// C start-up code calls, a non-entry `main` is internal, and a library (no
/// entry point) keeps its declared ABI.
#[test]
fn only_the_c_entry_main_is_wrapped() {
    let ll = lower(&module_with(narrow_main("answer", "bool", Operand::Bool(true))));
    assert!(ll.contains("define i1 @answer()"), "a non-`main` entry is unchanged:\n{ll}");

    let module = IIRModule {
        name: "test".into(),
        functions: vec![narrow_main("main", "bool", Operand::Bool(true)), narrow_main("f", "i64", Operand::Int(1))],
        entry_point: Some("f".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let ll = lower(&module);
    assert!(ll.contains("define internal i1 @main()"), "a non-entry `main` is unchanged:\n{ll}");

    let mut library = module_with(narrow_main("main", "u8", Operand::Int(1)));
    library.entry_point = None;
    let ll = lower(&library);
    assert!(ll.contains("define i8 @main()"), "a library keeps its declared ABI:\n{ll}");
}

/// #22993: the count above which `alloc_array` refuses to multiply is exactly
/// `(i64::MAX - 8) / elem_size`, compared with `ugt` so that the threshold
/// itself still allocates. The numbers are spelled out so that an off-by-one in
/// the formula or the predicate is caught.
#[test]
fn alloc_array_heap_limit_threshold_is_exact() {
    for (elem, largest) in [
        ("i64", 1_152_921_504_606_846_974_i64),
        ("i32", 2_305_843_009_213_693_949),
        ("u8", 9_223_372_036_854_775_799),
    ] {
        let ty = format!("array<{elem}>");
        let ll = lower(&module_with(IIRFunction::new(
            "main",
            vec![("n".into(), "i64".into())],
            "i64",
            vec![
                IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("n".into())], &ty),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        )));
        let compare = ll.lines().find(|l| l.contains("icmp ugt i64")).expect("threshold compare");
        assert!(compare.ends_with(&format!(", {largest}")), "{elem}: {compare}");
    }
}
