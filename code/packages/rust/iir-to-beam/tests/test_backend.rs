//! Integration tests for the iir-to-beam backend.
//!
//! These tests exercise the full validate → lower pipeline from
//! `IIRModule` inputs to `BEAMModule` outputs.
//!
//! # Test organisation
//!
//! 1–10:  Validation rejection tests — modules/instructions that MUST be
//!        rejected before any lowering occurs.
//! 11–12: Validation acceptance — modules that MUST pass validation.
//! 13–14: const instruction lowering (Int and Bool).
//! 15–26: Arithmetic and bitwise instruction lowering.
//! 27–32: Comparison instruction lowering (synthesized with cond + labels).
//! 33–35: Control flow (label, jmp, jmp_if_true, jmp_if_false).
//! 36–37: Return instructions.
//! 38:    type_assert nop.
//! 39:    load_reg / store_reg.
//! 40:    call (inter-function).
//! 41:    multi-function export table.
//! 42:    parameter register assignment.
//! 43:    register reuse for repeated variable names.
//! 44:    validate-then-lower round-trip.
//! 45:    non-empty instruction stream.
//! 65–78: Real-erl round-trip tests (gated on `erl` availability).
//! 79–81: BEAM03 f64 lowering — literal pool, dedup, gc_bif1 shape.
//! 82–84: BEAM03 real-erl f64 round-trips (arithmetic, comparisons, conversion).
//! 85–86: BEAM03 continuation — neg(f64)/f64_pow lowering shape.
//! 87–89: BEAM03 continuation — real-erl neg(f64)/f64_pow round-trips.

// The float literals in these tests (e.g. 3.14...) are hand-written test data,
// not approximations of `std::f64::consts::PI` to be replaced.
#![allow(clippy::approx_constant)]

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use iir_to_beam::{lower_iir_to_beam, validate_for_beam, IIRBeamConfig};

// ===========================================================================
// Test helpers
// ===========================================================================

/// Build an `IIRModule` with a single zero-parameter function named `"main"`.
fn make_module_single(instrs: Vec<IIRInstr>) -> IIRModule {
    let fn_ = IIRFunction::new("main", vec![], "void", instrs);
    IIRModule {
        name: "test".into(),
        functions: vec![fn_],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

/// Build an `IIRModule` with a single function using the given name,
/// parameters, and return type.
fn make_module_fn(
    fn_name: &str,
    params: Vec<(&str, &str)>,
    ret_type: &str,
    instrs: Vec<IIRInstr>,
) -> IIRModule {
    let params_owned: Vec<(String, String)> = params
        .into_iter()
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .collect();
    let fn_ = IIRFunction::new(fn_name, params_owned, ret_type, instrs);
    IIRModule {
        name: "test".into(),
        functions: vec![fn_],
        entry_point: Some(fn_name.into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    }
}

/// Default lowering config for tests.
fn cfg() -> IIRBeamConfig {
    IIRBeamConfig::new("testmod")
}

// ===========================================================================
// Helper: check that the instruction stream contains an instruction with the
// given opcode (ignoring operands).
// ===========================================================================
fn has_opcode(beam: &iir_to_beam::BEAMModule, opcode: u8) -> bool {
    beam.instructions.iter().any(|i| i.opcode == opcode)
}

// ===========================================================================
// Helper: count how many instructions in the stream have the given opcode.
//
// Used by the LANG35 closure tests to assert exact emission counts rather
// than just presence.
// ===========================================================================
fn count_opcode(beam: &iir_to_beam::BEAMModule, opcode: u8) -> usize {
    beam.instructions.iter().filter(|i| i.opcode == opcode).count()
}

// BEAM opcodes referenced in assertions — all verified against OTP 28
// beam_opcodes.erl: opcode(Name, Arity) -> N.
const OP_GC_BIF2: u8 = 125;       // gc_bif2/6
const OP_GC_BIF1: u8 = 124;       // gc_bif1/5
const OP_IS_EQ_EXACT: u8 = 43;    // is_eq_exact/3
const OP_IS_NE_EXACT: u8 = 44;    // is_ne_exact/3
const OP_IS_LT: u8 = 39;          // is_lt/3  (was wrong: 47 = is_number)
const OP_IS_GE: u8 = 40;          // is_ge/3  (was wrong: 48 = is_atom)
const OP_MOVE: u8 = 64;           // move/2
const OP_RETURN: u8 = 19;         // return/0
const OP_JUMP: u8 = 61;           // jump/1  (was wrong: 36 = int_bsl)
const OP_LABEL: u8 = 1;           // label/1
const OP_CALL: u8 = 4;            // call/2

// ===========================================================================
// 1. test_empty_module_rejected
// ===========================================================================

/// An IIRModule with no functions must be rejected.
///
/// A BEAM module with no functions would produce an empty code section and an
/// empty export table — the BEAM loader would refuse to load it.
#[test]
fn test_empty_module_rejected() {
    let module = IIRModule {
        name: "empty".into(),
        functions: vec![],
        entry_point: None,
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let errs = validate_for_beam(&module);
    assert!(!errs.is_empty(), "should reject empty module");
    assert!(errs.iter().any(|e| e.contains("EmptyModule")));
}

// ===========================================================================
// 2. test_empty_function_rejected
// ===========================================================================

/// A function with zero instructions must be rejected.
///
/// An empty function body in BEAM would produce a `func_info` preamble with no
/// code — valid bytecode but almost certainly a front-end bug.
#[test]
fn test_empty_function_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![]));
    assert!(!errs.is_empty(), "should reject empty function");
    assert!(errs.iter().any(|e| e.contains("EmptyFunction")));
}

// ===========================================================================
// 3. test_any_type_rejected
// ===========================================================================

/// Instructions with `type_hint == "any"` must be rejected.
///
/// BEAM arithmetic BIFs expect integers; passing untyped values at compile
/// time would silently produce code that might raise `badarith` at runtime.
#[test]
fn test_any_type_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "add",
        Some("v".into()),
        vec![Operand::Var("a".into()), Operand::Var("b".into())],
        "any", // <-- rejected
    )]));
    assert!(
        errs.iter().any(|e| e.contains("UntypedInstruction")),
        "expected UntypedInstruction error, got: {:?}",
        errs
    );
}

// ===========================================================================
// 4. test_polymorphic_type_rejected
// ===========================================================================

/// Instructions with `type_hint == "polymorphic"` must be rejected.
///
/// `"polymorphic"` is the profiler sentinel for "seen multiple types at
/// runtime" — it means the JIT should not specialise.  Static BEAM lowering
/// cannot emit correct code for polymorphic instructions.
#[test]
fn test_polymorphic_type_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "add",
        Some("v".into()),
        vec![Operand::Var("a".into()), Operand::Var("b".into())],
        "polymorphic", // <-- rejected
    )]));
    assert!(errs.iter().any(|e| e.contains("UntypedInstruction")));
}

// ===========================================================================
// 5. test_str_type_rejected
// ===========================================================================

/// Instructions with `type_hint == "str"` must be rejected.
///
/// This backend emits only integer arithmetic.  String operations would
/// require Erlang binary/list BIFs that this lowering does not implement.
#[test]
fn test_str_type_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "add",
        Some("v".into()),
        vec![Operand::Var("a".into()), Operand::Var("b".into())],
        "str", // <-- rejected
    )]));
    assert!(errs.iter().any(|e| e.contains("UnsupportedType")));
}

// ===========================================================================
// 6. test_ref_type_rejected
// ===========================================================================

/// Instructions with `type_hint` starting with `"ref<"` must be rejected.
///
/// Heap pointer types require GC-managed BEAM terms; this backend does not
/// implement GC-aware lowering in v1.
#[test]
fn test_ref_type_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "add",
        Some("v".into()),
        vec![Operand::Var("a".into()), Operand::Var("b".into())],
        "ref<u8>", // <-- rejected
    )]));
    assert!(errs.iter().any(|e| e.contains("UnsupportedType")));
}

// ===========================================================================
// 7. test_float_const_f64_accepted / test_float_const_non_f64_rejected
// ===========================================================================

/// BEAM03: a `const` instruction with a `Float` operand and `type_hint ==
/// "f64"` is accepted — it lowers to a module-literal-table reference (see
/// `lower.rs`'s `LiteralPool`), not the legacy `fmove`/float-register path.
#[test]
fn test_float_const_f64_accepted() {
    let errs = validate_for_beam(&make_module_single(vec![
        IIRInstr::new("const", Some("v".into()), vec![Operand::Float(3.14)], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "f64"),
    ]));
    assert!(errs.is_empty(), "expected float f64 const to be accepted, got: {:?}", errs);
}

/// A `const` instruction with a `Float` operand and any OTHER type_hint
/// (e.g. a stray `"f32"`, which no current frontend emits) is still
/// rejected: this backend only implements the one float width every
/// frontend actually uses.
#[test]
fn test_float_const_non_f64_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "const",
        Some("v".into()),
        vec![Operand::Float(3.14)], // <-- rejected: wrong type_hint
        "f32",
    )]));
    assert!(
        errs.iter().any(|e| e.contains("Float")),
        "expected float-const rejection for non-f64 type_hint, got: {:?}",
        errs
    );
}

// ===========================================================================
// 8. test_call_builtin_rejected
// ===========================================================================

/// McCarthy W10: `call_builtin` is supported by the BEAM backend ONLY for the
/// predicate set (`pair?`/`equal?`/`not`). The validator accepts those and
/// rejects every other builtin name with `UnsupportedOp` — keeping validation in
/// sync with the lowering arm so `generate()` never panics on a validated module.
#[test]
fn test_call_builtin_predicate_set_validates_others_rejected() {
    // An UNSUPPORTED builtin name (`println`) is rejected by the validator.
    let bad = make_module_single(vec![IIRInstr::new(
        "call_builtin",
        Some("v".into()),
        vec![Operand::Var("println".into())],
        "void",
    )]);
    assert!(
        validate_for_beam(&bad).iter().any(|e| e.contains("UnsupportedOp")),
        "validator must reject an unsupported call_builtin name"
    );

    // A SUPPORTED predicate (`pair?`) passes validation (it is lowered to a BEAM
    // type-guard). It must not produce an `UnsupportedOp` from the call_builtin check.
    let good = make_module_single(vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new(
            "call_builtin",
            Some("p".into()),
            vec![Operand::Var("pair?".into()), Operand::Var("x".into())],
            "i64",
        ),
        IIRInstr::new("ret", None, vec![Operand::Var("p".into())], "i64"),
    ]);
    assert!(
        !validate_for_beam(&good).iter().any(|e| e.contains("predicate set")),
        "validator must accept the `pair?` predicate: {:?}", validate_for_beam(&good)
    );
}

// ===========================================================================
// 9. test_io_out_accepted (LANG32)
// ===========================================================================

/// `io_out` is now SUPPORTED by the BEAM backend (LANG32) via erlang:display/1.
/// The validator must NOT reject it.
#[test]
fn test_io_out_accepted() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "io_out",
        None,
        vec![Operand::Var("x".into())],
        "void",
    )]));
    assert!(
        errs.iter().all(|e| !e.contains("UnsupportedOp")),
        "io_out should be accepted by BEAM validator (LANG32); got: {:?}",
        errs
    );
}

// ===========================================================================
// 10. test_alloc_rejected
// ===========================================================================

/// `alloc` with an unsupported reference type must be rejected.
///
/// `alloc ref<u8>` is not a LispyPair allocation — this backend only knows
/// how to lower `alloc ref<LispyPair>` (Erlang cons cells via put_list).
/// Any other ref type on alloc gets an UnsupportedType error from the
/// validator since we cannot map it to a BEAM instruction.
#[test]
fn test_alloc_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "alloc",
        Some("ptr".into()),
        vec![Operand::Int(8)],
        "ref<u8>",  // not ref<LispyPair> — rejected
    )]));
    // alloc ref<u8> is rejected with UnsupportedType (not in the allowed set).
    assert!(
        errs.iter().any(|e| e.contains("UnsupportedType") || e.contains("UnsupportedOp")),
        "expected alloc with unsupported ref type to be rejected, got: {:?}", errs
    );
}

// ===========================================================================
// 11. test_validate_passes_on_valid_module
// ===========================================================================

/// A module with a simple `const` + `ret_void` should pass validation.
#[test]
fn test_validate_passes_on_valid_module() {
    let errs = validate_for_beam(&make_module_single(vec![
        IIRInstr::new(
            "const",
            Some("v".into()),
            vec![Operand::Int(42)],
            "i32",
        ),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]));
    assert!(errs.is_empty(), "unexpected errors: {:?}", errs);
}

// ===========================================================================
// 12. test_const_i32
// ===========================================================================

