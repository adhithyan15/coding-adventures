//! # iir-to-llvm — IIR → textual LLVM IR backend.
//!
//! Lowers an [`interpreter_ir::IIRModule`] to a `String` containing valid
//! LLVM textual IR (a `.ll` source file).
//!
//! ## Why a new crate?
//!
//! The existing IIR backends (wasm / JVM / CLR / BEAM) all target *managed*
//! runtimes that own register allocation, memory layout, GC, and exception
//! handling.  LLVM is a different beast: an AOT-native target whose output
//! runs on the bare metal of whatever CPU LLVM ships a backend for, with the
//! user's choice of LLVM optimization quality (`opt -O0` … `opt -O3`) in
//! front of it.
//!
//! ## Why textual LLVM IR (not `llvm-sys`)?
//!
//! - **Zero build-time dep.**  We emit a `String`; CI does not need LLVM
//!   installed.  `cargo install` ships a tiny crate.
//! - **Debuggability.**  The output IS the human-readable form.  No FFI ABI
//!   drift, no opaque builder API — just strings we can `assert!` on.
//! - **Forward-compat.**  If we later want JIT execution via `llvm-sys`, we
//!   can add a second emitter alongside the textual one without breaking
//!   callers.
//!
//! ## Pipeline
//!
//! ```text
//! IIRModule
//!   → validate_for_llvm()     pre-flight, returns Vec<String>
//!   → lower_iir_to_llvm()     two-pass, returns String (the .ll source)
//!   → (optional) llc / opt    user runs these — out of scope for this crate
//!   → object file → linker → native executable
//! ```
//!
//! ## Scope of v0.2.0 (LLVM02)
//!
//! Function signatures + four instructions:
//!
//! | IIR op     | Lowering strategy                                      |
//! |------------|--------------------------------------------------------|
//! | `const`    | tracked in a name→operand map, no LLVM line emitted    |
//! | `mov`      | aliases dest to source's operand, no LLVM line emitted |
//! | `ret_void` | `  ret void`                                           |
//! | `ret`      | `  ret <ty> <operand>`                                 |
//!
//! Tracking constants and moves in a side map (rather than emitting
//! `%dest = add 0, src` no-ops) keeps the output looking like what
//! `opt -mem2reg` would produce — short, idiomatic, easy to eyeball-verify.
//!
//! Everything else is `UnsupportedOp` / `UnsupportedType`.  v0.3.0 (LLVM03)
//! adds typed arithmetic + comparisons + branches.
//!
//! ## Quick start
//!
//! ```
//! use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
//! use iir_to_llvm::{lower_iir_to_llvm, IIRLlvmConfig};
//!
//! let fn_ = IIRFunction::new(
//!     "answer",
//!     vec![],
//!     "i64",
//!     vec![
//!         IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "i64"),
//!         IIRInstr::new("ret",   None,             vec![Operand::Var("v".into())], "i64"),
//!     ],
//! );
//! let module = IIRModule {
//!     name: "demo".into(),
//!     functions: vec![fn_],
//!     entry_point: Some("answer".into()),
//!     language: "test".into(),
//!     exports: vec![],
//!     imports: vec![],
//!     release: None,
//!     str_max_bytes: None,
//! };
//!
//! let ll = lower_iir_to_llvm(&module, &IIRLlvmConfig::default())
//!     .expect("lowering should succeed");
//! assert!(ll.contains("define i64 @answer()"));
//! assert!(ll.contains("ret i64 42"));
//! ```

use interpreter_ir::opcodes::{array_elem_type, is_array_type};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;

/// LANG83: this backend's declaration for every standard operation (see the
/// module docs and `code/specs/LANG83-iir-standard-operation-registry.md`).
pub mod op_support;
mod lang83_f64;
pub use op_support::{op_support, OP_SUPPORT};

// ===========================================================================
// IIRLlvmConfig
// ===========================================================================

/// Configuration for the IIR → LLVM textual IR lowering pass.
///
/// `target_triple` defaults to a fixed string (`"x86_64-unknown-linux-gnu"`)
/// for deterministic test output.  Override via [`IIRLlvmConfig::with_target`]
/// when you actually intend to run `llc` for a non-default architecture.
///
/// We deliberately do NOT detect the host triple at build time: that would
/// make doctests host-dependent and create a cross-compilation footgun.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IIRLlvmConfig {
    pub module_name: String,
    pub target_triple: String,
}

impl IIRLlvmConfig {
    /// Build a config with a custom module name; keeps the default triple.
    pub fn new(module_name: impl Into<String>) -> Self {
        Self {
            module_name: module_name.into(),
            ..Self::default()
        }
    }

    /// Override the LLVM target triple.
    pub fn with_target(mut self, triple: impl Into<String>) -> Self {
        self.target_triple = triple.into();
        self
    }
}

impl Default for IIRLlvmConfig {
    fn default() -> Self {
        Self {
            module_name: "iir_module".into(),
            target_triple: "x86_64-unknown-linux-gnu".into(),
        }
    }
}

// ===========================================================================
// IIRLlvmError
// ===========================================================================

/// Errors that can occur during IIR → LLVM IR lowering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IIRLlvmError {
    /// The module failed pre-flight validation.
    ValidationFailed(Vec<String>),
    /// An IIR opcode not yet supported by this backend.
    UnsupportedOp { function: String, op: String },
    /// A type hint that does not map to any LLVM type this backend handles.
    UnsupportedType { function: String, type_hint: String },
    /// An operand has an unexpected shape (e.g. `Int` where `Var` expected).
    InvalidOperand { function: String, detail: String },
    /// A `Var` operand references a name never defined in this function.
    UndefinedVariable { function: String, name: String },
}

impl fmt::Display for IIRLlvmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValidationFailed(errs) => {
                write!(f, "validation failed:\n  {}", errs.join("\n  "))
            }
            Self::UnsupportedOp { function, op } => {
                write!(f, "unsupported op in function {function:?}: {op}")
            }
            Self::UnsupportedType { function, type_hint } => {
                write!(f, "unsupported type in function {function:?}: {type_hint}")
            }
            Self::InvalidOperand { function, detail } => {
                write!(f, "invalid operand in function {function:?}: {detail}")
            }
            Self::UndefinedVariable { function, name } => {
                write!(f, "undefined variable {name:?} in function {function:?}")
            }
        }
    }
}

impl std::error::Error for IIRLlvmError {}

// ===========================================================================
// Type mapping — IIR type-hint → LLVM type name
// ===========================================================================
//
// LLVM types have no signedness — `i32` covers both `i32` and `u32`.  The
// signed-ness shows up in the *opcode* (`sdiv` vs `udiv`, `slt` vs `ult`)
// rather than the type, which is why arithmetic lowering in v0.3.0+ has to
// remember both pieces of information.
//
// Float and double map to LLVM's `float` and `double` respectively.
//
// Anything else (refs, str, polymorphic) is rejected in this scalar layer.
fn llvm_type_for(type_hint: &str, function: &str) -> Result<&'static str, IIRLlvmError> {
    match type_hint {
        "void" => Ok("void"),
        // i1 is LLVM's boolean — added in LLVM03 so comparison results can
        // be requested at i1 width without a redundant zext+trunc round-trip.
        "i1"  | "bool" => Ok("i1"),
        // u4 (Nib's 4-bit nibble) has no native LLVM width; it rides in an i8
        // and the E2 wrap mask (`and i64 …, 0xF`) enforces the 4-bit range.
        "u4"  => Ok("i8"),
        "i8"  | "u8"  => Ok("i8"),
        "i16" | "u16" => Ok("i16"),
        "i32" | "u32" => Ok("i32"),
        "i64" | "u64" => Ok("i64"),
        "f32" => Ok("float"),
        "f64" => Ok("double"),
        // McCarthy W12b (tagged-word lisp): a lisp value is a tagged 64-bit word
        // (the C runtime's `LispyValue`), and the polymorphic `any` flows as the
        // same word. A lisp heap reference (`ref<LispyPair>`, and any future
        // `ref<Lispy…>`) is likewise carried as a tagged `i64` — the runtime owns
        // the cell layout, the backend only moves words and calls `__dyn_*`.
        // NON-lisp references (`ref<Foo>`) remain unsupported (no value model).
        "any" => Ok("i64"),
        // A lisp heap reference is carried as a tagged `i64`: `ref<LispyPair>`
        // (a cons cell) and `ref<any>` (a `dyn_pair_first`/`dyn_pair_rest` result, or a
        // re-boxed `dyn_box_int` arithmetic result — E6d-2b) alike. The runtime
        // owns the cell layout; the backend only moves words and calls `__dyn_*`.
        "ref<any>" => Ok("i64"),
        t if t.starts_with("ref<Lispy") => Ok("i64"),
        // McCarthy W13 (F6): an interned symbol is a tagged 64-bit immediate.
        "symbol" => Ok("i64"),
        // E4-dyn (E4d-2b): a `str` VALUE is carried as an i64 **handle** — the
        // address of a `[i64 len][bytes…]` block.  Mapping it here lets a string
        // flow through a function boundary (a `str` parameter or return type) and
        // a `call` result, so an ALGOL `string procedure`'s returned string is a
        // first-class value.  String *operations* still dispatch on the `"str"`
        // type_hint separately (`lower_str_*`); this only governs the LLVM value
        // type at those boundaries.
        "str" => Ok("i64"),
        t if is_array_type(t) => Ok("ptr"),
        other => Err(IIRLlvmError::UnsupportedType {
            function: function.to_string(),
            type_hint: other.to_string(),
        }),
    }
}

// ===========================================================================
// validate_for_llvm
// ===========================================================================

/// Supported instruction opcodes through v0.3.0 (LLVM03).
///
/// Adding an opcode here requires also handling it in
/// [`lower_instr`] — the validator and the lowerer must stay in lockstep.
///
/// LLVM02 added: `const`, `mov`, `ret`, `ret_void`.
/// LLVM03 added: arithmetic (`add`/`sub`/`mul`/`div`/`mod`/`rem`), comparison
/// (`eq`/`ne`/`lt`/`le`/`gt`/`ge` plus their `cmp_`-prefixed aliases per
/// gap G1 in the multi-language backend plan), and control flow
/// (`label`/`jmp`/`jmp_if_true`/`jmp_if_false`).
const SUPPORTED_OPS: &[&str] = &[
    // LLVM02
    "const", "mov", "ret", "ret_void",
    // LLVM03 — arithmetic and bitwise/logical scalar ops
    "add", "sub", "mul", "div", "mod", "rem",
    "and", "or", "xor",
    // logical shifts — `shl` / `shr`, with the NIB00 N4 count rule (a count of
    // N or more, N the width, gives 0); see `lower_shift`. Unlocks Nib `<<` / `>>`
    // and the `hi` built-in (#21477).
    "shl", "shr",
    // bitwise NOT — synthesised as `xor x, -1` (LLVM has no `not`); unlocks
    // Nib N3-`~` and Oct O2-`~`.
    "not",
    // unary negation — `fneg` for floats, `sub 0, x` for integers.  Used by
    // BASIC ABS/SGN inline conditionals and any frontend that emits unary `-`.
    "neg",
    // LLVM03 — comparison (both naked and cmp_-prefixed; see G1)
    "eq", "ne", "lt", "le", "gt", "ge",
    "cmp_eq", "cmp_ne", "cmp_lt", "cmp_le", "cmp_gt", "cmp_ge",
    // LLVM03 — control flow
    "label", "jmp", "jmp_if_true", "jmp_if_false",
    // LLVM04 — calls
    "call", "call_builtin",
    // LLVM05 — byte-tape memory (LANG-MATRIX LM-L Brainfuck). `alloc_bytes`
    // mallocs a zero-filled tape, `load_byte`/`store_byte` index it at byte
    // width (zero-extend on load, truncate on store). The same op trio the
    // x86_64 / native AOT backend already supports (LANG76); we add the LLVM
    // lowering so Brainfuck — which builds an implicit byte tape — compiles.
    "alloc_bytes", "load_byte", "store_byte",
    // E6d-6-LLVM — word-granular heap objects: the structural `alloc` /
    // `field_store` / `field_load` / `is_null` ops a Twig record/union
    // constructor + accessors emit (a `ref<LispyPair>` cons chain), matching the
    // native backend (LANG77). `alloc [size]` calls `__twig_gc_alloc`; a field is
    // a raw 64-bit word at index*8. Lets records/unions/`match` run on LLVM (they
    // already run on native/WASM/JVM/CLR).
    "alloc", "field_store", "field_load", "is_null",
    // LANG-FULL E5 — bounds-checked arrays (the *static* representation:
    // length-prefixed flat `calloc` block + an explicit compare/trap, vs the
    // JVM/CLR managed-array native check). `alloc_array` allocates `[i64 len]
    // [elems…]`; `array_get`/`array_set` bounds-check the index then GEP+load/
    // store; `array_len` reads the header.
    "alloc_array", "array_get", "array_set", "array_len",
    // LANG-FULL E6 (layer 1) — typed module globals. A function reads/writes a
    // module-level variable via `global_load`/`global_store`; each distinct
    // global name becomes a module-level `@__twig_global_N = internal global i64`
    // (the LLVM analogue of the native `_twig_globals` slots / JVM-CLR static
    // fields). The name is a string literal, never a register.
    "global_load", "global_store",
    // LANG-FULL E8 — numeric conversions integer↔real. `int_to_real` is
    // `sitofp i64 → double`; `real_to_int_trunc`/`real_to_int_floor` round
    // (`@llvm.trunc.f64`/`@llvm.floor.f64`), range-check (trap on
    // NaN/∞/out-of-i64-range, matching the VM), then `fptosi double → i64`.
    "int_to_real", "real_to_int_trunc", "real_to_int_floor",
    // AL8 sqrt + transcendentals — IEEE-754 ops via LLVM intrinsics / libm.
    "f64_sqrt", "f64_sin", "f64_cos", "f64_ln", "f64_exp", "f64_atan", "f64_tan",
    // BA-pow — two-argument pow(base, exp) via libm `@pow`.
    "f64_pow",
    // LANG-FULL E4 — string literal foothold for the static LLVM column.
    // `str_const` materialises a length-prefixed private constant. `str_index`,
    // `str_concat`, `str_slice`, `str_len`, and `str_eq` use literal metadata where
    // possible; `str_cmp` also calls the generic C runtime for non-literal handles.
    // Richer dynamic byte-string ops remain unsupported.
    "str_const", "str_index", "str_concat", "str_slice", "str_len", "str_eq", "str_cmp",
    "print_str",
    // LANG83 PR1b — floor division with defined traps, and `trap` itself. Both
    // lower to code that calls the module's own `@__iir_trap` definition (see
    // `emit_lang83_runtime`), so no harness C runtime is needed.
    "i64_div_floor", "i64_mod_floor", "trap",
    // LANG83 PR4 — overflow-checked arithmetic via the
    // `@llvm.s{add,sub,mul}.with.overflow.i64` intrinsics; overflow branches
    // to the same module-local `@__iir_trap` with `Trap.Overflow`.
    "i64_add_ovf", "i64_sub_ovf", "i64_mul_ovf", "i64_neg_ovf",
    // LANG83 PR6c — non-trapping IEEE-754 binary64 arithmetic (`fadd` …
    // `fneg`, which never trap in LLVM's default floating-point environment)
    // and the sign-bit test (`bitcast` + `lshr 63`).
    "f64_add", "f64_sub", "f64_mul", "f64_div", "f64_neg", "f64_signbit",
    // LANG83 PR7b — the language-neutral float primitives. `f64_class` is a
    // `bitcast` and three integer compares inline; `f64_digits` / `f64_exp10`
    // call the module's own `internal` wrappers around the PR6a digit
    // core (`lang83_f64.rs`), so they need no runtime and no `putchar`.
    "f64_class", "f64_digits", "f64_exp10",
    // LANG83 A3 — the host byte ops, as calls into `twig_runtime.c`.
    "host_read_byte", "host_write_byte",
];

/// Builtins the LLVM backend knows how to lower.
///
/// Each entry maps to an extern declaration emitted once per module (at the
/// top, after the header) and a `call` site at each use point.  Today only
/// `print_i64` is supported — the LLVM counterpart to wasm's
/// `env.__print_i64` import (iir-to-wasm v0.8.0), JVM's
/// `env/BasicRuntime.println(J)V` (iir-to-jvm-class-file v0.7.0), and CLR's
/// `env.BasicRuntime::PrintI64(int64)` (iir-to-cil-bytecode v0.7.0). E4 also
/// adds `print_str`, which lowers to a separate `@__print_str(ptr, i64)` runtime
/// call from the dedicated `print_str` opcode rather than through `call_builtin`.
///
/// Convention: BASIC's PRINT lowers to `@__print_i64` in textual LLVM IR.
/// We pick that name (rather than `@env.__print_i64` etc.) because LLVM
/// global names commonly use `__` for runtime / launcher symbols, and the
/// downstream linker resolves the host implementation.
///
/// LLVM05 (LANG-MATRIX LM-L Brainfuck) adds `putchar` / `getchar` — Brainfuck's
/// `.` and `,`. These lower directly to the libc `@putchar(i32)` / `@getchar()`
/// the C standard library already provides, so no host-runtime shim is needed
/// (unlike `print_i64`); `clang` links libc by default.
/// `input_i64` — BASIC's `INPUT X` — lowers to `@__twig_input_i64()` from the
/// AOT runtime archive, which reads a line from stdin and parses it as `int64_t`.
/// `input_str` — BASIC's string `INPUT A$` (E4-dyn) — lowers to
/// `@__twig_input_str()`, which reads a whole line and returns an i64 handle to a
/// `[i64 len][bytes]` heap block (the runtime-string repr `print_str` reads).
///
/// `gc_live_bytes` (Twig GC completion round) — mirrors aarch64/x86_64-backend's
/// identically-named diagnostic builtin — lowers to `@__twig_gc_live_bytes()`,
/// exposing `FlatHeap::live_bytes` so a Twig program (or an end-to-end test) can
/// observe the collector's live-byte total directly, rather than assuming it
/// behaves the same as the native backends from reading source alone.
///
/// `gc_set_auto_minor` / `gc_collect_minor_precise` / `gc_kind_of` (AOT00-T8
/// follow-up, write-barrier emission): test-only diagnostic seams, not exposed to
/// Twig source. `gc_collect_minor_precise` (a *direct*, unconditional minor
/// collection) is gated on `__gc_set_auto_minor`'s attestation, same as the
/// automatic `should_collect_minor` policy path — see `__gc_collect_minor_precise`'s
/// own doc (security-review finding: an earlier version of this seam bypassed that
/// gate entirely, since the direct entry point didn't yet enforce it). `gc_set_auto_minor`
/// is what a hand-built end-to-end test calls first to attest before driving a real
/// minor collection; `gc_kind_of` then checks a specific object's survival by kind
/// id, the only reliable signal per this crate's own `array_ref_tracing.rs` lesson
/// (a `freed`-count or conservative-scan-dependent assertion is not deterministic
/// enough to prove one specific object's fate).
const SUPPORTED_BUILTINS: &[&str] = &[
    "print_i64",
    // LANG83 PR1b — decimal, no newline. Lowers to the module's own
    // `linkonce_odr` `@__iir_write_i64` (libc `printf("%lld")`), so it needs no
    // host shim and shares libc's `stdout` with `putchar`.
    "write_i64",
    // No float writer: LANG83 PR6a's `write_f64_py` / `write_f64_js` were
    // removed in PR7e. A compiler prints a float with its own helper over
    // `f64_digits` / `f64_exp10` (the module-local core in `lang83_f64.rs`).
    "putchar",
    "getchar",
    "input_i64",
    "input_more",
    "input_str",
    "gc_live_bytes",
    "gc_set_auto_minor",
    "gc_collect_minor_precise",
    "gc_kind_of",
];

#[derive(Debug, Clone)]
struct LlvmStringLiteralDef {
    symbol: String,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
struct LlvmStringLiteralRef {
    symbol: String,
    len: usize,
}

/// McCarthy W12b — the **tagged-word dynamic-value** builtins the LLVM backend
/// lowers to `call`s into the shared C runtime
/// (`twig-aot/runtime/dynval_runtime.c`), the same runtime the native AOT
/// backend links. Each entry is `(iir_name, runtime_symbol, arity)`; every
/// dynamic value is a tagged 64-bit word, so the signature is always
/// `i64 (i64 × arity)`. The registered names (LANG83 PR7f, family `Dynamic`)
/// map to the runtime's `__dyn_*` symbols by prefixing `__`.
///
/// | iir name          | runtime symbol      | meaning                              |
/// |-------------------|---------------------|--------------------------------------|
/// | `dyn_pair_new`    | `__dyn_pair_new`    | a fresh pair `[a|b]` (Lisp `cons`)   |
/// | `dyn_pair_first`  | `__dyn_pair_first`  | a pair's first field (`car`)         |
/// | `dyn_pair_rest`   | `__dyn_pair_rest`   | a pair's second field (`cdr`)        |
/// | `dyn_is_pair`     | `__dyn_is_pair`     | pair test → dynamic boolean          |
/// | `dyn_is_nil`      | `__dyn_is_nil`      | nil test → dynamic boolean           |
/// | `dyn_tag`         | `__dyn_tag`         | the tag number (`x & 7`)             |
/// | `dyn_box_int`     | `__dyn_box_int`     | int → tagged word                    |
/// | `dyn_unbox_int`   | `__dyn_unbox_int`   | tagged word → int                    |
/// | `dyn_nil`         | `__dyn_nil`         | nil                                  |
///
/// Lisp's `equal?`, `not`, truthiness and exit coercion were rows here too
/// (`dyn_equal`, `dyn_not`, `dyn_truthy`, `dyn_to_exit_code`) until LANG83
/// PR7f-2. They are one language family's rules, so the Lisp-family lowering
/// now writes them as module IIR over the rows above.
const DYN_BUILTINS: &[(&str, &str, usize)] = &[
    ("dyn_pair_new", "__dyn_pair_new", 2),
    ("dyn_pair_first", "__dyn_pair_first", 1),
    ("dyn_pair_rest", "__dyn_pair_rest", 1),
    ("dyn_is_pair", "__dyn_is_pair", 1),
    ("dyn_is_nil", "__dyn_is_nil", 1),
    ("dyn_tag", "__dyn_tag", 1),
    ("dyn_box_int", "__dyn_box_int", 1),
    ("dyn_unbox_int", "__dyn_unbox_int", 1),
    ("dyn_nil", "__dyn_nil", 0),
];

/// Look up a `dyn_*` builtin by its IIR name.
fn dyn_builtin(name: &str) -> Option<&'static (&'static str, &'static str, usize)> {
    DYN_BUILTINS.iter().find(|(n, _, _)| *n == name)
}

/// Pre-flight validation for IIR → LLVM lowering.
///
/// Returns a `Vec<String>` of human-readable error messages.  An empty vector
/// means the module is safe to pass to [`lower_iir_to_llvm`].
///
/// # Checks
///
/// 1. Every instruction's `op` is in [`SUPPORTED_OPS`].
/// 2. Every instruction's `type_hint` maps to an LLVM type (see
///    [`llvm_type_for`]).
/// 3. Every function's return type maps to an LLVM type.
/// 4. The module's string ceiling (LANG83 PR5a, #18800):
///    [`IIRModule::str_ceiling_errors`] — no `str_const` longer than
///    `str_ceiling()`, and no `str_max_bytes` above `STR_MAX_BYTES`.
///
/// These mirror the post-hoc checks the lowerer would do anyway, but
/// surfaced up-front so callers can fail-fast and aggregate all errors.
pub fn validate_for_llvm(module: &IIRModule) -> Vec<String> {
    let mut errors = Vec::new();

    // ── LANG83 PR5a: the module's string ceiling (#18800) ───────────────────
    //
    // A `str_const` longer than the module's ceiling (`StrTooLong`), or a
    // ceiling above the registry's (`StrMaxBytes`), is malformed IR: no
    // column could hold the literal, and `str_concat` is the only op allowed
    // to find an over-long string at run time.  `IIRModule::validate` knew
    // this, but nothing on the way to a backend called it, so every column
    // compiled such a module.  The shared check lives in `interpreter-ir`, so
    // every column refuses exactly the same modules.
    errors.extend(module.str_literal_errors());

    for func in &module.functions {
        // Return type check.
        if llvm_type_for(&func.return_type, &func.name).is_err() {
            errors.push(format!(
                "UnsupportedType: function {:?}, return type {:?} not supported by LLVM backend",
                func.name, func.return_type
            ));
            // Don't bail — keep collecting so the caller sees everything.
        }
        // Per-param type check.
        for (pname, pty) in &func.params {
            if llvm_type_for(pty, &func.name).is_err() {
                errors.push(format!(
                    "UnsupportedType: function {:?}, param {:?} type {:?} not supported",
                    func.name, pname, pty
                ));
            }
        }
        // Per-instruction checks.
        for instr in &func.instructions {
            if !SUPPORTED_OPS.contains(&instr.op.as_str()) {
                errors.push(format!(
                    "UnsupportedOp: function {:?}, op {:?} not in LLVM backend's whitelist (supported: {:?})",
                    func.name, instr.op, SUPPORTED_OPS
                ));
            }
            if instr.op == "str_const" {
                validate_str_const(func, instr, &mut errors);
                continue;
            }
            if instr.op == "str_concat" {
                validate_str_concat(func, instr, &mut errors);
                continue;
            }
            if instr.op == "str_slice" {
                validate_str_slice(func, instr, &mut errors);
                continue;
            }
            if instr.op == "str_index" {
                validate_str_index(func, instr, &mut errors);
                continue;
            }
            if instr.op == "str_len" {
                validate_str_len(func, instr, &mut errors);
                continue;
            }
            if instr.op == "str_eq" {
                validate_str_eq(func, instr, &mut errors);
                continue;
            }
            if instr.op == "str_cmp" {
                validate_str_cmp(func, instr, &mut errors);
                continue;
            }
            if instr.op == "print_str" {
                validate_print_str(func, instr, &mut errors);
                continue;
            }
            if instr.op == "trap" {
                // `trap` carries a kind literal, not a value: srcs = [Str(kind)]
                // with the kind in the closed LANG83 table.
                if trap_kind_operand(instr).is_none() {
                    errors.push(format!(
                        "InvalidOperand: function {:?}, trap requires srcs = [Operand::Str(registered trap kind)], got {:?}",
                        func.name, instr.srcs
                    ));
                }
                continue;
            }
            // `ret_void` carries type_hint "void"; everything else carries a
            // real type.  Both go through `llvm_type_for`. An `alloc_array`
            // carries an `array<T>` hint (LANG-FULL E5) — not a scalar LLVM type,
            // so validate its *element* `T` instead (the handle itself is a `ptr`).
            let type_ok = match array_elem_type(&instr.type_hint) {
                Some(elem) => llvm_type_for(&elem, &func.name).is_ok(),
                None => llvm_type_for(&instr.type_hint, &func.name).is_ok(),
            };
            if !type_ok {
                errors.push(format!(
                    "UnsupportedType: function {:?}, instr {:?} type_hint {:?} not supported",
                    func.name, instr.op, instr.type_hint
                ));
            }
        }
    }

    errors
}

fn validate_str_const(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_const requires a dest",
            func.name
        ));
    }
    if instr.type_hint != "str" {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_const type_hint {:?} must be \"str\"",
            func.name, instr.type_hint
        ));
    }
    // Any bytes (LANG83 PR5b): the constant is written as `c"\XX…"`, one
    // hex escape per byte, so no byte needs a special case. This accepted
    // printable ASCII plus tab, newline and carriage return only.
    match instr.srcs.as_slice() {
        [Operand::Str(_) | Operand::Bytes(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_const requires exactly one string literal (Operand::Str or Operand::Bytes)",
            func.name
        )),
    }
}

fn validate_print_str(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_some() {
        errors.push(format!(
            "InvalidOperand: function {:?}, print_str must not have a dest",
            func.name
        ));
    }
    if instr.type_hint != "void" {
        errors.push(format!(
            "UnsupportedType: function {:?}, print_str type_hint {:?} must be \"void\"",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, print_str requires exactly one Operand::Var",
            func.name
        )),
    }
}

