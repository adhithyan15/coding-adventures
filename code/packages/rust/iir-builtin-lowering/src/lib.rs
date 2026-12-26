//! # iir-builtin-lowering — Phase 1 numeric builtin lowering pass.
//!
//! This crate implements the first phase of the LANG31 lowering pipeline.
//! It transforms `call_builtin` instructions for arithmetic and comparison
//! operations into the typed IIR opcodes that the `iir-to-*` backends
//! (`iir-to-beam`, `iir-to-wasm`, `iir-to-jvm-class-file`, `iir-to-cil-bytecode`)
//! can directly lower to target bytecode.
//!
//! ## Pipeline position
//!
//! ```text
//! twig-ir-compiler  →  iir-type-checker  →  iir-builtin-lowering  →  iir-to-<target>
//! ```
//!
//! **This pass MUST run after `iir-type-checker`.**  The type checker promotes
//! `"any"` type hints to concrete types (e.g. `"i64"`, `"bool"`).  The backends
//! need concrete types on arithmetic instructions.  If this pass runs before the
//! type checker, it would produce `add`, `sub`, etc. instructions with `"any"`
//! type hints — which the backends reject.
//!
//! ## What this pass does (Phase 1)
//!
//! For each `call_builtin` instruction whose builtin name appears in the numeric
//! lowering table, the instruction is rewritten in place:
//!
//! ```text
//! BEFORE:  %r0 = call_builtin("+", %a, %b) : i64
//! AFTER:   %r0 = add(%a, %b) : i64
//! ```
//!
//! The `type_hint`, `dest`, and all profiling fields (`observed_slot`,
//! `observed_type`, `observation_count`, `deopt_anchor`, `ic_slot`) are
//! preserved from the original instruction.  Only `op`, `srcs`, and `may_alloc`
//! change.
//!
//! ## Lowering table (18 numeric builtins)
//!
//! | Builtin   | Arity | IIR op emitted |
//! |-----------|:-----:|----------------|
//! | `+`       | 2     | `add`          |
//! | `-`       | 2     | `sub`          |
//! | `*`       | 2     | `mul`          |
//! | `/`       | 2     | `div`          |
//! | `%`       | 2     | `mod`          |
//! | `neg`     | 1     | `neg`          |
//! | `=`       | 2     | `cmp_eq`       |
//! | `!=`      | 2     | `cmp_ne`       |
//! | `<`       | 2     | `cmp_lt`       |
//! | `<=`      | 2     | `cmp_le`       |
//! | `>`       | 2     | `cmp_gt`       |
//! | `>=`      | 2     | `cmp_ge`       |
//! | `and`     | 2     | `and`          |
//! | `or`      | 2     | `or`           |
//! | `not`     | 1     | `not`          |
//! | `shl`     | 2     | `shl`          |
//! | `shr`     | 2     | `shr`          |
//! | `xor`     | 2     | `xor`          |
//!
//! ## What this pass does NOT touch (Phase 1)
//!
//! - `call_builtin "cons"`, `"car"`, `"cdr"`, `"null?"` — Phase 2 (LANG31).
//! - `call_builtin "make_closure"`, `"apply_closure"` — Phase 4 (LANG34).
//! - `call_builtin "global_set"`, `"global_get"`, `"print"` — Phase 3 (LANG32).
//! - Any other unrecognised builtin name — left entirely unchanged.
//!
//! ## Error handling
//!
//! `lower_builtins` returns a `Vec<BuiltinLoweringError>` collecting all
//! problems found across all functions.  This is intentionally non-short-
//! circuiting: accumulating all errors gives better diagnostics.
//!
//! ## Quick start
//!
//! ```rust
//! use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
//! use iir_builtin_lowering::lower_builtins;
//!
//! let fn_ = IIRFunction::new(
//!     "add",
//!     vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
//!     "i64",
//!     vec![
//!         IIRInstr::new(
//!             "call_builtin",
//!             Some("%r0".into()),
//!             vec![
//!                 Operand::Var("+".into()),
//!                 Operand::Var("a".into()),
//!                 Operand::Var("b".into()),
//!             ],
//!             "i64",
//!         ),
//!         IIRInstr::new("ret", None, vec![Operand::Var("%r0".into())], "i64"),
//!     ],
//! );
//! let mut module = IIRModule {
//!     name: "demo".into(),
//!     functions: vec![fn_],
//!     entry_point: Some("add".into()),
//!     language: "twig".into(),
//!     exports: vec![],
//!     imports: vec![],
//!     release: None,
//!     str_max_bytes: None,
//! };
//!
//! let errors = lower_builtins(&mut module);
//! assert!(errors.is_empty());
//!
//! let instr = &module.functions[0].instructions[0];
//! assert_eq!(instr.op, "add");
//! assert_eq!(instr.srcs.len(), 2);
//! assert_eq!(instr.type_hint, "i64");
//! ```