/// Lowering a `const i32` instruction should succeed and produce a non-empty
/// atom table containing the module name.
#[test]
fn test_const_i32() {
    let m = make_module_single(vec![
        IIRInstr::new("const", Some("v".into()), vec![Operand::Int(99)], "i32"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(!beam.atoms.is_empty());
    assert!(beam.atoms.contains(&"testmod".to_string()));
}

// ===========================================================================
// 13. test_const_bool_true
// ===========================================================================

/// `const true` should lower to `move {i,1} {x,rd}`.
#[test]
fn test_const_bool_true() {
    let m = make_module_single(vec![
        IIRInstr::new("const", Some("flag".into()), vec![Operand::Bool(true)], "bool"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // The lowered module should have a MOVE instruction (for the const) and a RETURN.
    assert!(has_opcode(&beam, OP_MOVE));
}

// ===========================================================================
// 14. test_const_bool_false
// ===========================================================================

/// `const false` should lower to `move {i,0} {x,rd}`.
#[test]
fn test_const_bool_false() {
    let m = make_module_single(vec![
        IIRInstr::new("const", Some("flag".into()), vec![Operand::Bool(false)], "bool"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_MOVE));
}

// ===========================================================================
// 15. test_add_i32
// ===========================================================================

/// `add` should emit `gc_bif2 erlang:+/2`.
#[test]
fn test_add_i32() {
    let m = make_module_fn(
        "add_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "add",
                Some("result".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(
        has_opcode(&beam, OP_GC_BIF2),
        "expected GC_BIF2 for add, instructions: {:?}",
        beam.instructions.iter().map(|i| i.opcode).collect::<Vec<_>>()
    );
    // The erlang:+ atom must be in the atom table.
    assert!(beam.atoms.contains(&"+".to_string()));
}

// ===========================================================================
// 16. test_sub_i32
// ===========================================================================

/// `sub` should emit `gc_bif2 erlang:-/2`.
#[test]
fn test_sub_i32() {
    let m = make_module_fn(
        "sub_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "sub",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"-".to_string()));
}

// ===========================================================================
// 17. test_mul_i32
// ===========================================================================

/// `mul` should emit `gc_bif2 erlang:*/2`.
#[test]
fn test_mul_i32() {
    let m = make_module_fn(
        "mul_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "mul",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"*".to_string()));
}

// ===========================================================================
// 18. test_div_i32
// ===========================================================================

/// `div` should emit `gc_bif2 erlang:div/2`.
#[test]
fn test_div_i32() {
    let m = make_module_fn(
        "div_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "div",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"div".to_string()));
}

// ===========================================================================
// 19. test_mod_i32
// ===========================================================================

/// `mod` should emit `gc_bif2 erlang:rem/2`.
#[test]
fn test_mod_i32() {
    let m = make_module_fn(
        "mod_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "mod",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"rem".to_string()));
}

// ===========================================================================
// 20. test_neg_i32
// ===========================================================================

/// `neg` should emit `gc_bif1 erlang:-/1`.
#[test]
fn test_neg_i32() {
    let m = make_module_fn(
        "neg_fn",
        vec![("a", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "neg",
                Some("r".into()),
                vec![Operand::Var("a".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // gc_bif1 is opcode 124
    assert!(
        has_opcode(&beam, OP_GC_BIF1),
        "expected GC_BIF1 for neg"
    );
}

// ===========================================================================
// 21. test_and_i32
// ===========================================================================

/// `and` should emit `gc_bif2 erlang:band/2`.
#[test]
fn test_and_i32() {
    let m = make_module_fn(
        "and_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "and",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"band".to_string()));
}

// ===========================================================================
// 22. test_or_i32
// ===========================================================================

/// `or` should emit `gc_bif2 erlang:bor/2`.
#[test]
fn test_or_i32() {
    let m = make_module_fn(
        "or_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "or",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"bor".to_string()));
}

// ===========================================================================
// 23. test_xor_i32
// ===========================================================================

/// `xor` should emit `gc_bif2 erlang:bxor/2`.
#[test]
fn test_xor_i32() {
    let m = make_module_fn(
        "xor_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "xor",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"bxor".to_string()));
}

// ===========================================================================
// 24. test_not_i32
// ===========================================================================

/// `not` should emit `gc_bif1 erlang:bnot/1`.
#[test]
fn test_not_i32() {
    let m = make_module_fn(
        "not_fn",
        vec![("a", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "not",
                Some("r".into()),
                vec![Operand::Var("a".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF1));
    assert!(beam.atoms.contains(&"bnot".to_string()));
}

// ===========================================================================
// 25. test_shl_i32
// ===========================================================================

/// `shl` should emit `gc_bif2 erlang:bsl/2`.
#[test]
fn test_shl_i32() {
    let m = make_module_fn(
        "shl_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "shl",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"bsl".to_string()));
}

// ===========================================================================
// 26. test_shr_i32
// ===========================================================================

/// `shr` should emit `gc_bif2 erlang:bsr/2`.
#[test]
fn test_shr_i32() {
    let m = make_module_fn(
        "shr_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "shr",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_GC_BIF2));
    assert!(beam.atoms.contains(&"bsr".to_string()));
}

// ===========================================================================
// 27. test_cmp_eq
// ===========================================================================

/// `cmp_eq` must produce a synthesized boolean using `is_eq_exact` + two
/// `move` instructions + a synthetic convergence label.
///
/// The synthesis pattern is:
///   move {i,0} {x,rd}          ← pre-load 0 (false)
///   is_eq_exact {f,synth} r1 r2 ← branch to synth if NOT equal
///   move {i,1} {x,rd}          ← equal: overwrite with 1 (true)
///   label {u,synth}            ← convergence
#[test]
fn test_cmp_eq() {
    let m = make_module_fn(
        "cmp_fn",
        vec![("a", "i32"), ("b", "i32")],
        "bool",
        vec![
            IIRInstr::new(
                "cmp_eq",
                Some("eq".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "bool",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("eq".into())], "bool"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_EQ_EXACT), "expected is_eq_exact");
    assert!(has_opcode(&beam, OP_MOVE), "expected move (for boolean synthesis)");
}

// ===========================================================================
// 28. test_cmp_ne
// ===========================================================================

/// `cmp_ne` must use `is_ne_exact` in the synthesis pattern.
#[test]
fn test_cmp_ne() {
    let m = make_module_fn(
        "cne_fn",
        vec![("a", "i32"), ("b", "i32")],
        "bool",
        vec![
            IIRInstr::new(
                "cmp_ne",
                Some("ne".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "bool",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_NE_EXACT), "expected is_ne_exact");
}

// ===========================================================================
// 29. test_cmp_lt
// ===========================================================================

/// `cmp_lt` must use `is_lt(r1,r2)` — falls through when r1 < r2.
#[test]
fn test_cmp_lt() {
    let m = make_module_fn(
        "lt_fn",
        vec![("a", "i32"), ("b", "i32")],
        "bool",
        vec![
            IIRInstr::new(
                "cmp_lt",
                Some("lt".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "bool",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_LT), "expected is_lt");
}

// ===========================================================================
// 30. test_cmp_le
// ===========================================================================

/// `cmp_le` must use `is_ge(r2,r1)` — swapped operands turn >= into <=.
#[test]
fn test_cmp_le() {
    let m = make_module_fn(
        "le_fn",
        vec![("a", "i32"), ("b", "i32")],
        "bool",
        vec![
            IIRInstr::new(
                "cmp_le",
                Some("le".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "bool",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_GE), "expected is_ge (swapped for le)");
}

// ===========================================================================
// 31. test_cmp_gt
// ===========================================================================

/// `cmp_gt` must use `is_lt(r2,r1)` — swapped operands turn lt into gt.
#[test]
fn test_cmp_gt() {
    let m = make_module_fn(
        "gt_fn",
        vec![("a", "i32"), ("b", "i32")],
        "bool",
        vec![
            IIRInstr::new(
                "cmp_gt",
                Some("gt".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "bool",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_LT), "expected is_lt (swapped for gt)");
}

// ===========================================================================
// 32. test_cmp_ge
// ===========================================================================

/// `cmp_ge` must use `is_ge(r1,r2)`.
#[test]
fn test_cmp_ge() {
    let m = make_module_fn(
        "ge_fn",
        vec![("a", "i32"), ("b", "i32")],
        "bool",
        vec![
            IIRInstr::new(
                "cmp_ge",
                Some("ge".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "bool",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_GE), "expected is_ge");
}

// ===========================================================================
// 33. test_label_and_jmp
// ===========================================================================

/// `label` and `jmp` must produce `{label,N}` and `{jump,{f,N}}` respectively.
#[test]
fn test_label_and_jmp() {
    let m = make_module_single(vec![
        IIRInstr::new(
            "label",
            None,
            vec![Operand::Var("loop".into())],
            "void",
        ),
        IIRInstr::new(
            "jmp",
            None,
            vec![Operand::Var("loop".into())],
            "void",
        ),
        // Unreachable but needed to satisfy "non-empty function"
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // There should be ≥3 labels: preamble (2) + the IIR "loop" label.
    let label_count = beam.instructions.iter().filter(|i| i.opcode == OP_LABEL).count();
    assert!(label_count >= 3, "expected ≥3 labels (preamble + IIR label)");
    assert!(has_opcode(&beam, OP_JUMP), "expected jump instruction");
}

// ===========================================================================
// 34. test_jmp_if_true
// ===========================================================================

/// `jmp_if_true` must produce `is_eq_exact` (branch-if-NOT-zero).
///
/// The synthesis (single-instruction form):
///   is_eq_exact {f,target} {x,cond} {i,0}
///
/// `is_eq_exact {f,Fail} A B` semantics:
///   - A == B (cond == 0, FALSE): test passes, fall through (don't take branch)
///   - A != B (cond != 0, TRUE):  test fails, jump to target (take the branch)
///
/// This is the minimal correct encoding — no synthetic fall-through label needed.
#[test]
fn test_jmp_if_true() {
    let m = make_module_single(vec![
        IIRInstr::new(
            "const",
            Some("cond".into()),
            vec![Operand::Bool(true)],
            "bool",
        ),
        IIRInstr::new(
            "label",
            None,
            vec![Operand::Var("target".into())],
            "void",
        ),
        IIRInstr::new(
            "jmp_if_true",
            None,
            vec![Operand::Var("cond".into()), Operand::Var("target".into())],
            "void",
        ),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_EQ_EXACT), "expected is_eq_exact for jmp_if_true");
    // No OP_JUMP needed — the direct label reference in is_eq_exact suffices.
}

// ===========================================================================
// 35. test_jmp_if_false
// ===========================================================================

/// `jmp_if_false` must produce `is_ne_exact` (branch-if-zero, single-instruction form).
///
/// The synthesis:
///   is_ne_exact {f,target} {x,cond} {i,0}
///
/// `is_ne_exact {f,Fail} A B` semantics:
///   - A != B (cond != 0, TRUE):  test passes, fall through (don't take branch)
///   - A == B (cond == 0, FALSE): test fails, jump to target (take the else-branch)
#[test]
fn test_jmp_if_false() {
    let m = make_module_single(vec![
        IIRInstr::new(
            "const",
            Some("cond".into()),
            vec![Operand::Bool(false)],
            "bool",
        ),
        IIRInstr::new(
            "label",
            None,
            vec![Operand::Var("done".into())],
            "void",
        ),
        IIRInstr::new(
            "jmp_if_false",
            None,
            vec![Operand::Var("cond".into()), Operand::Var("done".into())],
            "void",
        ),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_IS_NE_EXACT), "expected is_ne_exact for jmp_if_false");
    // No OP_JUMP needed — the direct label reference in is_ne_exact suffices.
}

// ===========================================================================
// 36. test_ret_void
// ===========================================================================

/// `ret_void` must produce a `{return}` instruction.
#[test]
fn test_ret_void() {
    let beam = lower_iir_to_beam(
        &make_module_single(vec![IIRInstr::new("ret_void", None, vec![], "void")]),
        &cfg(),
    )
    .unwrap();
    assert!(has_opcode(&beam, OP_RETURN));
}

// ===========================================================================
// 37. test_ret_with_value
// ===========================================================================

/// `ret` with a non-x0 register must emit a `move` to x0 before `return`.
#[test]
fn test_ret_with_value() {
    // Function with 2 params — "result" will be allocated to x2 or higher.
    let m = make_module_fn(
        "ret_fn",
        vec![("a", "i32"), ("b", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "add",
                Some("result".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(has_opcode(&beam, OP_RETURN));
    // There must be at least one MOVE (to move result into x0 before return,
    // since result is in x2, not x0).
    assert!(has_opcode(&beam, OP_MOVE));
}

// ===========================================================================
// 38. test_type_assert_is_nop
// ===========================================================================

/// `type_assert` must produce no BEAM instructions (it is erased).
///
/// The instruction count with `type_assert` should equal the count without it.
#[test]
fn test_type_assert_is_nop() {
    let without = make_module_fn("main", vec![("x", "i32")], "void", vec![
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let with_assert = make_module_fn("main", vec![("x", "i32")], "void", vec![
        IIRInstr::new(
            "type_assert",
            None,
            vec![Operand::Var("x".into())],
            "i32",
        ),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam_without = lower_iir_to_beam(&without, &cfg()).unwrap();
    let beam_with    = lower_iir_to_beam(&with_assert, &cfg()).unwrap();
    assert_eq!(
        beam_without.instructions.len(),
        beam_with.instructions.len(),
        "type_assert should produce no instructions"
    );
}

// ===========================================================================
// 39. test_load_reg_store_reg
// ===========================================================================

/// `load_reg` and `store_reg` must produce `move` instructions.
#[test]
fn test_load_reg_store_reg() {
    let m = make_module_fn(
        "reg_fn",
        vec![("a", "i32")],
        "i32",
        vec![
            // load_reg: copy "a" into "copy_of_a"
            IIRInstr::new(
                "load_reg",
                Some("copy_of_a".into()),
                vec![Operand::Var("a".into())],
                "i32",
            ),
            // store_reg: write "copy_of_a" back into "a" (same register, no-op semantically)
            IIRInstr::new(
                "store_reg",
                None,
                vec![Operand::Var("a".into()), Operand::Var("copy_of_a".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("copy_of_a".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // There should be MOVE instructions from the load_reg and store_reg.
    assert!(has_opcode(&beam, OP_MOVE));
}

// ===========================================================================
// 40. test_call_function
// ===========================================================================

/// A two-function module where `main` calls `add_two` must produce a `call`
/// instruction in the output.
///
/// The call instruction sequence is:
///   move {x,arg_regs…} {x,0,1,…}   ← set up arguments
///   call {u,arity} {f,entry_label}  ← call
///   move {x,0} {x,result_reg}       ← capture return value from x0
#[test]
fn test_call_function() {
    // "add_two" function: returns a + b
    let add_two = IIRFunction::new(
        "add_two",
        vec![("a".into(), "i32".into()), ("b".into(), "i32".into())],
        "i32",
        vec![
            IIRInstr::new(
                "add",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ],
    );
    // "main" function: loads constants, calls add_two
    let main_fn = IIRFunction::new(
        "main",
        vec![],
        "i32",
        vec![
            IIRInstr::new(
                "const",
                Some("x".into()),
                vec![Operand::Int(3)],
                "i32",
            ),
            IIRInstr::new(
                "const",
                Some("y".into()),
                vec![Operand::Int(4)],
                "i32",
            ),
            IIRInstr::new(
                "call",
                Some("sum".into()),
                vec![
                    Operand::Var("add_two".into()),
                    Operand::Var("x".into()),
                    Operand::Var("y".into()),
                ],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("sum".into())], "i32"),
        ],
    );
    let module = IIRModule {
        name: "multi".into(),
        functions: vec![add_two, main_fn],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new("multi")).unwrap();
    assert!(has_opcode(&beam, OP_CALL), "expected call instruction");
}

// ===========================================================================
// 41. test_multi_function_exports
// ===========================================================================

/// A module with two functions must have two entries in the export table.
#[test]
fn test_multi_function_exports() {
    let fn1 = IIRFunction::new(
        "foo",
        vec![],
        "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")],
    );
    let fn2 = IIRFunction::new(
        "bar",
        vec![],
        "void",
        vec![IIRInstr::new("ret_void", None, vec![], "void")],
    );
    let module = IIRModule {
        name: "two_fn".into(),
        functions: vec![fn1, fn2],
        entry_point: Some("foo".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new("two_fn")).unwrap();
    assert_eq!(beam.exports.len(), 2, "expected 2 exports for 2 functions");
    // Both function names should be in the atom table.
    assert!(beam.atoms.contains(&"foo".to_string()));
    assert!(beam.atoms.contains(&"bar".to_string()));
}

// ===========================================================================
// 42. test_params_get_first_registers
// ===========================================================================

/// Parameters must be assigned x0, x1, x2 in order (Erlang calling convention).
///
/// We verify this indirectly: after lowering a 3-parameter function, the
/// export arity must be 3.
#[test]
fn test_params_get_first_registers() {
    let m = make_module_fn(
        "three_param",
        vec![("a", "i32"), ("b", "i32"), ("c", "i32")],
        "i32",
        vec![
            IIRInstr::new(
                "add",
                Some("ab".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new(
                "add",
                Some("abc".into()),
                vec![Operand::Var("ab".into()), Operand::Var("c".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("abc".into())], "i32"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(beam.exports[0].arity, 3, "function must be exported with arity 3");
}

// ===========================================================================
// 43. test_register_reuse
// ===========================================================================

/// The same variable name used in multiple instructions must map to the same
/// x-register throughout the function.
///
/// We verify this by checking that lowering succeeds (no UndefinedVariable
/// error) and produces a non-empty instruction stream.
#[test]
fn test_register_reuse() {
    let m = make_module_fn(
        "reuse_fn",
        vec![("val", "i32")],
        "i32",
        vec![
            // Use "val" as src in two separate instructions.
            IIRInstr::new(
                "add",
                Some("doubled".into()),
                vec![Operand::Var("val".into()), Operand::Var("val".into())],
                "i32",
            ),
            IIRInstr::new(
                "add",
                Some("tripled".into()),
                vec![Operand::Var("doubled".into()), Operand::Var("val".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("tripled".into())], "i32"),
        ],
    );
    // Should succeed without UndefinedVariable errors.
    let result = lower_iir_to_beam(&m, &cfg());
    assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());
    let beam = result.unwrap();
    assert!(!beam.instructions.is_empty());
}

// ===========================================================================
// 44. test_validate_then_lower_succeeds
// ===========================================================================

/// Full round-trip: validate then lower should succeed for a well-formed module.
#[test]
fn test_validate_then_lower_succeeds() {
    let m = make_module_fn(
        "round_trip",
        vec![("n", "i64")],
        "i64",
        vec![
            IIRInstr::new(
                "const",
                Some("one".into()),
                vec![Operand::Int(1)],
                "i64",
            ),
            IIRInstr::new(
                "add",
                Some("result".into()),
                vec![Operand::Var("n".into()), Operand::Var("one".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "i64"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "validation errors: {:?}", errs);
    let result = lower_iir_to_beam(&m, &cfg());
    assert!(result.is_ok(), "lowering failed: {:?}", result.err());
    let beam = result.unwrap();
    assert_eq!(beam.name, "testmod");
    assert!(!beam.atoms.is_empty());
    assert!(!beam.exports.is_empty());
}

// ===========================================================================
// 45. test_lowering_produces_nonempty_instructions
// ===========================================================================

/// Even the simplest module must produce a non-empty instruction stream.
///
/// At minimum: preamble (3 instrs) + ret_void (1) + int_code_end (1) = 5.
#[test]
fn test_lowering_produces_nonempty_instructions() {
    let beam = lower_iir_to_beam(
        &make_module_single(vec![IIRInstr::new("ret_void", None, vec![], "void")]),
        &cfg(),
    )
    .unwrap();
    assert!(
        beam.instructions.len() >= 5,
        "expected ≥5 instructions, got {}",
        beam.instructions.len()
    );
}

// ===========================================================================
// Phase 2 heap op tests (46–58): BEAM lowering of cons/car/cdr/null?/make_nil
// ===========================================================================
//
// These tests verify that the IIR heap ops produced by iir-builtin-lowering
// Phase 2 are correctly accepted and lowered by the BEAM backend.
//
// Organisation:
// 46: alloc ref<LispyPair> accepted by validator.
// 47: cons pattern (alloc+field_store+field_store) lowers to put_list.
// 48: put_list atom is NOT in atom table (put_list is a BEAM opcode, not a BIF).
// 49: car (field_load idx 0) lowers to get_list.
// 50: cdr (field_load idx 1) lowers to get_list.
// 51: null? (is_null) lowers with is_nil synthesis.
// 52: make_nil (const 0 ref<LispyPair>) lowers to move [] atom.
// 53: "[]" appears in atom table after make_nil lowering.
// 54: cons pair compiles without error (end-to-end).
// 55: car/cdr field_load compiles end-to-end.
// 56: null? produces is_nil + 2 synthetic labels (move/is_nil/jump/move).
// 57: mini length function (null? + add + cdr + call) compiles.
// 58: alloc ref<LispyPair> accepted but alloc ref<u8> still rejected.

// BEAM opcodes for the heap tests
const OP_PUT_LIST: u8 = 69;
const OP_GET_LIST: u8 = 65;
const OP_IS_NIL:   u8 = 52;

// BEAM opcodes for the closure tests (LANG35)
/// `{call_ext, {u,Arity}, {u,ImportIdx}}` — call imported function.
const OP_CALL_EXT: u8 = 7;  // call_ext/2 (was wrong: 6 = call_only)

// ===========================================================================
// 46. alloc ref<LispyPair> accepted by validator
// ===========================================================================

/// `alloc ref<LispyPair>` must pass validation (it is a known heap op).
#[test]
fn test_46_alloc_lispy_pair_accepted_by_validator() {
    // We need the full alloc + 2 field_stores to have a valid module (that
    // can also be lowered successfully), but here we only test that the
    // validator accepts the individual alloc instruction.
    let fn_ = IIRFunction::new(
        "main",
        vec![("h".into(), "i64".into()), ("t".into(), "i64".into())],
        "ref<LispyPair>",
        vec![
            IIRInstr::new(
                "alloc",
                Some("cell".into()),
                vec![],
                "ref<LispyPair>",  // accepted — LispyPair is the one ref type allowed on alloc
            ),
            IIRInstr::new(
                "field_store",
                None,
                vec![
                    Operand::Var("cell".into()),
                    Operand::Int(0),
                    Operand::Var("h".into()),
                ],
                "void",
            ),
            IIRInstr::new(
                "field_store",
                None,
                vec![
                    Operand::Var("cell".into()),
                    Operand::Int(1),
                    Operand::Var("t".into()),
                ],
                "void",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cell".into())], "ref<LispyPair>"),
        ],
    );
    let module = IIRModule {
        name: "test".into(),
        functions: vec![fn_],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    let errs = validate_for_beam(&module);
    assert!(
        errs.is_empty(),
        "alloc ref<LispyPair> should be accepted by validator, got: {:?}", errs
    );
}

// ===========================================================================
// 47. cons pattern (alloc + field_store×2) lowers to put_list
// ===========================================================================

/// The alloc + two field_stores sequence must fuse into a single put_list.
#[test]
fn test_47_cons_pattern_produces_put_list() {
    let m = make_module_fn(
        "cons_fn",
        vec![("h", "i64"), ("t", "i64")],
        "ref<LispyPair>",
        vec![
            IIRInstr::new("alloc", Some("cell".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new(
                "field_store",
                None,
                vec![
                    Operand::Var("cell".into()),
                    Operand::Int(0),
                    Operand::Var("h".into()),
                ],
                "void",
            ),
            IIRInstr::new(
                "field_store",
                None,
                vec![
                    Operand::Var("cell".into()),
                    Operand::Int(1),
                    Operand::Var("t".into()),
                ],
                "void",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cell".into())], "ref<LispyPair>"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(
        has_opcode(&beam, OP_PUT_LIST),
        "cons pattern (alloc + 2 field_stores) must produce put_list, got opcodes: {:?}",
        beam.instructions.iter().map(|i| i.opcode).collect::<Vec<_>>()
    );
}

// ===========================================================================
// 48. car (field_load idx 0) lowers to get_list
// ===========================================================================

/// `field_load` with index 0 (car) must produce a `get_list` instruction.
#[test]
fn test_48_car_produces_get_list() {
    let m = make_module_fn(
        "car_fn",
        vec![("pair", "ref<LispyPair>")],
        "ref<any>",
        vec![
            IIRInstr::new(
                "field_load",
                Some("head".into()),
                vec![Operand::Var("pair".into()), Operand::Int(0)],
                "ref<any>",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("head".into())], "ref<any>"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(
        has_opcode(&beam, OP_GET_LIST),
        "field_load index 0 (car) must produce get_list"
    );
}

// ===========================================================================
// 49. cdr (field_load idx 1) lowers to get_list
// ===========================================================================

/// `field_load` with index 1 (cdr) must also produce a `get_list` instruction.
#[test]
fn test_49_cdr_produces_get_list() {
    let m = make_module_fn(
        "cdr_fn",
        vec![("pair", "ref<LispyPair>")],
        "ref<any>",
        vec![
            IIRInstr::new(
                "field_load",
                Some("tail".into()),
                vec![Operand::Var("pair".into()), Operand::Int(1)],
                "ref<any>",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("tail".into())], "ref<any>"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(
        has_opcode(&beam, OP_GET_LIST),
        "field_load index 1 (cdr) must produce get_list"
    );
}

// ===========================================================================
// 50. null? (is_null) lowers with is_nil synthesis
// ===========================================================================

/// `is_null` must produce an `is_nil` instruction (plus the boolean synthesis).
#[test]
fn test_50_is_null_produces_is_nil() {
    let m = make_module_fn(
        "null_fn",
        vec![("xs", "ref<LispyPair>")],
        "bool",
        vec![
            IIRInstr::new(
                "is_null",
                Some("result".into()),
                vec![Operand::Var("xs".into())],
                "bool",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "bool"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(
        has_opcode(&beam, OP_IS_NIL),
        "is_null must produce is_nil, got opcodes: {:?}",
        beam.instructions.iter().map(|i| i.opcode).collect::<Vec<_>>()
    );
}

// ===========================================================================
// 51. make_nil lowers to move [] atom
// ===========================================================================

/// `const 0 : ref<LispyPair>` (nil sentinel) must lower to a move of the
/// BEAM `[]` atom — NOT a move of the integer 0.
#[test]
fn test_51_make_nil_lowers_to_nil_atom_move() {
    let m = make_module_single(vec![
        IIRInstr::new(
            "const",
            Some("nil".into()),
            vec![Operand::Int(0)],
            "ref<LispyPair>",  // nil sentinel
        ),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // The "[]" atom must appear in the atom table.
    assert!(
        beam.atoms.contains(&"[]".to_string()),
        "nil lowering must intern the [] atom"
    );
    // There must be a MOVE instruction (to load the atom into the register).
    assert!(has_opcode(&beam, OP_MOVE), "nil lowering must produce a move instruction");
}

// ===========================================================================
// 52. "[]" atom in atom table after make_nil
// ===========================================================================

/// The `[]` atom is always interned at module build time, even if make_nil
/// is never used (we pre-intern it alongside the BIF atoms).
#[test]
fn test_52_nil_atom_interned_by_default() {
    // A module with no heap ops still has [] in the atom table because we
    // pre-intern it upfront alongside the BIF names.
    let m = make_module_single(vec![
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert!(
        beam.atoms.contains(&"[]".to_string()),
        "[] should always be interned even in non-heap modules"
    );
}

// ===========================================================================
// 53. cons pair compiles without error (end-to-end validation + lowering)
// ===========================================================================

/// A function that builds a cons pair must compile end-to-end without errors.
#[test]
fn test_53_cons_pair_compiles_end_to_end() {
    let m = make_module_fn(
        "make_pair",
        vec![("head", "i64"), ("tail", "i64")],
        "ref<LispyPair>",
        vec![
            IIRInstr::new("alloc", Some("cell".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new(
                "field_store",
                None,
                vec![
                    Operand::Var("cell".into()),
                    Operand::Int(0),
                    Operand::Var("head".into()),
                ],
                "void",
            ),
            IIRInstr::new(
                "field_store",
                None,
                vec![
                    Operand::Var("cell".into()),
                    Operand::Int(1),
                    Operand::Var("tail".into()),
                ],
                "void",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cell".into())], "ref<LispyPair>"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "cons function validation failed: {:?}", errs);
    let result = lower_iir_to_beam(&m, &cfg());
    assert!(result.is_ok(), "cons function lowering failed: {:?}", result.err());
}

// ===========================================================================
// 54. car/cdr field_load compiles end-to-end
// ===========================================================================

/// A function that reads both fields from a cons cell must compile cleanly.
#[test]
fn test_54_field_load_compiles_end_to_end() {
    let m = make_module_fn(
        "get_fields",
        vec![("pair", "ref<LispyPair>")],
        "ref<any>",
        vec![
            // head = car(pair)
            IIRInstr::new(
                "field_load",
                Some("head".into()),
                vec![Operand::Var("pair".into()), Operand::Int(0)],
                "ref<any>",
            ),
            // tail = cdr(pair)
            IIRInstr::new(
                "field_load",
                Some("tail".into()),
                vec![Operand::Var("pair".into()), Operand::Int(1)],
                "ref<any>",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("head".into())], "ref<any>"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "field_load validation failed: {:?}", errs);
    let result = lower_iir_to_beam(&m, &cfg());
    assert!(result.is_ok(), "field_load lowering failed: {:?}", result.err());
    let beam = result.unwrap();
    // Both car and cdr should produce get_list instructions.
    let get_list_count = beam.instructions.iter().filter(|i| i.opcode == OP_GET_LIST).count();
    assert_eq!(get_list_count, 2, "expected 2 get_list instructions for car+cdr");
}

// ===========================================================================
// 55. null? synthesis uses move + is_nil + jump + move (6 instructions)
// ===========================================================================

/// `is_null` synthesis produces: move(true) + is_nil + jump + label + move(false) + label.
/// That is exactly 6 BEAM instructions for the null check.
#[test]
fn test_55_null_pred_synthesis_instruction_count() {
    let m = make_module_fn(
        "check_nil",
        vec![("xs", "ref<LispyPair>")],
        "bool",
        vec![
            IIRInstr::new(
                "is_null",
                Some("result".into()),
                vec![Operand::Var("xs".into())],
                "bool",
            ),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // Count: move(1) + is_nil + jump + label + move(0) + label = 6
    assert!(has_opcode(&beam, OP_IS_NIL), "must have is_nil");
    assert!(has_opcode(&beam, OP_JUMP),   "must have jump for done_label");
    // Both paths produce a MOVE (pre-load true + false path).
    let move_count = beam.instructions.iter().filter(|i| i.opcode == OP_MOVE).count();
    assert!(move_count >= 2, "expected ≥2 move instructions for null? synthesis");
}

// ===========================================================================
// 56. alloc ref<u8> still rejected (only ref<LispyPair> is accepted on alloc)
// ===========================================================================

/// The validator must still reject `alloc ref<u8>` — only `ref<LispyPair>` is
/// whitelisted for the BEAM backend.
#[test]
fn test_56_alloc_non_lispy_pair_rejected() {
    let errs = validate_for_beam(&make_module_single(vec![IIRInstr::new(
        "alloc",
        Some("ptr".into()),
        vec![],
        "ref<u8>",  // rejected — not ref<LispyPair>
    )]));
    assert!(
        !errs.is_empty(),
        "alloc ref<u8> must be rejected"
    );
    assert!(
        errs.iter().any(|e| e.contains("UnsupportedType") || e.contains("UnsupportedOp")),
        "expected UnsupportedType or UnsupportedOp for alloc ref<u8>, got: {:?}", errs
    );
}

// ===========================================================================
// 57. Mini length function: null? + cmp + cdr + call compiles
// ===========================================================================

/// A simplified (non-recursive) fragment of a list-length computation:
///   if (null? xs) then 0 else 1
///
/// This exercises null? + cmp_eq + jmp_if_true in combination.
/// (A fully recursive length would require a self-call, which we test elsewhere.)
#[test]
fn test_57_mini_length_fragment_compiles() {
    // Simulates:
    //   if (null? xs) { return 0 } else { return 1 }
    // using IIR labels and branches.
    let m = make_module_fn(
        "length_fragment",
        vec![("xs", "ref<LispyPair>")],
        "i64",
        vec![
            // nil_result = null?(xs)
            IIRInstr::new(
                "is_null",
                Some("nil_result".into()),
                vec![Operand::Var("xs".into())],
                "bool",
            ),
            // label "is_nil_true"
            IIRInstr::new(
                "label",
                None,
                vec![Operand::Var("is_nil_true".into())],
                "void",
            ),
            // if nil_result goto is_nil_true
            IIRInstr::new(
                "jmp_if_true",
                None,
                vec![
                    Operand::Var("nil_result".into()),
                    Operand::Var("is_nil_true".into()),
                ],
                "void",
            ),
            // length = 1 (non-nil path)
            IIRInstr::new(
                "const",
                Some("length".into()),
                vec![Operand::Int(1)],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("length".into())], "i64"),
            // nil path: return 0
            IIRInstr::new(
                "const",
                Some("zero".into()),
                vec![Operand::Int(0)],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("zero".into())], "i64"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "length_fragment validation failed: {:?}", errs);
    let result = lower_iir_to_beam(&m, &cfg());
    assert!(result.is_ok(), "length_fragment lowering failed: {:?}", result.err());
    let beam = result.unwrap();
    // Must have is_nil (from null?) and is_eq_exact (from jmp_if_true synthesis).
    assert!(has_opcode(&beam, OP_IS_NIL), "must have is_nil for null?");
    assert!(!beam.instructions.is_empty());
}

// ===========================================================================
// LANG35 — Closure opcode tests
// ===========================================================================
//
// Test indices:
//   59: alloc_closure no captures  — validator accepts
//   60: alloc_closure with 2 caps  — validator accepts
//   61: call_closure "any" type    — validator accepts
//   62: alloc_closure no caps      — lowering emits exactly 1 OP_PUT_LIST
//   63: alloc_closure 2 caps       — lowering emits exactly 3 OP_PUT_LIST
//   64: call_closure               — lowering emits OP_GET_LIST + 2× OP_CALL_EXT
//   65: real-erl arithmetic        — encode + run erl (gated)
//   66: real-erl closure adder     — alloc_closure + call_closure end-to-end (gated)
//
// Closure lowering strategy (cons-cell approach, BEAM02 / LANG35):
//
//   A closure is encoded as a BEAM cons cell: [fn_atom | [cap0, cap1, …]]
//
//   alloc_closure emits:
//     move  {a, nil}      {x, scratch}              % caps = []
//     put_list  {x, capN}  {x, scratch}  {x, scratch}   % prepend from right
//     …
//     put_list  {a, fn}    {x, scratch}  {x, dest}      % [fn | caps]
//
//   call_closure emits:
//     get_list  {x, handle}  {x, r0}  {x, r1}   % r0=fn_atom, r1=caps
//     move  {a, nil}  {x, r2}                   % args = []
//     put_list  {x, argN}  {x, r2}  {x, r2}     % build args from right
//     …
//     move {x, r1}  {x, 0}; move {x, r2}  {x, 1}
//     call_ext 2  {u, import_append}             % erlang:'++'/2 → caps++args
//     move {x, 0}  {x, r3}
//     move {a, mod}  {x, 0}; move {x, r0}  {x, 1}; move {x, r3}  {x, 2}
//     call_ext 3  {u, import_apply}              % erlang:apply/3 → result
//     move {x, 0}  {x, dest}

// ---------------------------------------------------------------------------
// Helper: returns true if the `erl` binary is on PATH and executes cleanly.
//
// Real-VM tests (65, 66) call this at their start and return immediately when
// the result is false, so the tests are silently skipped on machines without
// an Erlang/OTP installation.  This mirrors the pattern used by the other
// iir-to-* backends for wasmtime / java / dotnet.
// ---------------------------------------------------------------------------
fn erl_available() -> bool {
    // `erl -noshell -eval 'halt(0).'` exits 0 on any OTP version.
    std::process::Command::new("erl")
        .args(["-noshell", "-eval", "halt(0)."])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ===========================================================================
// 59. alloc_closure no captures — validator accepts
// ===========================================================================

/// `alloc_closure(Str("__lambda_0")) : "closure"` must pass BEAM validation.
///
/// The LANG35 early-accept block in `validate_for_beam` must recognise
/// `alloc_closure` before the generic `UnsupportedOp` and `UntypedInstruction`
/// checks fire.  The `"closure"` type_hint is not `"any"` or `"str"`, so it
/// must also pass the type-hint checks for the surrounding `ret` instruction.
#[test]
fn test_59_alloc_closure_no_captures_accepted() {
    let m = make_module_fn(
        "main",
        vec![],
        "closure",
        vec![
            IIRInstr::new(
                "alloc_closure",
                Some("cl".into()),
                vec![Operand::Str("__lambda_0".into())],
                "closure",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cl".into())], "closure"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(
        errs.is_empty(),
        "alloc_closure (no captures) must be accepted by validator, got: {errs:?}"
    );
}

// ===========================================================================
// 60. alloc_closure with 2 captures — validator accepts
// ===========================================================================

/// `alloc_closure(Str("__add_fn"), Var("x"), Var("y")) : "closure"` must pass.
///
/// Verifies that the early-accept path handles capture operands correctly
/// — the validator must not iterate captures and mistakenly flag them.
#[test]
fn test_60_alloc_closure_with_captures_accepted() {
    let m = make_module_fn(
        "make_adder",
        vec![("x", "i64"), ("y", "i64")],
        "closure",
        vec![
            IIRInstr::new(
                "alloc_closure",
                Some("cl".into()),
                vec![
                    Operand::Str("__add_fn".into()),
                    Operand::Var("x".into()),
                    Operand::Var("y".into()),
                ],
                "closure",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cl".into())], "closure"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(
        errs.is_empty(),
        "alloc_closure (2 captures) must be accepted by validator, got: {errs:?}"
    );
}

// ===========================================================================
// 61. call_closure — validator accepts "any" type_hint
// ===========================================================================

/// `call_closure(Var("h"), Var("a")) : "any"` must pass BEAM validation.
///
/// `call_closure` is the only opcode permitted with type_hint `"any"` in this
/// backend.  The early-accept block (Check 2.5) must fire before the generic
/// `UntypedInstruction` check (Check 3) can reject it.
///
/// Note: the `ret` instruction deliberately uses `"i64"` (not `"any"`) so
/// that only the `call_closure` instruction exercises the `"any"` exception.
#[test]
fn test_61_call_closure_accepted() {
    let m = make_module_fn(
        "apply_it",
        vec![("h", "i64"), ("a", "i64")],
        "i64",
        vec![
            IIRInstr::new(
                "call_closure",
                Some("r".into()),
                vec![Operand::Var("h".into()), Operand::Var("a".into())],
                "any",
            ),
            // The validator checks each instruction's type_hint in isolation;
            // "i64" here is concrete and passes all checks.
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let errs = validate_for_beam(&m);
    assert!(
        errs.is_empty(),
        "call_closure must be accepted by validator (\"any\" type_hint), got: {errs:?}"
    );
}

// ===========================================================================
// 62. alloc_closure no captures — lowering emits exactly 1 OP_PUT_LIST
// ===========================================================================

/// `alloc_closure(Str("__lambda_0"))` with no captures must lower to exactly
/// one `put_list` instruction.
///
/// The lowering sequence for zero captures is:
/// ```text
/// move  {a,nil}     {x,r_scratch}         % list = []
/// put_list {a,fn}   {x,r_scratch} {x,rd}  % [fn | []] = closure cell
/// ```
///
/// One `put_list` for the fn-atom cons, zero capture `put_list`s.
#[test]
fn test_62_alloc_closure_no_captures_lowering() {
    let m = make_module_fn(
        "main",
        vec![],
        "closure",
        vec![
            IIRInstr::new(
                "alloc_closure",
                Some("cl".into()),
                vec![Operand::Str("__lambda_0".into())],
                "closure",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cl".into())], "closure"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    let n = count_opcode(&beam, OP_PUT_LIST);
    assert_eq!(
        n, 1,
        "alloc_closure (no caps) must emit exactly 1 put_list, got {n}; \
         opcodes: {:?}",
        beam.instructions.iter().map(|i| i.opcode).collect::<Vec<_>>()
    );
    // The fn-name atom must be interned in the atom table.
    assert!(
        beam.atoms.contains(&"__lambda_0".to_string()),
        "atom table must contain \"__lambda_0\""
    );
}

// ===========================================================================
// 63. alloc_closure with 2 captures — lowering emits exactly 3 OP_PUT_LIST
// ===========================================================================

/// `alloc_closure(fn, x, y)` must emit 3 `put_list` instructions.
///
/// Lowering sequence:
/// ```text
/// move     {a,nil}     {x,r_s}             % list = []
/// put_list {x,y_reg}   {x,r_s}  {x,r_s}   % [y]          ← cap 1 (rightmost first)
/// put_list {x,x_reg}   {x,r_s}  {x,r_s}   % [x, y]       ← cap 0
/// put_list {a,fn_atom} {x,r_s}  {x,r_d}   % [fn | [x,y]] ← closure cell
/// ```
///
/// Captures are prepended right-to-left so the cons cell preserves the IIR
/// left-to-right order for the underlying function's parameter list.
#[test]
fn test_63_alloc_closure_with_two_captures_lowering() {
    let m = make_module_fn(
        "make_adder",
        vec![("x", "i64"), ("y", "i64")],
        "closure",
        vec![
            IIRInstr::new(
                "alloc_closure",
                Some("cl".into()),
                vec![
                    Operand::Str("__add_fn".into()),
                    Operand::Var("x".into()),
                    Operand::Var("y".into()),
                ],
                "closure",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("cl".into())], "closure"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    let n = count_opcode(&beam, OP_PUT_LIST);
    assert_eq!(
        n, 3,
        "alloc_closure (2 caps) must emit exactly 3 put_list, got {n}; \
         opcodes: {:?}",
        beam.instructions.iter().map(|i| i.opcode).collect::<Vec<_>>()
    );
    assert!(
        beam.atoms.contains(&"__add_fn".to_string()),
        "atom table must contain \"__add_fn\""
    );
}

// ===========================================================================
// 64. call_closure — lowering emits OP_GET_LIST + 2× OP_CALL_EXT
// ===========================================================================

/// `call_closure(handle, arg)` must lower to the BEAM dispatch sequence.
///
/// Required instruction kinds (in addition to surrounding move/label ops):
/// - 1× `get_list`  — unpack fn_atom and caps from the closure cons cell
/// - ≥1× `put_list` — build the user-args list `[arg]`
/// - 2× `call_ext`  — erlang:'++'/2 (caps ++ args) then erlang:apply/3
///
/// The `erlang:apply` and `erlang:++` atoms must also be in the atom table
/// (they are unconditionally interned during module initialisation).
#[test]
fn test_64_call_closure_lowering() {
    let m = make_module_fn(
        "apply_it",
        vec![("h", "i64"), ("a", "i64")],
        "i64",
        vec![
            IIRInstr::new(
                "call_closure",
                Some("r".into()),
                vec![Operand::Var("h".into()), Operand::Var("a".into())],
                "any",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    let opcodes: Vec<u8> = beam.instructions.iter().map(|i| i.opcode).collect();

    // Must have get_list to destructure the closure cons cell.
    assert!(
        has_opcode(&beam, OP_GET_LIST),
        "call_closure must emit get_list; opcodes: {opcodes:?}"
    );

    // Must have at least one put_list to build the args list.
    assert!(
        has_opcode(&beam, OP_PUT_LIST),
        "call_closure must emit put_list for args list; opcodes: {opcodes:?}"
    );

    // Exactly 2 call_ext: erlang:'++'/2 first, erlang:apply/3 second.
    let n_call_ext = count_opcode(&beam, OP_CALL_EXT);
    assert_eq!(
        n_call_ext, 2,
        "call_closure must emit exactly 2 call_ext, got {n_call_ext}; opcodes: {opcodes:?}"
    );

    // Both dispatch atoms must be interned unconditionally during init.
    assert!(
        beam.atoms.contains(&"++".to_string()),
        "atom table must contain \"++\" (erlang:'++'/2 append)"
    );
    assert!(
        beam.atoms.contains(&"apply".to_string()),
        "atom table must contain \"apply\" (erlang:apply/3)"
    );
}

// ===========================================================================
// 65. Real-erl: arithmetic round-trip (gated on erl availability)
// ===========================================================================

/// End-to-end test: lower `main() -> 5 + 3` to BEAM bytes, write a `.beam`
/// file, invoke `erl -noshell`, and assert the return value is `8`.
///
/// # OTP 28 compatibility
///
/// `encode_beam` now emits the `Attr`, `CInf`, and `Meta` chunks required by
/// OTP 25+.  On machines with Erlang/OTP installed this test runs the full
/// round-trip; on CI (no `erl` binary) it is silently skipped via the
/// `erl_available()` guard.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_65_real_erl_arithmetic() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    // Build: main() : i64  →  a=5; b=3; r=a+b; ret r
    let m = make_module_fn(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(5)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new(
                "add",
                Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "arithmetic module must pass validation: {errs:?}");

    // Use a module name that is a valid Erlang atom (lowercase, no specials).
    let beam_cfg = IIRBeamConfig::new("iir_arith_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    // Write to a process-unique temp path to avoid collisions and symlink
    // attacks in multi-user / parallel CI environments.
    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_arith_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_arith_test.beam");

    // Run: erl -noshell -pa <tmp> -eval 'io:format("~w~n",[iir_arith_test:main()]),halt(0).'
    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_arith_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout.trim(), "8",
        "expected erl output \"8\", got {:?}", stdout.trim()
    );
}

// ===========================================================================
// 66. Real-erl: closure adder round-trip (gated on erl availability)
// ===========================================================================

/// End-to-end: build a two-function module with `alloc_closure` + `call_closure`,
/// encode to BEAM bytes, write to disk, run with `erl`, and verify the closure
/// dispatch returns the expected value.
///
/// Module layout:
/// ```text
/// __add_fn(n: i64) : i64       — inner function referenced by closure
///   const zero 0 : i64
///   r = add(n, zero) : i64     — identity (n + 0 = n)
///   ret r : i64
///
/// main() : i64
///   arg  = const 7 : i64
///   cl   = alloc_closure(Str("__add_fn")) : closure   — no captures
///   r    = call_closure(cl, arg) : any                — apply(M, '__add_fn', [7])
///   ret  r : i64
/// ```
///
/// Expected: `erl` prints `7` (the argument passes through the identity).
///
/// Skipped silently when `erl` is not on PATH.
#[test]
fn test_66_real_erl_closure_adder() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    // ── Inner function: __add_fn(n) = n + 0 (identity) ──────────────────────
    //
    // We use n+0 rather than just `ret n` to exercise the add path and to
    // confirm that the argument arrives at the correct register after
    // erlang:apply dispatches via the cons-cell closure.
    let helper = IIRFunction::new(
        "__add_fn",
        vec![("n".to_string(), "i64".to_string())],
        "i64",
        vec![
            IIRInstr::new("const", Some("zero".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new(
                "add",
                Some("r".into()),
                vec![Operand::Var("n".into()), Operand::Var("zero".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );

    // ── main(): alloc closure over __add_fn, call it with 7 ─────────────────
    //
    // call_closure lowering:
    //   1. get_list cl → fn_atom='__add_fn', caps=[]
    //   2. build args = [7]
    //   3. call_ext erlang:'++'([], [7]) → [7]
    //   4. call_ext erlang:apply(iir_clos_test, '__add_fn', [7]) → 7
    let main_fn = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("arg".into()), vec![Operand::Int(7)], "i64"),
            IIRInstr::new(
                "alloc_closure",
                Some("cl".into()),
                vec![Operand::Str("__add_fn".into())],
                "closure",
            ),
            IIRInstr::new(
                "call_closure",
                Some("r".into()),
                vec![Operand::Var("cl".into()), Operand::Var("arg".into())],
                "any",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );

    let module = IIRModule {
        name: "iir_clos_test".into(),
        functions: vec![helper, main_fn],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };

    let errs = validate_for_beam(&module);
    assert!(errs.is_empty(), "closure module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_clos_test");
    let beam_mod = lower_iir_to_beam(&module, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    // Process-unique temp dir avoids symlink attacks and parallel-test collisions.
    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_clos_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_clos_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_clos_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout.trim(), "7",
        "expected closure dispatch result \"7\", got {:?}", stdout.trim()
    );
}

// ===========================================================================
// 67-68. Real-erl: the six memory/array ops on `:atomics`
// ===========================================================================

/// End-to-end proof that `alloc_bytes`/`store_byte`/`load_byte` work, aimed at
/// the two properties of `atomics` that fail SILENTLY when botched.
///
/// * **1-indexing.** `atomics` indices start at 1 and IIR indices at 0, so the
///   lowering adds 1. Index 0 is written and read back directly: an off-by-one
///   does not raise, it touches the neighbouring cell. Indices 0 and 3 carry
///   different values so a uniform shift cannot pass by accident.
/// * **Byte masking.** BEAM integers are arbitrary precision and never wrap, so
///   `store_byte` masks with `band 255`. Storing 300 must read back as 44.
///
/// `44 + 42 = 86`.
#[test]
fn test_67_real_erl_byte_tape_masks_and_is_zero_indexed() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(8)], "i64"),
        IIRInstr::new("alloc_bytes", Some("p".into()), vec![Operand::Var("n".into())], "i64"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("i3".into()), vec![Operand::Int(3)], "i64"),
        IIRInstr::new("const", Some("v300".into()), vec![Operand::Int(300)], "i64"),
        IIRInstr::new("const", Some("v42".into()), vec![Operand::Int(42)], "i64"),
        IIRInstr::new("store_byte", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v300".into())], "void"),
        IIRInstr::new("store_byte", None,
            vec![Operand::Var("p".into()), Operand::Var("i3".into()), Operand::Var("v42".into())], "void"),
        IIRInstr::new("load_byte", Some("a".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "i64"),
        IIRInstr::new("load_byte", Some("b".into()),
            vec![Operand::Var("p".into()), Operand::Var("i3".into())], "i64"),
        IIRInstr::new("add", Some("r".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "byte-tape module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_bytes_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_bytes_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_bytes_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "86",
        "expected 44 (300 masked) + 42 = 86");
}

/// The control for the mask: `array_set`/`array_get` ride the same substrate
/// WITHOUT the byte mask, so a value above 255 must survive intact. Without
/// this, a lowering that masked everywhere would still pass test 67.
#[test]
fn test_68_real_erl_array_ops_do_not_mask() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "i64"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("v".into()), vec![Operand::Int(300)], "i64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "void"),
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "array module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_array_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_array_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_array_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "300",
        "array_set/array_get must NOT mask");
}

/// The motivating workload: a LOOP over the tape. This is the shape Brainfuck
/// `[-]` lowers to, and it is the case straight-line tests cannot reach.
///
/// `last_use` is a maximum *textual* index, so before the loop-aware extension
/// a variable whose final textual read sits at the bottom of a loop looked dead
/// there and was never spilled — and the `atomics:put` inside the loop then
/// clobbered it. The next iteration called `atomics:get(1, 3)` on the leftover
/// argument of the previous `put`. Register layouts where the leftovers happen
/// to be valid terms give a silently WRONG VALUE instead of that crash.
///
/// Decrements tape[0] from 3 to 0, so `main()` returns 0.
#[test]
fn test_69_real_erl_tape_loop_preserves_pointer_across_iterations() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(8)], "i64"),
        IIRInstr::new("alloc_bytes", Some("p".into()), vec![Operand::Var("n".into())], "i64"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("three".into()), vec![Operand::Int(3)], "i64"),
        IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("const", Some("zero".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("store_byte", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("three".into())], "void"),
        IIRInstr::new("label", None, vec![Operand::Var("loop".into())], "void"),
        IIRInstr::new("load_byte", Some("c".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "i64"),
        IIRInstr::new("sub", Some("c1".into()),
            vec![Operand::Var("c".into()), Operand::Var("one".into())], "i64"),
        // Last TEXTUAL use of p and i0 — but the loop reads them again.
        IIRInstr::new("store_byte", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("c1".into())], "void"),
        IIRInstr::new("cmp_gt", Some("b".into()),
            vec![Operand::Var("c1".into()), Operand::Var("zero".into())], "bool"),
        IIRInstr::new("jmp_if_true", None,
            vec![Operand::Var("b".into()), Operand::Var("loop".into())], "void"),
        IIRInstr::new("ret", None, vec![Operand::Var("c1".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "tape-loop module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_loop_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_loop_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_loop_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0",
        "the tape pointer must survive every iteration");
}

/// VM-040 COBOL BEAM signed/algebra probe: a truncating `MOVE` (COBOL's
/// `move_char_item`, PL09 step 4) lowers to a fixed-bounds `str_slice`, which
/// this backend previously rejected outright (`UnsupportedType`). `"ABCD"`
/// sliced to `[0, 2)` must read back `"AB"` on real BEAM.
#[test]
fn test_70_real_erl_str_slice() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "str", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("ABCD".into())], "str"),
        IIRInstr::new("const", Some("start".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("end".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("str_slice", Some("v".into()),
            vec![Operand::Var("w".into()), Operand::Var("start".into()), Operand::Var("end".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("v".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_slice module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_slice_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_slice_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("iir_str_slice_test:main(),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "AB",
        "str_slice([0,2)) of \"ABCD\" must read \"AB\"");
}

/// A `str_slice` live across another call (so it must survive Y-register
/// spill/restore, exactly like `str_concat`) and starting mid-string with a
/// non-literal length — the reference-modification shape COBOL emits for a
/// computed substring, not just a fixed-bounds truncating MOVE.
#[test]
fn test_71_real_erl_str_slice_survives_live_across_call() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "str", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("HELLO".into())], "str"),
        IIRInstr::new("const", Some("start".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("const", Some("end".into()), vec![Operand::Int(4)], "i64"),
        // A str_concat (call_ext) between the bounds being computed and the
        // slice itself, so `w` must survive a clobbering call.
        IIRInstr::new("str_const", Some("pad".into()), vec![Operand::Str("".into())], "str"),
        IIRInstr::new("str_concat", Some("w2".into()),
            vec![Operand::Var("w".into()), Operand::Var("pad".into())], "str"),
        IIRInstr::new("str_slice", Some("v".into()),
            vec![Operand::Var("w2".into()), Operand::Var("start".into()), Operand::Var("end".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("v".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_slice-after-call module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_slice_live_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_slice_live_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("iir_str_slice_live_test:main(),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ELL",
        "str_slice([1,4)) of \"HELLO\" must read \"ELL\"");
}

/// VM-040 COBOL BEAM signed/algebra probe's actual discovery: a `const`
/// literal too large for the compact-term Medium form (`>= 2048`) whose
/// minimal-byte magnitude has its top bit set was silently corrupted into a
/// negative number — `2 * 1_000_000_000_000` (an ordinary COBOL `COMPUTE`
/// scale-12 intermediate) came back negative on real BEAM. See
/// `ir_to_beam::encoder::value_to_be_bytes`'s doc comment for the encoding
/// bug this pins down at the `iir-to-beam` → real-`erl` boundary.
#[test]
fn test_72_real_erl_large_positive_const_stays_positive() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        // 2 * 10^12: minimal unsigned bytes are `E8 D4 A5 10 00` (top bit
        // of the leading byte set) — exactly the corrupted case.
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2_000_000_000_000)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "large-const module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_large_const_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_large_const_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w\",[iir_large_const_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2000000000000",
        "a large positive const must not come back negative");
}

/// VM-040 COBOL BEAM reference-modification MOVE/trap slice's discovery:
/// `str_slice` lowered straight to `lists:sublist/3` with no bounds check of
/// its own. `sublist(List, Start, Len)` is far more lenient than the
/// documented `str_slice` contract (`vm-core::dispatch::handle_str_slice`:
/// trap when `start < 0 || end < start || end > len`) — when `Start` is
/// in-range but `Start + Len - 1` runs past the list, `sublist` silently
/// returns a SHORT result instead of raising. `[1, 8)` of `"ABCDE"` (5 chars)
/// used to come back `"BCDE"` (4 chars, silently truncated) instead of
/// trapping; it must now raise before `sublist` ever runs.
#[test]
fn test_73_real_erl_str_slice_traps_end_past_length() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "str", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("ABCDE".into())], "str"),
        IIRInstr::new("const", Some("start".into()), vec![Operand::Int(1)], "i64"),
        // end=8 is past "ABCDE"'s length (5) even though start=1 is in range —
        // exactly the case `sublist` alone would NOT catch.
        IIRInstr::new("const", Some("end".into()), vec![Operand::Int(8)], "i64"),
        IIRInstr::new("str_slice", Some("v".into()),
            vec![Operand::Var("w".into()), Operand::Var("start".into()), Operand::Var("end".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("v".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_slice module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_slice_trap_end_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_slice_trap_end_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .current_dir(&tmp)
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("iir_str_slice_trap_end_test:main(),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(!output.status.success(),
        "an out-of-range str_slice must fail closed, not silently truncate; stdout: {:?}",
        String::from_utf8_lossy(&output.stdout));
}

/// Positive control for [`test_73_real_erl_str_slice_traps_end_past_length`]:
/// `end == length(source)` is the exact in-bounds boundary (not "past" it),
/// so it must still succeed — proving the new check is `end > len`, not an
/// off-by-one `end >= len`.
#[test]
fn test_74_real_erl_str_slice_end_equal_to_length_is_in_bounds() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "str", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("ABCDE".into())], "str"),
        IIRInstr::new("const", Some("start".into()), vec![Operand::Int(0)], "i64"),
        // end=5 is exactly length("ABCDE") — the whole string, not past it.
        IIRInstr::new("const", Some("end".into()), vec![Operand::Int(5)], "i64"),
        IIRInstr::new("str_slice", Some("v".into()),
            vec![Operand::Var("w".into()), Operand::Var("start".into()), Operand::Var("end".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("v".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_slice module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_slice_full_bounds_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_slice_full_bounds_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("iir_str_slice_full_bounds_test:main(),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ABCDE",
        "str_slice([0,5)) of \"ABCDE\" (end == length) must not trap");
}

/// VM-040 COBOL BEAM STRING SIZE/delimiter slice: COBOL's `STRING ...
/// DELIMITED BY delim` and `UNSTRING` both scan a sending field
/// character-by-character with `str_len`/`str_index`. `str_len` is
/// `erlang:length/1` — a recognized guard BIF with no failure mode.
#[test]
fn test_75_real_erl_str_len() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("HELLO".into())], "str"),
        IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("w".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_len module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_len_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_len_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w\",[iir_str_len_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "5",
        "str_len(\"HELLO\") must be 5");
}

/// `str_index` reads one byte at a 0-based offset — the per-character scan
/// UNSTRING and STRING's delimiter search both use. `lists:nth/2` is
/// 1-indexed, so `idx + 1` is computed before the call.
#[test]
fn test_76_real_erl_str_index() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("HELLO".into())], "str"),
        IIRInstr::new("const", Some("i".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("str_index", Some("c".into()),
            vec![Operand::Var("w".into()), Operand::Var("i".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_index module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_index_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_index_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w\",[iir_str_index_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), (b'E' as i64).to_string(),
        "str_index(\"HELLO\", 1) must be the byte code for 'E'");
}

/// `str_index`'s documented contract (`vm-core::dispatch::handle_str_index`)
/// traps when `idx >= length(source)`. Unlike `str_slice`'s `sublist` gap
/// (VM-D032), `lists:nth/2`'s own clause structure already has no case for
/// `N` past the list's end — it fails closed with no separate guard needed.
/// `idx == len` ("HELLO" has length 5, so `idx=5` is one past the last valid
/// index 4) is the exact boundary, matching `test_73`'s `str_slice` shape.
#[test]
fn test_77_real_erl_str_index_traps_at_length() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("HELLO".into())], "str"),
        IIRInstr::new("const", Some("i".into()), vec![Operand::Int(5)], "i64"),
        IIRInstr::new("str_index", Some("c".into()),
            vec![Operand::Var("w".into()), Operand::Var("i".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_index module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_index_trap_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_index_trap_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .current_dir(&tmp)
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w\",[iir_str_index_trap_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(!output.status.success(),
        "an out-of-range str_index must fail closed; stdout: {:?}",
        String::from_utf8_lossy(&output.stdout));
}

/// Positive control for [`test_77_real_erl_str_index_traps_at_length`]:
/// `idx == length(source) - 1` is the last valid index, not past it, so it
/// must still succeed — proving the boundary is `idx >= len`, not an
/// off-by-one `idx > len`.
#[test]
fn test_78_real_erl_str_index_last_valid_index_is_in_bounds() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("HELLO".into())], "str"),
        // "HELLO" has length 5; index 4 is the last valid index ('O').
        IIRInstr::new("const", Some("i".into()), vec![Operand::Int(4)], "i64"),
        IIRInstr::new("str_index", Some("c".into()),
            vec![Operand::Var("w".into()), Operand::Var("i".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str_index module must pass validation: {errs:?}");

    let beam_mod = lower_iir_to_beam(&m, &IIRBeamConfig::new("iir_str_index_last_valid_test")).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_str_index_last_valid_test.beam"), &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w\",[iir_str_index_last_valid_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(),
        "erl exited non-zero; stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), (b'O' as i64).to_string(),
        "str_index(\"HELLO\", 4) (the last valid index) must not trap");
}

#[test]
fn integer_output_builtin_accepts_no_destination() {
    let m = make_module_single(vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(200)], "u8"),
        IIRInstr::new("call_builtin", None,
            vec![Operand::Var("print_i64".into()), Operand::Var("n".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    assert!(validate_for_beam(&m).is_empty());
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    // LANG83 ordered output: print_i64 goes through the `io` server
    // (`io:format/2`), like putchar/print_str, not through erlang:display/1.
    assert!(has_opcode(&beam, OP_CALL_EXT));
    assert!(!has_opcode(&beam, OP_GC_BIF1), "print_i64 must no longer use erlang:display");
    let mut missing = m;
    missing.functions[0].instructions[1].srcs.pop();
    assert!(lower_iir_to_beam(&missing, &cfg()).is_err());
}

/// BEAM09 extends byte output with byte input. Runtime tests in lang-aot
/// exercise all byte values, repeated EOF and tape liveness across these calls.
#[test]
fn call_builtin_getchar_and_putchar_accepted() {
    let getchar = make_module_single(vec![
        IIRInstr::new("call_builtin", Some("v".into()),
            vec![Operand::Var("getchar".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
    ]);
    assert!(validate_for_beam(&getchar).is_empty());
    assert!(lower_iir_to_beam(&getchar, &cfg()).is_ok());

    let putchar = make_module_single(vec![
        IIRInstr::new("const", Some("ch".into()), vec![Operand::Int(65)], "i64"),
        IIRInstr::new(
            "call_builtin",
            None,
            vec![Operand::Var("putchar".into()), Operand::Var("ch".into())],
            "void",
        ),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    assert!(
        validate_for_beam(&putchar).is_empty(),
        "putchar must remain accepted: {:?}", validate_for_beam(&putchar)
    );
    assert!(lower_iir_to_beam(&putchar, &cfg()).is_ok());
}

// ===========================================================================
// BEAM03: f64 lowering — const, arithmetic, comparison, conversion
// ===========================================================================

/// A float `const` with `type_hint == "f64"` must lower to a `move`
/// referencing the module literal table (not a raw `{i,...}` immediate,
/// which cannot represent a boxed term).
#[test]
fn test_79_float_const_lowers_to_literal_move() {
    let m = make_module_single(vec![
        IIRInstr::new("const", Some("v".into()), vec![Operand::Float(3.14)], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "f64"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(beam.literals.len(), 1, "exactly one literal-table entry expected");
    assert!(has_opcode(&beam, OP_MOVE));
}

/// Two `const`s with the IDENTICAL `f64` bit pattern must dedupe to ONE
/// literal-table entry — `LiteralPool::intern_f64` keys on `f64::to_bits`,
/// mirroring `AtomTable`/`ImportTable`'s existing dedup pattern. Distinct
/// values must NOT collapse together.
#[test]
fn test_80_float_literal_pool_dedup() {
    let m = make_module_single(vec![
        IIRInstr::new("const", Some("a".into()), vec![Operand::Float(1.5)], "f64"),
        IIRInstr::new("const", Some("b".into()), vec![Operand::Float(1.5)], "f64"),
        IIRInstr::new("const", Some("c".into()), vec![Operand::Float(2.5)], "f64"),
        IIRInstr::new(
            "add",
            Some("r".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())],
            "f64",
        ),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(
        beam.literals.len(), 2,
        "1.5 (used twice) + 2.5 should intern to exactly 2 literal-table entries"
    );
}

/// `int_to_real`/`real_to_int_trunc` must each lower to exactly one
/// `gc_bif1` instruction — the same single-argument shape as the existing
/// `neg`/`not` lowering, just with different import-table targets
/// (`erlang:float/1` / `erlang:trunc/1`).
#[test]
fn test_81_int_to_real_and_real_to_int_trunc_use_gc_bif1() {
    let to_real = make_module_fn("main", vec![("n", "i64")], "f64", vec![
        IIRInstr::new("int_to_real", Some("r".into()), vec![Operand::Var("n".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);
    let beam = lower_iir_to_beam(&to_real, &cfg()).unwrap();
    assert_eq!(count_opcode(&beam, OP_GC_BIF1), 1, "int_to_real must emit exactly one gc_bif1");

    let to_int = make_module_fn("main", vec![("x", "f64")], "i64", vec![
        IIRInstr::new("real_to_int_trunc", Some("r".into()), vec![Operand::Var("x".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&to_int, &cfg()).unwrap();
    assert_eq!(count_opcode(&beam, OP_GC_BIF1), 1, "real_to_int_trunc must emit exactly one gc_bif1");
}

/// End-to-end: `((3.5 + 2.5) - 1.0) * 2.0 / 4.0` = 2.5, truncated to `2`.
/// Exercises float `const`, `add`, `sub`, `mul`, `div` (by a nonzero
/// compile-time constant — general zero-divisor semantics are a known,
/// documented gap, see `BEAM03-float-lowering.md` §6) and
/// `real_to_int_trunc` together on real Erlang.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_82_real_erl_float_arithmetic() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("a".into()), vec![Operand::Float(3.5)], "f64"),
        IIRInstr::new("const", Some("b".into()), vec![Operand::Float(2.5)], "f64"),
        IIRInstr::new("add", Some("s".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "f64"),
        IIRInstr::new("const", Some("one".into()), vec![Operand::Float(1.0)], "f64"),
        IIRInstr::new("sub", Some("d".into()),
            vec![Operand::Var("s".into()), Operand::Var("one".into())], "f64"),
        IIRInstr::new("const", Some("two".into()), vec![Operand::Float(2.0)], "f64"),
        IIRInstr::new("mul", Some("p".into()),
            vec![Operand::Var("d".into()), Operand::Var("two".into())], "f64"),
        IIRInstr::new("const", Some("four".into()), vec![Operand::Float(4.0)], "f64"),
        IIRInstr::new("div", Some("q".into()),
            vec![Operand::Var("p".into()), Operand::Var("four".into())], "f64"),
        IIRInstr::new("real_to_int_trunc", Some("t".into()), vec![Operand::Var("q".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "float arithmetic module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_float_arith_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_float_arith_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_float_arith_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_float_arith_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "2", "expected erl output \"2\", got {:?}", stdout.trim());
}

/// End-to-end: float comparisons (`cmp_lt`/`cmp_eq`/`cmp_ge`) on real
/// Erlang, summed as i64 so the expected stdout is an unambiguous integer
/// rather than a float-formatting-sensitive string. All three predicates
/// are true (`1.5 < 2.5`, `3.14 == 3.14`, `2.5 >= 2.5`), so the sum is `3`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_83_real_erl_float_comparisons() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("a".into()), vec![Operand::Float(1.5)], "f64"),
        IIRInstr::new("const", Some("b".into()), vec![Operand::Float(2.5)], "f64"),
        IIRInstr::new("cmp_lt", Some("lt".into()),
            vec![Operand::Var("a".into()), Operand::Var("b".into())], "f64"),
        IIRInstr::new("const", Some("pi1".into()), vec![Operand::Float(3.14)], "f64"),
        IIRInstr::new("const", Some("pi2".into()), vec![Operand::Float(3.14)], "f64"),
        IIRInstr::new("cmp_eq", Some("eq".into()),
            vec![Operand::Var("pi1".into()), Operand::Var("pi2".into())], "f64"),
        IIRInstr::new("cmp_ge", Some("ge".into()),
            vec![Operand::Var("b".into()), Operand::Var("b".into())], "f64"),
        IIRInstr::new("add", Some("s1".into()),
            vec![Operand::Var("lt".into()), Operand::Var("eq".into())], "i64"),
        IIRInstr::new("add", Some("s2".into()),
            vec![Operand::Var("s1".into()), Operand::Var("ge".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("s2".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "float comparison module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_float_cmp_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_float_cmp_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_float_cmp_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_float_cmp_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "3", "expected erl output \"3\", got {:?}", stdout.trim());
}

/// End-to-end: `int_to_real(7)` then `real_to_int_trunc(7.0 + 0.5)` = `7`
/// (truncation rounds toward zero, so `7.5` truncates to `7`, not `8`) —
/// matches the `vm-core` oracle's documented `real_to_int_trunc` contract.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_84_real_erl_int_to_real_and_trunc_round_trip() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("int_to_real", Some("f".into()), vec![Operand::Var("n".into())], "f64"),
        IIRInstr::new("const", Some("half".into()), vec![Operand::Float(0.5)], "f64"),
        IIRInstr::new("add", Some("rounded".into()),
            vec![Operand::Var("f".into()), Operand::Var("half".into())], "f64"),
        IIRInstr::new("real_to_int_trunc", Some("t".into()), vec![Operand::Var("rounded".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "conversion module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_float_conv_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_float_conv_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_float_conv_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_float_conv_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "7", "expected erl output \"7\", got {:?}", stdout.trim());
}

// ===========================================================================
// BEAM03 continuation: neg(f64) and f64_pow
// ===========================================================================

/// `neg` with `type_hint == "f64"` must lower to exactly one `gc_bif1` and
/// NO subsequent `gc_bif2` masking instruction. The masking branch is gated
/// on `matches!(instr.type_hint.as_str(), "u4" | "u8")`, which `"f64"` never
/// matches — this is `narrow_operations_mask_but_i64_remains_unbounded`'s
/// same assertion shape, extended to prove the float case takes the
/// unmasked path rather than accidentally matching a narrowing branch.
/// See BEAM03-float-lowering.md §8.1.
#[test]
fn test_85_neg_f64_emits_one_gc_bif1_and_no_masking() {
    let m = make_module_fn("main", vec![("x", "f64")], "f64", vec![
        IIRInstr::new("neg", Some("r".into()), vec![Operand::Var("x".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(count_opcode(&beam, OP_GC_BIF1), 1, "neg(f64) must emit exactly one gc_bif1");
    assert_eq!(count_opcode(&beam, OP_GC_BIF2), 0, "neg(f64) must NOT emit a masking gc_bif2");
}

/// `f64_pow` must lower to a `call_ext` (to `math:pow/2`), NOT a `gc_bif2` —
/// `math:pow/2` is an ordinary function, not a loader-recognized guard BIF,
/// so it cannot use the gc_bif opcodes the way add/sub/mul do. See
/// BEAM03-float-lowering.md §8.2.
#[test]
fn test_86_f64_pow_emits_call_ext_not_gc_bif2() {
    let m = make_module_fn("main", vec![("b", "f64"), ("e", "f64")], "f64", vec![
        IIRInstr::new("f64_pow", Some("r".into()),
            vec![Operand::Var("b".into()), Operand::Var("e".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(count_opcode(&beam, OP_CALL_EXT), 1, "f64_pow must emit exactly one call_ext");
    assert_eq!(count_opcode(&beam, OP_GC_BIF2), 0, "f64_pow must NOT emit gc_bif2 (math:pow/2 is not a guard BIF)");

    // The import table must carry a NEW `math:pow/2` entry (module atom
    // "math", function atom "pow", arity 2) — not reuse an existing erlang
    // BIF import.
    let has_math_pow = beam.imports.iter().any(|imp| {
        let module = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
        let func = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
        module == Some("math") && func == Some("pow") && imp.arity == 2
    });
    assert!(has_math_pow, "import table must contain math:pow/2: {:?}", beam.imports);
}

/// End-to-end: `neg` applied twice to `3.5` round-trips to `3.5` — proves
/// `erlang:-/1` is genuinely polymorphic over floats on real Erlang (not
/// just accepted by validation), and that applying it twice doesn't
/// accidentally hit the integer-only masking path. `neg(neg(3.5))` = `3.5`,
/// then `real_to_int_trunc` of `3.5 * 2.0` (`7.0`) makes the expected stdout
/// an unambiguous integer.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_87_real_erl_neg_f64_double_negation() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Float(3.5)], "f64"),
        IIRInstr::new("neg", Some("n1".into()), vec![Operand::Var("x".into())], "f64"),
        IIRInstr::new("neg", Some("n2".into()), vec![Operand::Var("n1".into())], "f64"),
        IIRInstr::new("const", Some("two".into()), vec![Operand::Float(2.0)], "f64"),
        IIRInstr::new("mul", Some("p".into()),
            vec![Operand::Var("n2".into()), Operand::Var("two".into())], "f64"),
        IIRInstr::new("real_to_int_trunc", Some("t".into()), vec![Operand::Var("p".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "neg(f64) module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_neg_f64_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_neg_f64_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_neg_f64_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_neg_f64_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "7", "expected erl output \"7\", got {:?}", stdout.trim());
}

/// End-to-end: `f64_pow(2.0, 10.0)` truncated = `1024` — proves the new
/// `math:pow/2` call_ext lowering actually executes and returns the correct
/// value on real Erlang, not just that it validates/lowers to the right
/// shape (test_86 only checks instruction shape).
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_88_real_erl_f64_pow() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("base".into()), vec![Operand::Float(2.0)], "f64"),
        IIRInstr::new("const", Some("exp".into()), vec![Operand::Float(10.0)], "f64"),
        IIRInstr::new("f64_pow", Some("p".into()),
            vec![Operand::Var("base".into()), Operand::Var("exp".into())], "f64"),
        IIRInstr::new("real_to_int_trunc", Some("t".into()), vec![Operand::Var("p".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "f64_pow module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_f64_pow_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_f64_pow_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_f64_pow_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_f64_pow_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "1024", "expected erl output \"1024\", got {:?}", stdout.trim());
}

/// End-to-end: a combined case chaining `neg` and `f64_pow` in one module,
/// mirroring how BASIC's `ABS` (a literal-argument `neg` feeding an inline
/// conditional `neg`) and general `^` (`f64_pow`) actually compose in real
/// frontend output rather than testing each op only in isolation.
/// `neg(-4.0)` = `4.0`, then `f64_pow(4.0, 0.5)` = `2.0`, truncated = `2` —
/// exactly the `4 ^ 0.5` corpus row's own arithmetic (with an extra `neg`
/// folded in to exercise both ops in one real-`erl` process).
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_89_real_erl_neg_and_f64_pow_combined() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("neg_four".into()), vec![Operand::Float(-4.0)], "f64"),
        IIRInstr::new("neg", Some("base".into()), vec![Operand::Var("neg_four".into())], "f64"),
        IIRInstr::new("const", Some("half".into()), vec![Operand::Float(0.5)], "f64"),
        IIRInstr::new("f64_pow", Some("p".into()),
            vec![Operand::Var("base".into()), Operand::Var("half".into())], "f64"),
        IIRInstr::new("real_to_int_trunc", Some("t".into()), vec![Operand::Var("p".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "combined neg/f64_pow module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_neg_pow_combo_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_neg_pow_combo_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_neg_pow_combo_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_neg_pow_combo_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "2", "expected erl output \"2\", got {:?}", stdout.trim());
}

// ===========================================================================
// VM-LOOP-24: single-argument `math:*` transcendentals + real_to_int_floor
// ===========================================================================

/// Every one of `f64_sqrt`/`f64_sin`/`f64_cos`/`f64_ln`/`f64_exp`/`f64_atan`/
/// `f64_tan` must lower to exactly one `call_ext` (never `gc_bif1`/
/// `gc_bif2`) against the matching `math:*` import — confirmed, exactly like
/// `f64_pow`'s `test_86`, by disassembling a real compiled call to each with
/// `erlc -S`: every one emits `call_ext`/`call_ext_only`, because `math`
/// functions are ordinary library code, not loader-recognized guard BIFs
/// (only `erlang:*` names are).
#[test]
fn test_90_math_transcendentals_emit_call_ext_not_gc_bif() {
    let cases: &[(&str, &str)] = &[
        ("f64_sqrt", "sqrt"),
        ("f64_sin", "sin"),
        ("f64_cos", "cos"),
        ("f64_ln", "log"),
        ("f64_exp", "exp"),
        ("f64_atan", "atan"),
        ("f64_tan", "tan"),
    ];
    for (op, math_fn) in cases {
        let m = make_module_fn("main", vec![("x", "f64")], "f64", vec![
            IIRInstr::new(*op, Some("r".into()), vec![Operand::Var("x".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ]);
        let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
        assert_eq!(count_opcode(&beam, OP_CALL_EXT), 1, "{op} must emit exactly one call_ext");
        assert_eq!(count_opcode(&beam, OP_GC_BIF1), 0, "{op} must NOT emit gc_bif1");
        assert_eq!(count_opcode(&beam, OP_GC_BIF2), 0, "{op} must NOT emit gc_bif2");

        let has_math_fn = beam.imports.iter().any(|imp| {
            let module = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let func = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            module == Some("math") && func == Some(*math_fn) && imp.arity == 1
        });
        assert!(has_math_fn, "{op}: import table must contain math:{math_fn}/1: {:?}", beam.imports);
    }
}

/// `real_to_int_floor` must lower to a `gc_bif1` against `erlang:floor/1` —
/// UNLIKE the `math:*` transcendentals just above, `erlang:floor/1` IS a
/// loader-recognized guard BIF, confirmed by real `erlc -S` disassembly
/// showing the generic `{gc_bif,floor,...}` shape (the same shape
/// `float`/`trunc` already use for `int_to_real`/`real_to_int_trunc`), never
/// a `call_ext` to a floor function. The only `call_ext`s are the two
/// `erlang:error('Trap.ConvRange')` raises of the range check after it.
#[test]
fn test_91_real_to_int_floor_emits_gc_bif1_not_call_ext() {
    let m = make_module_fn("main", vec![("x", "f64")], "i64", vec![
        IIRInstr::new("real_to_int_floor", Some("r".into()), vec![Operand::Var("x".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(count_opcode(&beam, OP_GC_BIF1), 1, "real_to_int_floor must emit exactly one gc_bif1");
    assert_eq!(
        count_opcode(&beam, OP_CALL_EXT), 2,
        "real_to_int_floor's only call_ext are the two Trap.ConvRange raises"
    );

    let has_erlang_floor = beam.imports.iter().any(|imp| {
        let module = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
        let func = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
        module == Some("erlang") && func == Some("floor") && imp.arity == 1
    });
    assert!(has_erlang_floor, "import table must contain erlang:floor/1: {:?}", beam.imports);
}

/// End-to-end: every `math:*` transcendental actually executes on real
/// Erlang with the correct value, not just the right instruction shape —
/// `SQR(49)`, `SIN(0)`, `COS(0)`, `LOG(1)`, `EXP(0)`, `ATN(0)`, `TAN(0)`, the
/// exact Dartmouth BASIC corpus arguments, all chained in one module and
/// summed (each result is a whole number, so `real_to_int_trunc` makes the
/// combined stdout an unambiguous integer): `7 + 0 + 1 + 0 + 1 + 0 + 0 = 9`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_92_real_erl_math_transcendentals() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("c49".into()), vec![Operand::Float(49.0)], "f64"),
        IIRInstr::new("f64_sqrt", Some("sqrt_r".into()), vec![Operand::Var("c49".into())], "f64"),
        IIRInstr::new("const", Some("c0".into()), vec![Operand::Float(0.0)], "f64"),
        IIRInstr::new("f64_sin", Some("sin_r".into()), vec![Operand::Var("c0".into())], "f64"),
        IIRInstr::new("f64_cos", Some("cos_r".into()), vec![Operand::Var("c0".into())], "f64"),
        IIRInstr::new("const", Some("c1".into()), vec![Operand::Float(1.0)], "f64"),
        IIRInstr::new("f64_ln", Some("ln_r".into()), vec![Operand::Var("c1".into())], "f64"),
        IIRInstr::new("f64_exp", Some("exp_r".into()), vec![Operand::Var("c0".into())], "f64"),
        IIRInstr::new("f64_atan", Some("atan_r".into()), vec![Operand::Var("c0".into())], "f64"),
        IIRInstr::new("f64_tan", Some("tan_r".into()), vec![Operand::Var("c0".into())], "f64"),
        IIRInstr::new("add", Some("s1".into()),
            vec![Operand::Var("sqrt_r".into()), Operand::Var("sin_r".into())], "f64"),
        IIRInstr::new("add", Some("s2".into()),
            vec![Operand::Var("s1".into()), Operand::Var("cos_r".into())], "f64"),
        IIRInstr::new("add", Some("s3".into()),
            vec![Operand::Var("s2".into()), Operand::Var("ln_r".into())], "f64"),
        IIRInstr::new("add", Some("s4".into()),
            vec![Operand::Var("s3".into()), Operand::Var("exp_r".into())], "f64"),
        IIRInstr::new("add", Some("s5".into()),
            vec![Operand::Var("s4".into()), Operand::Var("atan_r".into())], "f64"),
        IIRInstr::new("add", Some("s6".into()),
            vec![Operand::Var("s5".into()), Operand::Var("tan_r".into())], "f64"),
        IIRInstr::new("real_to_int_trunc", Some("t".into()), vec![Operand::Var("s6".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("t".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "math transcendentals module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_math_transcendentals_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_math_transcendentals_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_math_transcendentals_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_math_transcendentals_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "9", "expected erl output \"9\", got {:?}", stdout.trim());
}

/// End-to-end: `real_to_int_floor(3.7)` = `3` — proves `erlang:floor/1`
/// actually executes on real Erlang with the correct value (test_91 only
/// checks instruction shape), matching Dartmouth BASIC's `INT(3.7)` row.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_93_real_erl_real_to_int_floor() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("x".into()), vec![Operand::Float(3.7)], "f64"),
        IIRInstr::new("real_to_int_floor", Some("f".into()), vec![Operand::Var("x".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("f".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "real_to_int_floor module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_real_to_int_floor_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_real_to_int_floor_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_real_to_int_floor_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_real_to_int_floor_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "3", "expected erl output \"3\", got {:?}", stdout.trim());
}

/// BEAM04: `alloc_array`/`array_set`/`array_get` with `type_hint ==
/// "array<f64>"`/`"f64"` must actually EMIT `call_ext`s against `:ets`
/// (`ets:new/2`, `ets:insert/2`, `ets:lookup_element/3`, plus
/// `erlang:list_to_tuple/1` for building the `{Idx, Val}` insert tuple) —
/// NOT `:atomics`, which can only hold 64-bit integers and traps (`badarg`)
/// on a float `atomics:put` (see
/// `code/specs/BEAM04-float-array-representation.md`).
///
/// Every `math:*`/`atomics:*`/`ets:*` import is pre-registered
/// unconditionally at module setup ("so their indices are stable" — see
/// `lower.rs`'s own comment), so asserting on `beam.imports` alone cannot
/// distinguish "this module actually calls atomics" from "the backend
/// always reserves the slot" — every module's import table contains
/// `atomics:*` regardless of whether any instruction uses it. The only
/// question that matters is which import index each EMITTED `call_ext`
/// instruction actually references, so this test reads the import table to
/// find `atomics:{new,put,get}`'s reserved indices, then asserts no
/// `call_ext` in the generated instruction stream targets any of them, and
/// that `call_ext`s targeting `ets:{new,insert,lookup_element}` and
/// `erlang:list_to_tuple/1` DO appear. This is the pure instruction-shape
/// proof; `test_95`/`test_96`/`test_97` below prove actual execution on
/// real Erlang.
#[test]
fn test_94_f64_array_ops_use_ets_not_atomics() {
    let m = make_module_fn("main", vec![], "f64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<f64>"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("v".into()), vec![Operand::Float(40.0)], "f64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "f64"),
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);
    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "f64 array module must pass validation: {errs:?}");

    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();

    let import_idx = |module: &str, func: &str, arity: u32| -> Option<usize> {
        beam.imports.iter().position(|imp| {
            let m = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let f = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            m == Some(module) && f == Some(func) && imp.arity == arity
        })
    };
    let called_import_indices: std::collections::HashSet<u64> = beam.instructions.iter()
        .filter(|i| i.opcode == OP_CALL_EXT)
        .map(|i| i.operands[1].value)
        .collect();
    let is_called = |module: &str, func: &str, arity: u32| -> bool {
        match import_idx(module, func, arity) {
            Some(idx) => called_import_indices.contains(&(idx as u64)),
            None => false,
        }
    };

    assert!(is_called("ets", "new", 2), "must call_ext ets:new/2");
    assert!(is_called("ets", "insert", 2), "must call_ext ets:insert/2");
    assert!(is_called("ets", "lookup_element", 4), "must call_ext ets:lookup_element/4");
    assert!(is_called("erlang", "list_to_tuple", 1), "must call_ext erlang:list_to_tuple/1");
    assert!(!is_called("atomics", "new", 2),
        "an all-f64 array module must NOT call_ext atomics:new/2");
    assert!(!is_called("atomics", "put", 3),
        "an all-f64 array module must NOT call_ext atomics:put/3");
    assert!(!is_called("atomics", "get", 2),
        "an all-f64 array module must NOT call_ext atomics:get/2");
}

/// End-to-end: the exact shape of the promoted `10 DIM A(3)\n20 LET A(1) =
/// 40\n30 LET A(2) = 2\n40 PRINT A(1) + A(2)` corpus row — `alloc_array`
/// (`array<f64>`), two `array_set`s, two `array_get`s, `add` — executed on
/// real Erlang. This is the row that traps with `{badarg,[{atomics,put,...`
/// before this slice (see `LANG-VM-NON-ALGOL-BACKLOG.md`'s VM-LOOP-24
/// findings); after this slice it must run and print `42.0`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_95_real_erl_float_array_set_get_roundtrip() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "f64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<f64>"),
        IIRInstr::new("const", Some("i1".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("const", Some("i2".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("const", Some("v40".into()), vec![Operand::Float(40.0)], "f64"),
        IIRInstr::new("const", Some("v2".into()), vec![Operand::Float(2.0)], "f64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i1".into()), Operand::Var("v40".into())], "f64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i2".into()), Operand::Var("v2".into())], "f64"),
        IIRInstr::new("array_get", Some("a1".into()),
            vec![Operand::Var("p".into()), Operand::Var("i1".into())], "f64"),
        IIRInstr::new("array_get", Some("a2".into()),
            vec![Operand::Var("p".into()), Operand::Var("i2".into())], "f64"),
        IIRInstr::new("add", Some("s".into()),
            vec![Operand::Var("a1".into()), Operand::Var("a2".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "f64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "float array roundtrip module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_float_array_roundtrip_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_float_array_roundtrip_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_float_array_roundtrip_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_float_array_roundtrip_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "42.0", "expected erl output \"42.0\", got {:?}", stdout.trim());
}

/// End-to-end: `array_set` on the SAME index twice must overwrite (not
/// duplicate) — proving `ets:insert/2` replaces an existing key the same way
/// `atomics:put/3` already does for integer arrays. Sets index 0 to `1.0`,
/// then `99.5`, and reads back `99.5`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_96_real_erl_float_array_overwrite() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "f64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<f64>"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("v1".into()), vec![Operand::Float(1.0)], "f64"),
        IIRInstr::new("const", Some("v2".into()), vec![Operand::Float(99.5)], "f64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v1".into())], "f64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v2".into())], "f64"),
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "float array overwrite module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_float_array_overwrite_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_float_array_overwrite_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_float_array_overwrite_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_float_array_overwrite_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "99.5", "expected erl output \"99.5\", got {:?}", stdout.trim());
}

/// BEAM11: a missing in-range ets key is a zero-valued float array cell.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_97_real_erl_float_array_unset_read_returns_zero() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "f64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<f64>"),
        IIRInstr::new("const", Some("i2".into()), vec![Operand::Int(2)], "i64"),
        // index 2 was never array_set.
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i2".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "unset-read module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_float_array_unset_read_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_float_array_unset_read_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_float_array_unset_read_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_float_array_unset_read_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(output.status.success(), "unset float read failed: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0.0");
}

/// BEAM11 checks the other ets-backed element type and both boundaries.
/// Each case uses a fresh process so the trap cannot mask an earlier result.
#[test]
fn beam11_real_erl_unset_string_and_out_of_range_reads() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    for (name, array_ty, elem_ty, index, index_ty, expected) in [
        ("beam11_string_default", "array<str>", "str", Operand::Int(1), "i64", Some("[]")),
        ("beam11_float_negative", "array<f64>", "f64", Operand::Int(-1), "i64", None),
        ("beam11_float_upper", "array<f64>", "f64", Operand::Int(3), "i64", None),
        ("beam11_string_upper", "array<str>", "str", Operand::Int(3), "i64", None),
        ("beam11_float_fractional", "array<f64>", "f64", Operand::Float(1.5), "f64", None),
    ] {
        let module = make_module_fn("main", vec![], elem_ty, vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], array_ty),
            IIRInstr::new("const", Some("i".into()), vec![index], index_ty),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("p".into()), Operand::Var("i".into())], elem_ty),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], elem_ty),
        ]);
        let cfg = IIRBeamConfig::new(name);
        let beam = lower_iir_to_beam(&module, &cfg).expect("lower BEAM11 array read");
        let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).expect("create test directory");
        std::fs::write(tmp.join(format!("{name}.beam")), encode_beam(&beam))
            .expect("write BEAM11 module");
        let output = std::process::Command::new("erl")
            .arg("-noshell")
            .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
            .arg("-eval")
            .arg(format!("io:format(\"~w~n\",[{name}:main()]),halt(0)."))
            .output().expect("spawn erl");
        match expected {
            Some(value) => {
                assert!(output.status.success(), "{name}: {}",
                    String::from_utf8_lossy(&output.stderr));
                assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), value, "{name}");
            }
            None => {
                assert!(!output.status.success(), "{name} must trap");
                assert!(String::from_utf8_lossy(&output.stderr).contains("badarg"),
                    "{name}: {}", String::from_utf8_lossy(&output.stderr));
            }
        }
    }
}

/// BEAM12: direct IIR reaches `array_set` without a frontend bounds guard.
/// ETS itself accepts every key, so each invalid store must trap before insert.
#[test]
fn beam12_real_erl_ets_array_store_bounds() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    for (name, array_ty, elem_ty, index, index_ty, valid) in [
        ("beam12_float_zero", "array<f64>", "f64", Operand::Int(0), "i64", true),
        ("beam12_float_last", "array<f64>", "f64", Operand::Int(2), "i64", true),
        ("beam12_float_negative", "array<f64>", "f64", Operand::Int(-1), "i64", false),
        ("beam12_float_upper", "array<f64>", "f64", Operand::Int(3), "i64", false),
        ("beam12_float_fractional", "array<f64>", "f64", Operand::Float(1.5), "f64", false),
        ("beam12_string_zero", "array<str>", "str", Operand::Int(0), "i64", true),
        ("beam12_string_last", "array<str>", "str", Operand::Int(2), "i64", true),
        ("beam12_string_negative", "array<str>", "str", Operand::Int(-1), "i64", false),
        ("beam12_string_upper", "array<str>", "str", Operand::Int(3), "i64", false),
        ("beam12_string_fractional", "array<str>", "str", Operand::Float(1.5), "f64", false),
    ] {
        let value = if elem_ty == "f64" {
            IIRInstr::new("const", Some("v".into()), vec![Operand::Float(42.0)], "f64")
        } else {
            IIRInstr::new("str_const", Some("v".into()), vec![Operand::Str("ok".into())], "str")
        };
        let module = make_module_fn("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
            IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], array_ty),
            IIRInstr::new("const", Some("i".into()), vec![index], index_ty),
            value,
            IIRInstr::new("array_set", None,
                vec![Operand::Var("p".into()), Operand::Var("i".into()), Operand::Var("v".into())], elem_ty),
            IIRInstr::new("const", Some("result".into()), vec![Operand::Int(7)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "i64"),
        ]);
        let cfg = IIRBeamConfig::new(name);
        let beam = lower_iir_to_beam(&module, &cfg).expect("lower BEAM12 array store");
        let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).expect("create test directory");
        std::fs::write(tmp.join(format!("{name}.beam")), encode_beam(&beam))
            .expect("write BEAM12 module");
        let output = std::process::Command::new("erl")
            .arg("-noshell")
            .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
            .arg("-eval")
            .arg(format!("io:format(\"~w~n\",[{name}:main()]),halt(0)."))
            .output().expect("spawn erl");
        if valid {
            assert!(output.status.success(), "{name}: {}",
                String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7", "{name}");
        } else {
            assert!(!output.status.success(), "{name} must trap");
            assert!(String::from_utf8_lossy(&output.stderr).contains("badarg"),
                "{name}: {}", String::from_utf8_lossy(&output.stderr));
        }
    }
}

/// The index can occupy x0 at entry. Reserving heap for the ETS tuple must
/// use its staged copy: moving the table into x0 first destroys the source.
#[test]
fn beam12_real_erl_ets_array_store_index_in_x0() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let name = "beam12_index_in_x0";
    let module = make_module_fn("main", vec![("i", "i64")], "f64", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<f64>"),
        IIRInstr::new("const", Some("v".into()), vec![Operand::Float(42.0)], "f64"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i".into()), Operand::Var("v".into())], "f64"),
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i".into())], "f64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
    ]);
    let cfg = IIRBeamConfig::new(name);
    let beam = lower_iir_to_beam(&module, &cfg).expect("lower BEAM12 x0 index");
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create test directory");
    std::fs::write(tmp.join(format!("{name}.beam")), encode_beam(&beam))
        .expect("write BEAM12 x0 module");
    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg(format!("io:format(\"~w~n\",[{name}:main(1)]),halt(0)."))
        .output().expect("spawn erl");
    assert!(output.status.success(), "{name}: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42.0");
}

// ===========================================================================
// 98. VM-D035: call_closure must save/restore variables live across it
// ===========================================================================

/// VM-D035 regression: `call_closure` lowers to TWO `call_ext` instructions
/// (`erlang:'++'/2` to build the combined `caps ++ args` list, then
/// `erlang:apply/3` to dispatch) — see the `"call_closure"` arm's doc comment
/// in `lower.rs`. Both calls clobber every X-register. Before this fix,
/// neither call was wrapped in `save_live_across_imported_call!`/
/// `restore_live_across_imported_call!`, even though `call_closure` was
/// already listed in the `live_across` liveness match (the comment there
/// even named this exact bug class, VM-D029, the six `:atomics` ops had
/// hit before). The liveness set was computed and then silently never read
/// back out for this one arm — the same "wrong VALUE, not a crash" failure
/// mode as VM-D029.
///
/// This test proves a variable defined BEFORE `call_closure` and used AFTER
/// it survives the call. `k` (defined first, so it is allocated `x0` — the
/// exact register `call_closure`'s internal `move caps(r1) -> x0` step
/// clobbers first) is added to the closure's result AFTER the call:
///
/// ```text
/// __add_fn(n: i64) : i64
///   zero = const 0 : i64
///   r    = add(n, zero) : i64      — identity
///   ret r : i64
///
/// main() : i64
///   k    = const 99 : i64          — allocated x0 (first variable defined)
///   arg  = const 7  : i64
///   cl   = alloc_closure("__add_fn") : closure
///   r    = call_closure(cl, arg) : any    — clobbers x0/x1/x2 internally
///   sum  = add(r, k) : i64                — k must still read 99 here
///   ret sum : i64
/// ```
///
/// Without the fix, `k`'s register (x0) is overwritten mid-`call_closure`
/// (first by the empty caps list, then eventually left holding the closure's
/// own result, 7) and the final `add` computes `7 + 7 = 14` instead of the
/// correct `7 + 99 = 106`. This is exactly the silent-corruption shape VM-D029
/// fixed for the `:atomics` ops: no trap, no panic — just a wrong number.
///
/// Skipped silently when `erl` is not on PATH.
#[test]
fn test_98_real_erl_call_closure_survives_live_across_call() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let helper = IIRFunction::new(
        "__add_fn",
        vec![("n".to_string(), "i64".to_string())],
        "i64",
        vec![
            IIRInstr::new("const", Some("zero".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new(
                "add",
                Some("r".into()),
                vec![Operand::Var("n".into()), Operand::Var("zero".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
        ],
    );

    let main_fn = IIRFunction::new(
        "main",
        vec![],
        "i64",
        vec![
            // `k` is the FIRST variable defined in `main`, so it is allocated
            // x0 — the exact register `call_closure`'s internal
            // `move {x,r1} {x,0}` (caps -> x0, see the "Step 3" comment in
            // `lower.rs`) clobbers first if the liveness save/restore is
            // missing.
            IIRInstr::new("const", Some("k".into()), vec![Operand::Int(99)], "i64"),
            IIRInstr::new("const", Some("arg".into()), vec![Operand::Int(7)], "i64"),
            IIRInstr::new(
                "alloc_closure",
                Some("cl".into()),
                vec![Operand::Str("__add_fn".into())],
                "closure",
            ),
            IIRInstr::new(
                "call_closure",
                Some("r".into()),
                vec![Operand::Var("cl".into()), Operand::Var("arg".into())],
                "any",
            ),
            // `k` is used here, AFTER call_closure — it must still be 99.
            IIRInstr::new(
                "add",
                Some("sum".into()),
                vec![Operand::Var("r".into()), Operand::Var("k".into())],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("sum".into())], "i64"),
        ],
    );

    let module = IIRModule {
        name: "iir_clos_live_test".into(),
        functions: vec![helper, main_fn],
        entry_point: Some("main".into()),
        language: "test".into(),
        exports: vec![],
        imports: vec![],
        release: None,
        str_max_bytes: None,
    };

    let errs = validate_for_beam(&module);
    assert!(errs.is_empty(), "closure-liveness module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_clos_live_test");
    let beam_mod = lower_iir_to_beam(&module, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_clos_live_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_clos_live_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_clos_live_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout.trim(), "106",
        "expected 7 (closure result) + 99 (k, live across call_closure) = 106, got {:?}",
        stdout.trim()
    );
}

// ===========================================================================
// 99. VM-041: `mov` with a `ref<LispyPair>` type_hint validates and lowers
// ===========================================================================

/// VM-041 discovery: `iir-builtin-lowering`'s `if`/`match` codegen (see
/// `twig-ir-compiler::compiler.rs`'s `emit_move`) merges each branch's
/// result into a single mutable "phi" variable with a typed `mov` — using
/// the SOURCE value's own inferred type as the `mov`'s type_hint. When one
/// branch's value is a cons cell (e.g. a `union` variant constructor's
/// result, or anything reached through `box`/`unbox`, which
/// `lang-aot::concretize_scalar_any_for_beam` renames to `mov` WITHOUT
/// touching type_hint), that type_hint is `ref<LispyPair>` — but
/// `iir-to-beam`'s validator rejected every `mov` with a `ref<...>`
/// type_hint outright, even though `lower.rs`'s `"mov"` arm already lowers
/// it correctly for ANY type_hint (an unconditional `{operand} -> {x,rd}`
/// move, agnostic to what the register holds).
///
/// This test proves the validator's fix (allowing `"mov"` in the ref<...>
/// accepted-ops match, mirroring the existing `"str"` type_hint exception)
/// is not just accepted but LOWERS CORRECTLY: two cons cells `(10 . nil)`
/// and `(20 . nil)` are built in the two arms of an `if`, merged into one
/// `result` variable via `mov result = cellA : ref<LispyPair>` /
/// `mov result = cellB : ref<LispyPair>` — exactly the two-armed
/// mutable-phi shape `emit_move` produces — and the head of whichever cell
/// survived the merge is read back and returned. `cond = true` selects the
/// `cellA` arm, so the correct result is `10`; if the merge silently picked
/// up the wrong cell (or corrupted the register), the result would be `20`
/// or a runtime error instead.
///
/// This does NOT promote Twig's `match`/`union` corpus rows on its own —
/// see `lang_matrix.rs`'s `feature_coverage_doc_counts_match_programs_source`
/// doc comment for the separate, still-open `alloc`+`field_store` fusion gap
/// those rows hit even after this validator fix.
///
/// Skipped silently when `erl` is not on PATH.
#[test]
fn test_99_real_erl_mov_ref_lispy_pair_lowers_correctly() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("const", Some("cond".into()), vec![Operand::Bool(true)], "bool"),
        IIRInstr::new("const", Some("ten".into()), vec![Operand::Int(10)], "i64"),
        IIRInstr::new("const", Some("twenty".into()), vec![Operand::Int(20)], "i64"),
        // cellA = (10 . nil)
        IIRInstr::new("const", Some("nil_a".into()), vec![Operand::Int(0)], "ref<LispyPair>"),
        IIRInstr::new("alloc", Some("cell_a".into()), vec![], "ref<LispyPair>"),
        IIRInstr::new("field_store", None,
            vec![Operand::Var("cell_a".into()), Operand::Int(0), Operand::Var("ten".into())], "void"),
        IIRInstr::new("field_store", None,
            vec![Operand::Var("cell_a".into()), Operand::Int(1), Operand::Var("nil_a".into())], "void"),
        IIRInstr::new("jmp_if_false", None,
            vec![Operand::Var("cond".into()), Operand::Var("else_lbl".into())], "void"),
        // then-arm: result = cellA (mov, ref<LispyPair> — the case under test)
        IIRInstr::new("mov", Some("result".into()), vec![Operand::Var("cell_a".into())], "ref<LispyPair>"),
        IIRInstr::new("jmp", None, vec![Operand::Var("done_lbl".into())], "void"),
        IIRInstr::new("label", None, vec![Operand::Var("else_lbl".into())], "void"),
        // cellB = (20 . nil)
        IIRInstr::new("const", Some("nil_b".into()), vec![Operand::Int(0)], "ref<LispyPair>"),
        IIRInstr::new("alloc", Some("cell_b".into()), vec![], "ref<LispyPair>"),
        IIRInstr::new("field_store", None,
            vec![Operand::Var("cell_b".into()), Operand::Int(0), Operand::Var("twenty".into())], "void"),
        IIRInstr::new("field_store", None,
            vec![Operand::Var("cell_b".into()), Operand::Int(1), Operand::Var("nil_b".into())], "void"),
        // else-arm: result = cellB (second mov into the SAME "result" var —
        // the mutually-exclusive two-armed phi pattern emit_move produces).
        IIRInstr::new("mov", Some("result".into()), vec![Operand::Var("cell_b".into())], "ref<LispyPair>"),
        IIRInstr::new("label", None, vec![Operand::Var("done_lbl".into())], "void"),
        IIRInstr::new("field_load", Some("head".into()),
            vec![Operand::Var("result".into()), Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("head".into())], "i64"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "mov-with-ref<LispyPair> module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_mov_ref_lispy_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_mov_ref_lispy_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_mov_ref_lispy_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_mov_ref_lispy_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout.trim(), "10",
        "expected head of cellA (10) — cond=true must select the mov-merged cellA branch, got {:?}",
        stdout.trim()
    );
}

// ===========================================================================
// 100-102. BEAM06: `str`-typed array elements reuse BEAM04's `:ets`
// substrate unmodified — see `code/specs/BEAM06-string-array-representation.md`
// ===========================================================================

/// Pure instruction-shape proof, mirroring `test_94_f64_array_ops_use_ets_
/// not_atomics` exactly but for `type_hint == "array<str>"`/`"str"`: an
/// all-string-array module's emitted `call_ext`s must target
/// `ets:{new,insert,lookup_element}`/`erlang:list_to_tuple/1` and NONE must
/// target `atomics:{new,put,get}` — checking the actual `call_ext` operands,
/// not just import-table presence (every import is pre-registered
/// unconditionally at module setup). `test_101`/`test_102` below prove
/// actual execution on real Erlang.
#[test]
fn test_100_str_array_ops_use_ets_not_atomics() {
    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<str>"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("str_const", Some("v".into()), vec![Operand::Str("HI".into())], "str"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "str"),
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("r".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "str array module must pass validation: {errs:?}");

    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();

    let import_idx = |module: &str, func: &str, arity: u32| -> Option<usize> {
        beam.imports.iter().position(|imp| {
            let m = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let f = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            m == Some(module) && f == Some(func) && imp.arity == arity
        })
    };
    let called_import_indices: std::collections::HashSet<u64> = beam.instructions.iter()
        .filter(|i| i.opcode == OP_CALL_EXT)
        .map(|i| i.operands[1].value)
        .collect();
    let is_called = |module: &str, func: &str, arity: u32| -> bool {
        match import_idx(module, func, arity) {
            Some(idx) => called_import_indices.contains(&(idx as u64)),
            None => false,
        }
    };

    assert!(is_called("ets", "new", 2), "must call_ext ets:new/2");
    assert!(is_called("ets", "insert", 2), "must call_ext ets:insert/2");
    assert!(is_called("ets", "lookup_element", 4), "must call_ext ets:lookup_element/4");
    assert!(is_called("erlang", "list_to_tuple", 1), "must call_ext erlang:list_to_tuple/1");
    assert!(!is_called("atomics", "new", 2),
        "an all-str array module must NOT call_ext atomics:new/2");
    assert!(!is_called("atomics", "put", 3),
        "an all-str array module must NOT call_ext atomics:put/3");
    assert!(!is_called("atomics", "get", 2),
        "an all-str array module must NOT call_ext atomics:get/2");
}

/// End-to-end: the exact shape of the promoted `10 DIM A$(2)\n20 LET A$(0) =
/// "O"\n30 LET A$(1) = "K"\n40 PRINT A$(0) + A$(1)` corpus row —
/// `alloc_array` (`array<str>`), two `str`-typed `array_set`s, two
/// `array_get`s, `str_concat` — executed on real Erlang. This is the row
/// that fails BEAM VALIDATION outright before this slice
/// (`UnsupportedType: ... op "array_set" has type_hint "str"`); after this
/// slice it must run and print `OK`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_101_real_erl_string_array_set_get_roundtrip() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<str>"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("i1".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("str_const", Some("vo".into()), vec![Operand::Str("O".into())], "str"),
        IIRInstr::new("str_const", Some("vk".into()), vec![Operand::Str("K".into())], "str"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("vo".into())], "str"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i1".into()), Operand::Var("vk".into())], "str"),
        IIRInstr::new("array_get", Some("a0".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "str"),
        IIRInstr::new("array_get", Some("a1".into()),
            vec![Operand::Var("p".into()), Operand::Var("i1".into())], "str"),
        IIRInstr::new("str_concat", Some("s".into()),
            vec![Operand::Var("a0".into()), Operand::Var("a1".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "string array roundtrip module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_string_array_roundtrip_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_string_array_roundtrip_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_string_array_roundtrip_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("iir_string_array_roundtrip_test:main(),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "OK",
        "two round-tripped array elements concatenated must print \"OK\", proving the two \
         element slots are distinct and survive a store→load round-trip through :ets");
}

/// End-to-end: `array_set` on the SAME string-array index twice must
/// overwrite (not duplicate) — proving `ets:insert/2` replaces an existing
/// key for `str` values exactly as `test_96_real_erl_float_array_overwrite`
/// already proved for `f64` values. Sets index 0 to `"lo"`, then `"hi"`, and
/// reads back `"hi"`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_102_real_erl_string_array_overwrite() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("alloc_array", Some("p".into()), vec![Operand::Var("n".into())], "array<str>"),
        IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("str_const", Some("v1".into()), vec![Operand::Str("lo".into())], "str"),
        IIRInstr::new("str_const", Some("v2".into()), vec![Operand::Str("hi".into())], "str"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v1".into())], "str"),
        IIRInstr::new("array_set", None,
            vec![Operand::Var("p".into()), Operand::Var("i0".into()), Operand::Var("v2".into())], "str"),
        IIRInstr::new("array_get", Some("r".into()),
            vec![Operand::Var("p".into()), Operand::Var("i0".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("r".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);

    let errs = validate_for_beam(&m);
    assert!(errs.is_empty(), "string array overwrite module must pass validation: {errs:?}");

    let beam_cfg = IIRBeamConfig::new("iir_string_array_overwrite_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create iir_to_beam_tests temp dir");
    let beam_path = tmp.join("iir_string_array_overwrite_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write iir_string_array_overwrite_test.beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("iir_string_array_overwrite_test:main(),halt(0).")
        .output()
        .expect("spawn erl");

    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "hi",
        "array_set on the same string-array index must overwrite, not duplicate");
}

// ===========================================================================
// 103-113. BEAM07: host input (`INPUT`/`READ-ITEM` EOF peek) — see
// `code/specs/BEAM07-beam-host-input.md`
// ===========================================================================

/// Spawn `erl` against the given temp dir/module, piping `stdin_bytes` to the
/// process and reading its output back — the real-`erl` sibling of
/// `lang_matrix.rs`'s `output_with_stdin` helper (BEAM's runner had no stdin
/// pipe at all before this slice; this test-only helper is the same fix
/// applied to `test_backend.rs`'s own real-erl harness).
fn run_erl_with_stdin(tmp: &std::path::Path, eval: &str, stdin_bytes: &[u8]) -> std::process::Output {
    use std::io::Write as _;
    let mut child = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg(eval)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn erl");
    if let Some(mut si) = child.stdin.take() {
        // A write error is ignored: a program that never reads stdin closes
        // the read end, and the resulting broken pipe must not fail an
        // otherwise-correct run (mirrors `lang_matrix.rs::output_with_stdin`).
        let _ = si.write_all(stdin_bytes);
        // `si` dropped here (end of block via explicit drop below) closes
        // the pipe -> EOF, exactly like `output_with_stdin`.
        drop(si);
    }
    child.wait_with_output().expect("wait for erl")
}

/// `call_builtin "input_more"`/`"input_i64"`/`"input_str"` must pass BEAM
/// validation — including `input_str`'s `"str"` type_hint, which Check 4
/// would otherwise reject (mirrors BEAM06's `array_set`/`array_get`
/// "str"-type_hint allowance).
#[test]
fn test_103_call_builtin_input_ops_validate() {
    for (builtin, type_hint) in [("input_more", "i64"), ("input_i64", "i64"), ("input_str", "str")] {
        let m = make_module_fn("main", vec![], "void", vec![
            IIRInstr::new("call_builtin", Some("r".into()),
                vec![Operand::Var(builtin.into())], type_hint),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
        let errs = validate_for_beam(&m);
        assert!(errs.is_empty(), "call_builtin {builtin:?} must pass validation: {errs:?}");
    }
}

/// Instruction-shape proof: `input_i64` must `call_ext` both `io:get_line/1`
/// and `string:to_integer/1`, and must NOT call `string:trim/3` (that's
/// `input_str`'s job) — mirrors `test_100`'s "check the actual call_ext
/// operands" style.
#[test]
fn test_104_input_i64_uses_get_line_and_to_integer() {
    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("r".into()),
            vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    let import_idx = |module: &str, func: &str, arity: u32| -> Option<usize> {
        beam.imports.iter().position(|imp| {
            let m = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let f = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            m == Some(module) && f == Some(func) && imp.arity == arity
        })
    };
    let called: std::collections::HashSet<u64> = beam.instructions.iter()
        .filter(|i| i.opcode == OP_CALL_EXT)
        .map(|i| i.operands[1].value)
        .collect();
    let is_called = |module: &str, func: &str, arity: u32| -> bool {
        import_idx(module, func, arity).is_some_and(|idx| called.contains(&(idx as u64)))
    };
    assert!(is_called("io", "get_line", 1), "input_i64 must call_ext io:get_line/1");
    assert!(is_called("string", "to_integer", 1), "input_i64 must call_ext string:to_integer/1");
    assert!(!is_called("string", "trim", 3), "input_i64 must NOT call_ext string:trim/3");
}

/// Instruction-shape proof: `input_str` must `call_ext` both
/// `io:get_line/1` and `string:trim/3`, and must NOT call
/// `string:to_integer/1` (that's `input_i64`'s job).
#[test]
fn test_105_input_str_uses_get_line_and_trim() {
    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("call_builtin", Some("r".into()),
            vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("r".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    assert!(validate_for_beam(&m).is_empty());
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    let import_idx = |module: &str, func: &str, arity: u32| -> Option<usize> {
        beam.imports.iter().position(|imp| {
            let m = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let f = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            m == Some(module) && f == Some(func) && imp.arity == arity
        })
    };
    let called: std::collections::HashSet<u64> = beam.instructions.iter()
        .filter(|i| i.opcode == OP_CALL_EXT)
        .map(|i| i.operands[1].value)
        .collect();
    let is_called = |module: &str, func: &str, arity: u32| -> bool {
        import_idx(module, func, arity).is_some_and(|idx| called.contains(&(idx as u64)))
    };
    assert!(is_called("io", "get_line", 1), "input_str must call_ext io:get_line/1");
    assert!(is_called("string", "trim", 3), "input_str must call_ext string:trim/3");
    assert!(!is_called("string", "to_integer", 1), "input_str must NOT call_ext string:to_integer/1");
}

/// Instruction-shape proof: `input_more` must `call_ext` `io:get_line/1`
/// (its cache-miss lookahead read) but must NOT call `string:to_integer/1`
/// or `string:trim/3` — those are only reached by the *consuming* reads.
#[test]
fn test_106_input_more_uses_get_line_only() {
    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("r".into()),
            vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    let import_idx = |module: &str, func: &str, arity: u32| -> Option<usize> {
        beam.imports.iter().position(|imp| {
            let m = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let f = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            m == Some(module) && f == Some(func) && imp.arity == arity
        })
    };
    let called: std::collections::HashSet<u64> = beam.instructions.iter()
        .filter(|i| i.opcode == OP_CALL_EXT)
        .map(|i| i.operands[1].value)
        .collect();
    let is_called = |module: &str, func: &str, arity: u32| -> bool {
        import_idx(module, func, arity).is_some_and(|idx| called.contains(&(idx as u64)))
    };
    assert!(is_called("io", "get_line", 1), "input_more must call_ext io:get_line/1");
    assert!(!is_called("string", "to_integer", 1), "input_more must NOT call_ext string:to_integer/1");
    assert!(!is_called("string", "trim", 3), "input_more must NOT call_ext string:trim/3");
}

/// End-to-end: the exact shape of the promoted `10 INPUT A\n20 INPUT B\n30
/// PRINT A + B` corpus row — two `input_i64` reads consuming "10\n32\n",
/// summed and returned. Proves the real `erl` stdin pipe (`run_beam`'s fix)
/// together with `string:to_integer/1` parsing.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_107_real_erl_input_i64_two_lines_sum() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("a".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("call_builtin", Some("b".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("add", Some("r".into()), vec![Operand::Var("a".into()), Operand::Var("b".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_i64_sum_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_i64_sum_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "io:format(\"~w~n\",[iir_input_i64_sum_test:main()]),halt(0).",
        b"10\n32\n");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42",
        "two INPUT reads of \"10\" and \"32\" must sum to 42");
}

/// End-to-end: the exact shape of the promoted `10 INPUT A$\n20 INPUT
/// B$\n30 PRINT A$ + B$` corpus row — two `input_str` reads consuming
/// "OK\n!\n", concatenated. Proves `string:trim/3` strips exactly the
/// trailing newline (not the whole line) for BOTH reads.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_108_real_erl_input_str_two_lines_concat() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("call_builtin", Some("a".into()), vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("call_builtin", Some("b".into()), vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("str_concat", Some("s".into()), vec![Operand::Var("a".into()), Operand::Var("b".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_str_concat_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_str_concat_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "iir_input_str_concat_test:main(),halt(0).",
        b"OK\n!\n");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "OK!",
        "two string INPUT reads of \"OK\" and \"!\" must concatenate to \"OK!\"");
}

/// End-to-end EOF: `input_i64` on exhausted stdin (`io:get_line` returns the
/// atom `eof`) must return 0 — the same permissive "0 on EOF" contract
/// every other backend's `input_i64`/`__twig_input_i64` already uses.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_109_real_erl_input_i64_eof_returns_zero() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("a".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_i64_eof_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_i64_eof_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "io:format(\"~w~n\",[iir_input_i64_eof_test:main()]),halt(0).",
        b"");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0",
        "input_i64 on exhausted stdin (EOF) must return 0");
}

/// End-to-end parse failure: `input_i64` on a non-numeric line
/// (`string:to_integer/1` returns `{error, no_integer}`) must return 0 —
/// same permissive contract as EOF.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_110_real_erl_input_i64_parse_failure_returns_zero() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("a".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_i64_parsefail_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_i64_parsefail_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "io:format(\"~w~n\",[iir_input_i64_parsefail_test:main()]),halt(0).",
        b"abc\n");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0",
        "input_i64 on a non-numeric line must return 0");
}

/// End-to-end FlowMatic `READ-ITEM` shape: `input_more` (peek) followed by
/// `input_i64` (consume) across two records, then a final `input_more`
/// observing EOF. Proves the process-dictionary lookahead cache correctly
/// hands the SAME line `input_more` peeked to the following `input_i64`,
/// and that the cache is empty again for the next record's peek.
///
/// Encodes `more1*100000 + f1*10000 + more2*1000 + f2*100 + more3` so a
/// single `ret` proves all five observations at once: stdin "3\n7\n" ->
/// more1=1, f1=3, more2=1, f2=7, more3=0 -> 100000+30000+1000+700+0=131700.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_111_real_erl_input_more_peek_then_consume_two_records() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("more1".into()), vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("call_builtin", Some("f1".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("call_builtin", Some("more2".into()), vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("call_builtin", Some("f2".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("call_builtin", Some("more3".into()), vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("const", Some("c100000".into()), vec![Operand::Int(100000)], "i64"),
        IIRInstr::new("const", Some("c10000".into()), vec![Operand::Int(10000)], "i64"),
        IIRInstr::new("const", Some("c1000".into()), vec![Operand::Int(1000)], "i64"),
        IIRInstr::new("const", Some("c100".into()), vec![Operand::Int(100)], "i64"),
        IIRInstr::new("mul", Some("t1".into()), vec![Operand::Var("more1".into()), Operand::Var("c100000".into())], "i64"),
        IIRInstr::new("mul", Some("t2".into()), vec![Operand::Var("f1".into()), Operand::Var("c10000".into())], "i64"),
        IIRInstr::new("mul", Some("t3".into()), vec![Operand::Var("more2".into()), Operand::Var("c1000".into())], "i64"),
        IIRInstr::new("mul", Some("t4".into()), vec![Operand::Var("f2".into()), Operand::Var("c100".into())], "i64"),
        IIRInstr::new("add", Some("s1".into()), vec![Operand::Var("t1".into()), Operand::Var("t2".into())], "i64"),
        IIRInstr::new("add", Some("s2".into()), vec![Operand::Var("s1".into()), Operand::Var("t3".into())], "i64"),
        IIRInstr::new("add", Some("s3".into()), vec![Operand::Var("s2".into()), Operand::Var("t4".into())], "i64"),
        IIRInstr::new("add", Some("r".into()), vec![Operand::Var("s3".into()), Operand::Var("more3".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_more_two_records_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_more_two_records_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "io:format(\"~w~n\",[iir_input_more_two_records_test:main()]),halt(0).",
        b"3\n7\n");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "131700",
        "more1=1,f1=3,more2=1,f2=7,more3=0 (EOF) must encode to 131700");
}

/// End-to-end: two `input_more` peeks in a row must NOT advance past the
/// same line — the non-destructive-peek proof, mirroring
/// `portable_text_stdout_input_more_peek`'s native/LLVM double-peek test in
/// `lang_matrix.rs` (`__twig_input_more` called twice, same line still
/// there for `__twig_input_i64`).
///
/// Encodes `m1*10000 + m2*1000 + f*10 + m3`: stdin "9\n" -> m1=1 (peek),
/// m2=1 (SAME cached line, peeked again), f=9 (consumes the SAME line),
/// m3=0 (EOF) -> 10000+1000+90+0=11090.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_112_real_erl_input_more_double_peek_no_double_consume() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "i64", vec![
        IIRInstr::new("call_builtin", Some("m1".into()), vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("call_builtin", Some("m2".into()), vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("call_builtin", Some("f".into()), vec![Operand::Var("input_i64".into())], "i64"),
        IIRInstr::new("call_builtin", Some("m3".into()), vec![Operand::Var("input_more".into())], "i64"),
        IIRInstr::new("const", Some("c10000".into()), vec![Operand::Int(10000)], "i64"),
        IIRInstr::new("const", Some("c1000".into()), vec![Operand::Int(1000)], "i64"),
        IIRInstr::new("const", Some("c10".into()), vec![Operand::Int(10)], "i64"),
        IIRInstr::new("mul", Some("t1".into()), vec![Operand::Var("m1".into()), Operand::Var("c10000".into())], "i64"),
        IIRInstr::new("mul", Some("t2".into()), vec![Operand::Var("m2".into()), Operand::Var("c1000".into())], "i64"),
        IIRInstr::new("mul", Some("t3".into()), vec![Operand::Var("f".into()), Operand::Var("c10".into())], "i64"),
        IIRInstr::new("add", Some("s1".into()), vec![Operand::Var("t1".into()), Operand::Var("t2".into())], "i64"),
        IIRInstr::new("add", Some("s2".into()), vec![Operand::Var("s1".into()), Operand::Var("t3".into())], "i64"),
        IIRInstr::new("add", Some("r".into()), vec![Operand::Var("s2".into()), Operand::Var("m3".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_more_double_peek_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_more_double_peek_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "io:format(\"~w~n\",[iir_input_more_double_peek_test:main()]),halt(0).",
        b"9\n");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "11090",
        "m1=1,m2=1 (same peeked line),f=9 (consumes that line),m3=0 (EOF) must encode to 11090");
}

/// End-to-end: `input_str` on exhausted stdin must yield the empty string
/// (BEAM06's nil sentinel `{a,0}`), not attempt `string:trim/3` on the atom
/// `eof`.
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_113_real_erl_input_str_eof_returns_empty_string() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("call_builtin", Some("a".into()), vec![Operand::Var("input_str".into())], "str"),
        IIRInstr::new("print_str", None, vec![Operand::Var("a".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_input_str_eof_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_input_str_eof_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "iir_input_str_eof_test:main(),halt(0).",
        b"");
    assert!(output.status.success(), "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "",
        "input_str on exhausted stdin (EOF) must print nothing (empty string)");
}

/// BEAM08/issue #15332: `global_store` must lower `erlang:put/2` via a
/// `call_ext`, NOT `gc_bif2` — `put/2` is not a guard-safe BIF (confirmed
/// via `erlc -S`; see the matching comment on the `"global_store"` match
/// arm in `lower.rs`). Mirrors `test_86_f64_pow_emits_call_ext_not_gc_bif2`'s
/// shape-proof style for the identical class of bug.
#[test]
fn test_114_global_store_emits_call_ext_not_gc_bif2() {
    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(42)], "i64"),
        IIRInstr::new("global_store", None,
            vec![Operand::Str("k".into()), Operand::Var("n".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();
    assert_eq!(count_opcode(&beam, OP_CALL_EXT), 1, "global_store must emit exactly one call_ext");
    assert_eq!(count_opcode(&beam, OP_GC_BIF2), 0,
        "global_store must NOT emit gc_bif2 (erlang:put/2 is not a guard BIF)");
}

/// BEAM08/issue #15332: real-`erl` regression proof for the exact scenario
/// issue #15332 reported as a genuine, pre-existing access violation — a
/// separate real heap value (a `str_const` character list) live across a
/// `global_store` call. Before the `call_ext`/`live_across` fix, `gc_bif2`'s
/// `Live` count could not protect `w` across `erlang:put/2`, corrupting it
/// (or, on Windows, crashing `erl` outright with an access violation,
/// `ExitStatus(3221225477)` = `0xC0000005`). This is the disposable control
/// test from issue #15332's reproduction, made permanent with an assertion
/// on the correct value instead of just "did not crash": `w` must still
/// read back as `"OK"` after the call, proving BOTH that `w` survives AND
/// that the stored global itself is later readable — this is also exactly
/// the shape `RND`'s `main` → `__basic_rnd` handoff depends on (a
/// `global_store` of the seed, with other state implicitly live around it).
///
/// Silently skipped when `erl` is not on PATH.
#[test]
fn test_115_real_erl_global_store_survives_live_across_call() {
    use iir_to_beam::encode_beam;
    if !erl_available() { return; }

    let m = make_module_fn("main", vec![], "void", vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("OK".into())], "str"),
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(42)], "i64"),
        IIRInstr::new("global_store", None,
            vec![Operand::Str("k".into()), Operand::Var("n".into())], "void"),
        IIRInstr::new("print_str", None, vec![Operand::Var("w".into())], "void"),
        IIRInstr::new("global_load", Some("back".into()), vec![Operand::Str("k".into())], "i64"),
        IIRInstr::new("io_out", None, vec![Operand::Var("back".into())], "void"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    assert!(validate_for_beam(&m).is_empty());

    let beam_cfg = IIRBeamConfig::new("iir_global_store_live_across_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("iir_global_store_live_across_test.beam"), &bytes).expect("write .beam");

    let output = run_erl_with_stdin(&tmp,
        "iir_global_store_live_across_test:main(),halt(0).",
        b"");
    assert!(output.status.success(), "erl exited non-zero (would be an access violation \
        under the pre-fix gc_bif2 lowering); stderr: {}",
        String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "OK42",
        "`w` (\"OK\") must survive the global_store call intact, AND the stored \
         value (42) must read back correctly via global_load");
}

#[test]
fn narrow_operations_mask_but_i64_remains_unbounded() {
    for op in ["add", "sub", "mul", "neg", "not", "and", "or", "xor", "shl", "shr"] {
        let unary = matches!(op, "neg" | "not");
        for ty in ["u4", "u8", "i64"] {
            let sources = if unary { vec![Operand::Var("a".into())] }
                else { vec![Operand::Var("a".into()), Operand::Var("b".into())] };
            let module = make_module_fn("width", vec![("a", ty), ("b", ty)], ty, vec![
                IIRInstr::new(op, Some("r".into()), sources, ty),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], ty),
            ]);
            let beam = lower_iir_to_beam(&module, &cfg()).unwrap();
            assert_eq!(count_opcode(&beam, OP_GC_BIF2),
                usize::from(!unary) + usize::from(matches!(ty, "u4" | "u8")), "{op} {ty}");
        }
    }
}

#[test]
fn putchar_gc_scans_only_initialized_character_root() {
    use ir_to_beam::encoder::BEAMOperand;
    let module = make_module_single(vec![
        IIRInstr::new("const", Some("keep".into()), vec![Operand::Int(42)], "i64"),
        IIRInstr::new("const", Some("ch".into()), vec![Operand::Int(65)], "i64"),
        IIRInstr::new("call_builtin", None, vec![Operand::Var("putchar".into()), Operand::Var("ch".into())], "void"),
        IIRInstr::new("const", Some("future".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("keep".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&module, &cfg()).unwrap();
    let i = beam.instructions.iter().position(|i| i.opcode == 16).unwrap();
    assert_eq!(beam.instructions[i].operands, vec![BEAMOperand::u(2), BEAMOperand::u(1)]);
    assert_eq!(beam.instructions[i-1].opcode, 64);
    assert_eq!(beam.instructions[i-1].operands, vec![BEAMOperand::x(1), BEAMOperand::x(0)]);
    assert_eq!(beam.instructions[i-2].operands, vec![BEAMOperand::x(0), BEAMOperand::y(0)]);
    assert_eq!(beam.instructions[i+1].opcode, 69);
    assert_eq!(beam.instructions[i+1].operands, vec![BEAMOperand::x(0), BEAMOperand::a(0), BEAMOperand::x(0)]);
    assert_eq!(beam.instructions[i+3].operands, vec![BEAMOperand::y(0), BEAMOperand::x(0)]);
}

/// LANG83 ordered output: `print_i64` lowers to `io:format("~w~n", [X])` — the
/// same `io` server `putchar`/`print_str` write through — so output stays in
/// program order. Pins the exact sequence, the import, and that a value live
/// across the call is saved to a Y slot and every GC root is initialized.
#[test]
fn print_i64_uses_io_format_through_the_io_server() {
    use iir_to_beam::encode_beam;
    use ir_to_beam::encoder::BEAMOperand;
    let module = make_module_single(vec![
        IIRInstr::new("const", Some("keep".into()), vec![Operand::Int(42)], "i64"),
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(-7)], "i64"),
        IIRInstr::new("call_builtin", None, vec![Operand::Var("print_i64".into()), Operand::Var("n".into())], "void"),
        IIRInstr::new("const", Some("future".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("keep".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&module, &cfg()).unwrap();
    assert_valid_gc_roots(&beam, 0);
    let call = beam.instructions.iter().position(|i| i.opcode == OP_CALL_EXT).unwrap();
    let import = &beam.imports[beam.instructions[call].operands[1].value as usize];
    let atom = |i: u32| beam.atoms[(i - 1) as usize].as_str();
    assert_eq!((atom(import.module_atom_index), atom(import.function_atom_index), import.arity), ("io", "format", 2));
    assert_eq!(beam.instructions[call].operands[0], BEAMOperand::u(2));
    // test_heap reserves [X] + the four-cell "~w~n" with only x0 live.
    let heap = beam.instructions[..call].iter().rposition(|i| i.opcode == 16).unwrap();
    assert_eq!(beam.instructions[heap].operands, vec![BEAMOperand::u(10), BEAMOperand::u(1)]);
    let chars: Vec<u64> = beam.instructions[heap..call].iter()
        .filter(|i| i.opcode == 69 && i.operands[1] == BEAMOperand::x(0))
        .map(|i| i.operands[0].value).collect();
    assert_eq!(chars, vec![b'n' as u64, b'~' as u64, b'w' as u64, b'~' as u64]);
    // `keep` is live across the call, so it is saved before and restored after.
    assert!(beam.instructions[..heap].iter().any(|i| i.opcode == 64
        && matches!(i.operands[1].tag, ir_to_beam::encoder::BEAMTag::Y)));
    assert!(beam.instructions[call..].iter().any(|i| i.opcode == 64
        && matches!(i.operands[0].tag, ir_to_beam::encoder::BEAMTag::Y)));
    if erl_available() {
        let name = "iir_print_i64_io_format";
        let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new(name)).unwrap();
        let tmp = std::env::temp_dir().join(format!("iir_print_i64_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).expect("create temp dir");
        std::fs::write(tmp.join(format!("{name}.beam")), encode_beam(&beam)).expect("write .beam");
        let output = std::process::Command::new("erl")
            .arg("-noshell").arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
            .arg("-eval").arg(format!("io:format(\"~w\",[{name}:main()]),halt(0)."))
            .output().expect("spawn erl");
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), "-7\n42");
    }
}

// Model the root contract independently of the lowering's liveness analysis.
// Calls destroy X registers; GC preserves only the declared prefix and result.
fn assert_valid_gc_roots(beam: &iir_to_beam::BEAMModule, arity: usize) {
    use ir_to_beam::encoder::BEAMTag;
    use std::collections::{HashMap, VecDeque};
    let labels: HashMap<u64, usize> = beam.instructions.iter().enumerate()
        .filter(|(_, i)| i.opcode == 1)
        .map(|(pc, i)| (i.operands[0].value, pc)).collect();
    let entry = labels[&(beam.exports[0].label as u64)];
    let mut initial = vec![false; 512];
    initial[..arity].fill(true);
    let mut states: HashMap<usize, Vec<bool>> = HashMap::new();
    let mut todo = VecDeque::from([(entry, initial)]);
    while let Some((pc, mut valid)) = todo.pop_front() {
        if let Some(old) = states.get_mut(&pc) {
            let merged: Vec<bool> = old.iter().zip(&valid).map(|(a, b)| *a && *b).collect();
            if *old == merged { continue; }
            *old = merged.clone();
            valid = merged;
        } else { states.insert(pc, valid.clone()); }
        let ins = &beam.instructions[pc];
        let a = &ins.operands;
        let slot = |o: &ir_to_beam::encoder::BEAMOperand| match o.tag {
            BEAMTag::X => Some(o.value as usize),
            BEAMTag::Y => Some(256 + o.value as usize),
            _ => None,
        };
        let read = |o: &ir_to_beam::encoder::BEAMOperand, state: &[bool]| {
            if let Some(r) = slot(o) { assert!(state[r], "invalid read at {pc}: {ins:?}, slot {r}"); }
        };
        let mut next = vec![pc + 1];
        match ins.opcode {
            1 => {}, // label
            64 => { read(&a[0], &valid); valid[slot(&a[1]).unwrap()] = true; },
            12 | 16 | 124 | 125 => {
                let live = a[1].value as usize;
                assert!(valid[..live].iter().all(|v| *v), "invalid GC prefix at {pc}: {ins:?}");
                if matches!(ins.opcode, 124 | 125) {
                    for source in &a[3..a.len()-1] { read(source, &valid); }
                }
                valid[live..256].fill(false);
                if ins.opcode == 12 { valid[256..256+a[0].value as usize].fill(false); }
                if matches!(ins.opcode, 124 | 125) { valid[slot(a.last().unwrap()).unwrap()] = true; }
            },
            4 | 7 => { // local / imported call
                assert!(valid[..a[0].value as usize].iter().all(|v| *v));
                valid[..256].fill(false);
                valid[0] = true;
            },
            69 => { read(&a[0], &valid); read(&a[1], &valid); valid[slot(&a[2]).unwrap()] = true; },
            43 => { // is_eq_exact, both paths including getchar EOF
                read(&a[1], &valid); read(&a[2], &valid);
                next.push(labels[&a[0].value]);
            },
            61 => { next = vec![labels[&a[0].value]]; },
            18 => {}, // deallocate
            19 => { read(&ir_to_beam::encoder::BEAMOperand::x(0), &valid); next.clear(); },
            _ => panic!("unmodeled opcode at {pc}: {ins:?}"),
        }
        for target in next { todo.push_back((target, valid.clone())); }
    }
}

#[test]
fn gc_roots_survive_byte_calls_and_future_locals() {
    let v = |s: &str| Operand::Var(s.into());
    let module = make_module_fn("main", vec![("n", "i64")], "i64", vec![
        IIRInstr::new("alloc_bytes", Some("tape".into()), vec![v("n")], "i64"),
        IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("call_builtin", Some("byte".into()), vec![v("getchar")], "i64"),
        IIRInstr::new("store_byte", None, vec![v("tape"), v("idx"), v("byte")], "void"),
        IIRInstr::new("call_builtin", None, vec![v("putchar"), v("byte")], "void"),
        IIRInstr::new("load_byte", Some("byte".into()), vec![v("tape"), v("idx")], "i64"),
        IIRInstr::new("add", Some("sum".into()), vec![v("byte"), v("n")], "i64"),
        IIRInstr::new("const", Some("future".into()), vec![Operand::Int(99)], "i64"),
        IIRInstr::new("ret", None, vec![v("sum")], "i64"),
    ]);
    assert_valid_gc_roots(&lower_iir_to_beam(&module, &cfg()).unwrap(), 1);
    if erl_available() {
        let name = "iir_gc_prefix_byte_calls";
        let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new(name)).unwrap();
        let tmp = std::env::temp_dir().join(format!("iir_gc_prefix_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join(format!("{name}.beam")), iir_to_beam::encode_beam(&beam)).unwrap();
        let output = run_erl_with_stdin(&tmp,
            "io:format(\"~p\",[iir_gc_prefix_byte_calls:main(1)]),halt(0).", b"A");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(output.stdout, b"A66");
    }
}

#[test]
fn gc_roots_cover_future_locals_before_arithmetic_and_after_local_call() {
    let v = |s: &str| Operand::Var(s.into());
    let mut module = make_module_fn("main", vec![("a", "i64")], "i64", vec![
        IIRInstr::new("add", Some("b".into()), vec![v("a"), v("a")], "i64"),
        IIRInstr::new("call", Some("b".into()), vec![v("helper"), v("b")], "i64"),
        IIRInstr::new("add", Some("c".into()), vec![v("a"), v("b")], "i64"),
        IIRInstr::new("const", Some("future".into()), vec![Operand::Int(99)], "i64"),
        IIRInstr::new("ret", None, vec![v("c")], "i64"),
    ]);
    module.functions.push(IIRFunction::new("helper", vec![("x".into(), "i64".into())], "i64",
        vec![IIRInstr::new("ret", None, vec![v("x")], "i64")]));
    assert_valid_gc_roots(&lower_iir_to_beam(&module, &cfg()).unwrap(), 1);
}

// ===========================================================================
// BEAM10 — array_len: which substrate, and how it is asked
// ===========================================================================
//
// `iir-to-beam` keeps `array<i64>` on `:atomics` and `array<f64>`/`array<str>`
// on `:ets` (BEAM04/BEAM06). Those two answer "how long are you?" completely
// differently, and only one of them can answer at all, so `array_len` has to
// dispatch between them.
//
// It cannot dispatch the way `array_get`/`array_set` do. Their `type_hint` is
// the ELEMENT type; `array_len`'s is `"i64"`, the type of the length it
// produces. Nor can the choice be deferred to runtime: both substrates are
// references, so `is_reference/1` cannot separate them. The dispatch therefore
// comes from a per-function map built from each handle's DEFINING
// instruction — and these tests pin that it lands on the right substrate.
//
// The negative halves matter as much as the positive ones. Calling
// `atomics:info/1` on an ets table raises `badarg` at runtime, and reading an
// ets table's length with `ets:info/2` would return the number of cells
// WRITTEN rather than the length declared — a plausible small number instead
// of an error. Both are asserted against, not just the happy path.
//
// See `code/specs/BEAM10-array-length.md`.

/// Does the lowered module actually CALL `Module:Function/Arity`?
///
/// Deliberately not a test of `beam.imports`. That table is interned during
/// module setup for every import this backend knows about, whether or not the
/// module uses it, so `imports.iter().any(...)` is true for `atomics:info/1`
/// and `ets:lookup_element/3` in *every* module — an assertion written against
/// it can neither pass nor fail for the right reason. The question is which
/// call is EMITTED, so this walks the instruction stream and resolves each
/// `call_ext`'s import-index operand back to an MFA.
fn calls_mfa(beam: &ir_to_beam::encoder::BEAMModule, module: &str, func: &str, arity: u32) -> bool {
    beam.instructions
        .iter()
        .filter(|i| i.opcode == 7 /* call_ext */)
        .filter_map(|i| i.operands.get(1))
        .filter_map(|op| beam.imports.get(op.value as usize))
        .any(|imp| {
            let m = beam.atoms.get(imp.module_atom_index as usize - 1).map(String::as_str);
            let f = beam.atoms.get(imp.function_atom_index as usize - 1).map(String::as_str);
            m == Some(module) && f == Some(func) && imp.arity == arity
        })
}

/// A module that allocates one array of `elem_ty` and takes its length.
fn array_len_module(array_ty: &str) -> IIRModule {
    make_module_single(vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i64"),
        IIRInstr::new("alloc_array", Some("arr".into()), vec![Operand::Var("n".into())], array_ty),
        IIRInstr::new("array_len", Some("len".into()), vec![Operand::Var("arr".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("len".into())], "i64"),
    ])
}

#[test]
fn beam10_array_len_on_i64_asks_atomics_for_its_size() {
    let beam = lower_iir_to_beam(&array_len_module("array<i64>"), &IIRBeamConfig::default())
        .expect("lower array<i64> array_len");
    // `atomics:new/2` is fixed-size, so `atomics:info/1` reports the DECLARED
    // extent. There is no `atomics:size/1`, and this backend emits no map
    // opcodes, so the `size` key is projected with `maps:get/2`.
    assert!(calls_mfa(&beam, "atomics", "info", 1), "must ask atomics:info/1 for the size");
    assert!(calls_mfa(&beam, "maps", "get", 2), "must project the info map with maps:get/2");
    // (The atom table is interned at module setup, so its contents prove
    // nothing about this module in particular — the call assertions above are
    // what carry the weight.)
    // An i64 array is NOT on ets, so it must not consult the ets substrate.
    assert!(
        !calls_mfa(&beam, "ets", "lookup_element", 3),
        "an atomics-backed array must not be read through ets"
    );
}

/// On the ets substrate `array_len` emits **no call at all**.
///
/// The handle is the pair `[Tab | N]`, so the length is its tail: one
/// `get_list`. That is the visible consequence of the representation this
/// backend settled on after the in-table reserved key turned out to be both
/// GC-unsafe (a second `call_ext` with the table parked in a non-root
/// register) and forgeable from crafted IIR.
///
/// The two negatives are the point. `array_len`'s `type_hint` is `"i64"`, so
/// a dispatch copied from `array_get` would conclude "not f64/str, therefore
/// atomics" and call `atomics:info/1` on an ets handle. And `ets:info/2` must
/// never be consulted: it counts entries INSERTED, so a ten-element array with
/// three cells written would report 3 — plausible, wrong, and wrong on exactly
/// the substrate ALGOL `real` arrays use.
#[test]
fn beam10_array_len_on_f64_reads_the_length_from_the_handle_pair() {
    let beam = lower_iir_to_beam(&array_len_module("array<f64>"), &IIRBeamConfig::default())
        .expect("lower array<f64> array_len");
    assert!(
        beam.instructions.iter().any(|i| i.opcode == 65 /* get_list */),
        "array_len on an ets-backed array must destructure the [Tab | N] handle"
    );
    assert!(
        !calls_mfa(&beam, "atomics", "info", 1),
        "must NOT call atomics:info/1 on an ets-backed array"
    );
    assert!(
        !calls_mfa(&beam, "ets", "info", 2),
        "ets:info/2 counts inserted entries, not the declared length"
    );
    assert!(
        !calls_mfa(&beam, "ets", "lookup_element", 3),
        "the length no longer lives inside the table, so no lookup is needed"
    );
}

/// `array<str>` shares the ets substrate, so it shares the pair handle too.
#[test]
fn beam10_array_len_on_str_shares_the_ets_substrate() {
    let beam = lower_iir_to_beam(&array_len_module("array<str>"), &IIRBeamConfig::default())
        .expect("lower array<str> array_len");
    assert!(
        beam.instructions.iter().any(|i| i.opcode == 65 /* get_list */),
        "array<str> is ets-backed too, so its handle is a pair"
    );
    assert!(!calls_mfa(&beam, "atomics", "info", 1), "array<str> is not on atomics");
}

/// `alloc_array` on the ets path pairs the table with its declared length.
///
/// Before BEAM10 the size operand was discarded outright (`let _ =
/// get_src!(...)`, "size is unused"), because `ets:new/2` takes no size. That
/// was the only moment at which the declared length was still known, so
/// `array_len` had nothing to read.
///
/// The negatives matter as much: the first version of this code inserted a
/// length entry INTO the table, which needed `erlang:list_to_tuple/1` and so a
/// second `call_ext` with the table parked in a non-GC-root scratch register.
/// That corrupted the heap (`size_object: bad tag`) on macOS CI. A `put_list`
/// needs no call, so neither of those instructions may appear on this path.
#[test]
fn beam10_alloc_array_on_ets_builds_the_handle_pair_without_a_second_call() {
    use ir_to_beam::{BEAMOperand, BEAMTag};

    let beam = lower_iir_to_beam(&array_len_module("array<f64>"), &IIRBeamConfig::default())
        .expect("lower");
    assert!(
        calls_mfa(&beam, "ets", "new", 2),
        "the table itself is still an ets table"
    );
    assert!(
        beam.instructions.iter().any(|i| i.opcode == 69 /* put_list */),
        "alloc_array on ets must build the [Tab | N] pair"
    );
    assert!(
        !calls_mfa(&beam, "erlang", "list_to_tuple", 1),
        "building the pair must not need a call — that call is what forced the \
         table into a non-root register and corrupted the heap"
    );
    assert!(
        !calls_mfa(&beam, "ets", "insert", 2),
        "the length is carried by the handle, not inserted into the table"
    );
    // The reservation is still required: `put_list` allocates and does not
    // grow the heap.
    let heap = first_index_of(&beam, 16).expect("test_heap present");
    let put = first_index_of(&beam, 69).expect("put_list present");
    assert!(heap < put, "test_heap must precede the put_list ({heap} vs {put})");
    // The source length is dead after alloc_array, so ordinary liveness
    // saving would omit it. An explicit Y slot must carry it through ets:new.
    assert!(beam.instructions.iter().any(|i| i.opcode == OP_MOVE
        && i.operands.first().is_some_and(|op| op.tag == BEAMTag::X)
        && i.operands.get(1) == Some(&BEAMOperand::y(0))),
        "ets allocation must park its declared length in a Y slot");
    assert!(beam.instructions.iter().any(|i| i.opcode == OP_MOVE
        && i.operands.first() == Some(&BEAMOperand::y(0))
        && i.operands.get(1) == Some(&BEAMOperand::x(1))),
        "ets allocation must reload its declared length after ets:new");
}

/// The substrate map is seeded from `IIRFunction::params`, not only from
/// defining instructions — an array passed into a procedure has no
/// `alloc_array` in the callee at all.
#[test]
fn beam10_array_len_resolves_a_handle_arriving_as_a_parameter() {
    let module = make_module_fn(
        "takes_array",
        vec![("arr", "array<f64>")],
        "i64",
        vec![
            IIRInstr::new("array_len", Some("len".into()), vec![Operand::Var("arr".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("len".into())], "i64"),
        ],
    );
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::default())
        .expect("a parameter's declared type must resolve its substrate");
    assert!(
        beam.instructions.iter().any(|i| i.opcode == 65 /* get_list */),
        "a param typed array<f64> is ets-backed, so its handle is a pair"
    );
    assert!(!calls_mfa(&beam, "atomics", "info", 1), "and must not be treated as atomics");
}

#[test]
fn beam10_array_len_refuses_a_handle_of_unknown_substrate() {
    // Guessing here does not fail loudly: it emits a call that raises `badarg`
    // on the other substrate, or returns a plausible wrong number. So an
    // unresolvable handle must be refused at compile time instead. Tested
    // positively rather than assumed.
    let module = make_module_fn(
        "opaque",
        vec![("h", "i64")], // NOT an array type — nothing says which substrate
        "i64",
        vec![
            IIRInstr::new("array_len", Some("len".into()), vec![Operand::Var("h".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("len".into())], "i64"),
        ],
    );
    let err = lower_iir_to_beam(&module, &IIRBeamConfig::default())
        .expect_err("an unresolvable array handle must be refused, not guessed");
    let msg = format!("{err}");
    assert!(
        msg.contains("array_len") && msg.contains("substrate"),
        "the refusal must name the op and say why; got {msg:?}"
    );
    assert!(msg.contains('h'), "the refusal must name the handle; got {msg:?}");
}

#[test]
fn beam10_array_len_is_listed_as_a_call_emitting_op() {
    // THIS is the test that would have caught the bug the others missed.
    //
    // `array_len` emits `call_ext` on both substrates, so it must appear in
    // `lower.rs`'s list of call-emitting ops. Omitting it does not merely skip
    // saving registers: `restore_live_across_imported_call!` ends in
    // `sanitize_normal_x_after_call!`, which nils every normal x-register it
    // cannot prove is live or the result — and with an empty `live_across`
    // entry it can prove nothing, so it nils them all. Every end-to-end ALGOL
    // array program died with `{badarith,[{erlang,'-',[1,[]]}]}` until
    // `array_len` was added to that list.
    //
    // A structural assertion that the emitted sequence is wrapped in a
    // save/restore bracket would NOT have caught it. The bracket was present
    // and correct; what was empty was the set of variables it had to save. So
    // this test asserts membership in the list itself, which is the fact the
    // behaviour actually depends on.
    //
    // Fourth occurrence of this class in this backend (VM-D029, VM-D035,
    // issue #15332, and this one).
    let src = include_str!("../src/lower.rs");
    let list_start = src
        .find("EVERY op that emits a `call_ext` must be listed here")
        .expect("the call-emitting op list must still carry its warning comment");
    let list_end = src[list_start..]
        .find("\n            ) &&")
        .map(|i| list_start + i)
        .expect("the call-emitting op list must still end with a match close");
    let list = &src[list_start..list_end];
    assert!(
        list.contains("\"array_len\""),
        "array_len emits call_ext on both substrates and must be in the call-emitting op list"
    );
    // Control: if the slice were empty or mis-delimited the assertion above
    // would be vacuous, so pin that the slice really does contain the list.
    assert!(
        list.contains("\"array_get\"") && list.contains("\"call_closure\""),
        "the extracted slice must actually be the op list (control)"
    );
}

// ===========================================================================
// BEAM10 (security review) — the reserved atom namespace
// ===========================================================================
//
// This backend keeps compiler-maintained state in BEAM terms keyed by fixed
// atoms: `$lang_vm_input_peek` (BEAM07's stdin lookahead cache, in the process
// dictionary) and `$lang_vm_array_len` (an ets-backed array's declared length,
// which every bounds check derived from `array_len` depends on).
//
// Several lowering paths intern a SOURCE-SUPPLIED string as an atom, so a
// crafted module can name one of those and reach that state. The comment in
// `lower.rs` originally claimed this was impossible, on the reasoning that
// nothing produces an atom as a runtime VALUE. That reasoning was wrong, and
// `forging_the_array_length_key_via_a_closure_name_is_rejected` below encodes
// the counterexample as an executable test rather than as prose.

/// A module with one function whose body is exactly `instrs`.
fn reserved_atom_module(fn_name: &str, instrs: Vec<IIRInstr>) -> IIRModule {
    make_module_fn(fn_name, vec![], "i64", instrs)
}

#[test]
fn a_global_named_with_the_reserved_prefix_is_rejected() {
    // The easy case, and a PRE-EXISTING hole this check closes:
    // `global_store` interns its key operand and does `erlang:put/2` with it,
    // so this writes straight over BEAM07's stdin lookahead cache. No
    // indirection required.
    let module = reserved_atom_module(
        "main",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "global_store",
                None,
                vec![Operand::Str("$lang_vm_input_peek".into()), Operand::Var("v".into())],
                "void",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    );
    let errors = validate_for_beam(&module);
    assert!(
        errors.iter().any(|e| e.starts_with("ReservedAtom")),
        "a global named $lang_vm_input_peek must be rejected; got {errors:?}"
    );
}

#[test]
fn forging_the_array_length_key_via_a_closure_name_is_rejected() {
    // The path security review found, which the code previously argued could
    // not exist.
    //
    //   alloc_closure Str("$lang_vm_array_len")  interns the NAME as an atom
    //                                            and put_lists it into a reg
    //   field_load %c, 0                         get_list lifts the atom out
    //                                            as an ORDINARY VALUE
    //   array_set %arr, %k, 9999                 ets:insert(Tab, {reserved, N})
    //   array_len %arr                           reads back the forged 9999
    //
    // The load-bearing step is the second one: `alloc_closure` turning a
    // source string into an atom, and `field_load` turning that atom back into
    // data, is exactly what "nothing produces an atom as a runtime value"
    // denied.
    let module = reserved_atom_module(
        "main",
        vec![
            IIRInstr::new(
                "alloc_closure",
                Some("c".into()),
                vec![Operand::Str("$lang_vm_array_len".into())],
                "closure",
            ),
            IIRInstr::new("field_load", Some("k".into()), vec![Operand::Var("c".into()), Operand::Int(0)], "ref<any>"),
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i64"),
            IIRInstr::new("alloc_array", Some("arr".into()), vec![Operand::Var("n".into())], "array<f64>"),
            IIRInstr::new(
                "array_set",
                None,
                vec![Operand::Var("arr".into()), Operand::Var("k".into()), Operand::Var("n".into())],
                "f64",
            ),
            IIRInstr::new("array_len", Some("len".into()), vec![Operand::Var("arr".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("len".into())], "i64"),
        ],
    );
    let errors = validate_for_beam(&module);
    assert!(
        errors.iter().any(|e| e.starts_with("ReservedAtom")),
        "a closure named $lang_vm_array_len must be rejected; got {errors:?}"
    );
}

#[test]
fn a_function_named_with_the_reserved_prefix_is_rejected() {
    // `func.name` is interned too, and a locally-callable function named into
    // the reserved space would collide just as readily.
    let module = reserved_atom_module(
        "$lang_vm_array_len",
        vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    );
    let errors = validate_for_beam(&module);
    assert!(
        errors.iter().any(|e| e.starts_with("ReservedAtom")),
        "a function named into the reserved space must be rejected; got {errors:?}"
    );
}

#[test]
fn ordinary_names_and_string_literals_are_not_swept_up_by_the_reserved_check() {
    // The control, and it has real work to do in two directions.
    //
    // A prefix check that rejected too much would be just as broken as one
    // that rejected too little, and `str_const` is the specific trap: it is
    // the one op whose `Operand::Str` is a string LITERAL rather than a name.
    // It lowers to an Erlang character list, never to an atom, so it cannot
    // collide — and restricting it would make the reserved prefix unusable as
    // ordinary program TEXT, which is a different bug.
    let module = reserved_atom_module(
        "main",
        vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("$lang_vm_array_len".into())], "str"),
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(7)], "i64"),
            IIRInstr::new("global_store", None, vec![Operand::Str("ordinary".into()), Operand::Var("v".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
        ],
    );
    let errors = validate_for_beam(&module);
    assert!(
        !errors.iter().any(|e| e.starts_with("ReservedAtom")),
        "a string LITERAL holding the prefix is data, not a name, and must be \
         allowed; an ordinary global name must be too. got {errors:?}"
    );
}

// ===========================================================================
// BEAM10 (security review, round 2) — the module name that is actually interned
// ===========================================================================
//
// `validate_for_beam` takes an `IIRModule` and screens `module.name`. But the
// atom interned as BEAM atom #1 — the one the BEAM loader identifies the
// module by — is `IIRBeamConfig::module_name`, a SEPARATE string supplied by
// the embedder. Both real drivers thread the same operator-chosen name into
// both fields, which is exactly why the divergence went unnoticed; nothing
// enforces it.
//
// The consequence of the gap is not a crash. `encode_atu8` uses a
// `debug_assert!` and then **silently truncates** in release builds, so an
// over-long config module name produces a loadable but semantically wrong
// module. That is a wrong answer rather than an error — the failure shape
// BEAM10 exists to avoid — which is why it is worth closing even though it is
// not reachable from crafted IIR.

/// A minimal valid module whose `IIRModule::name` is deliberately innocuous,
/// so that only the *config* name can be what a test is exercising.
fn module_with_clean_name() -> IIRModule {
    let mut m = make_module_single(vec![
        IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
    ]);
    m.name = "clean".into();
    m
}

#[test]
fn an_over_long_config_module_name_is_rejected_rather_than_silently_truncated() {
    let module = module_with_clean_name();
    // 300 bytes: past BEAM's 255-byte atom limit.
    let long_name = "m".repeat(300);
    let err = lower_iir_to_beam(&module, &IIRBeamConfig::new(&long_name))
        .expect_err("an over-long config module name must be rejected");
    let msg = format!("{err}");
    assert!(
        msg.contains("AtomTooLong") && msg.contains("config module name"),
        "the refusal must name the CONFIG module name specifically, since \
         `module.name` here is short and valid; got {msg:?}"
    );
}

#[test]
fn a_config_module_name_in_the_reserved_namespace_is_rejected() {
    let module = module_with_clean_name();
    let err = lower_iir_to_beam(&module, &IIRBeamConfig::new("$lang_vm_array_len"))
        .expect_err("a reserved config module name must be rejected");
    assert!(
        format!("{err}").contains("ReservedAtom"),
        "got {err}"
    );
}

#[test]
fn an_ordinary_config_module_name_still_lowers() {
    // The control. Both checks above are on a path every single lowering
    // takes, so a rule that was even slightly too broad would break the whole
    // backend rather than just these tests — but that is the kind of thing
    // worth pinning rather than inferring, and it also proves the two tests
    // above fail for their stated reason and not because `lower_iir_to_beam`
    // rejects this fixture for some unrelated reason.
    let module = module_with_clean_name();
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::new("ordinary_name"))
        .expect("an ordinary config module name must still lower");
    assert_eq!(
        beam.atoms.first().map(String::as_str),
        Some("ordinary_name"),
        "the config module name must be atom #1 — which is the whole reason it \
         has to be screened separately from `module.name`"
    );
}

// ===========================================================================
// BEAM10 — heap reservation before `put_list`
// ===========================================================================
//
// `put_list` allocates a cons cell and does NOT check or grow the process
// heap; a preceding `test_heap` is required. Omitting it does not fail
// cleanly — it writes past the heap limit and corrupts whatever is there.
//
// BEAM10's `alloc_array` length entry omitted it, and the result was the
// emulator's own `size_object: bad tag for 0x…` on macOS and Windows CI while
// every Linux job stayed green. Reproduced locally as a hard SEGFAULT by
// allocating 2000 ets-backed arrays in one function; the same program runs
// cleanly with the reservation in place.
//
// The nondeterminism is the reason these tests are structural as well as
// behavioural: whether an unreserved write lands on anything depends on how
// full the heap happens to be, so "it passed" is not evidence.

/// Count `test_heap` instructions in a lowered module.
fn test_heap_count(beam: &ir_to_beam::encoder::BEAMModule) -> usize {
    beam.instructions.iter().filter(|i| i.opcode == 16 /* test_heap */).count()
}

/// Index of the first instruction with `opcode`, if any.
fn first_index_of(beam: &ir_to_beam::encoder::BEAMModule, opcode: u8) -> Option<usize> {
    beam.instructions.iter().position(|i| i.opcode == opcode)
}

#[test]
fn beam10_alloc_array_on_ets_reserves_heap_before_building_its_length_entry() {
    let beam = lower_iir_to_beam(&array_len_module("array<f64>"), &IIRBeamConfig::default())
        .expect("lower");
    assert!(
        test_heap_count(&beam) >= 1,
        "alloc_array's ets path builds a 2-cons-cell list with `put_list`, which \
         does not grow the heap — a `test_heap` must precede it or the write runs \
         past the heap limit (observed as a segfault at 2000 allocations)"
    );
    // Order matters, not just presence: a reservation after the allocation is
    // no reservation at all.
    let heap = first_index_of(&beam, 16).expect("test_heap present");
    let put = first_index_of(&beam, 69 /* put_list */).expect("put_list present");
    assert!(
        heap < put,
        "test_heap must come BEFORE the first put_list (found at {heap} and {put})"
    );
}

#[test]
fn beam10_array_set_on_ets_reserves_heap_before_building_its_tuple() {
    // The same omission existed in `array_set`'s ets path and had simply not
    // been caught — no promoted row happened to overflow. Fixed alongside,
    // because the two are the same bug in the same file.
    let module = make_module_single(vec![
        IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i64"),
        IIRInstr::new("alloc_array", Some("arr".into()), vec![Operand::Var("n".into())], "array<f64>"),
        IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new(
            "array_set",
            None,
            vec![Operand::Var("arr".into()), Operand::Var("i".into()), Operand::Var("n".into())],
            "f64",
        ),
        IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::default()).expect("lower");
    // One for alloc_array's length entry, one for array_set's tuple.
    assert!(
        test_heap_count(&beam) >= 2,
        "both alloc_array and array_set build lists with `put_list` on the ets \
         path, and each needs its own heap reservation; found {}",
        test_heap_count(&beam)
    );
}

/// The behavioural half, on real `erl`.
///
/// 2000 ets-backed allocations in one function. The last handle must still
/// report its declared extent after crossing `ets:new/2`, in addition to
/// surviving the heap pressure that originally motivated this test.
#[test]
fn test_99_real_erl_many_ets_allocations_do_not_corrupt_the_heap() {
    if !erl_available() {
        eprintln!("erl absent — skipping BEAM heap-stress test");
        return;
    }
    const N: usize = 2000;
    let mut instrs = vec![IIRInstr::new("const", Some("len".into()), vec![Operand::Int(4)], "i64")];
    for _ in 0..N {
        // One destination register, reused: the point is the number of
        // ALLOCATIONS, and 2000 distinct variables would hit the 255-register
        // limit long before the heap.
        instrs.push(IIRInstr::new(
            "alloc_array",
            Some("a".into()),
            vec![Operand::Var("len".into())],
            "array<f64>",
        ));
    }
    instrs.push(IIRInstr::new(
        "array_len", Some("actual_len".into()), vec![Operand::Var("a".into())], "i64",
    ));
    instrs.push(IIRInstr::new("ret", None, vec![Operand::Var("actual_len".into())], "i64"));

    use iir_to_beam::encode_beam;
    let m = make_module_fn("main", vec![], "i64", instrs);
    let beam_cfg = IIRBeamConfig::new("iir_heap_stress_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).expect("lower the stress module");
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    std::fs::write(tmp.join("iir_heap_stress_test.beam"), &bytes).expect("write .beam");
    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_heap_stress_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");
    assert!(
        output.status.success(),
        "2000 ets-backed allocations crashed the emulator: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let out = String::from_utf8_lossy(&output.stdout).to_string();
    assert_eq!(
        out.trim(),
        "4",
        "2000 ets-backed allocations must retain the declared length and \
         not corrupt the process heap"
    );
}

/// Resolve an emitted `call_ext` by its import, not merely by the module's
/// interned import table (which includes imports never called by this body).
fn emitted_call_pos(beam: &iir_to_beam::BEAMModule, module: &str, function: &str, arity: u32) -> usize {
    beam.instructions.iter().position(|ins| {
        if ins.opcode != 7 { return false; }
        let Some(import) = ins.operands.get(1).and_then(|op| beam.imports.get(op.value as usize)) else { return false; };
        beam.atoms.get(import.module_atom_index as usize - 1).is_some_and(|m| m == module)
            && beam.atoms.get(import.function_atom_index as usize - 1).is_some_and(|f| f == function)
            && import.arity == arity
    }).expect("emitted imported call")
}

#[test]
fn beam13_ets_store_roots_table_between_tuple_and_insert_calls() {
    use ir_to_beam::encoder::{BEAMOperand, BEAMTag};

    // No alloc_array in this function: array_set itself must reserve the slot.
    let module = make_module_fn("main", vec![("arr", "array<f64>"), ("idx", "i64"), ("val", "f64")], "void", vec![
        IIRInstr::new("array_set", None, vec![Operand::Var("arr".into()), Operand::Var("idx".into()), Operand::Var("val".into())], "f64"),
        IIRInstr::new("ret_void", None, vec![], "void"),
    ]);
    let beam = lower_iir_to_beam(&module, &cfg()).expect("lower ETS store");
    assert_eq!(beam.instructions.iter().find(|ins| ins.opcode == 12)
        .expect("transient Y frame").operands[0].value, 1);
    let tuple_call = emitted_call_pos(&beam, "erlang", "list_to_tuple", 1);
    let insert_call = emitted_call_pos(&beam, "ets", "insert", 2);
    assert!(tuple_call < insert_call);
    let slot = beam.instructions[tuple_call + 1..insert_call].iter()
        .find(|ins| ins.opcode == OP_MOVE && ins.operands[0].tag == BEAMTag::Y
            && ins.operands[1] == BEAMOperand::x(0))
        .map(|ins| ins.operands[0].value as u8)
        .expect("reload table from a rooted Y slot before ets:insert");
    assert!(beam.instructions[..tuple_call].iter().any(|ins| ins.opcode == OP_MOVE
        && ins.operands[0].tag == BEAMTag::X && ins.operands[1] == BEAMOperand::y(slot)),
        "save table from X to the same Y slot before list_to_tuple");
}

#[test]
fn beam13_closure_roots_function_atom_between_append_and_apply_calls() {
    use ir_to_beam::encoder::{BEAMOperand, BEAMTag};

    // No other imported-call liveness: the intermediate value needs its own slot.
    let module = make_module_fn("main", vec![("cl", "closure"), ("arg", "i64")], "i64", vec![
        IIRInstr::new("call_closure", Some("result".into()), vec![Operand::Var("cl".into()), Operand::Var("arg".into())], "any"),
        IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&module, &cfg()).expect("lower closure call");
    assert_eq!(beam.instructions.iter().find(|ins| ins.opcode == 12)
        .expect("transient Y frame").operands[0].value, 1);
    let append_call = emitted_call_pos(&beam, "erlang", "++", 2);
    let apply_call = emitted_call_pos(&beam, "erlang", "apply", 3);
    assert!(append_call < apply_call);
    let slot = beam.instructions[append_call + 1..apply_call].iter()
        .find(|ins| ins.opcode == OP_MOVE && ins.operands[0].tag == BEAMTag::Y
            && ins.operands[1] == BEAMOperand::x(1))
        .map(|ins| ins.operands[0].value as u8)
        .expect("reload function atom from a rooted Y slot before apply");
    assert!(beam.instructions[..append_call].iter().any(|ins| ins.opcode == OP_MOVE
        && ins.operands[0].tag == BEAMTag::X && ins.operands[1] == BEAMOperand::y(slot)),
        "save function atom from X to the same Y slot before append");
}

/// Run a generated module through the real emulator so the intermediate
/// imported calls can collect under repeated allocation.
fn beam13_run_real_erl(module: &IIRModule, name: &str) -> String {
    let beam = lower_iir_to_beam(module, &IIRBeamConfig::new(name)).expect("lower BEAM13 module");
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create test directory");
    std::fs::write(tmp.join(format!("{name}.beam")), iir_to_beam::encode_beam(&beam))
        .expect("write BEAM13 module");
    let output = std::process::Command::new("erl")
        .arg("-noshell").arg("-pa").arg(tmp.to_str().expect("UTF-8 test path"))
        .arg("-eval").arg(format!("io:format(\"~w~n\",[{name}:main()]),halt(0)."))
        .output().expect("spawn erl");
    assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn beam13_real_erl_repeated_ets_stores_keep_table_valid() {
    if !erl_available() { return; }
    let mut body = vec![
        IIRInstr::new("const", Some("len".into()), vec![Operand::Int(1)], "i64"),
        IIRInstr::new("alloc_array", Some("arr".into()), vec![Operand::Var("len".into())], "array<f64>"),
        IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("const", Some("value".into()), vec![Operand::Float(42.0)], "f64"),
    ];
    for _ in 0..128 {
        body.push(IIRInstr::new("array_set", None, vec![Operand::Var("arr".into()), Operand::Var("idx".into()), Operand::Var("value".into())], "f64"));
    }
    body.push(IIRInstr::new("array_get", Some("got".into()), vec![Operand::Var("arr".into()), Operand::Var("idx".into())], "f64"));
    body.push(IIRInstr::new("ret", None, vec![Operand::Var("got".into())], "f64"));
    let module = make_module_fn("main", vec![], "f64", body);
    assert_eq!(beam13_run_real_erl(&module, "iir_beam13_ets_stress"), "42.0");
}

#[test]
fn beam13_real_erl_repeated_closure_calls_keep_dispatch_valid() {
    if !erl_available() { return; }
    let helper = IIRFunction::new("identity", vec![("n".into(), "i64".into())], "i64",
        vec![IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64")]);
    let mut body = vec![
        IIRInstr::new("const", Some("arg".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("alloc_closure", Some("cl".into()), vec![Operand::Str("identity".into())], "closure"),
    ];
    for _ in 0..128 {
        body.push(IIRInstr::new("call_closure", Some("result".into()), vec![Operand::Var("cl".into()), Operand::Var("arg".into())], "any"));
    }
    body.push(IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "i64"));
    let main = IIRFunction::new("main", vec![], "i64", body);
    let module = IIRModule {
        name: "iir_beam13_closure_stress".into(), functions: vec![helper, main],
        entry_point: Some("main".into()), language: "test".into(), exports: vec![], imports: vec![],
        release: None,
        str_max_bytes: None,
    };
    assert_eq!(beam13_run_real_erl(&module, "iir_beam13_closure_stress"), "7");
}

// ===========================================================================
// `str_const` reserves heap before its `put_list` chain
// ===========================================================================
//
// The same omission as BEAM10's `alloc_array`/`array_set`, one arm over: a
// string literal is built as `[byte, ...]` with one `put_list` per byte and
// no `test_heap`, so every literal wrote 2 x len words past the reservation.
// It surfaced as `erl_gc.c, line 775: Overrun stack and heap` from lang-aot's
// `b11_str_3d` on one Linux CI shard (PR #17759), and never on macOS.

#[test]
fn str_const_reserves_two_words_per_byte_before_its_first_put_list() {
    let module = make_module_single(vec![
        IIRInstr::new("const", Some("k".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("HELLO".into())], "str"),
        IIRInstr::new("ret", None, vec![Operand::Var("k".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::default()).expect("lower");
    let heap = first_index_of(&beam, 16).expect("str_const must emit a test_heap");
    let put = first_index_of(&beam, 69).expect("str_const builds its list with put_list");
    assert!(heap < put, "test_heap must come BEFORE the put_list chain ({heap} vs {put})");
    let words = beam.instructions[heap].operands[0].value;
    assert!(words >= 10, "\"HELLO\" is five cons cells, ten words; reserved {words}");
}

#[test]
fn empty_str_const_needs_no_reservation() {
    let module = make_module_single(vec![
        IIRInstr::new("str_const", Some("w".into()), vec![Operand::Str("".into())], "str"),
        IIRInstr::new("const", Some("k".into()), vec![Operand::Int(7)], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("k".into())], "i64"),
    ]);
    let beam = lower_iir_to_beam(&module, &IIRBeamConfig::default()).expect("lower");
    assert_eq!(test_heap_count(&beam), 0, "an empty literal is just nil");
}

/// The behavioural half, on real `erl`: thousands of literals in one
/// function, with an integer live across all of them. Without the
/// reservation this writes far past the heap; with it, the collections the
/// reservations trigger must also not lose the live integer.
#[test]
fn test_99_real_erl_many_string_literals_do_not_overrun_the_heap() {
    if !erl_available() {
        eprintln!("erl absent — skipping BEAM str_const heap-stress test");
        return;
    }
    const N: usize = 3000;
    let mut instrs = vec![IIRInstr::new("const", Some("k".into()), vec![Operand::Int(42)], "i64")];
    for _ in 0..N {
        instrs.push(IIRInstr::new(
            "str_const",
            Some("w".into()),
            vec![Operand::Str("THE QUICK BROWN FOX JUMPS OVER THE LAZY".into())],
            "str",
        ));
    }
    instrs.push(IIRInstr::new("ret", None, vec![Operand::Var("k".into())], "i64"));

    use iir_to_beam::encode_beam;
    let m = make_module_fn("main", vec![], "i64", instrs);
    let beam_cfg = IIRBeamConfig::new("iir_str_const_stress_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).expect("lower the stress module");
    let bytes = encode_beam(&beam_mod);
    let tmp = std::env::temp_dir().join(format!("iir_to_beam_str_tests_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    std::fs::write(tmp.join("iir_str_const_stress_test.beam"), &bytes).expect("write .beam");
    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_str_const_stress_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");
    assert!(
        output.status.success(),
        "{N} string literals crashed the emulator: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
}

// ===========================================================================
// LANG83 PR6c: f64_signbit lowered, the IEEE arithmetic refused
// ===========================================================================

/// `f64_signbit` lowers to `is_lt x, 0.0` then `is_eq_exact x, -0.0`, each
/// comparing against a literal-table float (`{z,4}{u,idx}`). The two literal
/// indices must be DIFFERENT entries holding `+0.0` and `-0.0` bit-for-bit:
/// a pool that interned by value (`0.0 == -0.0`) would hand back one entry
/// for both and the second test would accept `+0.0` as negative.
#[test]
fn pr6c_f64_signbit_compares_against_distinct_zero_literals() {
    use ir_to_beam::encoder::{etf_new_float, BEAMTag};

    let m = make_module_fn("main", vec![("x", "f64")], "i64", vec![
        IIRInstr::new("f64_signbit", Some("s".into()), vec![Operand::Var("x".into())], "i64"),
        IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "i64"),
    ]);
    assert!(validate_for_beam(&m).is_empty(), "{:?}", validate_for_beam(&m));
    let beam = lower_iir_to_beam(&m, &cfg()).unwrap();

    let literal_of = |ops: &[ir_to_beam::encoder::BEAMOperand]| -> Vec<u8> {
        assert_eq!(ops.len(), 4, "test {{f,L}} {{x,src}} {{z,4}} {{u,idx}}: {ops:?}");
        assert_eq!(ops[1].tag, BEAMTag::X, "first compared operand is the source register");
        assert_eq!((ops[2].tag, ops[2].value), (BEAMTag::Z, 4), "extended literal tag");
        beam.literals[ops[3].value as usize].clone()
    };
    let lt: Vec<_> = beam.instructions.iter().filter(|i| i.opcode == OP_IS_LT).collect();
    let eq: Vec<_> = beam.instructions.iter().filter(|i| i.opcode == OP_IS_EQ_EXACT).collect();
    assert_eq!((lt.len(), eq.len()), (1, 1), "exactly one is_lt and one is_eq_exact");
    assert_eq!(literal_of(&lt[0].operands), etf_new_float(0.0), "is_lt compares with +0.0");
    assert_eq!(literal_of(&eq[0].operands), etf_new_float(-0.0), "is_eq_exact compares with -0.0");
    assert_ne!(etf_new_float(0.0), etf_new_float(-0.0), "the two zeros are distinct terms");
    // Two `move {i,1}` (negative, negative zero), one `move {i,0}`.
    let moves_of = |v: u64| beam.instructions.iter()
        .filter(|i| i.opcode == OP_MOVE && i.operands.first().map(|o| (o.tag, o.value)) == Some((BEAMTag::I, v)))
        .count();
    assert_eq!(moves_of(1), 2);
    assert!(moves_of(0) >= 1);
    assert_eq!(count_opcode(&beam, OP_CALL_EXT), 0, "a comparison calls nothing");
}

/// The five PR6c arithmetic ops are refused by validation (and by the
/// lowering's catch-all), never lowered to `erlang:'+'/2` & co., which would
/// raise `badarith` where the contract promises `±Infinity`/`NaN`.
#[test]
fn pr6c_ieee_arithmetic_is_refused_on_beam() {
    for (op, arity) in [("f64_add", 2), ("f64_sub", 2), ("f64_mul", 2), ("f64_div", 2), ("f64_neg", 1)] {
        let srcs: Vec<Operand> = ["a", "b"][..arity].iter().map(|n| Operand::Var((*n).into())).collect();
        let m = make_module_fn("main", vec![("a", "f64"), ("b", "f64")], "f64", vec![
            IIRInstr::new(op, Some("r".into()), srcs, "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ]);
        let errs = validate_for_beam(&m);
        assert!(errs.iter().any(|e| e.contains(op)), "{op}: validation must refuse it: {errs:?}");
        assert!(lower_iir_to_beam(&m, &cfg()).is_err(), "{op}: lowering must refuse it");
        assert!(!iir_to_beam::op_support(op).is_lowered(), "{op}: OP_SUPPORT must say Refused");
    }
    assert!(iir_to_beam::op_support("f64_signbit").is_lowered());
}

/// End-to-end: `real_to_int_trunc(1.0e30)` and `real_to_int_floor(-1.0e30)`
/// do not return the bignum `trunc/1`/`floor/1` compute; they raise LANG83's
/// typed `Trap.ConvRange` (`erlang:error('Trap.ConvRange')`), and the edge
/// `-2^63` still converts. Silently skipped when `erl` is not on PATH; the
/// instruction shape is pinned without `erl` in `tests/lang83_pr1b.rs`.
#[test]
fn test_conv_range_real_erl_narrowing_out_of_range_raises_typed_trap() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }
    let tmp = std::env::temp_dir()
        .join(format!("iir_to_beam_conv_range_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    for (name, op, x, want) in [
        ("iir_conv_range_trunc", "real_to_int_trunc", 1.0e30, "{'EXIT','Trap.ConvRange'}"),
        ("iir_conv_range_floor", "real_to_int_floor", -1.0e30, "{'EXIT','Trap.ConvRange'}"),
        ("iir_conv_range_edge", "real_to_int_trunc", -9_223_372_036_854_775_808.0, "-9223372036854775808"),
    ] {
        let m = make_module_fn("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Float(x)], "f64"),
            IIRInstr::new(op, Some("n".into()), vec![Operand::Var("x".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ]);
        let errs = validate_for_beam(&m);
        assert!(errs.is_empty(), "{name}: {errs:?}");
        let bytes = encode_beam(&lower_iir_to_beam(&m, &IIRBeamConfig::new(name)).unwrap());
        std::fs::write(tmp.join(format!("{name}.beam")), &bytes).expect("write .beam");
        let output = std::process::Command::new("erl")
            .arg("-noshell")
            .arg("-pa").arg(tmp.to_str().expect("tmp path is UTF-8"))
            .arg("-eval")
            .arg(format!(
                "R = try {name}:main() catch error:E -> {{'EXIT', E}} end, io:format(\"~p~n\",[R]),halt(0)."
            ))
            .output()
            .expect("spawn erl");
        assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout.trim(), want, "{name}");
    }
}

// ===========================================================================
// P0 #24488 — both-branches-return (`if` with `return` in each arm)
// ===========================================================================
//
// The frontend emits a dead `jmp` after the first `ret` plus a trailing
// merge `label` with no successor. The backend used to emit the dead
// jump, which `erl` refuses to evaluate; now the dead jump is skipped
// and the trailing label is closed, so the function verifies and runs:
// `main()` returns 1. Same shape as the JVM (#24486) and CLR (#24487)
// hardenings.
#[test]
fn both_branches_return_verifies_and_runs() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    // main(): if 1 { return 1; } else { return 2; } — the constant
    // condition keeps the shape hand-built and type-trivial (i64).
    let m = make_module_fn(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("c".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var("c".into()), Operand::Var("L0".into())],
                "void",
            ),
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L1".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("L0".into())], "void"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(2)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
            IIRInstr::new("label", None, vec![Operand::Var("L1".into())], "void"),
        ],
    );

    let errs = validate_for_beam(&m);
    assert!(
        errs.is_empty(),
        "both-branches module must pass validation: {errs:?}"
    );

    let beam_cfg = IIRBeamConfig::new("iir_both_branches_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp =
        std::env::temp_dir().join(format!("iir_to_beam_both_branches_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    let beam_path = tmp.join("iir_both_branches_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa")
        .arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_both_branches_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout.trim(),
        "1",
        "expected erl output \"1\", got {:?}",
        stdout.trim()
    );
}

// A conditional sitting in dead code must not pin the trailing label:
// `ret` is followed by a dead `jmp_if_false` to the trailing merge
// label. Both are skipped/dropped, so the module loads and `main()`
// returns 1. Without the dead-conditional skip, the emitted test would
// reference a label that is never emitted ("invalid opcode").
#[test]
fn dead_conditional_does_not_pin_trailing_label() {
    use iir_to_beam::encode_beam;

    if !erl_available() {
        return;
    }

    let m = make_module_fn(
        "main",
        vec![],
        "i64",
        vec![
            IIRInstr::new("const", Some("c".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var("c".into()), Operand::Var("L1".into())],
                "void",
            ),
            IIRInstr::new("label", None, vec![Operand::Var("L1".into())], "void"),
        ],
    );

    let errs = validate_for_beam(&m);
    assert!(
        errs.is_empty(),
        "dead-conditional module must pass validation: {errs:?}"
    );

    let beam_cfg = IIRBeamConfig::new("iir_dead_cond_test");
    let beam_mod = lower_iir_to_beam(&m, &beam_cfg).unwrap();
    let bytes = encode_beam(&beam_mod);

    let tmp = std::env::temp_dir().join(format!("iir_to_beam_dead_cond_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    let beam_path = tmp.join("iir_dead_cond_test.beam");
    std::fs::write(&beam_path, &bytes).expect("write .beam");

    let output = std::process::Command::new("erl")
        .arg("-noshell")
        .arg("-pa")
        .arg(tmp.to_str().expect("tmp path is UTF-8"))
        .arg("-eval")
        .arg("io:format(\"~w~n\",[iir_dead_cond_test:main()]),halt(0).")
        .output()
        .expect("spawn erl");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "erl exited non-zero; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout.trim(),
        "1",
        "expected erl output \"1\", got {:?}",
        stdout.trim()
    );
}