fn validate_str_len(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_len requires a dest",
            func.name
        ));
    }
    if llvm_type_for(&instr.type_hint, &func.name).is_err() {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_len result type {:?} is not supported",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_len requires exactly one Operand::Var",
            func.name
        )),
    }
}

fn validate_str_concat(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_concat requires a dest",
            func.name
        ));
    }
    if instr.type_hint != "str" {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_concat result type {:?} must be \"str\"",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_), Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_concat requires exactly two Operand::Var sources",
            func.name
        )),
    }
}

fn validate_str_slice(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_slice requires a dest",
            func.name
        ));
    }
    if instr.type_hint != "str" {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_slice result type {:?} must be \"str\"",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_), Operand::Var(_), Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_slice requires string, start, and end Operand::Var sources",
            func.name
        )),
    }
}

fn validate_str_index(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_index requires a dest",
            func.name
        ));
    }
    if llvm_type_for(&instr.type_hint, &func.name).is_err() {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_index result type {:?} is not supported",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_), Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_index requires exactly two Operand::Var sources",
            func.name
        )),
    }
}

fn validate_str_eq(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_eq requires a dest",
            func.name
        ));
    }
    if llvm_type_for(&instr.type_hint, &func.name).is_err() {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_eq result type {:?} is not supported",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_), Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_eq requires exactly two Operand::Var sources",
            func.name
        )),
    }
}

fn validate_str_cmp(func: &IIRFunction, instr: &IIRInstr, errors: &mut Vec<String>) {
    if instr.dest.is_none() {
        errors.push(format!(
            "InvalidOperand: function {:?}, str_cmp requires a dest",
            func.name
        ));
    }
    if llvm_type_for(&instr.type_hint, &func.name).is_err() {
        errors.push(format!(
            "UnsupportedType: function {:?}, str_cmp result type {:?} is not supported",
            func.name, instr.type_hint
        ));
    }
    match instr.srcs.as_slice() {
        [Operand::Var(_), Operand::Var(_)] => {}
        _ => errors.push(format!(
            "InvalidOperand: function {:?}, str_cmp requires exactly two Operand::Var sources",
            func.name
        )),
    }
}

// ===========================================================================
// Lowering
// ===========================================================================