pub mod error;
pub mod numeric;
pub mod heap;
pub mod dyn_repr;
pub mod dyn_repr_structural;
pub mod symbol_intern;
pub mod global_io;
pub mod closure;
pub mod core_io;
pub mod dynamic_arith;
pub mod list_ops;
pub mod closure_heap;
pub mod immediates;
// LANG83 PR7f-2: Lisp's truthiness, `not`, `equal?` and exit-code rules,
// written as compiler-emitted IIR over the registry's dynamic-value primitives.
pub mod lisp_semantics;
// #18470 / #18493: the same Lisp rules (truthiness, `not`, the type
// predicates, `list?`) for the generic VM, over the dynamic-value primitives
// vm-core lowers on its own value kinds, plus the dynamic division names.
pub mod vm_lisp;
// The rule both helper-adding passes (`list_ops`, `closure_heap`) follow: a
// function already named like their helper must *be* their helper.
pub mod helper_names;

// We keep the `lower` module for backward compatibility with any code that
// already imports from it, but the canonical implementation is now in
// `numeric.rs`.  The public API exported here is the primary interface.
pub mod lower;

// Re-export the public API at the crate root.
pub use error::BuiltinLoweringError;
// Re-export the heap lowering entry point for callers that want to invoke
// Phase 2 directly (e.g. the LANG31 pipeline driver).
pub use heap::lower_heap_builtins;
// Re-export the native runtime-call heap lowering (LANG77) — the target-aware
// counterpart of `lower_heap_builtins` that routes cons/car/cdr to the linked
// C lisp runtime (`__dyn_*`) instead of inline `alloc`/`field_*`.
// Used by `twig-aot` for the native backends.
pub use heap::lower_heap_builtins_runtime;
// Re-export the type-directed lisp-value representation pass (LANG77 / L3b-2c):
// boxes integer atoms that flow into `lispy_*` calls and unboxes the program
// result, so native lisp values carry their NaN-box tag.  Runs after
// `lower_heap_builtins_runtime`; a no-op for non-lisp modules.
pub use dyn_repr::lower_dyn_repr;
// Re-export the *structural* lisp-value representation pass (LANG77 / L3b-3a-3c):
// the managed-backend (wasm/jvm/clr/beam) twin of `lower_dyn_repr`. Boxes
// integer atoms stored into cons fields as `i31ref` (`box`) and unboxes the
// entry function's reference result (`unbox`), so the uniform-anyref value model
// is concretely typed. Runs after `lower_heap_builtins`; a no-op for functions
// that touch no heap op.
pub use dyn_repr_structural::lower_dyn_repr_structural;
// The per-function "is this on the uniform-anyref value model" classifier
// `lower_dyn_repr_structural` partitions a module's functions with. Re-exported
// so a sibling scalar-concretization pass in a downstream crate (e.g.
// `lang-aot::concretize_scalar_any_for_wasm`) can partition against the exact
// same set instead of recomputing its own, possibly-disagreeing, heuristic.
pub use dyn_repr_structural::lisp_functions;
// Re-export the compile-time symbol interning pass (LANG77 / L3b-2c-3):
// rewrites `const Var(name):symbol` → the tagged immediate `(id<<32)|TAG_SYMBOL`
// so native symbols carry identity (for `EQ`) without runtime interning.
// Runs before `lower_dyn_repr`.
pub use symbol_intern::intern_symbols;
// The managed-backend (uniform-reference) symbol interner (LANG77 / McCarthy
// W1): interns symbol literals to distinct integers in a reserved range so they
// box as `i31ref`s and `EQ` compares them with `i32.eq`. Twin of
// `intern_symbols`. Run before `lower_dyn_repr_structural`.
pub use symbol_intern::intern_symbols_structural;
// Re-export the global/IO lowering entry point (LANG32).
pub use core_io::{lower_core_io, CoreIoError};
pub use global_io::lower_global_io;
// Re-export the closure lowering entry point (LANG34).
pub use closure::lower_closure_builtins;
pub use dynamic_arith::lower_dynamic_arith;
pub use dynamic_arith::lower_box_unbox_to_runtime_calls;
pub use list_ops::lower_list_ops;
pub use vm_lisp::lower_lisp_for_vm;
pub use closure_heap::lower_closures_to_heap;
pub use helper_names::{HelperNameError, PASS_GENERATED_DYN_HELPERS};
pub use immediates::materialize_immediate_operands;