/// Lower an [`IIRModule`] to a `String` containing LLVM textual IR.
///
/// # Output shape
///
/// ```text
/// ; ModuleID = '<module_name>'
/// target triple = "<target_triple>"
///
/// define <ret_ty> @<fn_name>(<param_ty> %<param>, ...) {
///   ret <ty> <value>
/// }
/// ```
pub fn lower_iir_to_llvm(
    module: &IIRModule,
    cfg: &IIRLlvmConfig,
) -> Result<String, IIRLlvmError> {
    // ── Pre-flight ────────────────────────────────────────────────────────
    let errors = validate_for_llvm(module);
    if !errors.is_empty() {
        return Err(IIRLlvmError::ValidationFailed(errors));
    }

    // ── Build the callee signature table ──────────────────────────────────
    //
    // Every `call <name>(...)` site needs the param types of `<name>` to
    // emit a well-typed LLVM call.  IIR's `call` instruction carries the
    // return type in its `type_hint` but not the param types, so we
    // pre-scan the module once and stash a `name → FnSig` map.  This is
    // O(n) in the number of functions and avoids re-scanning per call.
    let mut callee_sigs: HashMap<String, FnSig> = HashMap::new();
    for f in &module.functions {
        let ret = llvm_type_for(&f.return_type, &f.name)?;
        let mut params = Vec::with_capacity(f.params.len());
        for (_, pty) in &f.params {
            params.push(llvm_type_for(pty, &f.name)?);
        }
        let wraps = is_c_entry(module, &f.name) && c_main_return_extension(&f.return_type, ret).is_some();
        let symbol = if wraps { C_ENTRY_BODY.to_string() } else { llvm_fn_ident(&f.name) };
        callee_sigs.insert(f.name.clone(), FnSig {
            param_types: params,
            return_type: ret,
            symbol,
        });
    }

    // ── Header ────────────────────────────────────────────────────────────
    let mut out = String::with_capacity(256);
    out.push_str(&format!("; ModuleID = '{}'\n", cfg.module_name));
    out.push_str(&format!("target triple = \"{}\"\n", cfg.target_triple));

    // ── Extern declarations for builtins actually used ────────────────────
    //
    // Pre-scan to find every `call_builtin "<name>"` that appears in any
    // function body, and emit one `declare` line per used builtin.  We do
    // this up-front (rather than incrementally as we lower) so the output
    // has the canonical LLVM shape: header → declares → defines.
    //
    // Currently the only supported builtin is `print_i64` (LLVM convention
    // chosen for BASIC's PRINT — see `SUPPORTED_BUILTINS` doc above).
    let mut used_print_i64 = false;
    let mut used_print_str = false;
    // LLVM05 — Brainfuck I/O + tape: libc `putchar`/`getchar` and the
    // allocator behind `alloc_bytes`. Declared once each, when used.
    let mut used_putchar = false;
    let mut used_getchar = false;
    // BA-INPUT: BASIC's `INPUT X` lowers to `@__twig_input_i64()` from the AOT
    // runtime archive (reads a line, parses as int64_t; 0 on EOF/parse failure).
    let mut used_input_i64 = false;
    let mut used_input_more = false;
    // E4-dyn: BASIC string `INPUT A$` lowers to `@__twig_input_str()` (reads a
    // line, returns an i64 handle to a `[i64 len][bytes]` heap block).
    let mut used_input_str = false;
    let mut used_alloc_bytes = false;
    let mut used_gc_alloc = false;
    // AOT00-T1y: set when any `alloc` takes the default/16-byte pair shape
    // (movable `__twig_gc_alloc_pair`), distinct from `used_gc_alloc` (the
    // conservative, kind-0 `__twig_gc_alloc` fallback for any other size).
    let mut used_gc_alloc_pair = false;
    // AOT00-T8 follow-up: `field_store` and `array_set` both need the
    // generational write barrier (`@__twig_gc_write_barrier`) so a real minor
    // collection can eventually be turned on for LLVM output — see
    // `lower_field_store`/`lower_array_set`'s own docs for why the call is
    // unconditional (no pointer/non-pointer discrimination needed).
    let mut used_write_barrier = false;
    // Twig GC completion round: `call_builtin "gc_live_bytes"` (a diagnostic,
    // mirroring aarch64/x86_64-backend's identically-named builtin) lowers to
    // `@__twig_gc_live_bytes()` from the shared `gc-core-capi` archive.
    let mut used_gc_live_bytes = false;
    // AOT00-T8 follow-up test seams — see `SUPPORTED_BUILTINS`'s own doc.
    let mut used_gc_set_auto_minor = false;
    let mut used_gc_collect_minor_precise = false;
    let mut used_gc_kind_of = false;
    // LANG-FULL E5: any array op needs `@calloc` (the allocation) and `@llvm.trap`
    // (the out-of-bounds trap). `is_array_op` covers alloc_array/array_*.
    let mut used_arrays = false;
    // LANG-FULL E4: direct-literal `str_index` can emit `@llvm.trap` when a
    // compile-known index is out of bounds.
    let mut used_str_index = false;
    // E4-dyn runtime string concatenation over non-literal operands lowers to a
    // call to `@__twig_str_concat` (from the AOT archive). Set whenever any
    // `str_concat` op appears; if it turns out to fold to a compile-time literal,
    // the declare is simply unused (a declare with no call site is legal LLVM and
    // creates no undefined-symbol reference at link time).
    let mut used_str_concat = false;
    let mut used_str_slice = false;
    // E4-dyn runtime string equality over non-literal operands lowers to a call to
    // `@__twig_str_eq`. Set whenever any `str_eq` op appears; an unused declare is
    // legal LLVM (same rationale as `used_str_concat`).
    let mut used_str_eq = false;
    // E4-dyn runtime lexical ordering over non-literal operands calls
    // `@__twig_str_cmp`. The literal fast path still folds to -1/0/1.
    let mut used_str_cmp = false;
    // LANG-FULL E8: the `real_to_int_*` conversions need `@llvm.trap` (the
    // out-of-range trap) plus the `@llvm.floor.f64`/`@llvm.trunc.f64` rounding
    // intrinsics. `is_conversion` covers int_to_real / real_to_int_{trunc,floor}.
    let mut used_conversions = false;
    // AL8 sqrt/trig: `f64_sqrt`/`f64_sin`/`f64_cos`/`f64_ln`/`f64_exp` each
    // lower to a single LLVM intrinsic call — one `declare` per used op.
    // `f64_atan`/`f64_tan` use direct libm declarations (no LLVM intrinsic).
    let mut used_f64_sqrt = false;
    let mut used_f64_sin  = false;
    let mut used_f64_cos  = false;
    let mut used_f64_ln   = false;
    let mut used_f64_exp  = false;
    let mut used_f64_atan = false;
    let mut used_f64_tan  = false;
    // BA-pow: `f64_pow` lowers to `call double @pow(double, double)` — libm.
    let mut used_f64_pow = false;
    // McCarthy W12b: collect the tagged-word lisp builtins actually used, in
    // first-seen order, so each gets exactly one `declare i64 @__dyn_*`.
    let mut used_lispy: Vec<&'static (&'static str, &'static str, usize)> = Vec::new();
    // LANG83 PR1b: `write_i64` and every trap kind the module can raise (an
    // explicit `trap`, or the defined traps of the floor-division ops) — each
    // gets one self-contained definition / message constant.
    let mut used_write_i64 = false;
    // LANG83 PR7b: `f64_digits` / `f64_exp10` pull in the digit core and its
    // two wrappers (`LANG83_F64_DIGITS_LL`); they write nothing, so no
    // `putchar`.
    let mut used_f64_digit_ops = false;
    let mut trap_kinds: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    // LANG83 PR4: the `*.with.overflow` intrinsics the checked ops call, each
    // declared once.
    let mut used_ovf_intrinsics: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    for f in &module.functions {
        for i in &f.instructions {
            match i.op.as_str() {
                "trap" => {
                    if let Some((_, id)) = trap_kind_operand(i) {
                        trap_kinds.insert(id);
                    }
                }
                "i64_div_floor" | "i64_mod_floor" => {
                    for kind in floor_trap_kinds(&i.op) {
                        trap_kinds.extend(interpreter_ir::exception_kind::trap_kind_id(kind));
                    }
                }
                // LANG83 PR5a: a folded out-of-range `str_index` / `str_slice`
                // raises `Trap.Bounds` through the module's own `@__iir_trap`.
                // (The runtime path's helpers trap through `__twig_trap`.)
                "str_index" | "str_slice" => {
                    trap_kinds.extend(interpreter_ir::exception_kind::trap_kind_id(
                        interpreter_ir::exception_kind::TRAP_BOUNDS,
                    ));
                }
                // LANG83: a failed narrowing raises the typed `Trap.ConvRange`.
                "real_to_int_trunc" | "real_to_int_floor" => {
                    trap_kinds.extend(interpreter_ir::exception_kind::trap_kind_id(
                        interpreter_ir::exception_kind::TRAP_CONV_RANGE,
                    ));
                }
                op if overflow_intrinsic(op).is_some() => {
                    trap_kinds.extend(interpreter_ir::exception_kind::trap_kind_id(
                        interpreter_ir::exception_kind::TRAP_OVERFLOW,
                    ));
                    used_ovf_intrinsics.extend(overflow_intrinsic(op));
                }
                _ => {}
            }
            if i.op == "alloc_bytes" {
                used_alloc_bytes = true;
            }
            if i.op == "alloc" {
                // AOT00-T1y: the default/16-byte pair shape (every Twig
                // record/union/cons/closure allocation site) is movable via
                // `__twig_gc_alloc_pair`, mirroring `aarch64-backend`/
                // `x86_64-backend`'s identical branch. Any other explicit
                // size keeps the conservative, kind-0 `__twig_gc_alloc` path
                // — its field layout is unknown here, so a precise ref-map
                // would be unsound.
                let explicit_size: Option<i64> = match i.srcs.first() {
                    Some(Operand::Int(n)) if *n > 0 => Some(*n),
                    _ => None,
                };
                match explicit_size {
                    None | Some(16) => used_gc_alloc_pair = true,
                    Some(_) => used_gc_alloc = true,
                }
            }
            if i.op == "field_store" || i.op == "array_set" {
                used_write_barrier = true;
            }
            if i.op == "print_str" {
                used_print_str = true;
            }
            if interpreter_ir::opcodes::is_array_op(&i.op) {
                used_arrays = true;
            }
            if i.op == "str_index" {
                used_str_index = true;
            }
            if i.op == "str_slice" {
                used_str_slice = true;
            }
            if i.op == "str_concat" {
                used_str_concat = true;
            }
            if i.op == "str_eq" {
                used_str_eq = true;
            }
            if i.op == "str_cmp" {
                used_str_cmp = true;
            }
            if interpreter_ir::opcodes::is_conversion(&i.op) {
                used_conversions = true;
            }
            if i.op == "f64_sqrt" { used_f64_sqrt = true; }
            if i.op == "f64_sin"  { used_f64_sin  = true; }
            if i.op == "f64_cos"  { used_f64_cos  = true; }
            if i.op == "f64_ln"   { used_f64_ln   = true; }
            if i.op == "f64_exp"  { used_f64_exp  = true; }
            if i.op == "f64_atan" { used_f64_atan = true; }
            if i.op == "f64_tan"  { used_f64_tan  = true; }
            if i.op == "f64_pow"  { used_f64_pow  = true; }
            if i.op == "f64_digits" || i.op == "f64_exp10" {
                used_f64_digit_ops = true;
            }
            if i.op == "call_builtin" {
                if let Some(Operand::Var(name)) = i.srcs.first() {
                    match name.as_str() {
                        "print_i64" => used_print_i64 = true,
                        "write_i64" => used_write_i64 = true,
                        "putchar" => used_putchar = true,
                        "getchar" => used_getchar = true,
                        "input_i64" => used_input_i64 = true,
                        "input_more" => used_input_more = true,
                        "input_str" => used_input_str = true,
                        "gc_live_bytes" => used_gc_live_bytes = true,
                        "gc_set_auto_minor" => used_gc_set_auto_minor = true,
                        "gc_collect_minor_precise" => used_gc_collect_minor_precise = true,
                        "gc_kind_of" => used_gc_kind_of = true,
                        _ => {
                            if let Some(b) = dyn_builtin(name) {
                                if !used_lispy.iter().any(|(n, _, _)| n == &b.0) {
                                    used_lispy.push(b);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // LANG83 PR7b: the digit core's module-local definitions are all named
    // `@__iir_*`; a module function with such a name would be a duplicate
    // definition that clang rejects with a confusing error. Refuse it here.
    if used_f64_digit_ops {
        if let Some(f) = module.functions.iter().find(|f| f.name.starts_with("__iir_")) {
            return Err(IIRLlvmError::InvalidOperand {
                function: f.name.clone(),
                detail: "a module function may not use the reserved `__iir_` prefix of the \
                         float digit core's module-local definitions"
                    .into(),
            });
        }
    }
    // The Windows CRT starts stdout in text mode, even when redirected to a
    // pipe: fwrite/putchar then turn byte 0A into 0D 0A. LANG83 output is one
    // byte stream, so select _O_BINARY before *any* generated output, including
    // bare putchar with no print-string or native runtime linked. LLVM lowers
    // global_ctors to the target's startup mechanism on both MSVC and MinGW.
    // Keep this target-driven (cross-compilation), and leave pure modules alone.
    let windows_stdout = (cfg.target_triple.contains("windows")
        || cfg.target_triple.contains("mingw32"))
        && (used_print_i64 || used_print_str || used_write_i64 || used_putchar);
    if windows_stdout {
        if let Some(f) = module.functions.iter().find(|f| f.name == "__iir_windows_stdout_binary") {
            return Err(IIRLlvmError::InvalidOperand {
                function: f.name.clone(),
                detail: "a module function may not use the reserved Windows stdout constructor name".into(),
            });
        }
        out.push_str("\ndeclare i32 @_setmode(i32, i32)\n\
@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] [{ i32, ptr, ptr } { i32 65535, ptr @__iir_windows_stdout_binary, ptr null }]\n\
define internal void @__iir_windows_stdout_binary() {\n\
  %mode = call i32 @_setmode(i32 1, i32 32768)\n\
  ret void\n\
}\n");
    }
    if used_print_i64 {
        out.push('\n');
        out.push_str("declare void @__print_i64(i64)\n");
    }
    emit_lang83_runtime(&mut out, used_write_i64, &trap_kinds);
    // LANG83 A3: the host byte helpers live in `twig_runtime.c` (shared with
    // the native backends), so the stream rules are written once.
    let uses_op = |op: &str| module.functions.iter().any(|f| f.instructions.iter().any(|i| i.op == op));
    if uses_op("host_read_byte") {
        out.push_str("\ndeclare i64 @__twig_host_read_byte(i64)\n");
    }
    if uses_op("host_write_byte") {
        out.push_str("\ndeclare void @__twig_host_write_byte(i64)\n");
    }
    // One copy of the digit core serves both PR7b ops.
    if used_f64_digit_ops {
        out.push_str(lang83_f64::LANG83_F64_DIGITS_LL);
    }
    if !used_ovf_intrinsics.is_empty() {
        out.push('\n');
        for name in &used_ovf_intrinsics {
            out.push_str(&format!("declare {{ i64, i1 }} {name}(i64, i64)\n"));
        }
    }
    if used_print_str {
        out.push('\n');
        out.push_str("declare void @__print_str(ptr, i64)\n");
    }
    // LLVM05 — libc / allocator declarations for the Brainfuck tape & I/O.
    // `calloc(nmemb, size)` returns a zero-filled buffer (BF cells start at 0);
    // `putchar`/`getchar` are the libc character I/O the BF `.`/`,` map to.
    if used_f64_sqrt || used_f64_sin || used_f64_cos || used_f64_ln || used_f64_exp
        || used_f64_atan || used_f64_tan {
        out.push('\n');
    }
    if used_f64_sqrt {
        // `@llvm.sqrt.f64` is an IEEE-754 hardware sqrt intrinsic — maps to
        // `sqrtsd` on x86_64 and `fsqrt` on aarch64.  No trap needed: NaN
        // propagates and negatives return NaN per IEEE-754.
        out.push_str("declare double @llvm.sqrt.f64(double)\n");
    }
    // AL8 transcendentals: LLVM maps `@llvm.sin/cos/log/exp.f64` to libm calls
    // (or hardware intrinsics where available).  `log` is the natural log.
    if used_f64_sin  { out.push_str("declare double @llvm.sin.f64(double)\n"); }
    if used_f64_cos  { out.push_str("declare double @llvm.cos.f64(double)\n"); }
    if used_f64_ln   { out.push_str("declare double @llvm.log.f64(double)\n"); }
    if used_f64_exp  { out.push_str("declare double @llvm.exp.f64(double)\n"); }
    // `f64_atan`/`f64_tan` — LLVM has no `@llvm.atan`/`@llvm.tan` standard
    // intrinsics; call libm directly.  libm is pre-linked on both platforms.
    if used_f64_atan { out.push_str("declare double @atan(double)\n"); }
    if used_f64_tan  { out.push_str("declare double @tan(double)\n"); }
    if used_f64_pow {
        out.push('\n');
        // `@pow` is the C99 libm two-argument power function.  There is no
        // LLVM intrinsic for pow; direct libm call is the canonical approach.
        out.push_str("declare double @pow(double, double)\n");
    }
    if used_alloc_bytes || used_arrays || used_conversions || used_str_index || used_putchar || used_getchar
        || used_input_more || used_input_i64 || used_input_str || used_str_concat || used_str_slice || used_str_eq || used_str_cmp || used_gc_alloc
        || used_gc_alloc_pair || used_gc_live_bytes || used_write_barrier || used_gc_set_auto_minor
        || used_gc_collect_minor_precise || used_gc_kind_of {
        out.push('\n');
        if used_alloc_bytes || used_arrays {
            // Twig GC completion round: `alloc_bytes` (Brainfuck's byte tape)
            // used to call raw `@calloc`, which is never freed and never
            // traced — a genuine, permanent leak, confirmed by investigation
            // to be the one remaining gap once `alloc`/`gc_alloc` (records/
            // cons cells) were confirmed to already auto-collect via
            // `__gc_alloc_kind`'s pre-allocation check. `@__twig_alloc_bytes`
            // (twig_runtime.c, already used by aarch64/x86_64-backend for the
            // identical op, and internally by this same runtime's own
            // string-concat/-slice helpers) routes through that same
            // GC-tracked allocator instead. `alloc_array` (LANG-FULL E5) also
            // declares this — a scalar-element array (`array<i64>`/
            // `array<f64>`) still allocates its backing block through this
            // same no-ref allocator; see `@__twig_alloc_ref_array_bytes`
            // below for the reference-element case and why the two must stay
            // distinct rather than one allocator covering every element type.
            out.push_str("declare i64 @__twig_alloc_bytes(i64)\n");
        }
        if used_arrays {
            // Twig GC completion round (array reference-tracing fix,
            // corrected after security review — see `elem_is_gc_reference`
            // and `lower_alloc_array`'s doc comment for the full mechanism
            // and why this is LLVM-only/conditional, not applied
            // unconditionally or on the native backends). A `str`/`any`/
            // `symbol`/`ref<T>` array element is itself a GC handle; a scalar
            // (`i64`/`f64`) element is not. `alloc_array` picks its allocator
            // per-array based on the *original* IIR element type: a
            // reference-typed array calls this allocator, which registers
            // under `__gc_register_ref_array_kind(NULL, 0, 8)` so every
            // element slot is traced as a possible reference (`tail_from = 8`
            // skips the length header) — otherwise a string/symbol reachable
            // ONLY via an array element could be collected out from under a
            // live array. A scalar-element array instead keeps calling the
            // plain `@__twig_alloc_bytes` above, registered under the no-ref
            // HeapKind — this is declared unconditionally whenever any array
            // exists (a single module may contain both kinds of array), and
            // an unused `declare` is harmless.
            out.push_str("declare i64 @__twig_alloc_ref_array_bytes(i64)\n");
        }
        if used_gc_alloc {
            // E6d-6-LLVM: the GC allocator (twig_gc.c), shared with the native
            // backend. `i64 __twig_gc_alloc(i64 n_bytes)` returns a heap pointer.
            out.push_str("declare i64 @__twig_gc_alloc(i64)\n");
        }
        if used_gc_alloc_pair {
            // AOT00-T1y: `gc-core-capi::__twig_gc_alloc_pair` (twig_compat.rs)
            // — the same movable, precisely-traced `{0,8}` allocator
            // `aarch64-backend`/`x86_64-backend` already use for every
            // record/union/cons/closure cell. No arguments; the pair shape
            // is fixed. `i64 __twig_gc_alloc_pair()` returns a heap pointer.
            out.push_str("declare i64 @__twig_gc_alloc_pair()\n");
        }
        if used_write_barrier {
            // AOT00-T8 follow-up: the generational write barrier. `void
            // __twig_gc_write_barrier(i64 parent, i64 child)` records `parent`
            // (the field_store/array_set target) in the remembered set when
            // it's already OLD, so a later minor collection rescans it for
            // young objects it may now reference — the pointers a young-only
            // cycle would otherwise never see. See `lower_field_store` and
            // `lower_array_set` for why every store calls it unconditionally,
            // not just reference-typed ones.
            out.push_str("declare void @__twig_gc_write_barrier(i64, i64)\n");
        }
        if used_gc_live_bytes {
            // Twig GC completion round: exposes `FlatHeap::live_bytes` to Twig
            // source as a diagnostic builtin, mirroring aarch64/x86_64-backend's
            // identically-named `gc_live_bytes` — lets an end-to-end test prove
            // `alloc`/`gc_alloc`'s auto-collection genuinely runs on LLVM,
            // instead of assuming it from reading the allocator's C source.
            out.push_str("declare i64 @__twig_gc_live_bytes()\n");
        }
        if used_gc_set_auto_minor {
            // AOT00-T8 follow-up: attests every heap-reference store this module's
            // compiled output performs is barrier-covered (see
            // `__gc_set_auto_minor`'s own doc for the full soundness argument) --
            // `gc_collect_minor_precise` below is a no-op without this.
            out.push_str("declare void @__twig_gc_set_auto_minor(i64)\n");
        }
        if used_gc_collect_minor_precise {
            // AOT00-T8 follow-up: a *direct* minor collection -- gated on
            // `gc_set_auto_minor`'s attestation, same as the automatic
            // `should_collect_minor`/`auto_minor` policy path (see
            // `SUPPORTED_BUILTINS`'s own doc) -- the test-only seam that proves the
            // write barrier above actually keeps a remembered-set edge alive.
            out.push_str("declare i64 @__twig_gc_collect_minor_precise()\n");
        }
        if used_gc_kind_of {
            // AOT00-T8 follow-up: read-only kind-id lookup, the deterministic
            // per-object survival signal an end-to-end test needs (see
            // `SUPPORTED_BUILTINS`'s own doc for why `freed`/live-bytes aren't enough).
            out.push_str("declare i64 @__twig_gc_kind_of(i64)\n");
        }
        if used_arrays || used_conversions || used_str_index || used_str_slice {
            // The trap target — out-of-bounds for arrays (LANG-FULL E5) and
            // `str_index`, and out-of-range for `real_to_int_*` (LANG-FULL E8).
            // `llvm.trap` is an intrinsic — declaring it is harmless and keeps
            // the module explicit. Declared once even when several users are present.
            out.push_str("declare void @llvm.trap()\n");
        }
        if used_conversions {
            // Rounding intrinsics for `real_to_int_floor` (toward −∞) and
            // `real_to_int_trunc` (toward zero). `int_to_real` needs no declare
            // (`sitofp` is a core instruction, not an intrinsic).
            out.push_str("declare double @llvm.floor.f64(double)\n");
            out.push_str("declare double @llvm.trunc.f64(double)\n");
        }
        if used_putchar {
            out.push_str("declare i32 @putchar(i32)\n");
        }
        if used_getchar {
            out.push_str("declare i32 @getchar()\n");
        }
        if used_input_more {
            out.push_str("declare i64 @__twig_input_more()\n");
        }
        if used_input_i64 {
            // `@__twig_input_i64` is provided by `twig_runtime.c` in the AOT archive:
            // reads one line from stdin and parses it as `int64_t`; returns 0 on
            // EOF or parse failure (V1 permissive contract).
            out.push_str("declare i64 @__twig_input_i64()\n");
        }
        if used_input_str {
            // `@__twig_input_str` (E4-dyn) is provided by `twig_runtime.c`: reads one
            // line and returns an i64 handle to a `[i64 len][bytes]` heap block — the
            // runtime-string repr `print_str` reads the length from at run time.
            out.push_str("declare i64 @__twig_input_str()\n");
        }
        if used_str_index {
            out.push_str("declare i64 @__twig_str_index(i64, i64)\n");
        }
        if used_str_slice {
            out.push_str("declare i64 @__twig_str_slice(i64, i64, i64)\n");
        }
        if used_str_concat {
            // `@__twig_str_concat(a, b, max)` (E4-dyn) is provided by `twig_runtime.c`:
            // reads both operands' `[i64 len][bytes]` headers and returns an i64 handle to
            // a fresh joined block, or raises `Trap.Overflow` when the join would exceed
            // `max`, the module's string ceiling (LANG83 PR5a). Used when `str_concat`
            // has a non-literal (runtime) operand, or its literal join is past the ceiling.
            out.push_str("declare i64 @__twig_str_concat(i64, i64, i64)\n");
        }
        if used_str_eq {
            // `@__twig_str_eq` (E4-dyn) is provided by `twig_runtime.c`: compares both
            // operands' `[i64 len][bytes]` headers then `memcmp`s the bytes, returning
            // 1/0. Used when `str_eq` has a non-literal (runtime) operand.
            out.push_str("declare i64 @__twig_str_eq(i64, i64)\n");
        }
        if used_str_cmp {
            // `@__twig_str_cmp` (E4-dyn) is provided by `twig_runtime.c`: it compares
            // length-prefixed byte strings and normalizes the result to -1/0/1.
            out.push_str("declare i64 @__twig_str_cmp(i64, i64)\n");
        }
    }
    if !used_lispy.is_empty() {
        out.push('\n');
        for (_iir_name, symbol, arity) in &used_lispy {
            let params = vec!["i64"; *arity].join(", ");
            out.push_str(&format!("declare i64 @{symbol}({params})\n"));
        }
    }

    // ── String literal constants (LANG-FULL E4 literal-output foothold) ─────
    //
    // Static backends use the unmanaged string layout from `lang-full-e4-strings`:
    // an `i64` byte-length header followed by the bytes. `str_const` binds a
    // pointer to this header, `str_len`/`str_eq`/`str_cmp` materialise literal metadata,
    // and `print_str` passes `header+8,len` to the C runtime. Richer ops
    // (`str_index`, `str_concat`) remain literal-only in this slice, but this
    // representation leaves the header in place for those later loads/checks.
    let (string_defs, string_literals) = collect_string_literals(module);
    if !string_defs.is_empty() {
        out.push('\n');
        for def in &string_defs {
            let len = def.bytes.len();
            let bytes = llvm_c_bytes(&def.bytes);
            out.push_str(&format!(
                "{} = private unnamed_addr constant {{ i64, [{} x i8] }} {{ i64 {}, [{} x i8] c\"{}\" }}, align 8\n",
                def.symbol, len, len, len, bytes
            ));
        }
    }

    // ── Module globals (LANG-FULL E6 layer 1) ─────────────────────────────
    //
    // Collect every distinct global name read/written by a `global_load`/
    // `global_store` (in first-seen order) and assign each an index-based LLVM
    // symbol `@__twig_global_N`. Index-based (not name-based) so an arbitrary
    // source identifier can never produce an invalid or colliding LLVM symbol —
    // the same lazy-slot discipline the native `_twig_globals` backend uses.
    // Numeric scalars and string handles use `i64`; arrays use typed pointer
    // globals so a captured handle remains a real LLVM pointer instead of being
    // forced through a word slot.
    let globals = collect_global_syms(module);
    let global_types = collect_global_types(module)?;
    if !globals.is_empty() {
        out.push('\n');
        // Emit in symbol order (0,1,2,…) for stable, readable output.
        let mut defs: Vec<(&String, &String)> = globals.iter().collect();
        defs.sort_by(|a, b| a.1.cmp(b.1));
        for (name, sym) in defs {
            let ty = global_types.get(name).copied().unwrap_or("i64");
            let init = match ty {
                "ptr" => "null",
                "double" | "float" => "0.000000e+00",
                _ => "0",
            };
            out.push_str(&format!("{sym} = internal global {ty} {init}\n"));
        }
    }

    // ── Function bodies ───────────────────────────────────────────────────
    //
    // Linkage (#18416). A module with an entry point is a whole program: the
    // only function anything outside the module calls is the entry (`main`,
    // which the C start-up code calls). Every other function is `internal`.
    //
    // External linkage made a program function a *global symbol*, and the
    // linker resolves every reference to a global symbol in the executable to
    // the one definition: the program's. So a program that defined a
    // function named like a libc or runtime function replaced it for the
    // linked C runtime and the collector too:
    //
    // | program defines   | what happened on LLVM (before)                                |
    // |-------------------|---------------------------------------------------------------|
    // | `abort`           | the runtime's fail-closed `abort()` returned into the program |
    // | `malloc`          | gc-core-capi's allocations got 0: "memory allocation failed"  |
    // | `calloc`          | `__dyn_pair_new`'s cell came back null                        |
    //
    // An `internal` function is visible only inside this module, so the C
    // runtime's `abort` / `malloc` references resolve to libc again. Nothing
    // in the runtime calls back into a program function by name (closures
    // dispatch through the module's own `__dyn_call_closure`), so the entry
    // is the one function that must stay external. A module *without* an
    // entry point is a library someone else links against, and keeps
    // external linkage for every function, as before.
    for func in &module.functions {
        out.push('\n');
        let internal = module.entry_point.as_deref().is_some_and(|entry| entry != func.name);
        // The C start-up code calls the entry `main` and reads its result as
        // a C `int` exit status (see `c_main_return_extension`).
        let c_entry = is_c_entry(module, &func.name);
        lower_function(
            func,
            internal,
            c_entry,
            &callee_sigs,
            &globals,
            &global_types,
            &string_literals,
            module.str_ceiling(),
            &mut out,
        )?;
    }

    Ok(out)
}

fn collect_string_literals(
    module: &IIRModule,
) -> (Vec<LlvmStringLiteralDef>, HashMap<Vec<u8>, LlvmStringLiteralRef>) {
    // LANG83 PR5a: the most bytes a folded `str_concat` may produce (#18800).
    let str_ceiling = module.str_ceiling();
    let mut defs = Vec::new();
    let mut map = HashMap::new();
    // Literals are keyed by their BYTES (LANG83 PR5b): a `Str` and a raw-byte
    // `Bytes` literal with the same bytes share one constant, and a folded
    // slice that splits a UTF-8 character is a literal like any other.
    fn intern_string_literal(
        text: &[u8],
        defs: &mut Vec<LlvmStringLiteralDef>,
        map: &mut HashMap<Vec<u8>, LlvmStringLiteralRef>,
    ) {
        if map.contains_key(text) {
            return;
        }
        let symbol = format!("@__twig_str_{}", defs.len());
        let bytes = text.to_vec();
        map.insert(text.to_vec(), LlvmStringLiteralRef {
            symbol: symbol.clone(),
            len: bytes.len(),
        });
        defs.push(LlvmStringLiteralDef { symbol, bytes });
    }
    for func in &module.functions {
        let mut fn_values: HashMap<String, Vec<u8>> = HashMap::new();
        let mut fn_ints: HashMap<String, i64> = HashMap::new();
        for instr in &func.instructions {
            match instr.op.as_str() {
                "const" => {
                    if let (Some(dest), Some(Operand::Int(value))) =
                        (instr.dest.as_ref(), instr.srcs.first())
                    {
                        fn_ints.insert(dest.clone(), *value);
                    }
                }
                "mov" => {
                    let (Some(dest), Some(Operand::Var(src))) =
                        (instr.dest.as_ref(), instr.srcs.first())
                    else {
                        continue;
                    };
                    if let Some(value) = fn_values.get(src).cloned() {
                        fn_values.insert(dest.clone(), value);
                    }
                    if let Some(value) = fn_ints.get(src).copied() {
                        fn_ints.insert(dest.clone(), value);
                    }
                }
                "add" | "sub" | "mul" | "div" => {
                    let Some(dest) = instr.dest.as_ref() else {
                        continue;
                    };
                    let left = instr.srcs.first().and_then(|src| match src {
                        Operand::Int(value) => Some(*value),
                        Operand::Var(name) => fn_ints.get(name).copied(),
                        _ => None,
                    });
                    let right = instr.srcs.get(1).and_then(|src| match src {
                        Operand::Int(value) => Some(*value),
                        Operand::Var(name) => fn_ints.get(name).copied(),
                        _ => None,
                    });
                    let value = match (instr.op.as_str(), left, right) {
                        ("add", Some(left), Some(right)) => left.checked_add(right),
                        ("sub", Some(left), Some(right)) => left.checked_sub(right),
                        ("mul", Some(left), Some(right)) => left.checked_mul(right),
                        ("div", Some(left), Some(right)) if right != 0 => left.checked_div(right),
                        _ => None,
                    };
                    if let Some(value) = value {
                        fn_ints.insert(dest.clone(), value);
                    }
                }
                "str_const" => {
                    let Some(s) = instr.srcs.first().and_then(Operand::as_lit_bytes) else {
                        continue;
                    };
                    intern_string_literal(s, &mut defs, &mut map);
                    if let Some(dest) = instr.dest.as_ref() {
                        fn_values.insert(dest.clone(), s.to_vec());
                    }
                }
                "str_concat" => {
                    let (Some(dest), Some(Operand::Var(left)), Some(Operand::Var(right))) = (
                        instr.dest.as_ref(),
                        instr.srcs.first(),
                        instr.srcs.get(1),
                    ) else {
                        continue;
                    };
                    let (Some(left), Some(right)) = (fn_values.get(left), fn_values.get(right))
                    else {
                        continue;
                    };
                    // LANG83 PR5a (#18800): the same ceiling `lower_str_concat`
                    // folds under. A longer join is a run-time
                    // `@__twig_str_concat` call that traps `Trap.Overflow`, so
                    // there is nothing to intern — and interning it anyway (as
                    // this pre-pass did) emitted the over-long bytes as a module
                    // constant and let a chain of `d = d ++ d` double in the
                    // compiler without bound (40 doublings of 8 bytes: 8 TiB).
                    // `dest` then holds a run-time string, so its value is
                    // forgotten too: a later join that reads it cannot fold.
                    if left.len().saturating_add(right.len()) > str_ceiling as usize {
                        fn_values.remove(dest);
                        continue;
                    }
                    let value = [left.as_slice(), right.as_slice()].concat();
                    intern_string_literal(&value, &mut defs, &mut map);
                    fn_values.insert(dest.clone(), value);
                }
                "str_slice" => {
                    let (
                        Some(dest),
                        Some(Operand::Var(src)),
                        Some(Operand::Var(start)),
                        Some(Operand::Var(end)),
                    ) = (
                        instr.dest.as_ref(),
                        instr.srcs.first(),
                        instr.srcs.get(1),
                        instr.srcs.get(2),
                    ) else {
                        continue;
                    };
                    let (Some(source), Some(start), Some(end)) = (
                        fn_values.get(src),
                        fn_ints.get(start).copied(),
                        fn_ints.get(end).copied(),
                    ) else {
                        continue;
                    };
                    if start < 0 || end < start || end as usize > source.len() {
                        continue;
                    }
                    // Any in-range slice is a literal (LANG83 PR5b). One that
                    // split a UTF-8 character used to be skipped here, and the
                    // lowering then refused to compile it.
                    let value = source[start as usize..end as usize].to_vec();
                    intern_string_literal(&value, &mut defs, &mut map);
                    fn_values.insert(dest.clone(), value);
                }
                "str_len" => {
                    let (Some(dest), Some(Operand::Var(src))) =
                        (instr.dest.as_ref(), instr.srcs.first())
                    else {
                        continue;
                    };
                    if let Some(value) = fn_values.get(src) {
                        fn_ints.insert(dest.clone(), value.len() as i64);
                    }
                }
                _ => {}
            }
        }
    }
    (defs, map)
}

fn llvm_c_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for b in bytes {
        out.push('\\');
        out.push_str(&format!("{:02X}", *b));
    }
    out
}

/// Collect every distinct module-global name (read or written) into a map
/// `name → "@__twig_global_N"`, numbered in first-seen order across all
/// functions (LANG-FULL E6 layer 1).
fn collect_global_syms(module: &IIRModule) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let mut next = 0usize;
    for f in &module.functions {
        for i in &f.instructions {
            if i.op == "global_load" || i.op == "global_store" {
                if let Some(Operand::Str(name)) = i.srcs.first() {
                    map.entry(name.clone()).or_insert_with(|| {
                        let s = format!("@__twig_global_{next}");
                        next += 1;
                        s
                    });
                }
            }
        }
    }
    map
}

/// Infer the storage type for each module global. Numeric scalars and string
/// handles use the historical i64 word slot; array handles are pointers and
/// must retain that type when a procedure captures an enclosing array.
fn collect_global_types(
    module: &IIRModule,
) -> Result<HashMap<String, &'static str>, IIRLlvmError> {
    let mut types = HashMap::new();
    for func in &module.functions {
        let mut registers: HashMap<&str, &'static str> = HashMap::new();
        for (name, ty) in &func.params {
            registers.insert(name, llvm_type_for(ty, &func.name)?);
        }
        for instr in &func.instructions {
            if let Some(dest) = &instr.dest {
                registers.insert(dest, llvm_type_for(&instr.type_hint, &func.name)?);
            }
            if !matches!(instr.op.as_str(), "global_load" | "global_store") {
                continue;
            }
            let Some(Operand::Str(name)) = instr.srcs.first() else {
                continue;
            };
            // A global's storage type comes from the INSTRUCTION's type hint on
            // both sides. The store arm used to take it from the stored VALUE's
            // register instead, which disagrees whenever a narrower value is
            // written into a wider slot — exactly what Nib and Oct do:
            //
            //     global_load  [Str("counter")] -> _n0 : i64     (hint i64)
            //     add          [_n0, step]      -> _n1 : u8      (value is u8)
            //     global_store [Str("counter"), _n1] : i64       (hint i64)
            //
            // Both hints already say `i64`; only the value was narrower, and
            // deriving the slot from it produced "global \"counter\" has
            // incompatible LLVM storage types i64 and i8" and refused the module.
            // The declared hint is the authority — the value is coerced to it at
            // the store (see the `global_store` lowering) — so read it there too.
            let ty = if instr.op == "global_load" {
                llvm_type_for(&instr.type_hint, &func.name)?
            } else {
                // A `global_store` produces no value, so some frontends type it
                // `void` — that names no storage. Use the hint when it names a
                // real value type (Nib/Oct say `i64`), and only then fall back to
                // the stored value's register.
                let hinted = llvm_type_for(&instr.type_hint, &func.name)?;
                if hinted == "void" {
                    match instr.srcs.get(1) {
                        Some(Operand::Var(value)) => {
                            registers.get(value.as_str()).copied().unwrap_or("i64")
                        }
                        _ => "i64",
                    }
                } else {
                    hinted
                }
            };
            if let Some(previous) = types.insert(name.clone(), ty) {
                if previous != ty {
                    return Err(IIRLlvmError::InvalidOperand {
                        function: func.name.clone(),
                        detail: format!(
                            "global {name:?} has incompatible LLVM storage types {previous} and {ty}"
                        ),
                    });
                }
            }
        }
    }
    Ok(types)
}

/// A user-defined function's signature, captured at the start of module
/// lowering so each `call` site knows the param types of its callee.
struct FnSig {
    /// LLVM type names for each parameter, in order.
    param_types: Vec<&'static str>,
    /// LLVM return type name.
    return_type: &'static str,
    /// The LLVM symbol a call site names: the function's own name, except
    /// for a narrow C entry `main`, whose body is emitted under
    /// [`C_ENTRY_BODY`] behind an `i32 @main` wrapper (see
    /// [`c_main_return_extension`]).
    symbol: String,
}

/// Per-function lowering state.
///
/// Splitting this out keeps `lower_instr`'s signature manageable now that
/// LLVM03 needs both an SSA env, a sidecar i1-form env (for comparisons
/// consumed by `jmp_if_*`), and a fresh-name counter for synthesized
/// fallthrough basic blocks; LLVM04 adds a reference to a module-wide map
/// of callee signatures so `call` knows each arg's type, and a flag set
/// when the function uses any extern builtin (so the module-level emitter
/// can emit `declare` lines).
struct FnState<'a> {
    /// IIR var name → emitted LLVM operand (e.g. `%v0` or `42`).
    env: HashMap<String, String>,
    /// IIR var name → its LLVM i1 form, when the var was produced by a
    /// comparison.  `jmp_if_true` / `jmp_if_false` consume this directly
    /// without an extra `trunc` round-trip.
    env_i1: HashMap<String, String>,
    /// IIR string var name → byte length. The pointer itself lives in `env`;
    /// this sidecar lets `print_str` pass `(base+8,len)` without inventing a
    /// general string value model for LLVM locals.
    str_lens: HashMap<String, usize>,
    /// IIR string var name → literal text for literal-only E4 folds (`str_eq`).
    str_values: HashMap<String, Vec<u8>>,
    /// Per-function counter for synthesized SSA names — used both for
    /// post-cmp zext'd values and for fallthrough block labels.
    counter: u32,
    /// The function name (for error messages).
    fn_name: &'a str,
    /// Module-wide map of every user-defined function's signature.  Built
    /// up-front by `lower_iir_to_llvm` before any function body is lowered.
    callee_sigs: &'a HashMap<String, FnSig>,
    /// Module-wide map: global variable name → its LLVM global symbol
    /// (`@__twig_global_N`). Built once by `lower_iir_to_llvm` so the same name
    /// resolves to the same symbol across every function (LANG-FULL E6).
    globals: &'a HashMap<String, String>,
    /// Module-wide map: global variable name → its LLVM storage type.
    global_types: &'a HashMap<String, &'static str>,
    /// Module-wide map of source literal text → LLVM private constant metadata.
    string_literals: &'a HashMap<Vec<u8>, LlvmStringLiteralRef>,
    /// Is the current LLVM basic block still **open** (no terminator yet)?
    /// LLVM requires every block to end in a terminator (`br`/`ret`/…). IIR
    /// blocks fall through to the next `label` implicitly, and a block whose
    /// body is all tracked-not-emitted `const`/`mov` emits nothing — so two
    /// `label`s can land back-to-back. Before emitting a `label` while a block
    /// is open we synthesize an explicit `br` fallthrough. `false` after
    /// `jmp`/`ret`; `true` at entry and after every `label`/`jmp_if_*`.
    /// (McCarthy W12b-3 — needed once `COND`'s clause blocks appeared.)
    block_open: bool,
    /// Variables that are assigned in **more than one place** (e.g. a `COND`
    /// result var written in each clause block). The `const`/`mov` side-map
    /// trick only models straight-line SSA, so a cross-block variable collapses
    /// to its last assignment. We instead give each such variable a stack slot
    /// (`alloca`): every assignment becomes a `store`, every read a `load`. This
    /// is the naive-frontend / `opt -mem2reg` pattern (McCarthy W12b-3, F5).
    slots: std::collections::HashSet<String>,
    /// The LLVM stack-slot type for each promoted variable — `i64` for the
    /// usual integer/word values, `i1` for booleans, and `double` for `f64`
    /// values. A slot's `alloca`/`load`/`store` all use this type. Any slot not
    /// present here defaults to `i64`. (See [`collect_slot_types`].)
    slot_types: std::collections::HashMap<String, &'static str>,
    /// The module's string ceiling (`IIRModule::str_ceiling`, LANG83 PR5a):
    /// the third argument of every `@__twig_str_concat` call, and the limit a
    /// literal concat fold may not pass.
    str_ceiling: u32,
    /// The variables held in an LLVM integer narrower than `i64`, with its
    /// width type and signedness. `host_write_byte` widens these.
    narrow_ints: HashMap<String, (&'static str, bool)>,
    /// Set while lowering an instruction whose `dest` is a promoted stack
    /// slot, which is always `i64` wide for integers.
    dest_is_slot: bool,
}

impl FnState<'_> {
    /// Forget everything known at compile time about `dest`'s string value.
    ///
    /// `str_lens` / `str_values` are *literal* facts: "this variable holds this
    /// exact string, of this length". They are only true while the variable has
    /// been assigned nothing but literals. The moment a **runtime** string is
    /// stored into it — a concat of a call result, an `INPUT`, a
    /// branch-selected handle — those facts stop being true, and every consumer
    /// keys off them to choose between two incompatible representations:
    ///
    /// * a literal is a `ptr` to a global (`@__twig_str_0`);
    /// * a runtime string is an `i64` handle needing `inttoptr`.
    ///
    /// Merely *not inserting* a new entry is not enough, because a stale one may
    /// already be there. ALGOL's `s := pick(1)` lowers to `str_const "" → s`
    /// followed by `str_concat(call_result, "") → s`, so `s` was registered as a
    /// zero-length literal and then reassigned a handle. `print_str s` then took
    /// the literal fast path and emitted `getelementptr … ptr %__scc3` on an
    /// `i64`, which clang rejects outright:
    ///
    /// ```text
    /// error: '%__scc3' defined with type 'i64' but expected 'ptr'
    /// ```
    ///
    /// The runtime paths' own comments already claim the result carries "no
    /// `str_lens`/`str_values` entry" — this is what makes that true.
    fn forget_literal_string(&mut self, dest: &str) {
        self.str_lens.remove(dest);
        self.str_values.remove(dest);
    }

    fn fresh(&mut self, hint: &str) -> String {
        self.counter += 1;
        format!("%__{}{}", hint, self.counter)
    }

    /// The LLVM type of a promoted variable's stack slot (`"i64"` by default,
    /// `"i1"` for a boolean slot, and `"double"` for an `f64` slot).
    fn slot_ty(&self, name: &str) -> &'static str {
        self.slot_types.get(name).copied().unwrap_or("i64")
    }

    /// Like [`fresh`](Self::fresh) but without the leading `%` — a *bare* SSA
    /// name suitable for use as an `IIRInstr::dest` (the lowering helpers add
    /// the `%` themselves). Used to give a promoted stack-slot's assignment a
    /// unique SSA name so a variable written more than once does not emit
    /// `%v = …` twice (LLVM rejects "multiple definition of local value").
    fn fresh_bare(&mut self, hint: &str) -> String {
        self.counter += 1;
        format!("__{}{}", hint, self.counter)
    }
}

/// The symbol a narrow C entry `main`'s own body is emitted under; the
/// exported `@main` is then a small `i32` wrapper around it.
const C_ENTRY_BODY: &str = "__iir_c_entry_main";

/// Whether `name` is the program's C entry: the module's entry point, named
/// `main`, which the C start-up code calls.
fn is_c_entry(module: &IIRModule, name: &str) -> bool {
    module.entry_point.as_deref() == Some(name) && name == "main"
}

/// How a program's C entry `main` whose result is narrower than a C `int`
/// must be widened to one: `Some("zext")`, `Some("sext")`, or `None` when the
/// result already fills an `int` (or is wider, or `void`).
///
/// The C start-up code calls `main` and uses all 32 bits of its result as the
/// process exit status. The x86-64 calling conventions do **not** require a
/// callee to extend an `i1`/`i8`/`i16` result to 32 bits, so a bare
/// `define i1 @main() { ret i1 true }` compiles to `movb $1, %al` and leaves
/// whatever was in the upper bits of `eax`:
///
/// | host    | exit status seen      | why                                        |
/// |---------|-----------------------|--------------------------------------------|
/// | Linux   | 1 (by luck)           | `waitpid` keeps only the low 8 bits        |
/// | Windows | e.g. 1827912449       | `GetExitCodeProcess` reports all 32 bits   |
///
/// A `zeroext` / `signext` return attribute is **not** enough: off Darwin,
/// LLVM's x86 back end widens such a result only to 8 bits
/// (`getTypeForExtReturn`), so `define zeroext i1 @main()` still compiles to
/// `movb $1, %al` and Windows still sees garbage. Instead the program's body
/// is emitted as an internal function [`C_ENTRY_BODY`] and the exported
/// `main` is a wrapper that widens the result explicitly in IR:
///
/// ```text
/// define i32 @main() {
///   %.cmain.r = call i1 @__iir_c_entry_main()
///   %.cmain.w = zext i1 %.cmain.r to i32
///   ret i32 %.cmain.w
/// }
/// ```
///
/// `bool` and the unsigned widths zero-extend; the signed widths
/// sign-extend, as a C `int main` would. A call to `main` from inside the
/// program goes to the body (its [`FnSig::symbol`]), so it still sees the
/// narrow value.
fn c_main_return_extension(iir_return_type: &str, llvm_ret_ty: &str) -> Option<&'static str> {
    match llvm_ret_ty {
        "i1" => Some("zext"),
        "i8" | "i16" if iir_return_type.starts_with('i') => Some("sext"),
        "i8" | "i16" => Some("zext"),
        _ => None,
    }
}

/// Emit one LLVM `define` block for one IIR function.
// One argument per module-wide table the body needs (LANG83 PR5a added the
// string ceiling); bundling them into a struct would only rename the list.
#[allow(clippy::too_many_arguments)]
fn lower_function(
    func: &IIRFunction,
    internal: bool,
    c_entry: bool,
    callee_sigs: &HashMap<String, FnSig>,
    globals: &HashMap<String, String>,
    global_types: &HashMap<String, &'static str>,
    string_literals: &HashMap<Vec<u8>, LlvmStringLiteralRef>,
    str_ceiling: u32,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    // ── Header line: `define <ret> @<name>(<params>) {`
    let ret_ty = llvm_type_for(&func.return_type, &func.name)?;
    // A narrow C entry `main` is emitted under `C_ENTRY_BODY` (internal)
    // behind an `i32 @main` wrapper written after the body.
    let widen = if c_entry { c_main_return_extension(&func.return_type, ret_ty) } else { None };
    let linkage = if internal || widen.is_some() { "internal " } else { "" };
    let symbol = if widen.is_some() { C_ENTRY_BODY.to_string() } else { llvm_fn_ident(&func.name) };
    out.push_str(&format!("define {linkage}{ret_ty} @{symbol}("));
    for (i, (pname, pty)) in func.params.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let llvm_pty = llvm_type_for(pty, &func.name)?;
        out.push_str(&format!("{llvm_pty} %{pname}"));
    }
    out.push_str(") {\n");

    // ── Per-function state ───────────────────────────────────────────────
    //
    // Seed the env with parameters (each param `a` is referenced in the
    // body as `%a`).  As we walk the body:
    //
    //   * `const` adds a literal mapping (`dest → "42"`) — no LLVM line.
    //   * `mov`   adds an alias mapping (`dest → operand_of(src)`) — no LLVM line.
    //   * `add`/`sub`/etc. emit `%dest = <op> <ty> <a>, <b>`, dest → "%dest".
    //   * `eq`/`lt`/etc. emit `%dest.i1 = icmp <op> <ty> <a>, <b>`; if the
    //     IIR type_hint is wider than i1, zext to that width.  env_i1 keeps
    //     the i1 form for downstream `jmp_if_*`.
    //   * `label`/`jmp`/`jmp_if_*` emit basic-block headers and terminators.
    //
    // This side-map trick (rather than emitting `%dest = add 0, x` no-ops
    // for const/mov) keeps output close to what `opt -mem2reg` would
    // produce — short, idiomatic, easy to eyeball-verify.
    // McCarthy W12b-3: any variable assigned in 2+ instructions is promoted to a
    // stack slot (an `alloca` in the entry block). Most slots are `i64` (every
    // tagged-word / scalar value), but an `f64` local gets a `double` slot
    // (LANG-FULL E3) — `collect_slot_types` decides per slot.
    let slots = collect_slot_vars(func);
    let slot_types = collect_slot_types(func, &slots);
    for slot in &slots {
        let ty = slot_types.get(slot).copied().unwrap_or("i64");
        out.push_str(&format!("  %{slot}.slot = alloca {ty}\n"));
    }

    // Initialise the slot of any **promoted parameter** (a parameter that is
    // reassigned in the body) from its incoming SSA argument, so the first
    // `load` sees the caller's value. Narrow integer / `i1` params are zero-
    // extended to the i64 slot width. Non-slot params stay pure SSA (seeded
    // into `env` below) and are unaffected.
    for (pname, pty) in &func.params {
        // Only initialise slots we can represent in the i64 slot model. A
        // non-compatible param (e.g. a `float` reassigned 2+ times) can still be
        // in `slots` via the body-`dest` count, but the i64 load/store protocol
        // already can't model it — so we must NOT emit a bogus `zext double …`
        // here. That float-in-slot case is pre-existing and tracked under E3.
        if !slots.contains(pname) || !param_slot_compatible(pty) {
            continue;
        }
        let pllvm = llvm_type_for(pty, &func.name)?;
        let slot_ty = slot_types.get(pname).copied().unwrap_or("i64");
        let init = if pllvm == slot_ty {
            format!("%{pname}")
        } else {
            // i1 / i8 / i16 / i32 → widen to the i64 slot.
            let widened = format!("%{pname}.init");
            out.push_str(&format!("  {widened} = zext {pllvm} %{pname} to i64\n"));
            widened
        };
        out.push_str(&format!("  store {slot_ty} {init}, ptr %{pname}.slot\n"));
    }

    let mut state = FnState {
        env: HashMap::new(),
        env_i1: HashMap::new(),
        str_lens: HashMap::new(),
        str_values: HashMap::new(),
        counter: 0,
        fn_name: &func.name,
        callee_sigs,
        globals,
        global_types,
        string_literals,
        block_open: true, // the entry block is open until its first terminator.
        slots,
        slot_types,
        str_ceiling,
        narrow_ints: collect_narrow_ints(func),
        dest_is_slot: false,
    };
    for (pname, pty) in &func.params {
        let llvm_val = format!("%{pname}");
        state.env.insert(pname.clone(), llvm_val.clone());
        // Bool/i1 parameters arrive as i1 SSA values — seed env_i1 so
        // `lower_bitwise` can use them directly without `trunc i64 → i1`.
        if matches!(pty.as_str(), "bool" | "i1") {
            state.env_i1.insert(pname.clone(), llvm_val);
        }
    }

    // ── Body ──────────────────────────────────────────────────────────────
    for instr in &func.instructions {
        lower_instr_with_slots(instr, &mut state, out)?;
    }

    // `trap` ends its block with `unreachable` and opens a fresh
    // `__after_trapN:` block for whatever follows. When the trap is the
    // function's *last* instruction nothing follows, and that empty block
    // would have no terminator — invalid IR that `llc`/`clang` reject. Close
    // it with `unreachable` too: control can never reach it.
    if state.block_open && func.instructions.last().is_some_and(|i| i.op == "trap") {
        out.push_str("  unreachable\n");
        state.block_open = false;
    }

    out.push_str("}\n");

    // ── The `i32 @main` wrapper of a narrow C entry (see
    // `c_main_return_extension`): call the body, widen its result in IR so
    // every bit of the exit status is defined, and return that. Its locals
    // are `%.cmain.*`: a `.` cannot appear in a source identifier, so they
    // never clash with a parameter's name.
    if let Some(ext) = widen {
        let mut params = Vec::with_capacity(func.params.len());
        let mut args = Vec::with_capacity(func.params.len());
        for (pname, pty) in &func.params {
            let llvm_pty = llvm_type_for(pty, &func.name)?;
            params.push(format!("{llvm_pty} %{pname}"));
            args.push(format!("{llvm_pty} %{pname}"));
        }
        out.push_str(&format!(
            "\ndefine i32 @{}({}) {{\n  %.cmain.r = call {ret_ty} @{C_ENTRY_BODY}({})\n  %.cmain.w = {ext} {ret_ty} %.cmain.r to i32\n  ret i32 %.cmain.w\n}}\n",
            llvm_fn_ident(&func.name),
            params.join(", "),
            args.join(", "),
        ));
    }
    Ok(())
}

/// Collect the variables that are the `dest` of **two or more** instructions in
/// `func`. Such a variable cannot be modelled by the `const`/`mov` compile-time
/// side-map (which keeps only the latest binding and so is valid only within a
/// single straight-line block); it needs a stack slot so each assignment is a
/// real `store` and each read a real `load` (McCarthy W12b-3, F5 — `COND`).
///
/// A **parameter** counts as already having one assignment — the incoming
/// argument binding. So a parameter that is reassigned even *once* in the body
/// (e.g. `x = x + 1`, the common shape of a loop accumulator) must also become a
/// stack slot: across a loop back-edge the straight-line side-map is invalid and
/// would silently drop the update, producing wrong LLVM IR (LANG-FULL — LLVM is
/// first-class). We seed each i64-slot-compatible parameter with a count of 1 so
/// that a single later reassignment crosses the `>= 2` promotion threshold.
fn collect_slot_vars(func: &IIRFunction) -> std::collections::HashSet<String> {
    use std::collections::HashMap as Map;
    let mut counts: Map<&str, usize> = Map::new();
    for (pname, pty) in &func.params {
        if param_slot_compatible(pty) {
            counts.insert(pname.as_str(), 1);
        }
    }
    // E4-dyn: a `str` variable is promoted to a slot only when it is assigned in
    // **more than one basic block** — i.e. its value is chosen by control flow
    // (a branch), so the compile-time last-write-wins string tracking can no
    // longer resolve it to a single literal and it must carry a runtime `i64`
    // **handle** through memory.  A str reassigned twice *straight-line*
    // (`s := "OK"; s := "NO"`) keeps the literal fast path — the linear tracking
    // is exactly right there.  Basic-block boundaries: a `label` starts a new
    // block, and a terminator (`jmp*`/`ret*`) ends one.
    let mut str_blocks: Map<&str, std::collections::HashSet<usize>> = Map::new();
    let mut block: usize = 0;
    for instr in &func.instructions {
        let op = instr.op.as_str();
        if op == "label" {
            block += 1;
        }
        if let Some(dest) = &instr.dest {
            if instr.type_hint == "str" {
                str_blocks.entry(dest.as_str()).or_default().insert(block);
            } else {
                *counts.entry(dest.as_str()).or_insert(0) += 1;
            }
        }
        if matches!(op, "jmp" | "jmp_if_false" | "jmp_if_true" | "ret" | "ret_void" | "trap") {
            block += 1;
        }
    }
    let mut slots: std::collections::HashSet<String> = counts
        .into_iter()
        .filter(|&(_, n)| n >= 2)
        .map(|(name, _)| name.to_string())
        .collect();
    for (name, blocks) in str_blocks {
        if blocks.len() >= 2 {
            slots.insert(name.to_string());
        }
    }
    slots
}

/// Decide the LLVM stack-slot type for each promoted variable in `slots`.
///
/// A slot is `"double"` if it ever holds an `f64` value, `"i1"` if it ever
/// holds a boolean, and otherwise uses the default `"i64"` word type. A typed
/// procedure's result variable has a seed plus an assignment and therefore
/// becomes a slot even when its body has only one source-level assignment.
/// (Float *parameters* are not promoted to slots — `param_slot_compatible`
/// excludes them — so every float slot we see here is a body local.)
fn collect_slot_types(
    func: &IIRFunction,
    slots: &std::collections::HashSet<String>,
) -> std::collections::HashMap<String, &'static str> {
    let mut types = std::collections::HashMap::new();
    for instr in &func.instructions {
        if let Some(dest) = &instr.dest {
            if slots.contains(dest) {
                match instr.type_hint.as_str() {
                    "bool" | "i1" => {
                        types.insert(dest.clone(), "i1");
                    }
                    ty if is_float_type(ty) => {
                        types.insert(dest.clone(), "double");
                    }
                    _ => {}
                }
            }
        }
    }
    types
}

/// Whether a parameter of IIR type `pty` can be promoted to a stack slot.
/// Slots represent integers as `i64` and booleans as `i1`, so integer widths,
/// `bool`, `any`, `symbol`, and lisp heap references qualify. Floats/doubles
/// remain SSA for reassigned parameters (that path is a separate concern).
fn param_slot_compatible(pty: &str) -> bool {
    matches!(
        pty,
        "bool" | "i1" | "u4" | "i8" | "u8" | "i16" | "u16" | "i32" | "u32" | "i64" | "u64"
            | "any" | "symbol"
    ) || pty.starts_with("ref<Lispy")
}

/// Wrap [`lower_instr`] with the slot (`alloca`/`load`/`store`) protocol:
///
/// 1. **Pre-load:** for every `Var` source operand that is a slot, emit
///    `%t = load <slot type>, ptr %v.slot` and temporarily rebind it in `env`
///    (and `env_i1` for booleans) so the instruction reads the loaded value.
/// 2. Lower the instruction normally.
/// 3. **Post-store:** if `dest` is a slot, emit `store <slot type> <value>, ptr %v.slot`
///    (the value the instruction left in `env[dest]` — a literal for `const`/`mov`
///    or an SSA name for an emitted op) and then drop `env[dest]` so the variable
///    is only ever read back through its slot.
/// 4. Restore the env bindings overridden in step 1.
///
/// Redundant loads/stores are fine: `opt -mem2reg` collapses them, and an
/// un-optimized `clang -O0` build runs them correctly.
fn lower_instr_with_slots(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    if state.slots.is_empty() {
        return lower_instr(instr, state, out); // fast path — no promoted vars.
    }

    // 1. Pre-load slot source operands.
    let mut saved: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    for op in &instr.srcs {
        if let Operand::Var(name) = op {
            if state.slots.contains(name) {
                let ty = state.slot_ty(name);
                let fresh = state.fresh("ld");
                out.push_str(&format!("  {fresh} = load {ty}, ptr %{name}.slot\n"));
                let old = state.env.insert(name.clone(), fresh.clone());
                let old_i1 = if ty == "i1" {
                    state.env_i1.insert(name.clone(), fresh)
                } else {
                    None
                };
                saved.push((name.clone(), old, old_i1));
            }
        }
    }

    // 2. Lower the instruction.
    //
    // If `dest` is a slot, rename it to a *fresh* SSA name first. A
    // value-producing op (`add`/`zext`/`load_byte`/…) emits `%<dest> = …`
    // using the dest name verbatim; a slot variable is by definition assigned
    // 2+ times, so reusing its name would emit `%v = …` twice — which LLVM
    // rejects ("multiple definition of local value named 'v'"). Lowering a
    // clone with a unique dest name sidesteps that; the post-store below then
    // writes the produced value into the *original* variable's slot. (`const`
    // and `mov` slot-dests emit no `%dest = …` line, so they were always fine —
    // but routing them through the same rename is harmless and keeps the code
    // uniform.) This is the LANG-MATRIX LM-L-Brainfuck trigger: BF's `ptr`/`v`
    // are the first slot variables to be the dest of real arithmetic.
    let slot_dest = instr
        .dest
        .as_ref()
        .filter(|d| state.slots.contains(*d))
        .cloned();
    if let Some(orig) = &slot_dest {
        let fresh = state.fresh_bare("slot");
        let mut renamed = instr.clone();
        renamed.dest = Some(fresh.clone());
        state.dest_is_slot = true;
        let lowered = lower_instr(&renamed, state, out);
        state.dest_is_slot = false;
        lowered?;

        // 3a. Post-store the produced value into the original slot.
        let ty = state.slot_ty(orig);
        let stored_value = if ty == "i1" {
            state.env_i1.get(&fresh).cloned()
        } else {
            state.env.get(&fresh).cloned()
        };
        if let Some(val) = stored_value {
            // E4-dyn: a `str` value is carried in `env` as a global-symbol
            // pointer (e.g. `@.str.3`), but its slot stores the runtime *handle*
            // (an `i64` block address).  Convert the symbol to an integer first —
            // a literal string's `{i64 len, [N x i8]}` global address IS a valid
            // string handle, so a str slot and a runtime heap string are the same
            // representation.  (Non-`@` values — SSA registers, integer literals —
            // store directly.)
            if ty == "i64" && val.starts_with('@') {
                let h = state.fresh("strh");
                out.push_str(&format!("  {h} = ptrtoint ptr {val} to i64\n"));
                out.push_str(&format!("  store i64 {h}, ptr %{orig}.slot\n"));
            } else {
                out.push_str(&format!("  store {ty} {val}, ptr %{orig}.slot\n"));
            }
        }
        state.env.remove(&fresh); // the fresh temp is not referenced again.
        state.env_i1.remove(&fresh);
        state.env.remove(orig); // future reads of `orig` go through its slot load.
        state.env_i1.remove(orig);
    } else {
        lower_instr(instr, state, out)?;
    }

    // 4. Restore the env bindings we overrode for the pre-loads.
    for (name, old, old_i1) in saved {
        match old {
            Some(v) => {
                state.env.insert(name.clone(), v);
            }
            None => {
                state.env.remove(&name);
            }
        }
        match old_i1 {
            Some(v) => {
                state.env_i1.insert(name, v);
            }
            None => {
                state.env_i1.remove(&name);
            }
        }
    }
    Ok(())
}

/// Emit (or record state for) one IIR instruction.
fn lower_instr(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let fn_name = state.fn_name;

    // Redefining a variable invalidates every compile-time literal fact about
    // it. Doing this once at dispatch — rather than remembering to do it in each
    // producer — is what makes the invariant hold by construction: a new
    // string-producing op cannot forget a step it never has to take.
    //
    // The listed ops are excluded because they *own* those facts and would be
    // sabotaged by clearing them first:
    //
    //   * `str_const` / `str_slice` re-insert the facts they compute.
    //   * `str_concat` READS the destination's own facts when the destination is
    //     also an operand (`s := s & "x"` folds only if `str_values[s]` survives
    //     until the fold runs); its runtime path forgets explicitly instead.
    //   * `mov` PROPAGATES the source's facts, so it decides per-source whether
    //     the destination ends up literal or runtime.
    //
    // Getting this wrong is not loud. A stale `str_lens` makes a consumer emit a
    // payload GEP on an `i64` and clang refuses the module — annoying, but it
    // tells you. A stale `str_values` instead feeds the constant-FOLDING paths:
    // `str_eq`/`str_len` fold against a literal the variable no longer holds and
    // the module compiles clean and computes the wrong answer, with the runtime
    // input read and then ignored.
    const MANAGES_OWN_STRING_FACTS: &[&str] = &["str_const", "str_concat", "str_slice", "mov"];
    if !MANAGES_OWN_STRING_FACTS.contains(&instr.op.as_str()) {
        if let Some(dest) = &instr.dest {
            state.forget_literal_string(dest);
        }
    }

    match instr.op.as_str() {
        // ── const: tracked, not emitted ──────────────────────────────────
        "const" => {
            let dest = require_dest(instr, "const", fn_name)?;
            let lit = render_literal(instr.srcs.first(), &instr.type_hint, fn_name)?;
            state.env.insert(dest.to_string(), lit.clone());
            if matches!(instr.type_hint.as_str(), "bool" | "i1") {
                state.env_i1.insert(dest.to_string(), lit);
            }
            Ok(())
        }

        // ── mov: alias, not emitted ──────────────────────────────────────
        "mov" => {
            let dest = require_dest(instr, "mov", fn_name)?;
            let src_operand =
                resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, fn_name)?;
            // A word-width `mov` of a *bare* `i1` — a `bool` call result or a
            // `bool` global/parameter, whose `env` operand IS its `env_i1` form,
            // unlike a comparison whose `env` operand is the `i64` zext — must
            // widen it first.  Otherwise the destination (typically a promoted
            // short-circuit slot, `r = mov big(x)` in `a() && b()`) would store
            // `i1` into an `i64` slot: "defined with type 'i1' but expected 'i64'".
            let bare_i1_src = match instr.srcs.first() {
                Some(Operand::Var(src)) => {
                    state.env_i1.get(src).is_some_and(|i1| *i1 == src_operand)
                        && src_operand.starts_with('%')
                }
                _ => false,
            };
            if bare_i1_src && !matches!(instr.type_hint.as_str(), "bool" | "i1") {
                let wide = state.fresh("bwide");
                out.push_str(&format!("  {wide} = zext i1 {src_operand} to i64\n"));
                state.env.insert(dest.to_string(), wide);
                state.env_i1.insert(dest.to_string(), src_operand);
                return Ok(());
            }
            state.env.insert(dest.to_string(), src_operand);
            if matches!(instr.type_hint.as_str(), "bool" | "i1") {
                if let Some(Operand::Var(src)) = instr.srcs.first() {
                    if let Some(value) = state.env_i1.get(src).cloned() {
                        state.env_i1.insert(dest.to_string(), value);
                    }
                }
            }
            // A `mov` copies the source's REPRESENTATION, so it must copy the
            // facts that identify which representation that is — in both
            // directions. Copying a literal without its facts left `env[dest]`
            // holding a `ptr` global while consumers took the runtime path and
            // emitted `inttoptr i64 @__twig_str_0`, the exact mirror of the
            // stale-literal bug (clang: "global variable reference must have
            // pointer type"). Copying a runtime handle must clear any facts the
            // destination carried from an earlier literal assignment.
            if let Some(Operand::Var(src)) = instr.srcs.first() {
                match (state.str_lens.get(src).copied(), state.str_values.get(src).cloned()) {
                    (Some(len), Some(value)) => {
                        state.str_lens.insert(dest.to_string(), len);
                        state.str_values.insert(dest.to_string(), value);
                    }
                    _ => state.forget_literal_string(dest),
                }
            }
            Ok(())
        }

        // ── ret_void ────────────────────────────────────────────────────
        "ret_void" => {
            out.push_str("  ret void\n");
            state.block_open = false; // `ret` terminates the block.
            Ok(())
        }

        // ── ret <var> ───────────────────────────────────────────────────
        "ret" => {
            let ty = llvm_type_for(&instr.type_hint, fn_name)?;
            let mut operand =
                resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, fn_name)?;
            // E4-dyn (E4d-2b): a `str` is returned as an i64 handle. A
            // single-assignment string is tracked as its literal GLOBAL POINTER
            // (`@__twig_str_N`), so returning it directly would emit
            // `ret i64 @global` — a type error. A literal's `{i64 len,[N×i8]}`
            // address IS a valid handle, so convert the pointer with `ptrtoint`
            // first (branch-selected / call-result strings already carry an i64).
            if instr.type_hint == "str" && operand.starts_with('@') {
                let h = state.fresh("reth");
                out.push_str(&format!("  {h} = ptrtoint ptr {operand} to i64\n"));
                operand = h;
            }
            // A `bool` return type is an LLVM `i1`, but the value being returned
            // may be an `i64` 0/1 (a comparison materialised at word width — see
            // `bool_operand_as_i1`). Hand `ret i1` the i1 form.
            if ty == "i1" {
                if let Some(Operand::Var(name)) = instr.srcs.first() {
                    operand = bool_operand_as_i1(name, state, out)?;
                }
            }
            out.push_str(&format!("  ret {ty} {operand}\n"));
            state.block_open = false; // `ret` terminates the block.
            Ok(())
        }

        // ── arithmetic ──────────────────────────────────────────────────
        //
        // Two-operand integer or float operation.  Signedness comes from
        // the type_hint prefix (`i*` = signed, `u*` = unsigned), which only
        // matters for `div` and `mod`/`rem` (LLVM splits these into `sdiv`/`udiv`
        // and `srem`/`urem`; `add`/`sub`/`mul` are signedness-agnostic).
        "add" | "sub" | "mul" | "div" | "mod" | "rem" => {
            lower_arith(instr.op.as_str(), instr, state, out)
        }

        // ── bitwise / logical ───────────────────────────────────────────
        //
        // On `bool`/`i1` this is logical `and`/`or`/`xor`; on integer widths
        // it is the usual bitwise operation.  The same IIR opcodes are used
        // by WASM/JVM/CLR/BEAM, so LLVM accepts them too.
        "and" | "or" | "xor" => lower_bitwise(instr.op.as_str(), instr, state, out),

        // ── logical shifts ──────────────────────────────────────────────
        //
        // `shl` / `shr` with the NIB00 N4 rule: a count of N (the type's width)
        // or more yields 0, never a wrapped count (#21477).
        "shl" | "shr" => lower_shift(instr.op.as_str(), instr, state, out),

        // ── bitwise NOT ─────────────────────────────────────────────────
        //
        // LLVM has no `not` instruction; bitwise complement is `xor x, -1`
        // (flip every bit). For a narrow unsigned width the E2 mask brings it
        // back into range (`~0u8 = 255`). Used by Nib/Oct unary `~`.
        "not" => lower_not(instr, state, out),

        // ── unary negation ───────────────────────────────────────────────
        //
        // `fneg` for floats; `sub 0, x` for integers.  BASIC ABS/SGN emit
        // this to negate a real value inside an inline conditional.
        "neg" => lower_neg(instr, state, out),

        // ── comparison ──────────────────────────────────────────────────
        //
        // LLVM `icmp` and `fcmp` always return i1.  IIR's type_hint on a
        // comparison is the *operand* type (matching the wasm convention
        // where cmps produce i32 0/1).  If the type_hint is wider than i1
        // we zext the i1 to that width; either way we remember the i1 form
        // in `env_i1` so a downstream `jmp_if_*` can use it directly.
        //
        // Both naked (`eq`) and `cmp_`-prefixed (`cmp_eq`) opcodes work —
        // the latter were introduced in gap G1 for the wasm backend and
        // we accept them here for consistency.
        "eq" | "ne" | "lt" | "le" | "gt" | "ge"
        | "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => {
            let bare = instr.op.strip_prefix("cmp_").unwrap_or(instr.op.as_str());
            lower_cmp(bare, instr, state, out)
        }

        // ── label "<name>": open a new basic block ──────────────────────
        //
        // LLVM requires every basic block to begin with a label (except the
        // implicit entry block).  The name comes from srcs[0] as a Var.
        "label" => {
            let name = match instr.srcs.first() {
                Some(Operand::Var(s)) => s.clone(),
                _ => return Err(IIRLlvmError::InvalidOperand {
                    function: fn_name.into(),
                    detail: "label requires srcs[0] = Operand::Var(name)".into(),
                }),
            };
            // If the current block never got a terminator (its body was all
            // tracked-not-emitted `const`/`mov`), LLVM would see two labels
            // back-to-back — an invalid empty block. Synthesize the implicit
            // fallthrough as an explicit `br` to this label (McCarthy W12b-3).
            if state.block_open {
                out.push_str(&format!("  br label %{name}\n"));
            }
            out.push_str(&format!("{name}:\n"));
            state.block_open = true;
            Ok(())
        }

        // ── jmp "<name>": unconditional branch ──────────────────────────
        "jmp" => {
            let target = match instr.srcs.first() {
                Some(Operand::Var(s)) => s.clone(),
                _ => return Err(IIRLlvmError::InvalidOperand {
                    function: fn_name.into(),
                    detail: "jmp requires srcs[0] = Operand::Var(name)".into(),
                }),
            };
            out.push_str(&format!("  br label %{target}\n"));
            state.block_open = false; // unconditional branch terminates the block.
            Ok(())
        }

        // ── jmp_if_true <cond>, "<name>" ────────────────────────────────
        //
        // LLVM conditional branches require *both* arms.  IIR's
        // `jmp_if_true` only names the true target; the false arm is the
        // implicit fallthrough to the next IIR instruction.  We synthesize
        // a fresh block label `%__fall<N>` and immediately emit it after
        // the branch, so the next instruction lands in a valid block.
        //
        // `jmp_if_false` is the same with arms swapped.
        "jmp_if_true" => lower_jmp_if(instr, state, out, /*true_first=*/ true),
        "jmp_if_false" => lower_jmp_if(instr, state, out, /*true_first=*/ false),

        // ── call <name>(<args>...) — user-defined function call ─────────
        //
        // Layout: srcs = [Var(callee), Var(arg1), Var(arg2), ...].  dest is
        // Some(name) for non-void return, None for void.  The IIR
        // type_hint is the callee's return type.  Per-arg types come from
        // the pre-built `callee_sigs` map; without it we cannot emit
        // well-typed LLVM (`call` requires explicit per-arg types).
        "call" => lower_call(instr, state, out),

        // ── call_builtin "<name>"(<args>...) — extern host call ─────────
        //
        // Layout: srcs = [Var("<builtin_name>"), Var(arg1), ...].  Today
        // only `print_i64` is supported (lowers to
        // `call void @__print_i64(i64 %v)`).  The matching `declare` line
        // is emitted once at the module top by `lower_iir_to_llvm`.
        "call_builtin" => lower_call_builtin(instr, state, out),

        // ── byte-tape memory (LLVM05 — LANG-MATRIX LM-L Brainfuck) ───────
        "alloc_bytes" => lower_alloc_bytes(instr, state, out),
        "alloc" => lower_alloc(instr, state, out),
        "field_store" => lower_field_store(instr, state, out),
        "field_load" => lower_field_load(instr, state, out),
        "is_null" => lower_is_null(instr, state, out),
        "load_byte" => lower_load_byte(instr, state, out),
        "store_byte" => lower_store_byte(instr, state, out),
        "alloc_array" => lower_alloc_array(instr, state, out),
        "array_get" => lower_array_get(instr, state, out),
        "array_set" => lower_array_set(instr, state, out),
        "array_len" => lower_array_len(instr, state, out),

        "global_load" => lower_global_load(instr, state, out),
        "global_store" => lower_global_store(instr, state, out),

        // ── numeric conversions integer↔real (LANG-FULL E8) ───────────────
        "int_to_real" => lower_int_to_real(instr, state, out),
        "real_to_int_trunc" => lower_real_to_int(instr, state, out, /*floor=*/ false),
        "real_to_int_floor" => lower_real_to_int(instr, state, out, /*floor=*/ true),
        // LANG83 PR1b.
        "i64_div_floor" => lower_floor_divmod(instr, state, out, /*want_mod=*/ false),
        "i64_mod_floor" => lower_floor_divmod(instr, state, out, /*want_mod=*/ true),
        "trap" => lower_trap(instr, state, out),
        // LANG83 A3.
        "host_read_byte" => lower_host_read_byte(instr, state, out),
        "host_write_byte" => lower_host_write_byte(instr, state, out),
        // LANG83 PR4.
        "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf" => lower_checked_arith(instr, state, out),
        // AL8 sqrt + transcendentals — via LLVM intrinsics.
        "f64_sqrt" => lower_f64_sqrt(instr, state, out),
        "f64_sin"  => lower_f64_intrinsic(instr, state, out, "f64_sin",  "@llvm.sin.f64"),
        "f64_cos"  => lower_f64_intrinsic(instr, state, out, "f64_cos",  "@llvm.cos.f64"),
        "f64_ln"   => lower_f64_intrinsic(instr, state, out, "f64_ln",   "@llvm.log.f64"),
        "f64_exp"  => lower_f64_intrinsic(instr, state, out, "f64_exp",  "@llvm.exp.f64"),
        // AL8-arctan: direct libm calls (no LLVM intrinsic for atan/tan).
        "f64_atan" => lower_f64_intrinsic(instr, state, out, "f64_atan", "@atan"),
        "f64_tan"  => lower_f64_intrinsic(instr, state, out, "f64_tan",  "@tan"),
        // BA-pow — two-argument pow(base, exp) via libm `@pow`.
        "f64_pow" => lower_f64_pow(instr, state, out),
        // LANG83 PR6c — IEEE arithmetic and the sign bit.
        "f64_add" | "f64_sub" | "f64_mul" | "f64_div" | "f64_neg" | "f64_signbit" => {
            lower_f64_ieee(instr, state, out)
        }
        // LANG83 PR7b — the neutral float primitives.
        "f64_class" | "f64_digits" | "f64_exp10" => lower_f64_digit_query(instr, state, out),

        // ── strings (LANG-FULL E4 literal-output foothold) ─────────────────
        "str_const" => lower_str_const(instr, state),
        "str_concat" => lower_str_concat(instr, state, out),
        "str_slice" => lower_str_slice(instr, state, out),
        "str_index" => lower_str_index(instr, state, out),
        "str_len" => lower_str_len(instr, state, out),
        "str_eq" => lower_str_eq(instr, state, out),
        "str_cmp" => lower_str_cmp(instr, state, out),
        "print_str" => lower_print_str(instr, state, out),

        other => Err(IIRLlvmError::UnsupportedOp {
            function: fn_name.into(),
            op: other.into(),
        }),
    }
}

fn lower_str_const(
    instr: &IIRInstr,
    state: &mut FnState,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_const", state.fn_name)?.to_string();
    let literal = match instr.srcs.first().and_then(Operand::as_lit_bytes) {
        Some(bytes) => bytes,
        None => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_const requires srcs[0] = a string literal (Operand::Str or Operand::Bytes)".into(),
            });
        }
    };
    let info = state.string_literals.get(literal).ok_or_else(|| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_const literal {:?} was not collected", literal.escape_ascii().to_string()),
        }
    })?;
    state.env.insert(dest.clone(), info.symbol.clone());
    state.str_lens.insert(dest.clone(), info.len);
    state.str_values.insert(dest, literal.to_vec());
    Ok(())
}