use interpreter_ir::IIRModule;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Lower all recognised `call_builtin` instructions in `module` to typed IIR
/// ops, mutating `module` in place.
///
/// Returns a (possibly empty) list of errors.  If the list is non-empty, some
/// instructions could not be lowered; they are left in the state they were in
/// at the time the error was detected.
///
/// **Ordering invariant:** this function must be called after `iir-type-checker`
/// has promoted all `"any"` type hints to concrete types.  Calling it on an
/// un-checked module will produce `BuiltinLoweringError::UntypedBuiltin` errors.
pub fn lower_builtins(module: &mut IIRModule) -> Vec<BuiltinLoweringError> {
    let mut all_errors = Vec::new();

    // ── Phase 1: numeric / comparison builtins ────────────────────────────
    //
    // Must run first because the type-checker has already resolved concrete
    // types onto arithmetic instructions.  Numeric lowering is a pure 1-to-1
    // replacement (call_builtin "+" → add, etc.) and does not change instruction
    // counts, so Phase 2 can treat the result as a stable instruction list.
    for fn_ in &mut module.functions {
        let errors = numeric::lower_function(fn_);
        all_errors.extend(errors);
    }

    // ── Phase 2: heap / list builtins ─────────────────────────────────────
    //
    // Runs after Phase 1 so that any numeric ops inside cons/car arguments
    // have already been lowered.  Heap lowering may expand one instruction
    // into several (cons → alloc + 2 field_stores), so it rebuilds the
    // instruction list rather than mutating in place.
    //
    // Malformed heap instructions are left unchanged for the backend's
    // validator to surface with clearer error messages. The one refusal is a
    // module that already defines a different function under a list helper's
    // name (`helper_names`): the module is returned untouched by this phase
    // and the later phases are skipped, so nothing is half-lowered.
    if let Err(e) = heap::lower_heap_builtins(module) {
        all_errors.push(BuiltinLoweringError::HelperName(e));
        return all_errors;
    }

    // ── Phase 3: global variables and I/O (LANG32) ────────────────────────
    //
    // Rewrites:
    //   call_builtin "global_set" name_reg, val_reg  →  global_store Str(name), val_reg
    //   call_builtin "global_get" name_reg           →  global_load Str(name)
    //   call_builtin "print" val_reg                 →  io_out val_reg
    //
    // Uses a look-back pass to resolve global names from preceding `const`
    // instructions (the twig-ir-compiler's string-literal convention).
    // Infallible: unresolvable instructions are left unchanged.
    global_io::lower_global_io(module);

    // ── Phase 4: closure builtins (LANG34) ────────────────────────────────
    //
    // Rewrites legacy call_builtin forms to first-class closure opcodes:
    //   call_builtin "make_closure" fn_name_reg cap0…  →  alloc_closure(Str(fn_name), cap0…)
    //   call_builtin "apply_closure" handle arg0…      →  call_closure(handle, arg0…)
    //
    // Must run last (after global/IO lowering) so the const-string look-back
    // sees a stable instruction list.  Infallible: unresolvable instructions
    // are left unchanged for the backend validator or twig-vm fallback.
    closure::lower_closure_builtins(module);

    all_errors
}

/// Same as [`lower_builtins`], but returns a fresh `IIRModule` and leaves the
/// original untouched.
///
/// Useful for tooling (debugger, LSP, coverage instrumentation) that needs to
/// display the pre-lowering module alongside the post-lowering module.
///
/// Returns a tuple `(lowered_module, errors)`.
///
/// # Example
///
/// ```rust
/// use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
/// use iir_builtin_lowering::lower_builtins_cloned;
///
/// let fn_ = IIRFunction::new(
///     "f",
///     vec![("a".into(), "i64".into()), ("b".into(), "i64".into())],
///     "i64",
///     vec![
///         IIRInstr::new(
///             "call_builtin",
///             Some("%r0".into()),
///             vec![
///                 Operand::Var("+".into()),
///                 Operand::Var("a".into()),
///                 Operand::Var("b".into()),
///             ],
///             "i64",
///         ),
///     ],
/// );
/// let original = IIRModule {
///     name: "test".into(),
///     functions: vec![fn_],
///     entry_point: None,
///     language: "twig".into(),
///     exports: vec![],
///     imports: vec![],
///     release: None,
///     str_max_bytes: None,
/// };
///
/// let (lowered, errors) = lower_builtins_cloned(&original);
/// assert!(errors.is_empty());
///
/// // Original unchanged — still call_builtin.
/// assert_eq!(original.functions[0].instructions[0].op, "call_builtin");
/// // Lowered copy has the typed op.
/// assert_eq!(lowered.functions[0].instructions[0].op, "add");
/// ```
pub fn lower_builtins_cloned(module: &IIRModule) -> (IIRModule, Vec<BuiltinLoweringError>) {
    let mut cloned = module.clone();
    let errors = lower_builtins(&mut cloned);
    (cloned, errors)
}

/// Same as `lower_builtins` but returns `Err` if any error occurs.
///
/// Useful in pipeline crates where any lowering failure is fatal (the source
/// is already type-checked, so any error indicates a pipeline bug).
pub fn lower_builtins_checked(module: &mut IIRModule) -> Result<(), Vec<BuiltinLoweringError>> {
    let errors = lower_builtins(module);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