fn lower_print_str(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    if instr.dest.is_some() {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "print_str must not have a dest".into(),
        });
    }
    let src = match instr.srcs.first() {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "print_str requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };

    // E4-dyn runtime path: any str value WITHOUT a compile-time length is a
    // runtime i64-**handle** — a branch-selected slot (E4d-2), OR a value that
    // arrives as a function **return value / call result** or a **parameter**
    // (E4d-2b).  In every case `env[src]` holds the handle (the slot protocol
    // pre-loads it; a `call` binds its i64 result; a param is its argument), so
    // read the length from the block header (`[i64 len][bytes…]`) at run time
    // rather than from compile-time metadata.  `inttoptr` recovers the pointer.
    // (A slot is never in `str_lens` — its `str_const` lowers through a renamed
    // temp — so this single check subsumes the old `slots.contains` test.)
    if !state.str_lens.contains_key(src) {
        let handle = state.env.get(src).cloned().ok_or_else(|| {
            IIRLlvmError::UndefinedVariable {
                function: state.fn_name.into(),
                name: src.clone(),
            }
        })?;
        let p = state.fresh("strp");
        out.push_str(&format!("  {p} = inttoptr i64 {handle} to ptr\n"));
        let len = state.fresh("strn");
        out.push_str(&format!("  {len} = load i64, ptr {p}\n"));
        let bytes = state.fresh("strb");
        out.push_str(&format!(
            "  {bytes} = getelementptr inbounds i8, ptr {p}, i64 8\n"
        ));
        out.push_str(&format!(
            "  call void @__print_str(ptr {bytes}, i64 {len})\n"
        ));
        return Ok(());
    }

    // Literal fast path: a single-assignment string folds to a known global +
    // compile-time length.
    let base = state.env.get(src).cloned().ok_or_else(|| {
        IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: src.clone(),
        }
    })?;
    let len = state.str_lens.get(src).copied().ok_or_else(|| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("print_str source {src:?} is not a string literal value"),
        }
    })?;
    let bytes = state.fresh("str");
    out.push_str(&format!(
        "  {bytes} = getelementptr inbounds i8, ptr {base}, i64 8\n"
    ));
    out.push_str(&format!("  call void @__print_str(ptr {bytes}, i64 {len})\n"));
    Ok(())
}

fn lower_str_len(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_len", state.fn_name)?.to_string();
    let src = match instr.srcs.first() {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_len requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };
    // Literal fast path: a single-assignment string has a compile-time length.
    if let Some(len) = state.str_lens.get(src).copied() {
        state.env.insert(dest, len.to_string());
        return Ok(());
    }

    // E4-dyn runtime path (E4d-2b): a runtime string (slot / call result / param)
    // has no compile-time length — read it from the block header at run time.
    // `env[src]` is the i64 handle; the length is the leading `i64` of the
    // `[i64 len][bytes…]` block.
    let handle = state.env.get(src).cloned().ok_or_else(|| {
        IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: src.clone(),
        }
    })?;
    let p = state.fresh("slp");
    out.push_str(&format!("  {p} = inttoptr i64 {handle} to ptr\n"));
    let len = state.fresh("sln");
    out.push_str(&format!("  {len} = load i64, ptr {p}\n"));
    state.env.insert(dest, len);
    Ok(())
}

fn lower_str_concat(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_concat", state.fn_name)?.to_string();
    let left = match instr.srcs.first() {
        Some(Operand::Var(s)) => s.clone(),
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_concat requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };
    let right = match instr.srcs.get(1) {
        Some(Operand::Var(s)) => s.clone(),
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_concat requires srcs[1] = Operand::Var(str)".into(),
            });
        }
    };

    // Literal fast path: when BOTH operands are compile-time string VALUES, the
    // collection pre-pass already interned the joined literal — reuse its symbol so
    // the result stays a known literal (downstream `str_len`/`str_index` keep folding).
    // LANG83 PR5a: never past the module's string ceiling — such a fold falls
    // through to the runtime call, which raises `Trap.Overflow`.
    let fold = match (state.str_values.get(&left).cloned(), state.str_values.get(&right).cloned()) {
        (Some(l), Some(r)) if l.len().saturating_add(r.len()) <= state.str_ceiling as usize => Some((l, r)),
        _ => None,
    };
    if let Some((left_value, right_value)) = fold {
        let value = [left_value.as_slice(), right_value.as_slice()].concat();
        let info = state.string_literals.get(&value).ok_or_else(|| {
            IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: format!("str_concat value {:?} was not collected", value.escape_ascii().to_string()),
            }
        })?;
        state.env.insert(dest.clone(), info.symbol.clone());
        state.str_lens.insert(dest.clone(), info.len);
        state.str_values.insert(dest, value);
        return Ok(());
    }

    // E4-dyn runtime path: at least one operand is a runtime string handle (an
    // `INPUT` result, a call result, a branch-selected string) with no compile-time
    // value. `env[operand]` holds the i64 handle to that operand's `[i64 len][bytes]`
    // block; call `@__twig_str_concat`, which reads both headers and returns a handle
    // to a fresh joined block. The result is a runtime string — stored ONLY in `env`,
    // with no `str_lens`/`str_values` entry — so `str_len`/`print_str` on it read the
    // length header at run time rather than folding a length that isn't known.
    let left_operand = state.env.get(&left).cloned().ok_or_else(|| {
        IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: left.clone(),
        }
    })?;
    let left_handle = if left_operand.starts_with('@') {
        let handle = state.fresh("scch");
        out.push_str(&format!("  {handle} = ptrtoint ptr {left_operand} to i64\n"));
        handle
    } else {
        left_operand
    };
    let right_operand = state.env.get(&right).cloned().ok_or_else(|| {
        IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: right.clone(),
        }
    })?;
    let right_handle = if right_operand.starts_with('@') {
        let handle = state.fresh("scch");
        out.push_str(&format!("  {handle} = ptrtoint ptr {right_operand} to i64\n"));
        handle
    } else {
        right_operand
    };
    let res = state.fresh("scc");
    // LANG83 PR5a: the third argument is the module's string ceiling; past it
    // the helper raises `Trap.Overflow` (through `__twig_trap`) before it
    // allocates.
    out.push_str(&format!(
        "  {res} = call i64 @__twig_str_concat(i64 {left_handle}, i64 {right_handle}, i64 {})\n",
        state.str_ceiling
    ));
    // `dest` now holds a runtime i64 handle. If it previously held a literal —
    // ALGOL's `s := pick(1)` is `str_const "" → s` then `str_concat(…) → s` —
    // its stale `str_lens`/`str_values` entries would send every later consumer
    // down the literal `ptr` path with an `i64` in hand.
    state.forget_literal_string(&dest);
    state.env.insert(dest, res);
    Ok(())
}

fn lower_str_slice(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_slice", state.fn_name)?.to_string();
    let src = match instr.srcs.first() {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_slice requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };
    let start = match instr.srcs.get(1) {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_slice requires srcs[1] = Operand::Var(start)".into(),
            });
        }
    };
    let end = match instr.srcs.get(2) {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_slice requires srcs[2] = Operand::Var(end)".into(),
            });
        }
    };
    // Keep the literal fast path, but computed bounds and runtime sources
    // use the same checked length-prefixed helper as native AOT. Read every
    // operand before invalidating dest so in-place slicing remains well-defined.
    if !state.str_values.contains_key(src)
        || state.env.get(start).and_then(|v| v.parse::<i64>().ok()).is_none()
        || state.env.get(end).and_then(|v| v.parse::<i64>().ok()).is_none()
    {
        let mut args = Vec::new();
        for name in [src, start, end] {
            args.push(state.env.get(name).cloned().ok_or_else(|| {
                IIRLlvmError::UndefinedVariable {
                    function: state.fn_name.into(), name: name.clone(),
                }
            })?);
        }
        if args[0].starts_with('@') {
            let handle = state.fresh("slice_handle");
            out.push_str(&format!("  {handle} = ptrtoint ptr {} to i64\n", args[0]));
            args[0] = handle;
        }
        let res = state.fresh("slice");
        out.push_str(&format!(
            "  {res} = call i64 @__twig_str_slice(i64 {}, i64 {}, i64 {})\n",
            args[0], args[1], args[2],
        ));
        state.forget_literal_string(&dest);
        state.env.insert(dest, res);
        return Ok(());
    }
    let literal = state.str_values.get(src).ok_or_else(|| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_slice source {src:?} is not a string literal value"),
        }
    })?;
    let start_value = state
        .env
        .get(start)
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_slice start {start:?} is not a constant integer value"),
        })?;
    let end_value = state
        .env
        .get(end)
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_slice end {end:?} is not a constant integer value"),
        })?;
    if start_value < 0 || end_value < start_value || end_value as usize > literal.len() {
        // LANG83 PR5a: the registered `Trap.Bounds` (flush, then the kind),
        // not `@llvm.trap` (SIGILL, buffered output lost). The trap ends the
        // block, so code after it lands in a fresh, unreachable one.
        emit_lang83_trap_mid_block(interpreter_ir::exception_kind::TRAP_BOUNDS, state, out);
        state.env.insert(dest.clone(), "null".to_string());
        state.str_lens.insert(dest.clone(), 0);
        state.str_values.insert(dest, Vec::new());
        return Ok(());
    }
    // LANG83 PR5b: any in-range slice is a string, even one that splits a
    // UTF-8 character (`"é"[1..2]` is `A9`); this refused to compile it.
    let value = literal[start_value as usize..end_value as usize].to_vec();
    let info = state.string_literals.get(&value).ok_or_else(|| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_slice value {:?} was not collected", value.escape_ascii().to_string()),
        }
    })?;
    state.env.insert(dest.clone(), info.symbol.clone());
    state.str_lens.insert(dest.clone(), info.len);
    state.str_values.insert(dest, value);
    Ok(())
}

fn lower_str_index(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_index", state.fn_name)?.to_string();
    let src = match instr.srcs.first() {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_index requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };
    let idx = match instr.srcs.get(1) {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_index requires srcs[1] = Operand::Var(idx)".into(),
            });
        }
    };
    if !state.str_values.contains_key(src)
        || state.env.get(idx).and_then(|v| v.parse::<i64>().ok()).is_none()
    {
        let source = state.env.get(src).cloned().ok_or_else(|| IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(), name: src.clone(),
        })?;
        let index = state.env.get(idx).cloned().ok_or_else(|| IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(), name: idx.clone(),
        })?;
        let handle = if source.starts_with('@') {
            let handle = state.fresh("index_handle");
            out.push_str(&format!("  {handle} = ptrtoint ptr {source} to i64\n"));
            handle
        } else {
            source
        };
        let res = state.fresh("index");
        out.push_str(&format!(
            "  {res} = call i64 @__twig_str_index(i64 {handle}, i64 {index})\n",
        ));
        state.env.insert(dest, res);
        return Ok(());
    }
    let literal = state.str_values.get(src).ok_or_else(|| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_index source {src:?} is not a string literal value"),
        }
    })?;
    let idx_value = state
        .env
        .get(idx)
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("str_index index {idx:?} is not a constant integer value"),
        })?;
    let Some(byte) = usize::try_from(idx_value)
        .ok()
        .and_then(|idx| literal.get(idx))
        .copied()
    else {
        // LANG83 PR5a: `Trap.Bounds` through `@__iir_trap`, as above.
        emit_lang83_trap_mid_block(interpreter_ir::exception_kind::TRAP_BOUNDS, state, out);
        state.env.insert(dest, "0".to_string());
        return Ok(());
    };
    state.env.insert(dest, byte.to_string());
    Ok(())
}

fn lower_str_eq(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_eq", state.fn_name)?.to_string();
    let left = match instr.srcs.first() {
        Some(Operand::Var(s)) => s.clone(),
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_eq requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };
    let right = match instr.srcs.get(1) {
        Some(Operand::Var(s)) => s.clone(),
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_eq requires srcs[1] = Operand::Var(str)".into(),
            });
        }
    };

    // Literal fast path: BOTH operands are compile-time string VALUES, so the
    // comparison folds to a constant 1/0 with no runtime call.
    if let (Some(lv), Some(rv)) =
        (state.str_values.get(&left).cloned(), state.str_values.get(&right).cloned())
    {
        state.env.insert(dest, if lv == rv { "1" } else { "0" }.into());
        return Ok(());
    }

    // E4-dyn runtime path: at least one operand is a runtime string handle (a param,
    // call result, branch-selected string, or `str_concat`/`str_slice` result). Both
    // must be i64 handles for `@__twig_str_eq(a, b)`, which reads the `[i64 len][bytes]`
    // headers and `memcmp`s. Each operand resolves to `env[op]`, which is either a
    // literal's GLOBAL POINTER (`@__twig_str_N` — convert with `ptrtoint`) or an i64
    // handle already (param / call-result / concat-result). Returns i64 1/0.
    let lop = state.env.get(&left).cloned().ok_or_else(|| IIRLlvmError::UndefinedVariable {
        function: state.fn_name.into(),
        name: left.clone(),
    })?;
    let lh = if lop.starts_with('@') {
        let h = state.fresh("seqh");
        out.push_str(&format!("  {h} = ptrtoint ptr {lop} to i64\n"));
        h
    } else {
        lop
    };
    let rop = state.env.get(&right).cloned().ok_or_else(|| IIRLlvmError::UndefinedVariable {
        function: state.fn_name.into(),
        name: right.clone(),
    })?;
    let rh = if rop.starts_with('@') {
        let h = state.fresh("seqh");
        out.push_str(&format!("  {h} = ptrtoint ptr {rop} to i64\n"));
        h
    } else {
        rop
    };
    let res = state.fresh("seq");
    out.push_str(&format!("  {res} = call i64 @__twig_str_eq(i64 {lh}, i64 {rh})\n"));
    state.env.insert(dest, res);
    Ok(())
}

fn lower_str_cmp(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "str_cmp", state.fn_name)?.to_string();
    let left = match instr.srcs.first() {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_cmp requires srcs[0] = Operand::Var(str)".into(),
            });
        }
    };
    let right = match instr.srcs.get(1) {
        Some(Operand::Var(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: "str_cmp requires srcs[1] = Operand::Var(str)".into(),
            });
        }
    };
    // Literal fast path: both operands are known byte strings, so fold to the
    // shared signed ordering convention without a runtime call.
    if let (Some(left_value), Some(right_value)) =
        (state.str_values.get(left), state.str_values.get(right))
    {
        let value = match left_value.cmp(right_value) {
            Ordering::Less => "-1",
            Ordering::Equal => "0",
            Ordering::Greater => "1",
        };
        state.env.insert(dest, value.into());
        return Ok(());
    }

    // Runtime path: params, call results, and branch-selected string locals are
    // all i64 handles. A literal mixed with one of those values is represented by
    // its global address and must be converted to the same handle form first.
    let left_operand = state
        .env
        .get(left)
        .cloned()
        .ok_or_else(|| IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: left.clone(),
        })?;
    let left_handle = if left_operand.starts_with('@') {
        let handle = state.fresh("scmph");
        out.push_str(&format!("  {handle} = ptrtoint ptr {left_operand} to i64\n"));
        handle
    } else {
        left_operand
    };
    let right_operand = state
        .env
        .get(right)
        .cloned()
        .ok_or_else(|| IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: right.clone(),
        })?;
    let right_handle = if right_operand.starts_with('@') {
        let handle = state.fresh("scmph");
        out.push_str(&format!("  {handle} = ptrtoint ptr {right_operand} to i64\n"));
        handle
    } else {
        right_operand
    };
    let result = state.fresh("scmp");
    out.push_str(&format!(
        "  {result} = call i64 @__twig_str_cmp(i64 {left_handle}, i64 {right_handle})\n"
    ));
    state.env.insert(dest, result);
    Ok(())
}

/// Lower `int_to_real dest <- x` — widen an `i64` to `f64` with `sitofp`
/// (IEEE-754 round-to-nearest-even). The dest slot is already typed `double` by
/// `collect_slot_types` (the op's `type_hint` is `f64`).
fn lower_int_to_real(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "int_to_real", state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    out.push_str(&format!("  %{dest} = sitofp i64 {a} to double\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

// ---------------------------------------------------------------------------
// LANG83 PR1b — floor division, `trap`, `write_i64`
// ---------------------------------------------------------------------------
//
// The module carries its own tiny runtime for these, as `linkonce_odr`
// definitions (one copy survives however many modules a link combines), so a
// `.ll` that uses them links with nothing but libc — the harness C runtime
// the older `print_i64` needs is not involved:
//
// ```llvm
// define linkonce_odr void @__iir_write_i64(i64 %x)        ; printf("%lld", x)
// define linkonce_odr void @__iir_trap(ptr %msg, i64 %len) noreturn
//     ; fflush(NULL)  — every buffered byte reaches stdout first
//     ; write(2, msg, len)  — "trap: <kind>\n" on stderr
//     ; abort()
// @__iir_trap_msg.<id> = linkonce_odr … c"trap: <kind>\0A"
// ```
//
// `fflush(NULL)` matters: libc `putchar`/`printf` output is buffered when
// stdout is a pipe, and `abort` (like `llvm.trap`) does not flush it.

/// The trap kind a well-formed `trap` instruction names, with its stable id.
fn trap_kind_operand(instr: &IIRInstr) -> Option<(&str, u32)> {
    match instr.srcs.as_slice() {
        [Operand::Str(kind)] => {
            interpreter_ir::exception_kind::trap_kind_id(kind).map(|id| (kind.as_str(), id))
        }
        _ => None,
    }
}

/// The kinds a floor-division op may raise (LANG83): both may divide by zero;
/// only the quotient can overflow (`MIN mod -1` is 0).
fn floor_trap_kinds(op: &str) -> &'static [&'static str] {
    use interpreter_ir::exception_kind::{TRAP_DIV_ZERO, TRAP_OVERFLOW};
    if op == "i64_div_floor" { &[TRAP_DIV_ZERO, TRAP_OVERFLOW] } else { &[TRAP_DIV_ZERO] }
}

/// The stderr line for trap kind `id`.
fn trap_message_bytes(id: u32) -> Vec<u8> {
    let kind = interpreter_ir::exception_kind::trap_kind_name(id).unwrap_or("Trap.Unknown");
    format!("trap: {kind}\n").into_bytes()
}

/// Emit the self-contained LANG83 runtime definitions this module uses.
fn emit_lang83_runtime(
    out: &mut String,
    used_write_i64: bool,
    trap_kinds: &std::collections::BTreeSet<u32>,
) {
    if used_write_i64 {
        out.push('\n');
        out.push_str("declare i32 @printf(ptr, ...)\n");
        out.push_str("@__iir_fmt_i64 = linkonce_odr unnamed_addr constant [5 x i8] c\"%lld\\00\"\n");
        out.push_str("define linkonce_odr void @__iir_write_i64(i64 %x) {\n");
        out.push_str("  %r = call i32 (ptr, ...) @printf(ptr @__iir_fmt_i64, i64 %x)\n");
        out.push_str("  ret void\n");
        out.push_str("}\n");
    }
    if !trap_kinds.is_empty() {
        out.push('\n');
        out.push_str("declare i32 @fflush(ptr)\n");
        out.push_str("declare i64 @write(i32, ptr, i64)\n");
        out.push_str("declare void @abort() noreturn\n");
        for &id in trap_kinds {
            let msg = trap_message_bytes(id);
            out.push_str(&format!(
                "@__iir_trap_msg.{id} = linkonce_odr unnamed_addr constant [{} x i8] c\"{}\"\n",
                msg.len(),
                llvm_c_bytes(&msg)
            ));
        }
        out.push_str("define linkonce_odr void @__iir_trap(ptr %msg, i64 %len) noreturn {\n");
        out.push_str("  %f = call i32 @fflush(ptr null)\n");
        out.push_str("  %w = call i64 @write(i32 2, ptr %msg, i64 %len)\n");
        out.push_str("  call void @abort()\n");
        out.push_str("  unreachable\n");
        out.push_str("}\n");
    }
}

/// `call @__iir_trap(<kind message>); unreachable` — ends the current block.
fn emit_trap_call(id: u32, out: &mut String) {
    let len = trap_message_bytes(id).len();
    out.push_str(&format!("  call void @__iir_trap(ptr @__iir_trap_msg.{id}, i64 {len})\n"));
    out.push_str("  unreachable\n");
}

/// Raise the registered trap `kind` in the middle of a lowering: the trap
/// sequence ends the current block, and a fresh (unreachable) block is opened
/// for whatever IIR follows, exactly as [`lower_trap`] does. The kind's
/// `@__iir_trap_msg.<id>` is emitted because the op's kinds are collected up
/// front (see `trap_kinds` in `lower_iir_to_llvm`).
fn emit_lang83_trap_mid_block(kind: &str, state: &mut FnState, out: &mut String) {
    let id = interpreter_ir::exception_kind::trap_kind_id(kind).expect("a registered trap kind");
    emit_trap_call(id, out);
    let after = state.fresh_bare("after_trap");
    out.push_str(&format!("{after}:\n"));
    state.block_open = true;
}

/// The variables of `func` that LLVM holds in an integer narrower than `i64`.
///
/// Integer values are `i64` in this backend except where the IIR type shows
/// through: a narrow parameter, the result of a call returning a narrow type,
/// and the result of an operation on a narrow *signed* type. (Narrow unsigned
/// arithmetic is computed and masked at `i64`.) A `mov` or `const` keeps its
/// source's representation.
fn collect_narrow_ints(func: &IIRFunction) -> HashMap<String, (&'static str, bool)> {
    fn narrow(ty: &str) -> Option<(&'static str, bool)> {
        Some(match ty {
            "bool" | "i1" => ("i1", false),
            "u4" | "u8" => ("i8", false),
            "u16" => ("i16", false),
            "u32" => ("i32", false),
            "i8" => ("i8", true),
            "i16" => ("i16", true),
            "i32" => ("i32", true),
            _ => return None,
        })
    }
    let mut vars = HashMap::new();
    for (name, ty) in &func.params {
        if let Some(width) = narrow(ty) {
            vars.insert(name.clone(), width);
        }
    }
    for instr in &func.instructions {
        let Some(dest) = &instr.dest else { continue };
        let width = match instr.op.as_str() {
            "const" => None,
            "mov" => match instr.srcs.first() {
                Some(Operand::Var(src)) => vars.get(src).copied(),
                _ => None,
            },
            "call" => narrow(&instr.type_hint),
            _ => narrow(&instr.type_hint).filter(|(width, signed)| *signed || *width == "i1"),
        };
        if let Some(width) = width {
            vars.insert(dest.clone(), width);
        }
    }
    vars
}

/// `dest <- host_read_byte [eof]` (LANG83 A3).
///
/// The result is an `i64`, except for a signed `i16`/`i32` hint, whose values
/// this backend holds at their own width.
fn lower_host_read_byte(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let end = interpreter_ir::host_ops::read_byte_end_value(instr).map_err(|fault| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("host_read_byte {fault}"),
        }
    })?;
    let dest = require_dest(instr, "host_read_byte", state.fn_name)?.to_string();
    match instr.type_hint.as_str() {
        ty @ ("i16" | "i32") if !state.dest_is_slot => {
            let wide = state.fresh("hr");
            out.push_str(&format!("  {wide} = call i64 @__twig_host_read_byte(i64 {end})\n"));
            out.push_str(&format!("  %{dest} = trunc i64 {wide} to {ty}\n"));
        }
        _ => out.push_str(&format!("  %{dest} = call i64 @__twig_host_read_byte(i64 {end})\n")),
    }
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// `host_write_byte v` (LANG83 A3). The runtime helper traps an out-of-range
/// value, so the value is widened to `i64` here, never truncated.
fn lower_host_write_byte(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let operand = interpreter_ir::host_ops::write_byte_operand(instr).map_err(|fault| {
        IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("host_write_byte {fault}"),
        }
    })?;
    let mut value = resolve_operand(Some(operand), &state.env, "i64", state.fn_name)?;
    if let Operand::Var(name) = operand {
        // A slot read was already loaded at `i64` (or `i1` for a boolean), and
        // a literal needs no widening.
        let is_slot = state.slots.contains(name);
        let narrow = match state.env_i1.get(name) {
            Some(i1) if *i1 == value => Some(("i1", false)),
            _ if is_slot => None,
            _ => state.narrow_ints.get(name).copied().filter(|(width, _)| *width != "i1"),
        };
        if let Some((width, signed)) = narrow.filter(|_| value.starts_with('%')) {
            let wide = state.fresh("hw");
            let ext = if signed { "sext" } else { "zext" };
            out.push_str(&format!("  {wide} = {ext} {width} {value} to i64\n"));
            value = wide;
        }
    }
    out.push_str(&format!("  call void @__twig_host_write_byte(i64 {value})\n"));
    Ok(())
}

/// Lower `trap "<kind>"`. Control never falls through, but IIR may still list
/// instructions after it (a frontend's dead tail, or the `ret` every function
/// ends with), so a fresh — unreachable — block is opened for them.
fn lower_trap(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    let (_, id) = trap_kind_operand(instr).ok_or_else(|| IIRLlvmError::InvalidOperand {
        function: state.fn_name.into(),
        detail: "trap requires srcs = [Operand::Str(registered trap kind)]".into(),
    })?;
    emit_trap_call(id, out);
    let after = state.fresh_bare("after_trap");
    out.push_str(&format!("{after}:\n"));
    state.block_open = true;
    Ok(())
}

/// Lower `i64_div_floor` / `i64_mod_floor` (LANG83).
///
/// ```llvm
///   %z = icmp eq i64 %b, 0
///   br i1 %z, label %trap_zero, label %nonzero
/// trap_zero:  call @__iir_trap(Trap.DivZero) ; unreachable
/// nonzero:
///   %m1 = icmp eq i64 %b, -1
///   ; div: (a == MIN && b == -1) → trap Trap.Overflow
///   ; mod: divide by 1 instead of -1 (MIN mod -1 = 0, and sdiv/srem of
///   ;      MIN by -1 is undefined behaviour in LLVM IR)
///   %q = sdiv i64 %a, %bs        ; truncating
///   %r = srem i64 %a, %bs
///   %adj = (r != 0) & ((r ^ bs) < 0)
///   %dest = select %adj, q - 1, q      ; mod: select %adj, r + bs, r
/// ```
///
/// `sdiv`/`srem` are only reached with a divisor that is neither 0 nor
/// (with `MIN`) -1, so no path relies on LLVM's undefined behaviour.
fn lower_floor_divmod(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
    want_mod: bool,
) -> Result<(), IIRLlvmError> {
    use interpreter_ir::exception_kind::{trap_kind_id, TRAP_DIV_ZERO, TRAP_OVERFLOW};
    let opname = if want_mod { "i64_mod_floor" } else { "i64_div_floor" };
    let dest = require_dest(instr, opname, state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let b = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
    let div_zero = trap_kind_id(TRAP_DIV_ZERO).expect("built-in kind");
    let overflow = trap_kind_id(TRAP_OVERFLOW).expect("built-in kind");

    let is_zero = state.fresh("fz");
    let trap_zero = state.fresh_bare("ftrapz");
    let nonzero = state.fresh_bare("fnz");
    out.push_str(&format!("  {is_zero} = icmp eq i64 {b}, 0\n"));
    out.push_str(&format!("  br i1 {is_zero}, label %{trap_zero}, label %{nonzero}\n"));
    out.push_str(&format!("{trap_zero}:\n"));
    emit_trap_call(div_zero, out);
    out.push_str(&format!("{nonzero}:\n"));

    let minus_one = state.fresh("fm1");
    out.push_str(&format!("  {minus_one} = icmp eq i64 {b}, -1\n"));
    let divisor = if want_mod {
        let bs = state.fresh("fbs");
        out.push_str(&format!("  {bs} = select i1 {minus_one}, i64 1, i64 {b}\n"));
        bs
    } else {
        let is_min = state.fresh("fmin");
        let ovf = state.fresh("fovf");
        let trap_ovf = state.fresh_bare("ftrapo");
        let ok = state.fresh_bare("fok");
        out.push_str(&format!("  {is_min} = icmp eq i64 {a}, {}\n", i64::MIN));
        out.push_str(&format!("  {ovf} = and i1 {minus_one}, {is_min}\n"));
        out.push_str(&format!("  br i1 {ovf}, label %{trap_ovf}, label %{ok}\n"));
        out.push_str(&format!("{trap_ovf}:\n"));
        emit_trap_call(overflow, out);
        out.push_str(&format!("{ok}:\n"));
        b
    };
    let q = state.fresh("fq");
    let r = state.fresh("fr");
    let rnz = state.fresh("frnz");
    let x = state.fresh("fx");
    let neg = state.fresh("fneg");
    let adj = state.fresh("fadj");
    let fixed = state.fresh("ffix");
    out.push_str(&format!("  {q} = sdiv i64 {a}, {divisor}\n"));
    out.push_str(&format!("  {r} = srem i64 {a}, {divisor}\n"));
    out.push_str(&format!("  {rnz} = icmp ne i64 {r}, 0\n"));
    out.push_str(&format!("  {x} = xor i64 {r}, {divisor}\n"));
    out.push_str(&format!("  {neg} = icmp slt i64 {x}, 0\n"));
    out.push_str(&format!("  {adj} = and i1 {rnz}, {neg}\n"));
    if want_mod {
        out.push_str(&format!("  {fixed} = add i64 {r}, {divisor}\n"));
        out.push_str(&format!("  %{dest} = select i1 {adj}, i64 {fixed}, i64 {r}\n"));
    } else {
        out.push_str(&format!("  {fixed} = sub i64 {q}, 1\n"));
        out.push_str(&format!("  %{dest} = select i1 {adj}, i64 {fixed}, i64 {q}\n"));
    }
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

// ---------------------------------------------------------------------------
// LANG83 PR4 — overflow-checked arithmetic
// ---------------------------------------------------------------------------

/// The `*.with.overflow` intrinsic a checked op calls (`neg` is `0 - a`).
fn overflow_intrinsic(op: &str) -> Option<&'static str> {
    match op {
        "i64_add_ovf" => Some("@llvm.sadd.with.overflow.i64"),
        "i64_sub_ovf" | "i64_neg_ovf" => Some("@llvm.ssub.with.overflow.i64"),
        "i64_mul_ovf" => Some("@llvm.smul.with.overflow.i64"),
        _ => None,
    }
}

/// Lower `i64_add_ovf` / `i64_sub_ovf` / `i64_mul_ovf` / `i64_neg_ovf`
/// (LANG83 PR4): the exact result, or `Trap.Overflow`.
///
/// LLVM's signed `*.with.overflow` intrinsics return the wrapped result
/// together with an `i1` that is set exactly when the true result does not fit
/// — the portable form of the CPU's overflow flag, which `llc` lowers to
/// `add`+`jo` on x86-64 and `adds`+`b.vs` on AArch64:
///
/// ```llvm
///   %t = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 %a, i64 %b)
///   %o = extractvalue { i64, i1 } %t, 1
///   br i1 %o, label %otrap, label %ook
/// otrap:  call @__iir_trap(Trap.Overflow) ; unreachable
/// ook:
///   %dest = extractvalue { i64, i1 } %t, 0
/// ```
///
/// `i64_neg_ovf a` is `ssub.with.overflow(0, a)`, which overflows only for
/// `a = MIN`. The destination is defined only on the non-trapping edge, so a
/// wrapped value can never be observed.
fn lower_checked_arith(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    use interpreter_ir::exception_kind::{trap_kind_id, TRAP_OVERFLOW};
    let opname = instr.op.as_str();
    let intrinsic = overflow_intrinsic(opname).ok_or_else(|| IIRLlvmError::InvalidOperand {
        function: state.fn_name.into(),
        detail: format!("{opname} is not an overflow-checked op"),
    })?;
    let dest = require_dest(instr, opname, state.fn_name)?.to_string();
    let (a, b) = if opname == "i64_neg_ovf" {
        ("0".to_string(), resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?)
    } else {
        (
            resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?,
            resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?,
        )
    };
    let pair = state.fresh("ovt");
    let flag = state.fresh("ovf");
    let trap_block = state.fresh_bare("ovtrap");
    let ok_block = state.fresh_bare("ovok");
    out.push_str(&format!("  {pair} = call {{ i64, i1 }} {intrinsic}(i64 {a}, i64 {b})\n"));
    out.push_str(&format!("  {flag} = extractvalue {{ i64, i1 }} {pair}, 1\n"));
    out.push_str(&format!("  br i1 {flag}, label %{trap_block}, label %{ok_block}\n"));
    out.push_str(&format!("{trap_block}:\n"));
    emit_trap_call(trap_kind_id(TRAP_OVERFLOW).expect("built-in kind"), out);
    out.push_str(&format!("{ok_block}:\n"));
    out.push_str(&format!("  %{dest} = extractvalue {{ i64, i1 }} {pair}, 0\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower `real_to_int_trunc` / `real_to_int_floor dest <- x` — round a `real` to
/// an integer, trapping (fail-closed, exactly like the VM and the E5 array
/// bounds) on a NaN/±∞/out-of-`i64`-range operand.
///
/// To match the VM's `real_to_i64_checked(f.floor()/f.trunc())` **exactly**, we
/// (1) round first with `@llvm.floor.f64` (toward −∞, `entier`) or
/// `@llvm.trunc.f64` (toward zero, `INT()`), (2) range-check the *rounded*
/// value, then (3) `fptosi` — which on an already-integral, in-range `double`
/// is exact and never the UB that a bare `fptosi` of an out-of-range value would
/// be.
fn lower_real_to_int(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
    floor: bool,
) -> Result<(), IIRLlvmError> {
    let opname = if floor { "real_to_int_floor" } else { "real_to_int_trunc" };
    let dest = require_dest(instr, opname, state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "f64", state.fn_name)?;

    let intrinsic = if floor { "@llvm.floor.f64" } else { "@llvm.trunc.f64" };
    let rounded = state.fresh("rrnd");
    out.push_str(&format!("  {rounded} = call double {intrinsic}(double {a})\n"));

    emit_real_range_check(&rounded, state, out);

    out.push_str(&format!("  %{dest} = fptosi double {rounded} to i64\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower `f64_sqrt dest <- x` — IEEE-754 hardware square root.
///
/// Maps to LLVM's `@llvm.sqrt.f64` intrinsic, which lowers to `sqrtsd` on
/// x86_64 and `fsqrt` on aarch64 — no libm call, no trap.  NaN propagates
/// naturally; `sqrt(negative)` returns NaN per IEEE-754 (same as Rust's
/// `f64::sqrt`).  The ALGOL 60 spec §3.2.4 defines `sqrt` only for non-negative
/// arguments; the NaN result for negative inputs is the "undefined" outcome.
fn lower_f64_sqrt(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "f64_sqrt", state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "f64", state.fn_name)?;
    out.push_str(&format!("  %{dest} = call double @llvm.sqrt.f64(double {a})\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Generic helper for `f64 → f64` LLVM intrinsic calls.
///
/// Used for `sin`/`cos`/`ln`/`exp` — each maps to `call double @llvm.<op>.f64(double)`.
/// `ln` maps to `@llvm.log.f64` (LLVM uses `log` for natural log).
fn lower_f64_intrinsic(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
    iir_op: &str,
    llvm_fn: &str,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, iir_op, state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "f64", state.fn_name)?;
    out.push_str(&format!("  %{dest} = call double {llvm_fn}(double {a})\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower `f64_pow dest <- base, exp` — two-argument IEEE-754 power via libm `@pow`.
///
/// LLVM has no `@llvm.pow.f64` intrinsic; the standard approach is a direct
/// call to the C library `pow(double, double)`.  The linker resolves `@pow`
/// from libm (`-lm`).  NaN / ±inf propagate per IEEE-754.
fn lower_f64_pow(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "f64_pow", state.fn_name)?.to_string();
    let base = resolve_operand(instr.srcs.first(), &state.env, "f64", state.fn_name)?;
    let exp_ = resolve_operand(instr.srcs.get(1), &state.env, "f64", state.fn_name)?;
    out.push_str(&format!("  %{dest} = call double @pow(double {base}, double {exp_})\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower the LANG83 PR6c ops — IEEE-754 binary64 arithmetic that never traps,
/// and the sign-bit test.
///
/// | IIR | LLVM IR |
/// |-----|---------|
/// | `f64_add d <- a, b` | `%d = fadd double a, b` |
/// | `f64_sub d <- a, b` | `%d = fsub double a, b` |
/// | `f64_mul d <- a, b` | `%d = fmul double a, b` |
/// | `f64_div d <- a, b` | `%d = fdiv double a, b` |
/// | `f64_neg d <- a` | `%d = fneg double a` |
/// | `f64_signbit d <- a` | `%t = bitcast double a to i64` ; `%d = lshr i64 %t, 63` |
///
/// Without fast-math flags these instructions are exactly IEEE: `1/0` is
/// `+Inf`, `0/0` is `NaN`, an overflow is `±Inf`, and nothing traps. `fneg`
/// (not `fsub -0.0, a`, and never `fsub 0.0, a`, which would turn `-0` into
/// `+0`) only flips the sign bit. `f64_signbit` is an ordinary `i64`: the
/// logical shift leaves exactly bit 63, so the result is 0 or 1.
fn lower_f64_ieee(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    let opname = instr.op.as_str();
    let dest = require_dest(instr, opname, state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "f64", state.fn_name)?;
    let binop = match opname {
        "f64_add" => Some("fadd"),
        "f64_sub" => Some("fsub"),
        "f64_mul" => Some("fmul"),
        "f64_div" => Some("fdiv"),
        _ => None,
    };
    if let Some(inst) = binop {
        let b = resolve_operand(instr.srcs.get(1), &state.env, "f64", state.fn_name)?;
        out.push_str(&format!("  %{dest} = {inst} double {a}, {b}\n"));
    } else if opname == "f64_neg" {
        out.push_str(&format!("  %{dest} = fneg double {a}\n"));
    } else {
        let bits = state.fresh("sgnbits");
        out.push_str(&format!("  {bits} = bitcast double {a} to i64\n"));
        out.push_str(&format!("  %{dest} = lshr i64 {bits}, 63\n"));
    }
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower the LANG83 PR7b float primitives (each `f64 → i64`, never a trap):
///
/// | IIR | LLVM |
/// |-----|------|
/// | `f64_class d <- a` | `%b = bitcast double a to i64` ; `%m = and i64 %b, 0x7FFF…F` ; three `icmp`s, each `zext`ed and summed |
/// | `f64_digits d <- a` | `%d = call i64 @__iir_f64_shortest_digits(double a)` |
/// | `f64_exp10 d <- a` | `%d = call i64 @__iir_f64_shortest_exp10(double a)` |
///
/// `f64_class` counts how far the magnitude has climbed past two thresholds:
///
/// ```text
///   class = (m != 0) + (m >= 0x7FF0…0) + (m > 0x7FF0…0)
///   ±0 → 0     finite ≠ 0 → 1     ±Infinity → 2     NaN → 3
/// ```
///
/// The two wrappers are the module's own `internal` definitions around
/// the PR6a digit core (`lang83_f64.rs`).
fn lower_f64_digit_query(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    let opname = instr.op.as_str();
    let dest = require_dest(instr, opname, state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, "f64", state.fn_name)?;
    match opname {
        "f64_class" => {
            let bits = state.fresh("clsbits");
            let mag = state.fresh("clsmag");
            out.push_str(&format!("  {bits} = bitcast double {a} to i64\n"));
            out.push_str(&format!("  {mag} = and i64 {bits}, 9223372036854775807\n"));
            let mut sum = String::from("0");
            for (cond, bound) in [("ne", "0"), ("uge", "9218868437227405312"), ("ugt", "9218868437227405312")] {
                let c = state.fresh("clscmp");
                let z = state.fresh("clsbit");
                let t = state.fresh("clssum");
                out.push_str(&format!("  {c} = icmp {cond} i64 {mag}, {bound}\n"));
                out.push_str(&format!("  {z} = zext i1 {c} to i64\n"));
                out.push_str(&format!("  {t} = add i64 {sum}, {z}\n"));
                sum = t;
            }
            out.push_str(&format!("  %{dest} = add i64 {sum}, 0\n"));
        }
        "f64_digits" => {
            out.push_str(&format!("  %{dest} = call i64 @__iir_f64_shortest_digits(double {a})\n"));
        }
        _ => {
            out.push_str(&format!("  %{dest} = call i64 @__iir_f64_shortest_exp10(double {a})\n"));
        }
    }
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Emit the finiteness + `i64`-range check shared by the `real_to_int_*` ops:
/// raise the LANG83 typed `Trap.ConvRange` (`@__iir_trap`, which flushes
/// stdout and reports `trap: Trap.ConvRange`, then `unreachable`) unless the
/// already-rounded operand is in
/// `[-2⁶³, 2⁶³)`. The comparisons are **ordered** (`fcmp oge`/`olt`), which are
/// `false` for NaN — so NaN and ±∞ fall through the same single check and trap.
/// The bounds are the `double` hex literals for −2⁶³ and +2⁶³ (`i64::MAX` =
/// 2⁶³−1 is unrepresentable as `double`, so the upper bound is the exact `< 2⁶³`
/// the VM uses). Mirrors `emit_bounds_check`; leaves the cursor in the "ok"
/// block.
fn emit_real_range_check(operand: &str, state: &mut FnState, out: &mut String) {
    let ge = state.fresh("rge");
    let lt = state.fresh("rlt");
    let inr = state.fresh("rin");
    state.counter += 1;
    let trap = format!("__rtrap{}", state.counter);
    state.counter += 1;
    let ok = format!("__rok{}", state.counter);
    // -2^63 = 0xC3E0000000000000 ; +2^63 = 0x43E0000000000000 (LLVM double hex).
    out.push_str(&format!("  {ge} = fcmp oge double {operand}, 0xC3E0000000000000\n"));
    out.push_str(&format!("  {lt} = fcmp olt double {operand}, 0x43E0000000000000\n"));
    out.push_str(&format!("  {inr} = and i1 {ge}, {lt}\n"));
    out.push_str(&format!("  br i1 {inr}, label %{ok}, label %{trap}\n"));
    out.push_str(&format!("{trap}:\n"));
    let conv_range = interpreter_ir::exception_kind::trap_kind_id(
        interpreter_ir::exception_kind::TRAP_CONV_RANGE,
    )
    .expect("Trap.ConvRange is a built-in kind");
    emit_trap_call(conv_range, out);
    out.push_str(&format!("{ok}:\n"));
}

// ---------------------------------------------------------------------------
// LLVM05 — byte-tape memory ops (Brainfuck's implicit tape)
// ---------------------------------------------------------------------------

/// Lower `alloc_bytes dest <- size` — allocate a `size`-byte, zero-filled tape.
///
/// ```llvm
/// %raw  = call i64 @__twig_alloc_bytes(i64 <size>)
/// %dest = inttoptr i64 %raw to ptr
/// ```
///
/// `@__twig_alloc_bytes` (`twig_runtime.c`) zero-initialises, same as the raw
/// `@calloc` this used to call — but that raw `calloc` was a genuine,
/// permanent leak (never freed, never traced): confirmed by investigation to
/// be the one remaining Twig-GC gap on this backend once `alloc`/`gc_alloc`
/// (records/cons cells) were confirmed to already auto-collect via
/// `__gc_alloc_kind`'s pre-allocation check. `__twig_alloc_bytes` registers
/// its blocks under a no-ref `HeapKind` (an empty field map — a Brainfuck
/// tape holds no GC references, so nothing needs tracing), matching how this
/// same runtime already allocates strings. Returns an i64 handle, like
/// `@__twig_gc_alloc`; `inttoptr` recovers the `ptr` `load_byte`/`store_byte`
/// expect in `env` — same shape `lower_field_store`/`lower_field_load` already
/// use to turn `alloc`'s i64 handle back into a pointer.
///
/// `dest` (the tape base) is bound in `env` as an LLVM `ptr`; it is written
/// exactly once by the `lower_brainfuck_for_aot` preamble, so it is never a
/// promoted stack slot — later `load_byte`/`store_byte` read it straight from
/// `env`.
///
/// The `size` operand is a compile-time constant from `lower_brainfuck_for_aot`
/// (30000); we emit it verbatim. A hostile hand-built IIR could pass a huge or
/// negative literal, but `__twig_alloc_bytes` returns `0` (null) for `n <= 0`,
/// same "crash on first store, not a compile-time or memory-safety defect in
/// this emitter" contract the native `alloc_bytes` lowering already relies on.
fn lower_alloc_bytes(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "alloc_bytes", state.fn_name)?.to_string();
    let size = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let raw = state.fresh("abraw");
    out.push_str(&format!("  {raw} = call i64 @__twig_alloc_bytes(i64 {size})\n"));
    out.push_str(&format!("  %{dest} = inttoptr i64 {raw} to ptr\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

// ── E6d-6-LLVM: word-granular heap objects (records / unions / closures) ──────
//
// A Twig record/union constructor erases (frontend) to a `ref<LispyPair>` cons
// chain built with the structural `alloc` / `field_store` ops, and its
// accessors read fields with `field_load`; `match` on a union tests the tag with
// `is_null`/`=`. The native backend (LANG77) already runs these directly; these
// four arms give LLVM the same word-granular heap model so records/unions/`match`
// run on the LLVM column too. The object handle and every field are raw 64-bit
// words (tagged `DynValue`s), so a field is at byte offset `idx*8` — one
// `getelementptr i64, ptr, i64 <idx>`.
//
// **(AOT00-T1y)** The default/16-byte shape — every record/union/cons/closure
// constructor site — is allocated under `__twig_gc_alloc_pair`'s MOVABLE,
// precisely-traced `{0,8}` kind, the same primitive `aarch64-backend`/
// `x86_64-backend` already use; only a non-default explicit size still falls
// back to `__twig_gc_alloc`'s conservative, kind-0, pinned path (its field
// layout is unknown here, so a precise ref-map would be unsound).

/// `alloc [<size>] -> dest` — GC-allocate a heap object; dest is the i64 handle.
/// `srcs[0]`, when present, is the compile-time payload size in bytes; default 16
/// (a 2-word `LispyPair`), matching the native backend. **(AOT00-T1y)** The
/// default/16-byte case is movable (`__twig_gc_alloc_pair`); any other explicit
/// size falls back to the conservative `__twig_gc_alloc(size)`.
fn lower_alloc(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "alloc", state.fn_name)?.to_string();
    let explicit_size: Option<i64> = match instr.srcs.first() {
        Some(Operand::Int(n)) if *n > 0 => Some(*n),
        _ => None,
    };
    match explicit_size {
        None | Some(16) => {
            out.push_str(&format!("  %{dest} = call i64 @__twig_gc_alloc_pair()\n"));
        }
        Some(size) => {
            out.push_str(&format!("  %{dest} = call i64 @__twig_gc_alloc(i64 {size})\n"));
        }
    }
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// `field_store ptr, idx, value` (no dest) — `[ptr + idx*8] = value`. `idx` is a
/// compile-time field index; values are raw 64-bit words.
///
/// **AOT00-T8 follow-up:** every store also calls the generational write
/// barrier (`@__twig_gc_write_barrier(ptr, value)`), unconditionally — `ptr`
/// is always a live GC object (the field_store target), but `value` may or may
/// not be a heap reference (this op has no static type information to tell
/// the two apart, unlike `vm-core`'s interpreter, which skips the call for a
/// non-`HeapRef` `Value`). Per the barrier's own contract
/// (`gc_core::FlatHeap::write_barrier`'s doc), that's fine: it never
/// dereferences `value`, only inspects `ptr`'s generation, and recording an
/// old parent that didn't actually store a young child is a harmless
/// over-approximation — the alternative (only calling it for statically-known
/// reference fields) would require plumbing field-type information this op
/// doesn't carry, and a missed call on a genuine reference store is a real
/// use-after-free once minor collection is enabled, so the unconditional call
/// is the only sound choice here.
fn lower_field_store(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    if instr.dest.is_some() {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "field_store must not have a dest".into(),
        });
    }
    let ptr = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let idx = field_index(instr, 1, state.fn_name)?;
    let val = resolve_operand(instr.srcs.get(2), &state.env, "i64", state.fn_name)?;
    let p = state.fresh("fsp");
    out.push_str(&format!("  {p} = inttoptr i64 {ptr} to ptr\n"));
    let ep = state.fresh("fsep");
    out.push_str(&format!("  {ep} = getelementptr i64, ptr {p}, i64 {idx}\n"));
    out.push_str(&format!("  store i64 {val}, ptr {ep}\n"));
    out.push_str(&format!("  call void @__twig_gc_write_barrier(i64 {ptr}, i64 {val})\n"));
    Ok(())
}

/// `field_load ptr, idx -> dest` — `dest = [ptr + idx*8]` (a raw 64-bit word).
fn lower_field_load(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "field_load", state.fn_name)?.to_string();
    let ptr = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let idx = field_index(instr, 1, state.fn_name)?;
    let p = state.fresh("flp");
    out.push_str(&format!("  {p} = inttoptr i64 {ptr} to ptr\n"));
    let ep = state.fresh("flep");
    out.push_str(&format!("  {ep} = getelementptr i64, ptr {p}, i64 {idx}\n"));
    out.push_str(&format!("  %{dest} = load i64, ptr {ep}\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// `is_null x -> dest` — `dest = (x == 0)` (the nil sentinel is the 0 word). The
/// i1 form is kept in `env_i1` so a downstream `jmp_if_*` uses it directly.
fn lower_is_null(instr: &IIRInstr, state: &mut FnState, out: &mut String) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "is_null", state.fn_name)?.to_string();
    let x = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let i1 = format!("%{dest}.i1");
    out.push_str(&format!("  {i1} = icmp eq i64 {x}, 0\n"));
    state.env_i1.insert(dest.clone(), i1.clone());
    out.push_str(&format!("  %{dest} = zext i1 {i1} to i64\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// The LLVM global-identifier token for a function name, ready to follow `@`.
///
/// LLVM unquoted named values match `[-a-zA-Z$._][-a-zA-Z$._0-9]*`; a name with
/// any other character (e.g. the Twig record accessor `point-x`'s `?`-suffixed
/// union predicate `Some?`, or `list->vector`'s `>`) must be **quoted** —
/// `@"Some?"`. A quoted identifier denotes the *same* symbol as the unquoted
/// spelling when the characters are identical, so quoting conservatively (any
/// name outside the safe set) is always sound; `"` and `\` inside the name are
/// hex-escaped as LLVM requires. Emitted identically at the `define` site and at
/// every `call` site so the reference always resolves.
fn llvm_fn_ident(name: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '$' | '.' | '_' | '-');
    let first_ok = name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    if first_ok && name.chars().all(safe) {
        name.to_string()
    } else {
        let mut q = String::with_capacity(name.len() + 2);
        q.push('"');
        for c in name.chars() {
            match c {
                '"' => q.push_str("\\22"),
                '\\' => q.push_str("\\5C"),
                _ => q.push(c),
            }
        }
        q.push('"');
        q
    }
}

/// A compile-time field index operand (`srcs[at]` = `Int(n)`, `n >= 0`).
fn field_index(instr: &IIRInstr, at: usize, fn_name: &str) -> Result<i64, IIRLlvmError> {
    match instr.srcs.get(at) {
        Some(Operand::Int(n)) if *n >= 0 => Ok(*n),
        _ => Err(IIRLlvmError::InvalidOperand {
            function: fn_name.into(),
            detail: format!("{}: srcs[{at}] must be a non-negative Int field index", instr.op),
        }),
    }
}

/// Lower `load_byte dest <- base, idx` — read one tape cell, zero-extended.
///
/// ```llvm
/// %p = getelementptr i8, ptr <base>, i64 <idx>
/// %b = load i8, ptr %p
/// %dest = zext i8 %b to i64
/// ```
///
/// The 8-bit cell becomes an `i64` register (the uniform BF value width); the
/// `zext` is the load half of the "byte width only at the tape boundary"
/// contract. `dest` may be a promoted slot — the slot wrapper stores the
/// `i64` value we leave in `env[dest]`.
fn lower_load_byte(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "load_byte", state.fn_name)?.to_string();
    let base = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let idx = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
    let p = state.fresh("gep");
    let b = state.fresh("byte");
    out.push_str(&format!("  {p} = getelementptr i8, ptr {base}, i64 {idx}\n"));
    out.push_str(&format!("  {b} = load i8, ptr {p}\n"));
    out.push_str(&format!("  %{dest} = zext i8 {b} to i64\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower `store_byte base, idx, val` (no dest) — write the low byte of `val`.
///
/// ```llvm
/// %p = getelementptr i8, ptr <base>, i64 <idx>
/// %t = trunc i64 <val> to i8
/// store i8 %t, ptr %p
/// ```
///
/// The `trunc` is the store half of the tape-boundary contract; it is exactly
/// what makes Brainfuck's 8-bit cell wrap-around (`255 + 1 == 0`) fall out
/// even though the arithmetic ran at `i64` width.
fn lower_store_byte(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    if instr.dest.is_some() {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "store_byte must not have a dest".into(),
        });
    }
    let base = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let idx = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
    let val = resolve_operand(instr.srcs.get(2), &state.env, "i64", state.fn_name)?;
    let p = state.fresh("gep");
    let t = state.fresh("trunc");
    out.push_str(&format!("  {p} = getelementptr i8, ptr {base}, i64 {idx}\n"));
    out.push_str(&format!("  {t} = trunc i64 {val} to i8\n"));
    out.push_str(&format!("  store i8 {t}, ptr {p}\n"));
    Ok(())
}

// ---------------------------------------------------------------------------
// LANG-FULL E6 (layer 1) — typed module globals
// ---------------------------------------------------------------------------

/// Resolve the `@__twig_global_N` symbol for the string-literal global name at
/// `instr.srcs[0]`. The name must be an `Operand::Str` (never a register), and
/// it must have been collected into the module's global map.
fn global_symbol<'a>(
    instr: &IIRInstr,
    state: &'a FnState,
    op: &str,
) -> Result<&'a str, IIRLlvmError> {
    let name = match instr.srcs.first() {
        Some(Operand::Str(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: format!("{op} expects a string-literal global name at srcs[0]"),
            })
        }
    };
    state.globals.get(name).map(String::as_str).ok_or_else(|| IIRLlvmError::InvalidOperand {
        function: state.fn_name.into(),
        detail: format!("{op}: global {name:?} was not collected (internal error)"),
    })
}

fn global_type(
    instr: &IIRInstr,
    state: &FnState,
    op: &str,
) -> Result<&'static str, IIRLlvmError> {
    let name = match instr.srcs.first() {
        Some(Operand::Str(s)) => s,
        _ => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: format!("{op} expects a string-literal global name at srcs[0]"),
            })
        }
    };
    state
        .global_types
        .get(name)
        .copied()
        .ok_or_else(|| IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("{op}: global {name:?} has no collected storage type"),
        })
}

/// The `i1` form of a boolean-valued variable.
///
/// ## Why a boolean has two shapes
///
/// This backend represents a boolean as an LLVM `i1` at every *boundary* —
/// a `bool` function return, a `bool` parameter, a `bool` module global —
/// but a comparison result is *also* kept as a word-width `i64` 0/1 (the
/// `zext` of its `icmp`), because a frontend may type that value `i64` or
/// `u8` and use it in arithmetic.  The i1 twin of such a value lives in
/// `env_i1`.
///
/// Anything that needs a real `i1` — `ret i1`, an `i1` call argument, a store
/// to an `i1` global — must therefore ask for the i1 form rather than use the
/// plain `env` operand:
///
/// | the variable is...                    | the i1 operand is...            |
/// |---------------------------------------|---------------------------------|
/// | in `env_i1` (cmp result, bool param)  | that i1 value                   |
/// | a `0`/`1`/`true`/`false` literal      | the literal itself              |
/// | any other `i64` value                 | `icmp ne i64 <v>, 0` (fresh)    |
fn bool_operand_as_i1(
    name: &str,
    state: &mut FnState,
    out: &mut String,
) -> Result<String, IIRLlvmError> {
    if let Some(i1) = state.env_i1.get(name) {
        return Ok(i1.clone());
    }
    let op = state.env.get(name).cloned().ok_or_else(|| IIRLlvmError::UndefinedVariable {
        function: state.fn_name.into(),
        name: name.into(),
    })?;
    if matches!(op.as_str(), "0" | "1" | "true" | "false") {
        return Ok(op);
    }
    let i1 = state.fresh("tobool");
    out.push_str(&format!("  {i1} = icmp ne i64 {op}, 0\n"));
    Ok(i1)
}

/// Lower `global_load dest <- "g"` — read a typed module global `g`.
///
/// ```llvm
/// %dest = load <global type>, ptr @__twig_global_N
/// ```
///
/// `dest` may be a promoted slot; array captures bypass slot promotion and keep
/// their typed pointer handle in `env[dest]`.
fn lower_global_load(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "global_load", state.fn_name)?.to_string();
    let sym = global_symbol(instr, state, "global_load")?.to_string();
    let ty = global_type(instr, state, "global_load")?;
    out.push_str(&format!("  %{dest} = load {ty}, ptr {sym}\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    // A `bool` global is an `i1` slot: record the i1 form so a branch or a
    // `ret i1` consumes the loaded bit directly (an `icmp ne i64` / `trunc`
    // of an `i1` is invalid IR).
    if ty == "i1" {
        state.env_i1.insert(dest.clone(), format!("%{dest}"));
    } else {
        state.env_i1.remove(&dest);
    }
    Ok(())
}

/// Lower `global_store "g", val` (no dest) — write the module global `g`.
///
/// ```llvm
/// store <global type> <val>, ptr @__twig_global_N
/// ```
fn lower_global_store(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    if instr.dest.is_some() {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "global_store must not have a dest".into(),
        });
    }
    let sym = global_symbol(instr, state, "global_store")?.to_string();
    let ty = global_type(instr, state, "global_store")?;
    let mut val = resolve_operand(instr.srcs.get(1), &state.env, ty, state.fn_name)?;
    // A `bool` global is an `i1`; the stored value may be an `i64` 0/1.
    if ty == "i1" {
        if let Some(Operand::Var(name)) = instr.srcs.get(1) {
            val = bool_operand_as_i1(name, state, out)?;
        }
    }
    // `str_const` records a literal as an LLVM global pointer. A string global
    // is an i64 handle, so materialize that pointer explicitly before storing;
    // runtime strings already arrive as i64 registers and pass through intact.
    if ty == "i64" && val.starts_with('@') {
        let handle = state.fresh("global_str_handle");
        out.push_str(&format!("  {handle} = ptrtoint ptr {val} to i64\n"));
        val = handle;
    }
    out.push_str(&format!("  store {ty} {val}, ptr {sym}\n"));
    Ok(())
}

// ---------------------------------------------------------------------------
// LANG-FULL E5 — bounds-checked arrays (static / length-prefixed model)
// ---------------------------------------------------------------------------
//
// An array is a single `calloc` block laid out as a **length header followed by
// the elements**:
//
//   base ──► [ i64 length | element 0 | element 1 | … ]   (zero-filled)
//            └─ 8 bytes ──┘
//
// The IIR *handle* is a pointer to the **payload** (`base + 8`), so element
// access is a plain typed GEP (`getelementptr <T>, ptr handle, i64 idx`) and the
// length lives at `handle − 8`. Unlike the JVM/CLR managed arrays (whose runtime
// bounds-checks `*aload`/`ldelem` for free), the native/LLVM target has no such
// check, so every `array_get`/`array_set` emits an **explicit** compare against
// the stored length and branches to a trap (`llvm.trap`) on an out-of-range
// index — the static-backend realisation of E5's "OOB → trap" rule. A single
// **unsigned** compare (`icmp uge`) catches both a `>= len` index and a negative
// one (a negative `i64` is a huge unsigned value).

/// The LLVM element type + its byte size for an array element type hint.
fn array_elem_llvm(elem: &str, fn_name: &str) -> Result<(&'static str, u32), IIRLlvmError> {
    let ty = llvm_type_for(elem, fn_name)?;
    let size = match ty {
        "i1" | "i8" => 1,
        "i16" => 2,
        "i32" | "float" => 4,
        "i64" | "double" => 8,
        other => {
            return Err(IIRLlvmError::UnsupportedType {
                function: fn_name.into(),
                type_hint: format!("array element {other}"),
            })
        }
    };
    Ok((ty, size))
}

/// Lower `alloc_array dest <- count : array<T>`.
///
/// ```llvm
/// %sz    = mul i64 <count>, <elemsize>
/// %total = add i64 %sz, 8
/// %raw   = call i64 @__twig_alloc_ref_array_bytes(i64 %total)   ; or @__twig_alloc_bytes for scalar T
/// %base  = inttoptr i64 %raw to ptr
/// store i64 <count>, ptr %base                 ; length header
/// %dest  = getelementptr i8, ptr %base, i64 8  ; handle = payload
/// ```
///
/// `dest`'s bounds-checked handle model (a `ptr` 8 bytes into the block, past
/// the length header) is unchanged — `FlatHeap::find_header` resolves an
/// *interior* address to its enclosing block, so this offset pointer stays a
/// valid, collectible root exactly like a base-address one.
///
/// **Reference-tracing fix (was a real, pre-existing correctness gap, found
/// by a security review during the `@calloc`→`@__twig_alloc_bytes` fix and
/// tracked as a follow-up rather than silently assumed away):**
/// `array_elem_llvm` maps `llvm_type_for`'s *LLVM* type, not the original IIR
/// type — and `llvm_type_for` maps several heap-*handle* types (`"str"`,
/// `"any"`, `"symbol"`, `"ref<Lispy...>"`) down to the same `"i64"` LLVM type
/// plain integers use, so `array<str>`/`array<any>`/`array<symbol>` elements
/// pass this function's checks (`algol-iir-compiler`'s `string array` feature
/// already emits exactly this shape). Registering the array's block under
/// `@__twig_alloc_bytes`'s no-ref `HeapKind` was only sound for genuinely
/// scalar elements (`i1`/`i8`/`i16`/`i32`/`i64`/`float`/`double`) — for a
/// heap-handle element type, the collector's precise tracer never scanned the
/// array's payload for the handles stored inside it, so a string/symbol
/// reachable *only* via an array element (no separate long-lived reference
/// elsewhere) could be collected while the array still held a now-dangling
/// handle.
///
/// Fixed by checking the *original IIR element type* (`elem`, before
/// `array_elem_llvm` collapses it) via [`elem_is_gc_reference`] and calling
/// `@__twig_alloc_ref_array_bytes` (`twig_runtime.c`) — registers under
/// `__gc_register_ref_array_kind(NULL, 0, 8)`, `tail_from = 8` skipping the
/// length header, tracing every element slot as a reference, the same
/// primitive McCarthy Lisp's variable-length ref arrays already use — only
/// when the element genuinely carries a reference; a scalar-element array
/// keeps calling the original no-ref `@__twig_alloc_bytes`.
///
/// **This distinction is not just a micro-optimisation — it is required for
/// soundness, found by a second security-review round on an earlier draft of
/// this very fix.** This backend's collector also has a real, live, exposed
/// *compacting* collector (`gc_collect_compacting`, callable directly from
/// Twig source). Its mobility classifier treats every word of a
/// ref-array-kind object's tail as a candidate reference edge; if a **scalar**
/// array's element bits coincidentally equal some *other* live, movable
/// object's exact base address, that unrelated object would be pulled into
/// the "reachable via this array" set and, if actually relocated during
/// compaction, the array's own scalar word would be silently **overwritten**
/// with the object's new (forwarded) address by `fixup_ref_fields` — real
/// data corruption, not mere harmless over-retention (over-retention *is*
/// sound for the non-moving mark/sweep path alone, which is why an earlier
/// draft of this fix mistakenly applied the reference-tracing allocator
/// unconditionally). Restricting it to genuinely reference-typed elements
/// avoids ever registering a scalar array under a kind the compactor may
/// relocate through, so this corruption path cannot occur for `array<T>`
/// where `T` is a real scalar. The native backends (`aarch64-backend`/
/// `x86_64-backend`) do **not** get this precise fix: the AOT specialiser
/// collapses `array<T>`'s element type to `any` before native codegen ever
/// sees it, so there is no reliable way to conditionally select the
/// reference-tracing allocator there without risking the same corruption on
/// a genuinely scalar array — they keep calling `@__twig_alloc_bytes`
/// unconditionally, same as before this round, leaving the narrower
/// (dangling-reference, not corruption) bug in place for reference-typed
/// arrays on those two backends until element-type information can be
/// threaded through the specialiser. See
/// `AOT00-T7-array-reference-tracing.md` for the full writeup.
///
/// **Trust boundary (size overflow).** `count` is a *compiler-produced* operand
/// (a constant or a bounded length expression from a frontend), not an
/// end-user-controlled value, so the size `mul`/`add` is left as plain wrapping
/// i64 arithmetic. A hostile *hand-built* IIR could pass `count ≈ 2⁶¹` so
/// `count*elemsize + 8` wraps to a small allocation while the stored `len`
/// stays huge — letting later in-bounds-looking indices overrun the
/// undersized block at runtime. This is the same trust contract the existing
/// `alloc_bytes` lowering already relies on (its `size` is likewise
/// unchecked), and the array path is strictly *safer*: it adds the per-access
/// bounds check `alloc_bytes` lacks. A future hardening could gate the size
/// on `@llvm.umul.with.overflow.i64` and branch to the same trap; unneeded
/// for the trusted-frontend threat model.
fn lower_alloc_array(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "alloc_array", state.fn_name)?.to_string();
    let elem = array_elem_type(&instr.type_hint).ok_or_else(|| IIRLlvmError::InvalidOperand {
        function: state.fn_name.into(),
        detail: format!("alloc_array type_hint must be array<T>, got {:?}", instr.type_hint),
    })?;
    let (_, elem_size) = array_elem_llvm(&elem, state.fn_name)?;
    let alloc_fn =
        if elem_is_gc_reference(&elem) { "__twig_alloc_ref_array_bytes" } else { "__twig_alloc_bytes" };
    let count = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let sz = state.fresh("asz");
    let total = state.fresh("atot");
    let raw = state.fresh("araw");
    let base = state.fresh("abase");
    out.push_str(&format!("  {sz} = mul i64 {count}, {elem_size}\n"));
    out.push_str(&format!("  {total} = add i64 {sz}, 8\n"));
    out.push_str(&format!("  {raw} = call i64 @{alloc_fn}(i64 {total})\n"));
    out.push_str(&format!("  {base} = inttoptr i64 {raw} to ptr\n"));
    out.push_str(&format!("  store i64 {count}, ptr {base}\n"));
    out.push_str(&format!("  %{dest} = getelementptr i8, ptr {base}, i64 8\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Whether an `array<T>` element type `elem` (the *original* IIR type string,
/// before `array_elem_llvm`/`llvm_type_for` collapse it to a plain LLVM
/// type) itself carries a GC reference — a heap handle the collector must
/// trace, not an inline scalar. Mirrors exactly the set `llvm_type_for`
/// collapses to `"i64"` for non-scalar reasons: `"str"`, `"any"`,
/// `"ref<any>"`, `"symbol"`, and any `"ref<Lispy...>"`. Used by
/// `lower_alloc_array` to choose between the reference-tracing
/// `@__twig_alloc_ref_array_bytes` and the plain no-ref `@__twig_alloc_bytes`
/// — see that function's doc comment for why this distinction is required
/// for soundness (not just precision) under the compacting collector.
fn elem_is_gc_reference(elem: &str) -> bool {
    matches!(elem, "str" | "any" | "ref<any>" | "symbol") || elem.starts_with("ref<Lispy")
}

/// Emit the bounds check shared by `array_get`/`array_set`: load the length from
/// the header at `handle − 8`, compare the index unsigned, and branch to a trap
/// block on out-of-range. Leaves the cursor in a fresh "ok" block (still open).
fn emit_bounds_check(
    handle: &str,
    idx: &str,
    state: &mut FnState,
    out: &mut String,
) {
    let hdr = state.fresh("ahdr");
    let len = state.fresh("alen");
    let oob = state.fresh("aoob");
    state.counter += 1;
    let trap = format!("__atrap{}", state.counter);
    state.counter += 1;
    let ok = format!("__aok{}", state.counter);
    out.push_str(&format!("  {hdr} = getelementptr i8, ptr {handle}, i64 -8\n"));
    out.push_str(&format!("  {len} = load i64, ptr {hdr}\n"));
    out.push_str(&format!("  {oob} = icmp uge i64 {idx}, {len}\n"));
    out.push_str(&format!("  br i1 {oob}, label %{trap}, label %{ok}\n"));
    out.push_str(&format!("{trap}:\n"));
    out.push_str("  call void @llvm.trap()\n");
    out.push_str("  unreachable\n");
    out.push_str(&format!("{ok}:\n"));
}

/// Lower `array_get dest <- handle, idx : T` — bounds-checked element load.
fn lower_array_get(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "array_get", state.fn_name)?.to_string();
    let (elem_ty, _) = array_elem_llvm(&instr.type_hint, state.fn_name)?;
    let handle = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let idx = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
    emit_bounds_check(&handle, &idx, state, out);
    let ep = state.fresh("aep");
    out.push_str(&format!("  {ep} = getelementptr {elem_ty}, ptr {handle}, i64 {idx}\n"));
    out.push_str(&format!("  %{dest} = load {elem_ty}, ptr {ep}\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    if elem_ty == "i1" {
        // Boolean loads are already an LLVM `i1`. Keep the parallel boolean
        // environment in sync so a following ALGOL `and`/`or` or branch uses
        // the loaded bit directly instead of attempting `trunc i64 %value`.
        state.env_i1.insert(dest.clone(), format!("%{dest}"));
    }
    Ok(())
}

/// Lower `array_set handle, idx, val : T` (no dest) — bounds-checked element store.
///
/// **AOT00-T8 follow-up:** every store also calls the generational write
/// barrier (`@__twig_gc_write_barrier(i64 parent, i64 child)`), unconditionally
/// — mirrors `lower_field_store`'s identical fix and its full soundness
/// argument (the barrier never dereferences `child`, only inspects `parent`'s
/// generation, so a non-reference element is a harmless over-approximation;
/// this op has no static information distinguishing a reference element array
/// from a scalar one worth special-casing).
///
/// **`parent` must be the array's true GC-payload base, NOT `handle`.**
/// `lower_alloc_array` returns `handle = raw_payload + 8` as the IIR-level
/// array handle — it skips past the array's own 8-byte length-prefix header
/// so every element access indexes cleanly from it (see that function and
/// `emit_bounds_check`, which reads the length back at `handle - 8`). But
/// `write_barrier`'s own contract trusts its `parent` argument unconditionally
/// (it computes `parent - HEADER_SIZE` with no validation that `parent` is
/// actually the address `__twig_alloc_bytes` returned) — `HEADER_SIZE` is 32,
/// not 8, so passing `handle` itself here would read 24 bytes into the
/// object's own payload as if it were the `FlatHeader`, corrupting the
/// remembered set on garbage bits instead of the real generation flag (the
/// same interior-pointer hazard the aarch64/x86_64 siblings' own `array_set`
/// fix independently discovered and fixed for their register-based lowering).
/// `handle - 8` recovers the true base — the identical arithmetic
/// `emit_bounds_check` already performs to read the length header, just
/// ptrtoint'd back to `i64` for the call.
///
/// `child` must be an `i64` for the call regardless of the array's element
/// type: `i64` elements pass through as-is; narrower integers (`i1`/`i8`/
/// `i16`/`i32`) zero-extend; `float`/`double` bitcast to same-width integers
/// (zero-extended to `i64` for `float`) — a bit-reinterpretation, never a
/// numeric conversion, since the barrier only inspects the pattern as a
/// potential heap address and never as a value.
fn lower_array_set(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    if instr.dest.is_some() {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "array_set must not have a dest".into(),
        });
    }
    let (elem_ty, _) = array_elem_llvm(&instr.type_hint, state.fn_name)?;
    let handle = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let idx = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
    let val = resolve_operand(instr.srcs.get(2), &state.env, elem_ty, state.fn_name)?;
    // E4d-BA-arr: a folded `str` literal stored into an `array<str>` element is
    // tracked as its `{i64 len,[N×i8]}` GLOBAL POINTER (`@__twig_str_N`), so
    // storing it directly would emit `store i64 @global` — a `ptr` constant in an
    // i64 slot (invalid IR). The literal's address IS a valid handle, so `ptrtoint`
    // it to i64 first — the exact mirror of the call-arg (line ~3209) and `ret`
    // guards. A runtime str element (branch-selected / read from another array_get)
    // already carries an i64, so the guard is scoped to the `@__twig_str` global.
    let val = if elem_ty == "i64" && val.starts_with("@__twig_str") {
        let h = state.fresh("aeh");
        out.push_str(&format!("  {h} = ptrtoint ptr {val} to i64\n"));
        h
    } else {
        val
    };
    emit_bounds_check(&handle, &idx, state, out);
    let ep = state.fresh("aep");
    out.push_str(&format!("  {ep} = getelementptr {elem_ty}, ptr {handle}, i64 {idx}\n"));
    out.push_str(&format!("  store {elem_ty} {val}, ptr {ep}\n"));
    let barrier_child = match elem_ty {
        "i64" => val,
        "double" => {
            let h = state.fresh("aebc");
            out.push_str(&format!("  {h} = bitcast double {val} to i64\n"));
            h
        }
        "float" => {
            let hb = state.fresh("aebf");
            out.push_str(&format!("  {hb} = bitcast float {val} to i32\n"));
            let hz = state.fresh("aebz");
            out.push_str(&format!("  {hz} = zext i32 {hb} to i64\n"));
            hz
        }
        _ => {
            let h = state.fresh("aebz");
            out.push_str(&format!("  {h} = zext {elem_ty} {val} to i64\n"));
            h
        }
    };
    // `handle` is `raw_payload + 8` (past the array's own length header, see
    // `lower_alloc_array`) — NOT the GC object's true base. Recover the base
    // the identical way `emit_bounds_check`/`lower_array_len` already do
    // (`handle - 8`), then ptrtoint it for the barrier's `i64 parent`. See
    // this function's own doc comment for why passing `handle` itself here
    // would be unsound.
    let base_ptr = state.fresh("awbbase");
    out.push_str(&format!("  {base_ptr} = getelementptr i8, ptr {handle}, i64 -8\n"));
    let parent = state.fresh("awbparent");
    out.push_str(&format!("  {parent} = ptrtoint ptr {base_ptr} to i64\n"));
    out.push_str(&format!(
        "  call void @__twig_gc_write_barrier(i64 {parent}, i64 {barrier_child})\n"
    ));
    Ok(())
}

/// Lower `array_len dest <- handle` — read the `i64` length header at `handle − 8`.
fn lower_array_len(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "array_len", state.fn_name)?.to_string();
    let handle = resolve_operand(instr.srcs.first(), &state.env, "i64", state.fn_name)?;
    let hdr = state.fresh("ahdr");
    out.push_str(&format!("  {hdr} = getelementptr i8, ptr {handle}, i64 -8\n"));
    out.push_str(&format!("  %{dest} = load i64, ptr {hdr}\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

// ---------------------------------------------------------------------------
// Helpers for LLVM03
// ---------------------------------------------------------------------------

fn require_dest<'a>(
    instr: &'a IIRInstr,
    op: &str,
    fn_name: &str,
) -> Result<&'a str, IIRLlvmError> {
    instr.dest.as_deref().ok_or_else(|| IIRLlvmError::InvalidOperand {
        function: fn_name.into(),
        detail: format!("{op} requires a dest"),
    })
}

fn is_float_type(s: &str) -> bool {
    s == "f32" || s == "f64"
}

fn is_unsigned_type(s: &str) -> bool {
    s.starts_with('u')
}

/// Pick the LLVM opcode for a binary arithmetic instruction.
///
/// The result is signedness-aware for `div` and `mod`/`rem` (split into
/// `sdiv`/`udiv` and `srem`/`urem`), and operand-type-aware for floats
/// (use `f*` variants).  `add`/`sub`/`mul` share opcodes between signed
/// and unsigned because in two's-complement they produce the same bits.
fn llvm_arith_op(iir_op: &str, type_hint: &str) -> &'static str {
    let f = is_float_type(type_hint);
    let u = is_unsigned_type(type_hint);
    match iir_op {
        "add" => if f { "fadd" } else { "add" },
        "sub" => if f { "fsub" } else { "sub" },
        "mul" => if f { "fmul" } else { "mul" },
        "div" => {
            if f { "fdiv" } else if u { "udiv" } else { "sdiv" }
        }
        "mod" | "rem" => {
            if f { "frem" } else if u { "urem" } else { "srem" }
        }
        _ => unreachable!("llvm_arith_op called with non-arith op {iir_op}"),
    }
}

/// The bit-mask for a narrow **unsigned** integer width, or `None` if the
/// width is the full machine word (`i64`/`u64`) or a signed/float/ref type.
///
/// LANG-FULL **E2 — register width & wrap**, LLVM column. Every IIR value flows
/// through a 64-bit slot in this backend (see the module header — arithmetic
/// operands are `i64` SSA values, never the narrow type), so a `u8`/`u16`/… op
/// must NOT be typed at its narrow LLVM width: `add i8 %a, %b` over two `i64`
/// SSA values is invalid IR that `clang` rejects. Instead we compute the op at
/// `i64` and AND-mask the result back into the declared width — the exact
/// "compute wide, mask the value" shape the VM, JIT, wasm, JVM, and CLR
/// backends already use (and the LLVM byte-tape `store_byte` already does at the
/// memory boundary; this generalises it to register arithmetic):
///
/// ```llvm
///   %nwN = add i64 %a, %b        ; 200 + 100 = 300  (wide)
///   %dst = and i64 %nwN, 255     ; 300 & 0xFF = 44  ✓ wrapped to u8
/// ```
///
/// | type_hint | mask         | example                       |
/// |-----------|--------------|-------------------------------|
/// | `u4`      | `0xF`        | `15u4 + 1u4` → `0`            |
/// | `u8`      | `0xFF`       | `200u8 + 100u8` → `44`        |
/// | `u16`     | `0xFFFF`     | `~0u16` → `65535`            |
/// | `u32`     | `0xFFFFFFFF` | wraps mod-2³²                 |
/// | `u64`,`i*`,`f*` | —      | full word / signed / float: unchanged |
///
/// Signed narrow widths (`i8`/`i16`/`i32`) are intentionally left alone — E2
/// models unsigned wrap; a signed wrap needs `trunc`+`sext`, out of scope here.
fn narrow_unsigned_width_mask(type_hint: &str) -> Option<i64> {
    match type_hint {
        "u4" => Some(0xF),
        "u8" => Some(0xFF),
        "u16" => Some(0xFFFF),
        "u32" => Some(0xFFFF_FFFF),
        _ => None,
    }
}

/// Emit a narrow-unsigned binary op as an `i64` computation followed by an
/// `and i64 %tmp, <mask>` that wraps the result into its declared width, then
/// bind `dest` to the masked value. Shared by [`lower_arith`] and
/// [`lower_bitwise`]; see [`narrow_unsigned_width_mask`] for the rationale.
fn emit_narrow_wrapped(
    llvm_op: &str,
    a: &str,
    b: &str,
    dest: &str,
    mask: i64,
    state: &mut FnState,
    out: &mut String,
) {
    let tmp = state.fresh("nw");
    out.push_str(&format!("  {tmp} = {llvm_op} i64 {a}, {b}\n"));
    out.push_str(&format!("  %{dest} = and i64 {tmp}, {mask}\n"));
    state.env.insert(dest.to_string(), format!("%{dest}"));
}

fn fold_i64_arith(iir_op: &str, a: &str, b: &str) -> Option<i64> {
    let a = a.parse::<i64>().ok()?;
    let b = b.parse::<i64>().ok()?;
    match iir_op {
        "add" => a.checked_add(b),
        "sub" => a.checked_sub(b),
        "mul" => a.checked_mul(b),
        "div" if b != 0 => a.checked_div(b),
        "mod" | "rem" if b != 0 => a.checked_rem(b),
        _ => None,
    }
}

fn lower_arith(
    iir_op: &str,
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, iir_op, state.fn_name)?.to_string();
    let ty = llvm_type_for(&instr.type_hint, state.fn_name)?;
    let a = resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, state.fn_name)?;
    let b = resolve_operand(instr.srcs.get(1), &state.env, &instr.type_hint, state.fn_name)?;
    let llvm_op = llvm_arith_op(iir_op, &instr.type_hint);
    if instr.type_hint == "i64" {
        if let Some(value) = fold_i64_arith(iir_op, &a, &b) {
            state.env.insert(dest, value.to_string());
            return Ok(());
        }
    }
    // E2: a narrow unsigned op (u4/u8/u16/u32) flows through i64 slots, so
    // compute at i64 then mask the result into its width (200u8+100u8=44).
    if let Some(mask) = narrow_unsigned_width_mask(&instr.type_hint) {
        emit_narrow_wrapped(llvm_op, &a, &b, &dest, mask, state, out);
        return Ok(());
    }
    out.push_str(&format!("  %{dest} = {llvm_op} {ty} {a}, {b}\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Pick the LLVM `icmp`/`fcmp` predicate for a comparison.
///
/// Equality predicates (`eq`/`ne`) are signedness-agnostic for integers.
/// Inequality predicates split by signedness (`slt`/`ult` etc.).  Float
/// comparisons use `o<pred>` (ordered) — meaning NaN compares false — to
/// match the most common language-level expectation.
fn llvm_cmp_predicate(bare_op: &str, type_hint: &str) -> Result<&'static str, IIRLlvmError> {
    let f = is_float_type(type_hint);
    let u = is_unsigned_type(type_hint);
    Ok(match bare_op {
        "eq" => if f { "oeq" } else { "eq" },
        "ne" => if f { "one" } else { "ne" },
        "lt" => if f { "olt" } else if u { "ult" } else { "slt" },
        "le" => if f { "ole" } else if u { "ule" } else { "sle" },
        "gt" => if f { "ogt" } else if u { "ugt" } else { "sgt" },
        "ge" => if f { "oge" } else if u { "uge" } else { "sge" },
        _ => unreachable!("llvm_cmp_predicate called with non-cmp op {bare_op}"),
    })
}

fn lower_cmp(
    bare_op: &str,
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, bare_op, state.fn_name)?.to_string();
    // A comparison's type_hint is normally its **operand** type (`i64`/`f64`/…),
    // and LLVM types the `icmp`/`fcmp` by it. But `lower_dynamic_arith` tags a
    // dynamic `DynValue` comparison result `"bool"` even though its operands are
    // the unboxed `i64`s — so a `"bool"` hint normally means "compare two `i64`s,
    // yielding an i1", not "compare two i1s". Without this, LLVM emitted
    // `icmp i1 %x` on a 64-bit `%x` (`'%x' defined with type 'i64' but expected
    // 'i1'`), blocking dynamic comparisons — E6d-6 match/union tag tests and the
    // E6d-7 closure dispatcher — on the LLVM column. (Numeric/E3 comparisons
    // carry the real operand type; the `"i1"` hint is a distinct, legitimate
    // "produce an i1, skip the zext" request — both are left untouched.)
    let has_i1_source = instr.srcs.iter().any(|operand| match operand {
        Operand::Var(name) => state.env_i1.contains_key(name),
        _ => false,
    });
    let cmp_hint: &str = match instr.type_hint.as_str() {
        // ALGOL boolean-array loads are real i1 values. Preserve that width
        // through direct equality and `not` (which uses an i64 hint for scalar
        // slot compatibility), rather than comparing an i1 register as i64.
        "bool" if has_i1_source => "i1",
        "bool" => "i64",
        "i64" if has_i1_source => "i1",
        other => other,
    };
    let operand_ty = llvm_type_for(cmp_hint, state.fn_name)?;
    let a = resolve_operand(instr.srcs.first(), &state.env, cmp_hint, state.fn_name)?;
    let b = resolve_operand(instr.srcs.get(1), &state.env, cmp_hint, state.fn_name)?;
    let pred = llvm_cmp_predicate(bare_op, cmp_hint)?;
    let icmp_or_fcmp = if is_float_type(cmp_hint) { "fcmp" } else { "icmp" };

    // i1 form: always synthesized.  Lives in env_i1 for downstream jmp_if_*.
    let i1_name = format!("%{dest}.i1");
    out.push_str(&format!(
        "  {i1_name} = {icmp_or_fcmp} {pred} {operand_ty} {a}, {b}\n"
    ));
    state.env_i1.insert(dest.clone(), i1_name.clone());

    // If the operand type maps to i1 (`i1` or `bool`), use the i1 form
    // directly. Otherwise zext to a wider integer so the boolean result can be
    // consumed as a value. A comparison ALWAYS yields a boolean — never a
    // float — so a *float* comparison (`operand_ty == "double"`) must still
    // zext to an integer (`i64`), not to `double` (`zext i1 to double` is
    // invalid IR clang rejects). Integer comparisons keep zext'ing to their
    // own operand width.
    if operand_ty == "i1" {
        state.env.insert(dest.clone(), i1_name.clone());
    } else {
        let result_ty = if is_float_type(&instr.type_hint) { "i64" } else { operand_ty };
        out.push_str(&format!(
            "  %{dest} = zext i1 {i1_name} to {result_ty}\n"
        ));
        state.env.insert(dest.clone(), format!("%{dest}"));
    }
    Ok(())
}

fn lower_bitwise(
    iir_op: &str,
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    if is_float_type(&instr.type_hint) {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!("{iir_op} does not support floating-point operands"),
        });
    }
    let dest = require_dest(instr, iir_op, state.fn_name)?.to_string();
    let ty = llvm_type_for(&instr.type_hint, state.fn_name)?;

    // E2: a narrow unsigned bitwise op (u4/u8/u16/u32) flows through i64 slots —
    // compute at i64 and mask the result into its width (matches lower_arith and
    // the register backends). `and`/`or`/`xor` of in-range operands is unchanged
    // by the mask; the mask matters once `not`/`shl` widen the result.
    // Note: narrow_unsigned_width_mask("bool") is None, so bool ops skip this path.
    if let Some(mask) = narrow_unsigned_width_mask(&instr.type_hint) {
        let a = resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, state.fn_name)?;
        let b = resolve_operand(instr.srcs.get(1), &state.env, &instr.type_hint, state.fn_name)?;
        emit_narrow_wrapped(iir_op, &a, &b, &dest, mask, state, out);
        return Ok(());
    }

    // When the target type is i1 (`bool` or `i1` type_hint), comparison results
    // are stored in `env` as zext'd i64 values — using them directly in `and i1`
    // would be a type error.  Prefer the i1 forms from `env_i1` (set by
    // `lower_cmp`), with a trunc fallback for other i64 sources.  Mirrors the
    // operand-lifting logic in `lower_jmp_if`.
    let (a, b) = if ty == "i1" {
        let lift_a = match instr.srcs.first() {
            Some(Operand::Var(name)) => {
                if let Some(i1) = state.env_i1.get(name).cloned() {
                    i1
                } else {
                    let wide = state.env.get(name).cloned().ok_or_else(|| {
                        IIRLlvmError::UndefinedVariable {
                            function: state.fn_name.into(),
                            name: name.clone(),
                        }
                    })?;
                    let t = state.fresh("tobool");
                    out.push_str(&format!("  {t} = trunc i64 {wide} to i1\n"));
                    t
                }
            }
            other => render_literal(other, "bool", state.fn_name)?,
        };
        let lift_b = match instr.srcs.get(1) {
            Some(Operand::Var(name)) => {
                if let Some(i1) = state.env_i1.get(name).cloned() {
                    i1
                } else {
                    let wide = state.env.get(name).cloned().ok_or_else(|| {
                        IIRLlvmError::UndefinedVariable {
                            function: state.fn_name.into(),
                            name: name.clone(),
                        }
                    })?;
                    let t = state.fresh("tobool");
                    out.push_str(&format!("  {t} = trunc i64 {wide} to i1\n"));
                    t
                }
            }
            other => render_literal(other, "bool", state.fn_name)?,
        };
        (lift_a, lift_b)
    } else {
        (
            resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, state.fn_name)?,
            resolve_operand(instr.srcs.get(1), &state.env, &instr.type_hint, state.fn_name)?,
        )
    };

    out.push_str(&format!("  %{dest} = {iir_op} {ty} {a}, {b}\n"));
    let value = format!("%{dest}");
    state.env.insert(dest.clone(), value.clone());
    if ty == "i1" {
        state.env_i1.insert(dest, value);
    }
    Ok(())
}

/// Lower a logical shift (`shl dest, a, n` / `shr dest, a, n`).
///
/// **The rule (NIB00 N4).** Shifts are logical (zero-fill), never arithmetic.
/// For a type of width `N` bits and modulus `M = 2^N`:
///
/// ```text
///   a << n  =  (a * 2^n) mod M     when n < N,   0 when n >= N
///   a >> n  =  floor(a / 2^n)      when n < N,   0 when n >= N
/// ```
///
/// A count of `N` or more gives 0. It is *not* an error and *not* a wrap of the
/// count: `1 << 8` as `u8` is 0, not `1 << 0`. A count is never reduced modulo `N`.
///
/// **Why it needs more than one LLVM instruction.** LLVM's own `shl`/`lshr` return
/// *poison* when the count is at least the operand width, and the values here live
/// in `i64` slots anyway (see [`narrow_unsigned_width_mask`]), so a bare `shl i64`
/// would happily shift a `u8` by 8 (the mask would hide the left-shift bits, but
/// `x >> 8` would not be 0 unless the operand is already masked). The count is
/// therefore range-checked explicitly:
///
/// ```text
///   %ge  = icmp uge i64 n, N          ; is the count out of range? (unsigned, so
///                                     ;   a stray negative count is "huge", not <0)
///   %c   = select %ge, 0, n           ; a safe count, so the shift is never poison
///   %t   = shl|lshr i64 a, %c
///   %m   = and i64 %t, mask           ; wrap into the declared width (shl overflow)
///   %dst = select %ge, 0, %m          ; the N4 rule itself
/// ```
///
/// Worked examples: `u8: 255 << 4` -> `4080 & 255 = 240`; `u4: 9 << 1` -> `18 & 15 = 2`;
/// `u8: 0xF0 >> 4 = 15`; `u4: x << 4`, `u8: x << 8`, `u8: x >> 200` -> 0.
///
/// Supported widths are the **unsigned** types only: `u4`/`u8`/`u16`/`u32` (masked to
/// their width) and `u64` (N = 64, no mask). NIB00 N4 defines shifts for unsigned
/// widths and nothing else, and the backends disagree about signed shifts (WASM uses
/// the arithmetic `shr_s` for a signed hint; the JVM's `LSHR`/`ISHR` are arithmetic
/// and reduce the count modulo the width), so `i64` and every other hint are
/// refused rather than guessed.
fn lower_shift(
    iir_op: &str,
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, iir_op, state.fn_name)?.to_string();
    let (width, mask) = match instr.type_hint.as_str() {
        "u4" => (4, Some(0xF_i64)),
        "u8" => (8, Some(0xFF)),
        "u16" => (16, Some(0xFFFF)),
        "u32" => (32, Some(0xFFFF_FFFF)),
        "u64" => (64, None),
        other => {
            return Err(IIRLlvmError::InvalidOperand {
                function: state.fn_name.into(),
                detail: format!(
                    "{iir_op} on type {other:?} is not supported: signed shift semantics \
                     differ across backends and are not defined by NIB00 N4 \
                     (only u4, u8, u16, u32 and u64 shift)"
                ),
            })
        }
    };
    let a = resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, state.fn_name)?;
    let n = resolve_operand(instr.srcs.get(1), &state.env, &instr.type_hint, state.fn_name)?;
    let llvm_op = if iir_op == "shl" { "shl" } else { "lshr" };

    let ge = state.fresh("shge");
    let count = state.fresh("shc");
    let raw = state.fresh("shr");
    out.push_str(&format!("  {ge} = icmp uge i64 {n}, {width}\n"));
    out.push_str(&format!("  {count} = select i1 {ge}, i64 0, i64 {n}\n"));
    out.push_str(&format!("  {raw} = {llvm_op} i64 {a}, {count}\n"));
    let masked = if let Some(mask) = mask {
        let m = state.fresh("shm");
        out.push_str(&format!("  {m} = and i64 {raw}, {mask}\n"));
        m
    } else {
        raw
    };
    out.push_str(&format!("  %{dest} = select i1 {ge}, i64 0, i64 {masked}\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower a bitwise NOT (`not dest, src`).
///
/// LLVM has no `not` instruction — bitwise complement is `xor x, -1` (every bit
/// flipped). For a narrow unsigned width (`u4`/`u8`/`u16`/`u32`) we reuse the E2
/// "compute wide, mask the value" path: `xor i64 src, -1` then `and i64 …, <mask>`,
/// so `~0u8` is `255` (`-1 & 0xFF`), not the i64 all-ones. Unlocks Nib N3-`~` and
/// Oct O2-`~` (whose `compile_unary` lowers `~` to this op).
fn lower_not(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "not", state.fn_name)?.to_string();
    let a = resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, state.fn_name)?;
    if let Some(mask) = narrow_unsigned_width_mask(&instr.type_hint) {
        // `xor i64 a, -1` then mask to width — reuses the E2 binary helper with
        // `-1` as the second operand.
        emit_narrow_wrapped("xor", &a, "-1", &dest, mask, state, out);
        return Ok(());
    }
    let ty = llvm_type_for(&instr.type_hint, state.fn_name)?;
    out.push_str(&format!("  %{dest} = xor {ty} {a}, -1\n"));
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

/// Lower `neg dest <- src` — unary arithmetic negation.
///
/// LLVM IR uses `fneg` for floating-point and `sub 0, x` for integers.
/// The `sub 0, x` form is idiomatic and matches every existing backend's
/// negation pattern (WASM `f64.neg`, native `fneg`/`neg r`).
fn lower_neg(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let dest = require_dest(instr, "neg", state.fn_name)?.to_string();
    let ty = llvm_type_for(&instr.type_hint, state.fn_name)?;
    let a = resolve_operand(instr.srcs.first(), &state.env, &instr.type_hint, state.fn_name)?;
    if is_float_type(&instr.type_hint) {
        out.push_str(&format!("  %{dest} = fneg {ty} {a}\n"));
    } else {
        out.push_str(&format!("  %{dest} = sub {ty} 0, {a}\n"));
    }
    state.env.insert(dest.clone(), format!("%{dest}"));
    Ok(())
}

fn lower_jmp_if(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
    true_first: bool,
) -> Result<(), IIRLlvmError> {
    // Operand layout: srcs = [Var(cond), Var(target_label)].
    let cond_name = match instr.srcs.first() {
        Some(Operand::Var(s)) => s.clone(),
        _ => return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "jmp_if_* requires srcs[0] = Operand::Var(cond)".into(),
        }),
    };
    let target = match instr.srcs.get(1) {
        Some(Operand::Var(s)) => s.clone(),
        _ => return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "jmp_if_* requires srcs[1] = Operand::Var(target_label)".into(),
        }),
    };

    // Prefer the i1 form when the cond was produced by a comparison; else
    // truncate the env operand back to i1.  type_hint on jmp_if_* carries
    // the cond's type (typically same as the producing cmp).
    let cond_i1 = if let Some(i1) = state.env_i1.get(&cond_name).cloned() {
        i1
    } else {
        let cond_op = state.env.get(&cond_name).cloned().ok_or_else(|| {
            IIRLlvmError::UndefinedVariable {
                function: state.fn_name.into(),
                name: cond_name.clone(),
            }
        })?;
        // Truncate to i1 unless the condition is already a boolean/i1 value.
        // Need to know the cond's current type for the trunc — use the
        // instr's type_hint as the operand type.
        let cond_ty = llvm_type_for(&instr.type_hint, state.fn_name)?;
        if cond_ty == "i1" {
            cond_op
        } else if cond_ty == "void" {
            // McCarthy W12b-3: a `COND` whose clause test is a tagged-word lisp
            // predicate carries NO operand type on `jmp_if_*` (type_hint "void");
            // the condition is the `i64` 0/1 from Lisp truthiness (inline since LANG83 PR7f-2). Compare it
            // against zero to get the `i1` — `trunc void …` would be invalid.
            let i1 = state.fresh("tobool");
            out.push_str(&format!("  {i1} = icmp ne i64 {cond_op}, 0\n"));
            i1
        } else {
            let i1 = state.fresh("trunc");
            out.push_str(&format!("  {i1} = trunc {cond_ty} {cond_op} to i1\n"));
            i1
        }
    };

    let fallthrough = format!("__fall{}", {
        state.counter += 1;
        state.counter
    });
    let (t_label, f_label) = if true_first {
        (target.clone(), fallthrough.clone())
    } else {
        (fallthrough.clone(), target.clone())
    };
    out.push_str(&format!(
        "  br i1 {cond_i1}, label %{t_label}, label %{f_label}\n"
    ));
    out.push_str(&format!("{fallthrough}:\n"));
    // The conditional branch terminated the prior block; we are now in the
    // freshly-opened fallthrough block (needs its own terminator later).
    state.block_open = true;
    Ok(())
}

/// Resolve an `Operand` to its LLVM textual form using `env` for variables
/// or rendering literals directly.
fn resolve_operand(
    op: Option<&Operand>,
    env: &HashMap<String, String>,
    type_hint: &str,
    fn_name: &str,
) -> Result<String, IIRLlvmError> {
    match op {
        Some(Operand::Var(name)) => env.get(name).cloned().ok_or_else(|| {
            IIRLlvmError::UndefinedVariable {
                function: fn_name.into(),
                name: name.clone(),
            }
        }),
        Some(other) => render_literal(Some(other), type_hint, fn_name),
        None => Err(IIRLlvmError::InvalidOperand {
            function: fn_name.into(),
            detail: "operand missing".into(),
        }),
    }
}

/// Render an `Operand` literal as LLVM textual form.
///
/// For floats we use `{:e}`-style formatting so the output is unambiguous
/// (LLVM parses `1.500000e+00` as a `double`/`float` literal directly).
/// Integers are decimal; bools are `0`/`1` in their declared int type.
fn render_literal(
    op: Option<&Operand>,
    type_hint: &str,
    fn_name: &str,
) -> Result<String, IIRLlvmError> {
    match op {
        Some(Operand::Int(n)) => Ok(n.to_string()),
        Some(Operand::Float(v)) => {
            // Render an `f64` as LLVM's **hexadecimal** double literal — `0x`
            // followed by the 16 hex digits of the IEEE-754 bit pattern.
            //
            // This is exact (no rounding — a `real` constant round-trips
            // bit-for-bit) *and* always parses. The previous `{:e}` form was
            // neither: Rust's scientific notation emits `2e0` / `0e0` for round
            // numbers (no decimal point), and LLVM's assembler rejects a
            // floating literal without a `.` — `store double 0e0` fails with
            // "integer constant must have integer type". The hex form sidesteps
            // decimal-point and precision pitfalls entirely. (Every float the
            // frontends emit is an `f64`/`double`; `llvm_type_for` maps the
            // matching `f64` type_hint to `double`, so the literal's type
            // agrees with its use site.)
            Ok(format!("0x{:016X}", v.to_bits()))
        }
        Some(Operand::Bool(b)) => Ok(if *b { "1".into() } else { "0".into() }),
        Some(Operand::Var(name)) => {
            // A literal slot containing a `Var` is invalid — that means the
            // caller asked us to render `%foo` as a constant, which is a
            // type error in IIR.
            Err(IIRLlvmError::InvalidOperand {
                function: fn_name.into(),
                detail: format!("expected literal, got Var({name:?})"),
            })
        }
        // Any other Operand variant (e.g. Str) is not yet supported by the
        // LLVM backend.  Strings would need a global constant + GEP dance
        // that's out of scope for v0.2.0.
        Some(other) => Err(IIRLlvmError::InvalidOperand {
            function: fn_name.into(),
            detail: format!("unsupported operand variant: {other:?}"),
        }),
        None => Err(IIRLlvmError::InvalidOperand {
            function: fn_name.into(),
            detail: format!("missing literal for type {type_hint}"),
        }),
    }
}

// ---------------------------------------------------------------------------
// LLVM04 — call / call_builtin
// ---------------------------------------------------------------------------

/// Lower an IIR `call` of a user-defined function.
///
/// Layout: `srcs = [Var(callee), Var(arg1), Var(arg2), ...]` and `dest =
/// Some(name)` for non-void return, `None` for void.  The IIR `type_hint`
/// is the callee's return type.
///
/// Output:
///
/// ```llvm
/// %dest = call <ret_ty> @<callee>(<arg_ty> <arg>, ...)   ; non-void
///         call void     @<callee>(<arg_ty> <arg>, ...)   ; void
/// ```
fn lower_call(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    // srcs[0] is the callee name.
    let callee = match instr.srcs.first() {
        Some(Operand::Var(s)) => s.clone(),
        _ => return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "call requires srcs[0] = Operand::Var(callee_name)".into(),
        }),
    };
    let sig = state.callee_sigs.get(&callee).ok_or_else(|| {
        IIRLlvmError::UndefinedVariable {
            function: state.fn_name.into(),
            name: format!("callee {callee:?} not in module"),
        }
    })?;

    // Validate arg count matches signature so we fail fast rather than
    // emitting malformed LLVM that `opt` would reject later.
    let arg_srcs = &instr.srcs[1..];
    if arg_srcs.len() != sig.param_types.len() {
        return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: format!(
                "call to {callee:?}: arg-count mismatch (got {}, want {})",
                arg_srcs.len(),
                sig.param_types.len()
            ),
        });
    }

    // Resolve each operand and pair it with its declared param type.
    let mut arg_parts = Vec::with_capacity(arg_srcs.len());
    for (src, pty) in arg_srcs.iter().zip(sig.param_types.iter()) {
        let mut op = match src {
            Operand::Var(name) => state.env.get(name).cloned().ok_or_else(|| {
                IIRLlvmError::UndefinedVariable {
                    function: state.fn_name.into(),
                    name: name.clone(),
                }
            })?,
            other => render_literal(Some(other), pty, state.fn_name)?,
        };
        // A `bool` parameter is an LLVM `i1`; the argument may be an `i64` 0/1
        // (a comparison result at word width), so pass the i1 form.
        if *pty == "i1" {
            if let Operand::Var(name) = src {
                op = bool_operand_as_i1(name, state, out)?;
            }
        }
        // E4-dyn: a `str` argument is passed as an i64 handle. A single-assignment
        // string literal is tracked as its `{i64 len,[N×i8]}` GLOBAL POINTER
        // (`@__twig_str_N`), so passing it directly would emit `call ...(i64
        // @global)` — a type error (a `ptr` constant in an `i64` slot). The literal's
        // address IS a valid handle, so `ptrtoint` it to i64 first — the exact mirror
        // of the `ret` path. The callee reads the length header via `inttoptr`+`load`.
        // (Branch-selected / call-result / param strings already carry an i64.)
        // Guard on the param slot being `i64`: a `@__twig_str` global only ever fills
        // an i64 (str-handle) slot today, but requiring it keeps the `ptrtoint … to
        // i64` correct if some future param type ever lowers to `ptr` instead.
        if *pty == "i64" && op.starts_with("@__twig_str") {
            let h = state.fresh("argh");
            out.push_str(&format!("  {h} = ptrtoint ptr {op} to i64\n"));
            op = h;
        }
        // The null handle: what a `str` whose producer always traps is bound
        // to. It is spelled `null` for a `ptr`, and is 0 in an `i64` slot.
        if *pty == "i64" && op == "null" {
            op = "0".to_string();
        }
        arg_parts.push(format!("{pty} {op}"));
    }
    let args_joined = arg_parts.join(", ");

    let ret_ty = sig.return_type;
    let callee_ref = sig.symbol.clone();
    if let Some(dest) = &instr.dest {
        out.push_str(&format!(
            "  %{dest} = call {ret_ty} @{callee_ref}({args_joined})\n"
        ));
        let value = format!("%{dest}");
        state.env.insert(dest.clone(), value.clone());
        // A user-defined boolean procedure returns an LLVM `i1`, just like a
        // boolean array read or comparison result. Keep the sidecar in sync so
        // a following `not`/`and`/branch consumes that bit directly rather
        // than trying to truncate it as an `i64` value.
        if ret_ty == "i1" {
            state.env_i1.insert(dest.clone(), value);
        }
    } else {
        // Void return — no dest binding.  Per LLVM IR, a void `call` must
        // not be on the LHS of an assignment.
        out.push_str(&format!("  call {ret_ty} @{callee_ref}({args_joined})\n"));
    }
    Ok(())
}

/// Lower an IIR `call_builtin "<name>"(...)` to an extern call.
///
/// Today only `print_i64` is supported (the LLVM counterpart to wasm's
/// `env.__print_i64`, JVM's `env/BasicRuntime.println(J)V`, and CLR's
/// `env.BasicRuntime::PrintI64(int64)`).  Layout:
///
/// ```text
/// srcs = [Var("print_i64"), Var(val: i64)]
/// dest = None
/// ```
///
/// emits:
///
/// ```llvm
/// call void @__print_i64(i64 <val>)
/// ```
///
/// The matching `declare void @__print_i64(i64)` is emitted at the module
/// top by `lower_iir_to_llvm` if any function uses the builtin.
fn lower_call_builtin(
    instr: &IIRInstr,
    state: &mut FnState,
    out: &mut String,
) -> Result<(), IIRLlvmError> {
    let name = match instr.srcs.first() {
        Some(Operand::Var(s)) => s.clone(),
        _ => return Err(IIRLlvmError::InvalidOperand {
            function: state.fn_name.into(),
            detail: "call_builtin requires srcs[0] = Operand::Var(builtin_name)".into(),
        }),
    };
    // McCarthy W12b: a tagged-word lisp builtin lowers to a `call` into the C
    // runtime. Every arg + the result is an `i64` (tagged word); the dest gets a
    // fresh SSA name registered in the env so later instructions can use it.
    if let Some((_iir_name, symbol, arity)) = dyn_builtin(&name) {
        let dest = require_dest(instr, &name, state.fn_name)?.to_string();
        let mut args = Vec::with_capacity(*arity);
        for k in 0..*arity {
            // srcs[0] is the builtin name; the operands start at srcs[1].
            let a = resolve_operand(instr.srcs.get(1 + k), &state.env, "i64", state.fn_name)?;
            args.push(format!("i64 {a}"));
        }
        out.push_str(&format!("  %{dest} = call i64 @{symbol}({})\n", args.join(", ")));
        state.env.insert(dest.clone(), format!("%{dest}"));
        return Ok(());
    }
    if !SUPPORTED_BUILTINS.contains(&name.as_str()) {
        return Err(IIRLlvmError::UnsupportedOp {
            function: state.fn_name.into(),
            op: format!("call_builtin {name:?}: not in LLVM backend whitelist"),
        });
    }
    match name.as_str() {
        // ── write_i64(v) — LANG83 PR1b: decimal, no newline ──────────────
        "write_i64" => {
            let val = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
            out.push_str(&format!("  call void @__iir_write_i64(i64 {val})\n"));
            Ok(())
        }
        "print_i64" => {
            let val = match instr.srcs.get(1) {
                Some(Operand::Var(s)) => state.env.get(s).cloned().ok_or_else(|| {
                    IIRLlvmError::UndefinedVariable {
                        function: state.fn_name.into(),
                        name: s.clone(),
                    }
                })?,
                Some(other) => render_literal(Some(other), "i64", state.fn_name)?,
                None => return Err(IIRLlvmError::InvalidOperand {
                    function: state.fn_name.into(),
                    detail: "call_builtin \"print_i64\" requires srcs[1] = Operand::Var(val:i64)".into(),
                }),
            };
            out.push_str(&format!("  call void @__print_i64(i64 {val})\n"));
            Ok(())
        }
        // ── putchar(v) — Brainfuck `.` (LLVM05) ─────────────────────────
        //
        // BF's value register is i64; libc `putchar` takes an `int` (i32), so
        // truncate to the low 32 bits (the cell already lives in the low 8).
        // The returned int is discarded.
        //
        //   srcs = [Var("putchar"), Var(v: i64)]  →  call i32 @putchar(i32 %t)
        "putchar" => {
            let val = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
            let t = state.fresh("pc");
            out.push_str(&format!("  {t} = trunc i64 {val} to i32\n"));
            out.push_str(&format!("  call i32 @putchar(i32 {t})\n"));
            Ok(())
        }
        // ── getchar() -> v — Brainfuck `,` (LLVM05) ─────────────────────
        //
        // libc `getchar` returns an `int` (the byte, or -1 at EOF). We
        // sign-extend to the i64 cell register; a subsequent `store_byte`
        // truncates to the 8-bit cell, so EOF (-1) lands as 0xFF — the
        // conventional Brainfuck "leave 255 on EOF" behaviour.
        //
        //   srcs = [Var("getchar")], dest = v  →  %g = call i32 @getchar()
        "getchar" => {
            let dest = require_dest(instr, "getchar", state.fn_name)?.to_string();
            let g = state.fresh("gc");
            out.push_str(&format!("  {g} = call i32 @getchar()\n"));
            out.push_str(&format!("  %{dest} = sext i32 {g} to i64\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        // ── input_i64() -> v — BASIC `INPUT X` (BA-INPUT) ───────────────
        //
        // `@__twig_input_i64()` (in `twig_runtime.c`) reads one line from
        // stdin and parses it as `int64_t`; returns 0 on EOF / parse
        // failure (V1 permissive contract). The result goes straight into
        // the dest register — no conversion needed since the return type
        // is already i64.
        //
        //   srcs = [Var("input_i64")], dest = v  →  %v = call i64 @__twig_input_i64()
        // FLOW-MATIC asks about EOF without consuming the next field.
        "input_more" => {
            let dest = require_dest(instr, "input_more", state.fn_name)?.to_string();
            out.push_str(&format!("  %{dest} = call i64 @__twig_input_more()\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        "input_i64" => {
            let dest = require_dest(instr, "input_i64", state.fn_name)?.to_string();
            out.push_str(&format!("  %{dest} = call i64 @__twig_input_i64()\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        // ── input_str() -> v — BASIC string `INPUT A$` (E4-dyn) ─────────
        //
        // `@__twig_input_str()` (in `twig_runtime.c`) reads one line and returns
        // an i64 **handle** — the base address of a `[i64 len][bytes]` heap
        // block, the same runtime-string repr `print_str` reads the length from
        // at run time. The handle goes straight into the dest register (no
        // conversion — a str value is carried as its i64 handle on this backend,
        // exactly like the E4-dyn branch-selected / call-result strings). A
        // later `mov`/`print_str` consuming this dest has no compile-time length
        // metadata, so it takes the runtime header-read path (E4d-2b).
        //
        //   srcs = [Var("input_str")], dest = v  →  %v = call i64 @__twig_input_str()
        "input_str" => {
            let dest = require_dest(instr, "input_str", state.fn_name)?.to_string();
            out.push_str(&format!("  %{dest} = call i64 @__twig_input_str()\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        // ── gc_live_bytes() -> v — diagnostic builtin (Twig GC completion) ──
        //
        // `@__twig_gc_live_bytes()` (`gc-core-capi`'s `twig_compat`, already
        // linked for `@__twig_gc_alloc`) returns `FlatHeap::live_bytes` as a
        // plain i64 — straight into the dest register, no conversion needed.
        //
        //   srcs = [Var("gc_live_bytes")], dest = v  →  %v = call i64 @__twig_gc_live_bytes()
        "gc_live_bytes" => {
            let dest = require_dest(instr, "gc_live_bytes", state.fn_name)?.to_string();
            out.push_str(&format!("  %{dest} = call i64 @__twig_gc_live_bytes()\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        // ── gc_set_auto_minor(on) — test-only seam (AOT00-T8), no dest ──────
        //
        //   srcs = [Var("gc_set_auto_minor"), <on:i64>]
        //     → call void @__twig_gc_set_auto_minor(i64 <on>)
        "gc_set_auto_minor" => {
            let on = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
            out.push_str(&format!("  call void @__twig_gc_set_auto_minor(i64 {on})\n"));
            Ok(())
        }
        // ── gc_collect_minor_precise() -> v — test-only seam (AOT00-T8) ─────
        //
        //   srcs = [Var("gc_collect_minor_precise")], dest = v
        //     → %v = call i64 @__twig_gc_collect_minor_precise()
        "gc_collect_minor_precise" => {
            let dest = require_dest(instr, "gc_collect_minor_precise", state.fn_name)?.to_string();
            out.push_str(&format!("  %{dest} = call i64 @__twig_gc_collect_minor_precise()\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        // ── gc_kind_of(ptr) -> v — test-only seam (AOT00-T8) ────────────────
        //
        //   srcs = [Var("gc_kind_of"), <ptr:i64>], dest = v
        //     → %v = call i64 @__twig_gc_kind_of(i64 <ptr>)
        "gc_kind_of" => {
            let dest = require_dest(instr, "gc_kind_of", state.fn_name)?.to_string();
            let ptr = resolve_operand(instr.srcs.get(1), &state.env, "i64", state.fn_name)?;
            out.push_str(&format!("  %{dest} = call i64 @__twig_gc_kind_of(i64 {ptr})\n"));
            state.env.insert(dest.clone(), format!("%{dest}"));
            Ok(())
        }
        _ => unreachable!("SUPPORTED_BUILTINS guard above prevents this"),
    }
}
