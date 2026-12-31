//! # `aarch64-backend` — ARM64 backend for jit-core / aot-core.
//!
//! Lowers a `Vec<CIRInstr>` into AArch64 machine code via
//! [`aarch64_encoder`].  Plugs into both `jit-core` and `aot-core` through
//! the shared [`jit_core::backend::Backend`] trait.
//!
//! ## Scope
//!
//! | Family | CIR mnemonics |
//! |--------|---------------|
//! | Constants | `const_u8` … `const_u64`, `const_i8` … `const_i64`, `const_bool` |
//! | Integer arithmetic | `add_<ty>`, `sub_<ty>`, `mul_<ty>` |
//! | Division | `div_<ty>` (SDIV/UDIV), `mod_<ty>` (SDIV+MSUB or UDIV+MSUB) — LANG38 |
//! | Comparisons | `cmp_eq_<ty>`, `cmp_ne_<ty>`, `cmp_lt_<ty>`, `cmp_le_<ty>`, `cmp_gt_<ty>`, `cmp_ge_<ty>` (signed and unsigned) |
//! | Logical | `and_<ty>`, `or_<ty>`, `xor_<ty>` — LANG38 |
//! | Shifts | `shl_<ty>`, `shr_<ty>` (arithmetic for `i*`, logical for `u*`) — LANG38 |
//! | Unary | `neg_<ty>` (negate), `not_<ty>` (bitwise NOT), `mov_<ty>` — LANG38 |
//! | Control flow | `label`, `jmp`, `jmp_if_true`, `jmp_if_false` |
//! | Returns | `ret_<ty>`, `ret_void` |
//! | Type guards | `type_assert` (lowered to `udf` trap — AOT has no deopt) |
//! | Calls | `call` (direct + cross-function BL via external relocs) |
//! | Globals | `global_load`, `global_store` (LANG39 — ADRP+ADD+LDR/STR via `_twig_globals`) |
//! | I/O | `io_out` (LANG40/LANG41 — BL `__twig_print_i64`; resolved by system linker from runtime archive) |
//! | Float, send, properties | **NOT YET** |
//! | Closures | **NOT YET** |
//!
//! Anything outside this list causes the backend to return `None`, which
//! `aot-core` reports as a compile failure for that function (it falls
//! back to the IIR table — same handling as any other backend miss).
//!
//! ## Register-allocation strategy — stack spill
//!
//! V1 uses the simplest correct allocator: every CIR virtual register
//! lives at a fixed 8-byte stack slot.  Each instruction:
//! 1. Loads its source operands into scratch registers `x0..x2`.
//! 2. Performs the operation.
//! 3. Stores the destination back to its stack slot.
//!
//! This is suboptimal — a real allocator would keep frequently-used values
//! in registers.  But it is trivially correct, easy to test, and gives a
//! working binary today.  A better allocator can replace it without
//! changing the public API.
//!
//! ## AAPCS64 prologue / epilogue
//!
//! ```text
//! stp  fp, lr, [sp, #-frame]!     ; save fp/lr, allocate frame
//! mov  fp, sp                     ; debugger-friendly frame pointer
//! str  x0, [sp, #(N+0)]           ; spill incoming args to their slots
//! str  x1, [sp, #(N+8)]
//! ...
//! <body>
//! ldp  fp, lr, [sp], #frame       ; restore + deallocate
//! ret
//! ```
//!
//! Up to 8 parameters (`x0..x7`) are supported in V1.  The frame must fit
//! in a 12-bit unsigned offset (≤ 4088 bytes / ~512 virtual registers).
//!
//! ## Type widths
//!
//! Every typed integer mnemonic computes on 64-bit ARM registers, then — for a
//! narrow **unsigned** type (`u4`/`u8`/`u16`/`u32`) — masks the result back to
//! its declared width with a follow-up `AND` (LANG-FULL E2, the native-AOT leg).
//! So `add_u8 200, 100` yields `44` (300 mod 256), `not_u8 0` yields `255`, and
//! `shl_u8 1, 8` yields `0`, matching the wrap semantics the other backends
//! (vm-core, jit-core, wasm, jvm, cil) already provide.  See [`mask_narrow_x0`].
//! Signed narrow types (`i8`/`i16`/`i32`) would need sign-extension rather than
//! a plain mask and are not emitted by any current frontend — left unmasked.

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

use std::collections::HashMap;

use aarch64_encoder::{Assembler, Cond, EncodeError, ExternalReloc, LabelId, Reg};
pub use aarch64_encoder::ExternalReloc as Reloc;

/// LANG83: this backend's declaration for every standard operation (see the
/// module docs and `code/specs/LANG83-iir-standard-operation-registry.md`).
pub mod op_support;
pub use op_support::{op_support, OP_SUPPORT};
use gc_core::{StackMapBuilder, StackMapRecord};
use jit_core::backend::{Backend, FunctionContext};
use jit_core::cir::{CIRInstr, CIROperand};
use vm_core::value::Value;

// ===========================================================================
// AArch64Backend
// ===========================================================================

/// ARM64 native-code backend.
///
/// Stateless — every `compile_function` call builds a fresh assembler.
/// `Send + Sync` is automatic because there are no fields.
#[derive(Debug, Default, Clone, Copy)]
pub struct AArch64Backend;

impl AArch64Backend {
    /// Construct a fresh backend instance.  No state to configure in V1.
    pub fn new() -> Self { AArch64Backend }
}

impl Backend for AArch64Backend {
    fn name(&self) -> &str { "aarch64" }

    /// Without function context we can't lay out the prologue properly
    /// (we don't know how many params arrive in `x0..x7`).  Return `None`
    /// so callers fall back to the interpreter; users should prefer the
    /// `compile_function` entry point.
    fn compile(&self, _ir: &[CIRInstr]) -> Option<Vec<u8>> { None }

    fn run(&self, _binary: &[u8], _args: &[Value]) -> Value {
        // Native-code execution requires a JIT loader (mmap + W^X) which
        // is a separate crate.  This backend is for AOT today; JIT
        // dispatch is wired up in a follow-up PR.
        Value::Null
    }

    fn compile_function(&self, ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Option<Vec<u8>> {
        compile(ctx, ir).ok()
    }
}

// ===========================================================================
// Register allocator — assigns each CIR virtual register a stack slot
// ===========================================================================

/// Stack-spill register allocator.
///
/// Each virtual lives at a fixed `[sp, #offset]` slot.  Offsets start at
/// **16** to leave the bottom 16 bytes of the frame free for the saved
/// `fp` (at `[sp + 0]`) and `lr` (at `[sp + 8]`) — that's where
/// `stp fp, lr, [sp, #-frame]!` writes them, and we must not let
/// virtuals overlap.
#[derive(Debug)]
struct RegAlloc {
    /// `name → byte offset from sp`, with the +16 fp/lr reservation
    /// already baked in.
    slots: HashMap<String, u32>,
    /// Next byte offset to hand out — also starts at 16 for the same
    /// reason.
    next_offset: u32,
}

impl Default for RegAlloc {
    fn default() -> Self {
        RegAlloc { slots: HashMap::new(), next_offset: 16 }
    }
}

impl RegAlloc {
    fn slot_of(&mut self, name: &str) -> u32 {
        if let Some(&s) = self.slots.get(name) { return s; }
        let s = self.next_offset;
        self.next_offset = self.next_offset.checked_add(8).expect("slot overflow");
        self.slots.insert(name.to_string(), s);
        s
    }

    /// Total frame size (saved fp/lr + virtual storage), 16-byte aligned.
    fn frame_size(&self) -> u32 {
        (self.next_offset + 15) & !15
    }
}

// ===========================================================================
// LANG75 — runtime-helper signature table
// ===========================================================================
//
// `call_builtin "<name>", <args>` looks `name` up in this table.  Every
// V1 helper has a fixed signature (arg count + returns-a-value bit);
// the backend rejects mismatched call sites with `MalformedInstr`.
//
// Linker symbols are always prefixed `__twig_` — see runtime/twig_runtime.c.
//
// | Mnemonic       | C signature                                   | Returns |
// |---------------|-----------------------------------------------|---------|
// | `print_i64`   | `void __twig_print_i64(int64_t)`              | no      |
// | `putchar`     | `void __twig_putchar(int32_t c)`              | no      |
// | `getchar`     | `int32_t __twig_getchar(void)`                | yes     |
// | `print_string`| `void __twig_print_string(const char*, int64_t)` | no      |
// | `input_i64`   | `int64_t __twig_input_i64(void)`              | yes     |
// | `input_str`   | `int64_t __twig_input_str(void)` (E4-dyn str handle) | yes |
// | `exit`        | `void __twig_exit(int32_t)` (noreturn)        | no      |
// | `alloc_bytes` | `int64_t __twig_alloc_byte_buffer(int64_t n)`       | yes     |
// | `dyn_pair_new`   | `uint64_t __dyn_pair_new(uint64_t, uint64_t)` | yes |
// | `dyn_pair_first` | `uint64_t __dyn_pair_first(uint64_t)`         | yes |
// | `dyn_pair_rest`  | `uint64_t __dyn_pair_rest(uint64_t)`          | yes |
// | `dyn_tag`        | `int64_t __dyn_tag(uint64_t)`                 | yes |
// | `dyn_nil`        | `uint64_t __dyn_nil(void)`                    | yes |
// | `str_eq`      | `int64_t __twig_str_eq(int64_t, int64_t)`    | yes     |
// | `str_cmp`     | `int64_t __twig_str_cmp(int64_t, int64_t)`   | yes     |

#[derive(Debug, Clone, Copy)]
struct BuiltinSig {
    name: &'static str,
    n_args: usize,
    returns: bool,
}

const V1_BUILTINS: &[BuiltinSig] = &[
    BuiltinSig { name: "print_i64",    n_args: 1, returns: false },
    // LANG83 PR1b — decimal, no newline (`__twig_write_i64`, same stdout FILE*).
    BuiltinSig { name: "write_i64",    n_args: 1, returns: false },
    // No float writer: LANG83 PR6a's `write_f64_py` / `write_f64_js` were
    // removed in PR7e (a compiler lays a float out itself over the PR7b
    // `__twig_f64_digits` / `__twig_f64_exp10` calls below), so a
    // `call_builtin "write_f64_py"` is now an unknown builtin, refused.
    BuiltinSig { name: "putchar",      n_args: 1, returns: false },
    BuiltinSig { name: "getchar",      n_args: 0, returns: true  },
    BuiltinSig { name: "print_string", n_args: 2, returns: false },
    BuiltinSig { name: "input_i64",    n_args: 0, returns: true  },
    // FLOW-MATIC EOF peek preserves the next input field.
    BuiltinSig { name: "input_more",   n_args: 0, returns: true  },
    // E4-dyn: BASIC string `INPUT A$` — reads a whole line as a runtime string.
    // Same 0-arg / returns-i64 shape as `input_i64`; the returned i64 is the
    // handle (base address) of a `[i64 len][bytes]` heap block, carried in x0
    // like any other pointer-as-i64 (`alloc_bytes`/`str_eq`), so no new lowering.
    BuiltinSig { name: "input_str",    n_args: 0, returns: true  },
    BuiltinSig { name: "exit",         n_args: 1, returns: false },
    // LANG76 — heap allocator.  Returns a pointer (treated as i64).
    BuiltinSig { name: "alloc_bytes",  n_args: 1, returns: true  },
    // LANG77 — the shared dynamic-value runtime (McCarthy Lisp L3b-2b).  These
    // dispatch to `__dyn_*` in `twig-aot/runtime/dynval_runtime.c`, which
    // implements `dynval-runtime`'s tagged-word value model.  Each takes/returns
    // an opaque 64-bit tagged word.  No backend-specific logic — the generic
    // `call_builtin` path marshals args + emits the BL.  LANG83 PR7f
    // registered the representation primitives under neutral names (they were
    // `dyn_cons`/`dyn_car`/`dyn_cdr`/`dyn_pair_p`/`dyn_null_p`); each row here
    // is what `op_support` reports as `Lowered`.
    BuiltinSig { name: "dyn_pair_new",   n_args: 2, returns: true  },
    BuiltinSig { name: "dyn_pair_first", n_args: 1, returns: true  },
    BuiltinSig { name: "dyn_pair_rest",  n_args: 1, returns: true  },
    // LANG83 PR7f — the tag number (`x & 7`) and the nil singleton.
    // `int64_t __dyn_tag(uint64_t)`, `uint64_t __dyn_nil(void)`.
    BuiltinSig { name: "dyn_tag",        n_args: 1, returns: true  },
    BuiltinSig { name: "dyn_nil",        n_args: 0, returns: true  },
    // LANG77 L3b-2c — unbox a tagged integer to a raw machine word at the
    // program-exit boundary.  `int64_t __dyn_unbox_int(uint64_t)`.
    BuiltinSig { name: "dyn_unbox_int", n_args: 1, returns: true },
    // E6d-2b — box a raw machine word back into a tagged `DynValue` at runtime
    // (`n << 3`), for a *dynamic* value that is not a compile-time constant —
    // e.g. the result of dynamic arithmetic re-entering the lisp value world.
    // `uint64_t __dyn_box_int(int64_t)`.
    BuiltinSig { name: "dyn_box_int", n_args: 1, returns: true },
    // LANG77 L3b-2c-2 — the pair and nil tests (return tagged #t/#f). Lisp's
    // `not`, `equal?`, truthiness and exit coercion were runtime calls here
    // too (`dyn_not`, `dyn_equal`, `dyn_truthy`, `dyn_to_exit_code`) until
    // LANG83 PR7f-2; they are language rules, so the Lisp-family lowering now
    // writes them as IIR and this table no longer has them.
    BuiltinSig { name: "dyn_is_pair",   n_args: 1, returns: true },
    BuiltinSig { name: "dyn_is_nil",    n_args: 1, returns: true },
    // LANG-STR-RT — runtime string ops on LANG-STR-RT length-prefixed buffers.
    // Both operands are i64 pointers to `[int64_t len][char bytes...]` buffers.
    BuiltinSig { name: "str_eq", n_args: 2, returns: true },
    // Lexicographic byte comparison normalized to -1/0/1 by `__twig_str_cmp`.
    BuiltinSig { name: "str_cmp", n_args: 2, returns: true },
    // E4-dyn runtime string concatenation.  `int64_t __twig_str_concat(int64_t a,
    // int64_t b, int64_t max)` reads both `[i64 len][bytes]` headers and returns a
    // handle to a fresh joined block.  LANG83 PR5a added `max`, the module's string
    // ceiling (`twig-aot` passes `IIRModule::str_ceiling()` as an immediate): past
    // it the helper raises `Trap.Overflow` through `__twig_trap`.  Same 3-arg /
    // returns-i64 shape as `str_slice` (the arguments ride x0/x1/x2, the result
    // handle the return register), so the generic `call_builtin` marshaller needs
    // no new codegen — only this table entry.
    BuiltinSig { name: "str_concat", n_args: 3, returns: true },
    // Length-prefixed substring handle; the shared helper checks [start, end).
    BuiltinSig { name: "str_slice", n_args: 3, returns: true },
    BuiltinSig { name: "str_len", n_args: 1, returns: true },
    // Checked byte read from a length-prefixed string and a live integer index.
    BuiltinSig { name: "str_index", n_args: 2, returns: true },
    // TWIG-GC (native-aot-substrate PR-1) — GC-managed allocation and safepoint.
    // `gc_alloc(n)` returns a GC-tracked pointer (0 on OOM).
    // `gc_safepoint()` triggers a collection when the live set exceeds the
    // adaptive threshold.  Used by IIR `safepoint` lowering.
    BuiltinSig { name: "gc_alloc",     n_args: 1, returns: true  },
    BuiltinSig { name: "gc_safepoint", n_args: 0, returns: false },
    // AOT00-T1 increment C — the GC observability/collection entry points a native
    // program uses to drive and measure a collection (→ `__twig_gc_*` aliases in
    // gc-core-capi). `gc_collect` is a forced *conservative* full collect;
    // `gc_collect_precise` is the precise-roots walk (returns objects freed);
    // `gc_collect_compacting` is the precise-roots *moving* collect (relocates the movable
    // survivors, rewriting the caller's root slots — spec AOT00-T3 §5; degrades to
    // `gc_collect_precise` when nothing is movable); `gc_live_bytes` reports the live
    // payload. Together they let the GC-stress differential show precise roots reclaiming a
    // look-alike-pinned object that the conservative scan retains.
    BuiltinSig { name: "gc_collect",            n_args: 0, returns: false },
    BuiltinSig { name: "gc_collect_precise",    n_args: 0, returns: true  },
    BuiltinSig { name: "gc_collect_compacting", n_args: 0, returns: true  },
    // The incremental (bounded-pause) collection cycle (spec AOT00-T4 §6), driven
    // start → step(budget)→done? → finish; the mutator's ref stores between steps go through
    // the write barrier. `step` takes a budget and returns 1 (done) / 0 (more); `finish`
    // returns objects reclaimed. Auto-emit `__twig_gc_collect_incremental_*` via the generic
    // `__twig_<name>` dispatch — no per-name lowering.
    BuiltinSig { name: "gc_collect_incremental_start",  n_args: 0, returns: false },
    BuiltinSig { name: "gc_collect_incremental_step",   n_args: 1, returns: true  },
    BuiltinSig { name: "gc_collect_incremental_finish", n_args: 0, returns: true  },
    BuiltinSig { name: "gc_live_bytes",         n_args: 0, returns: true  },
    BuiltinSig { name: "gc_stackmap_count",     n_args: 0, returns: true  },
    // AOT00-T8 follow-up test seams — mirror `iir-to-llvm`'s identically-named
    // `call_builtin`s (`gc-core-capi`'s `twig_compat`, already linked). `gc_set_auto_minor`
    // attests every heap-reference store this program's compiled output performs is
    // barrier-covered (see `__gc_set_auto_minor`'s own doc for the soundness argument);
    // `gc_collect_minor_precise` is a *direct*, unconditional minor collection, gated on
    // that attestation at the shared entry point itself (`__gc_collect_minor_precise`'s
    // own doc) — a safe no-op without it. Not exposed to Twig source; test-only, letting a
    // hand-built end-to-end differential drive a real minor collection and prove the
    // The checked field store keeps a remembered-set edge alive.
    BuiltinSig { name: "gc_set_auto_minor",         n_args: 1, returns: false },
    BuiltinSig { name: "gc_collect_minor_precise",  n_args: 0, returns: true  },
    // AOT00-T5 — declare a variable-length reference-array layout so the collector traces (and
    // under compaction relocates) the array + its elements precisely. `(fixed, fixed_count,
    // tail_from) -> kind_id`: the seam a language frontend's array type calls; auto-emits
    // `__twig_gc_register_ref_array_kind` via the generic `__twig_<name>` dispatch. Pass
    // `fixed = 0, fixed_count = 0, tail_from = 0` for a pure reference array (every word a ref).
    BuiltinSig { name: "gc_register_ref_array_kind", n_args: 3, returns: true },
];

fn lookup_builtin(name: &str) -> Option<BuiltinSig> {
    V1_BUILTINS.iter().copied().find(|s| s.name == name)
}

fn v1_builtin_names() -> Vec<&'static str> {
    V1_BUILTINS.iter().map(|s| s.name).collect()
}

// ===========================================================================
// Compile error — all variants encoder-internal so callers see only Option
// ===========================================================================

/// Internal compile errors.  Variants carry diagnostic context that's
/// surfaced to the caller through `format!("{e:?}")`; the data isn't
/// reached structurally, hence the `dead_code` allowance.
#[derive(Debug)]
#[allow(dead_code)]
enum BackendError {
    /// CIR contains an opcode this backend doesn't yet support.
    UnsupportedOp(String),
    /// CIR uses more parameters than AAPCS64 register-arg slots (8).
    TooManyParams(usize),
    /// Frame requires more than 12-bit `sub sp` immediate (≈ 4088 bytes).
    FrameTooLarge(u32),
    /// An instruction is missing a required `dest` or `srcs` field.
    MalformedInstr(String),
    /// Encoder rejected an immediate.
    Encoder(EncodeError),
}

impl From<EncodeError> for BackendError {
    fn from(e: EncodeError) -> Self { BackendError::Encoder(e) }
}

// ===========================================================================
// Top-level compile() — stitches the prologue, body, and epilogue together
// ===========================================================================

// ===========================================================================
// Global-variable relocation type (LANG39)
// ===========================================================================

/// Word-index positions of an ADRP+ADD instruction pair that references
/// `_twig_globals` and needs two Mach-O ARM64 relocations:
///
/// - `adrp_word` → `ARM64_RELOC_PAGE21` on the `ADRP X1, #0` instruction.
/// - `add_word`  → `ARM64_RELOC_PAGEOFF12` on the `ADD X1, X1, #0` instruction.
///
/// Both word indices are relative to the **start of this function's** byte
/// output.  `twig-aot` converts them to byte offsets in the fully-linked
/// text section by adding the function's byte offset.
///
/// # Example
///
/// If `global_load` for slot 2 is the 7th instruction in a function, `adrp_word`
/// will be 7 and `add_word` will be 8 (they are always adjacent).
#[derive(Debug, Clone, Copy)]
pub struct GlobalWordReloc {
    /// Word index of the `ADRP X1, #0` placeholder.
    pub adrp_word: usize,
    /// Word index of the `ADD X1, X1, #0` placeholder.
    pub add_word: usize,
}

// ===========================================================================
// Public compile entry points
// ===========================================================================

/// Public-ish entry point used by tests.  Production callers go through
/// the `Backend` trait.  Relocations are silently discarded; use
/// [`compile_with_relocs`] when you need them for AOT cross-function linking.
pub fn compile(ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Result<Vec<u8>, String> {
    compile_inner(ctx, ir, &HashMap::new())
        .map(|(bytes, _ext, _glob, _sm)| bytes)
        .map_err(|e| format!("aarch64-backend: {e:?}"))
}

/// Like [`compile`] but also returns external (cross-function) relocations.
///
/// Each [`ExternalReloc`] describes a `BL` placeholder instruction that must
/// be patched after all functions are linked into a single code section.
/// The linker writes the correct PC-relative offset into the placeholder once
/// it knows the absolute byte offsets of all functions.
pub fn compile_with_relocs(
    ctx: &FunctionContext<'_>,
    ir: &[CIRInstr],
) -> Result<(Vec<u8>, Vec<ExternalReloc>), String> {
    compile_inner(ctx, ir, &HashMap::new())
        .map(|(bytes, ext, _glob, _sm)| (bytes, ext))
        .map_err(|e| format!("aarch64-backend: {e:?}"))
}

/// Like [`compile_with_relocs`] but also handles `global_load`/`global_store`
/// CIR instructions using the provided slot map.
///
/// `global_slots` maps each global name (as it appears in `srcs[0].as_var()`)
/// to a zero-based slot index.  Slot `i` corresponds to bytes `[i*8, i*8+8)`
/// in the `_twig_globals` data section.
///
/// Returns the function's machine code bytes, any cross-function `BL`
/// relocation entries, and a list of [`GlobalWordReloc`] entries — one per
/// `global_load` / `global_store` instruction — that the Mach-O packager uses
/// to emit `ARM64_RELOC_PAGE21` / `ARM64_RELOC_PAGEOFF12` records.
// The tuple return carries the three parallel outputs of one pass (code bytes,
// external relocs, global-word relocs); splitting it into a named struct would
// only rename the same shape, so the complexity is intrinsic to the API.
#[allow(clippy::type_complexity)]
pub fn compile_with_globals(
    ctx: &FunctionContext<'_>,
    ir: &[CIRInstr],
    global_slots: &HashMap<String, usize>,
) -> Result<(Vec<u8>, Vec<ExternalReloc>, Vec<GlobalWordReloc>), String> {
    compile_inner(ctx, ir, global_slots)
        .map(|(bytes, ext, glob, _sm)| (bytes, ext, glob))
        .map_err(|e| format!("aarch64-backend: {e:?}"))
}

/// Like [`compile_with_globals`] but *also* returns the function's **GC stack map**
/// — one [`StackMapRecord`] per call return address, naming the frame slots that may
/// hold GC references (`AOT00-T1-stackmap-emission.md`).
///
/// Registering these via `__gc_register_stackmap` is what finally lets
/// `__gc_collect_precise` resolve a real frame instead of falling back to a
/// conservative scan.
///
/// This deliberately mirrors [`compile_with_globals`] rather than [`compile`]: it
/// returns the [`ExternalReloc`]s (a function with a safepoint has, by definition, at
/// least one call, whose `BL` is an unpatched placeholder until the linker fixes it)
/// and accepts `global_slots` (so a function using `global_load`/`global_store` can
/// get a map at all). An entry point that dropped either would hand back code that
/// cannot be linked, with no signal.
#[allow(clippy::type_complexity)]
pub fn compile_with_globals_and_stackmap(
    ctx: &FunctionContext<'_>,
    ir: &[CIRInstr],
    global_slots: &HashMap<String, usize>,
) -> Result<
    (Vec<u8>, Vec<ExternalReloc>, Vec<GlobalWordReloc>, Vec<StackMapRecord>),
    String,
> {
    compile_inner(ctx, ir, global_slots).map_err(|e| format!("aarch64-backend: {e:?}"))
}

// Same intrinsic tuple shape as `compile_with_globals`; not a refactor target.
#[allow(clippy::type_complexity)]
fn compile_inner(
    ctx: &FunctionContext<'_>,
    ir: &[CIRInstr],
    global_slots: &HashMap<String, usize>,
) -> Result<
    (Vec<u8>, Vec<ExternalReloc>, Vec<GlobalWordReloc>, Vec<StackMapRecord>),
    BackendError,
> {
    if ctx.params.len() > 8 {
        return Err(BackendError::TooManyParams(ctx.params.len()));
    }

    // ---- Pre-pass: assign slots (params first, then walk dests in CIR) ----
    let mut alloc = RegAlloc::default();
    for (name, _ty) in ctx.params {
        alloc.slot_of(name);
    }
    // Walk CIR pre-emption to assign deterministic slots to all dests.
    for instr in ir {
        if let Some(d) = &instr.dest {
            alloc.slot_of(d);
        }
        // Variables read but never written (e.g. constants embedded as
        // CIROperand::Var, runtime-fn names) get slots too — they may be
        // backend-recognised names and get special-cased below.
        for src in &instr.srcs {
            if let CIROperand::Var(s) = src {
                alloc.slot_of(s);
            }
        }
    }

    let frame = alloc.frame_size();
    // `sub_imm` takes a 12-bit unsigned immediate (0..4095), so the split
    // prologue (see below) supports frames up to 4080 bytes (4080 = 4096
    // rounded down to 16-byte alignment, covering 508 variable slots).
    // Functions beyond that are out of scope for V1.
    if frame > 4080 {
        return Err(BackendError::FrameTooLarge(frame));
    }

    // ---- Pre-pass: collect labels so forward jumps can be resolved -------
    let mut asm = Assembler::new();
    let mut labels: HashMap<String, LabelId> = HashMap::new();
    for instr in ir {
        if instr.op == "label" {
            if let Some(name) = label_name(instr) {
                labels.entry(name.to_string())
                    .or_insert_with(|| asm.create_label());
            }
        }
    }
    // Pre-create labels referenced by jmp* and call (targets may be before or
    // after their use; forward references require pre-creation).
    for instr in ir {
        if matches!(instr.op.as_str(), "jmp" | "jmp_if_true" | "jmp_if_false") {
            if let Some(target) = label_name(instr) {
                labels.entry(target.to_string())
                    .or_insert_with(|| asm.create_label());
            }
        }
        // For `call callee_name, args...`: pre-create a label for the callee
        // name so self-recursive calls can be resolved within this function.
        if instr.op == "call" {
            if let Some(CIROperand::Var(name)) = instr.srcs.first() {
                labels.entry(name.clone())
                    .or_insert_with(|| asm.create_label());
            }
        }
    }

    // ── Self-recursive call target ─────────────────────────────────────────
    //
    // Bind the current function's own name as a label pointing to the
    // very start of the prologue.  `call <fn_name> …` instructions in
    // the body emit `BL fn_name_label` which re-enters the function here,
    // re-executing the full AAPCS64 prologue (stp fp,lr + spill args) for
    // each new call frame — the same sequence the first call into the function
    // executes.
    //
    // Cross-function calls (callee_name != fn_name) are not yet supported and
    // will return `BackendError::UnsupportedOp` at instruction-emit time.
    if let Some(&entry_label) = labels.get(ctx.name) {
        asm.bind(entry_label).map_err(BackendError::from)?;
    }

    // ---- Prologue --------------------------------------------------------
    // Small frames (≤ 504 bytes): `STP X29,X30,[SP,#-frame]!` — pre-indexed
    // combined allocate+save in one instruction.
    // Large frames (> 504 bytes): split into `SUB SP,SP,#frame` (12-bit imm,
    // up to 4080 bytes) followed by two `STR`s.  The variable slots ([SP,#16]
    // onward) are the same in both cases; only the fp/lr save differs.
    if frame <= 504 {
        asm.stp_pre(Reg::Fp, Reg::Lr, Reg::Sp, -(frame as i32))?;
    } else {
        asm.sub_imm(Reg::Sp, Reg::Sp, frame)?;
        asm.str_(Reg::Fp, Reg::Sp, 0)?; // [sp+0] = saved fp
        asm.str_(Reg::Lr, Reg::Sp, 8)?; // [sp+8] = saved lr
    }
    asm.add_imm(Reg::Fp, Reg::Sp, 0)?; // fp = sp (alias for mov fp,sp)

    // Spill incoming params (x0..x7) to their slots.
    for (i, (name, _ty)) in ctx.params.iter().enumerate() {
        let slot = alloc.slot_of(name);
        asm.str_(arg_reg(i), Reg::Sp, slot)?;
    }

    // ---- Body ------------------------------------------------------------
    let mut global_relocs: Vec<GlobalWordReloc> = Vec::new();
    for instr in ir {
        emit_instr(&mut asm, instr, &mut alloc, &labels, frame, ctx.name,
                   global_slots, &mut global_relocs)?;
    }

    // ---- Final epilogue (only reached if the function falls off the end) -
    // Defensive: a well-formed CIR ends in `ret_*`/`ret_void`.  We still
    // append an epilogue+ret here so a missing terminator doesn't produce
    // arbitrary code execution past the end of the function.
    emit_epilogue(&mut asm, frame)?;

    let external_relocs = std::mem::take(&mut asm.external_relocs);
    let bytes = asm.finish().map_err(BackendError::from)?;

    // ---- GC stack map ----------------------------------------------------
    // Built from the *finished* code and the *actual* `RegAlloc`, so the slot
    // offsets a record names are byte-identical to the ones the code stores to.
    let stack_map = build_stack_map(ctx, ir, &alloc, frame, &bytes)?;

    Ok((bytes, external_relocs, global_relocs, stack_map))
}

// ===========================================================================
// GC stack maps (AOT00-T1-stackmap-emission)
// ===========================================================================

/// CIR types that **provably cannot** hold a GC reference — the machine scalars.
///
/// Note the polarity: this is a **deny-list**, and that is deliberate. A root set
/// must over-approximate, because the two errors are not symmetric — naming a
/// non-reference costs one cycle of floating garbage, while *failing* to name a live
/// reference frees it out from under the mutator. So anything not listed here is
/// treated as a potential reference (see [`is_gc_root_ty`]).
///
/// An allow-list of "known reference types" was tried first and was **wrong**:
/// `aot_core::specialise` validates every type against its own allow-list
/// (`u4…void`) which does **not** contain `ref<…>`, so every reference is erased to
/// `"any"` before it reaches this backend. A rule keyed on `ref<…>` therefore never
/// fires in production and would emit records naming *nothing* — and an empty record
/// is authoritative, suppressing the frame's conservative scan. This deny-list is
/// immune to that erasure, and to any type string added later.
fn is_definitely_not_ref(ty: &str) -> bool {
    matches!(
        ty,
        "u4" | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "f32"
            | "f64"
            | "bool"
            | "void"
    )
}

/// Could a value of this CIR type be a GC reference, and therefore need naming as a
/// root? True for `ref<…>`, `array<…>`, `str` (runtime strings are heap handles),
/// and — critically — **`any`**.
///
/// `any` is not a fallback here; it is the *normal* type of every dynamic value.
/// `__dyn_pair_new` and friends allocate through `__twig_gc_alloc`, and the whole
/// dyn-value world is typed `any` by design, so treating `any` as a non-root would
/// leave every lispy pair unrooted.
///
/// The cost is honest: in a dyn-heavy function most slots are `any`, so the map
/// approaches a conservative scan *for that frame*. The win is still real for
/// statically-typed frontends (ALGOL/BASIC/COBOL/…), where integer, float and bool
/// slots — the ones that produce heap-address look-alikes — are excluded outright.
/// Tightening `any` further needs the tag-aware or opcode-derived rule that a later
/// liveness rung brings.
fn is_gc_root_ty(ty: &str) -> bool {
    !is_definitely_not_ref(ty)
}

/// Byte offsets of every **return address** in `code` — i.e. the byte just after
/// each call instruction. These are exactly the PCs a precise stack walk observes
/// at `[fp + 8]` in a caller's frame, so each needs a stack-map record.
///
/// The scan reads the finished code rather than hooking the ~10 scattered
/// `bl`/`bl_external` emission sites, so a new call site can never silently escape
/// the map (an unmapped return address costs precision; a *wrong* one costs safety).
/// AArch64 is fixed-width and `Asm` stores a `Vec<u32>` of instructions only — no
/// inline literal pools — so every 4-byte word is a real instruction:
///
/// - `BL  imm26` — top 6 bits `100101`
/// - `BLR Rn`    — `1101_0110_0011_1111_0000_00nn_nnn0_0000`
///
/// A word that is neither is skipped. (Were a non-call word ever misread as a call,
/// the only effect is an inert record at a PC no return address ever equals.)
fn call_return_offsets(code: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    for (i, word) in code.as_chunks::<4>().0.iter().enumerate() {
        let w = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
        let is_bl = (w >> 26) == 0b100101;
        let is_blr = (w & 0xFFFF_FC1F) == 0xD63F_0000;
        if is_bl || is_blr {
            // The return address is the *next* instruction.
            out.push(((i + 1) * 4) as u32);
        }
    }
    out
}

/// Build this function's stack map: every reference-typed slot, and a record at
/// every call return address.
///
/// **Offsets need no translation.** `RegAlloc` hands out SP-relative offsets and the
/// prologue pins `fp = sp` for the whole frame, so an SP-relative offset *is* the
/// FP-relative offset [`gc_core::StackMapRecord::slots`] wants.
///
/// Slot lookups are **read-only** (`slots.get`, never `slot_of`): querying a name
/// that never got a slot must not mint one, which would silently grow the frame the
/// code was already compiled against.
fn build_stack_map(
    ctx: &FunctionContext<'_>,
    ir: &[CIRInstr],
    alloc: &RegAlloc,
    frame: u32,
    code: &[u8],
) -> Result<Vec<StackMapRecord>, BackendError> {
    let mut b = StackMapBuilder::new(frame);

    // Declare every possibly-reference slot. Order is irrelevant (see
    // `StackMapBuilder`: the set is joined at the end so emission order cannot
    // matter). A name with no slot, or an offset that will not fit the record
    // format, is a hard error rather than a skipped iteration — silently dropping a
    // root is a use-after-free, so it must never be the quiet path. (Neither is
    // reachable today: the pre-pass mints a slot for every param/dest/src before the
    // frame is fixed, and the frame is capped well inside `i32`.)
    let mut declare = |name: &str| -> Result<(), BackendError> {
        let off = *alloc.slots.get(name).ok_or_else(|| {
            BackendError::MalformedInstr(format!("stack map: no frame slot for '{name}'"))
        })?;
        let off = i32::try_from(off).map_err(|_| {
            BackendError::MalformedInstr(format!("stack map: slot offset {off} exceeds i32"))
        })?;
        b.define_ref_slot(off);
        Ok(())
    };
    // Incoming parameters — spilled to their slots by the prologue.
    for (name, ty) in ctx.params {
        if is_gc_root_ty(ty) {
            declare(name)?;
        }
    }
    // Instruction results.
    for instr in ir {
        if let Some(dest) = &instr.dest {
            if is_gc_root_ty(&instr.ty) {
                declare(dest)?;
            }
        }
    }

    for pc in call_return_offsets(code) {
        b.safepoint(pc);
    }
    Ok(b.into_records())
}

// ===========================================================================
// Per-instruction lowering
// ===========================================================================

// Lowering one instruction needs the full lowering context (assembler, reg
// allocator, label table, frame size, fn name, global slot map + reloc sink);
// bundling these into a struct would not reduce the coupling, only hide it.
#[allow(clippy::too_many_arguments)]
fn emit_instr(
    asm: &mut Assembler,
    instr: &CIRInstr,
    alloc: &mut RegAlloc,
    labels: &HashMap<String, LabelId>,
    frame: u32,
    fn_name: &str,
    global_slots: &HashMap<String, usize>,
    global_relocs: &mut Vec<GlobalWordReloc>,
) -> Result<(), BackendError> {
    let op = instr.op.as_str();

    if op == "label" {
        let name = label_name(instr)
            .ok_or_else(|| BackendError::MalformedInstr("label needs srcs[0]=Var(name)".into()))?;
        let id = *labels.get(name)
            .ok_or_else(|| BackendError::MalformedInstr(format!("undefined label {name}")))?;
        asm.bind(id).map_err(BackendError::from)?;
        return Ok(());
    }

    if op == "jmp" {
        let name = label_name(instr).ok_or_else(|| BackendError::MalformedInstr("jmp needs target".into()))?;
        let id = *labels.get(name).ok_or_else(|| BackendError::MalformedInstr(format!("unknown label {name}")))?;
        asm.b(id);
        return Ok(());
    }

    if op == "jmp_if_true" || op == "jmp_if_false" {
        // Convention: srcs = [cond_var, label_name_var]
        let cond_var = instr.srcs.first().and_then(CIROperand::as_var)
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]=cond")))?;
        let target = instr.srcs.get(1).and_then(CIROperand::as_var)
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[1]=label")))?;
        let target_id = *labels.get(target).ok_or_else(|| BackendError::MalformedInstr(format!("unknown label {target}")))?;
        let s = alloc.slot_of(cond_var);
        asm.ldr(Reg::X0, Reg::Sp, s)?;
        if op == "jmp_if_true" { asm.cbnz(Reg::X0, target_id); }
        else                   { asm.cbz(Reg::X0, target_id); }
        return Ok(());
    }

    if op == "type_assert" {
        // AOT lowering: emit `udf #0xDEAD` as a hard trap.  A real deopt
        // path is jit-only and added in a follow-up.
        asm.udf(0xDEAD);
        return Ok(());
    }

    if op == "ret_void" {
        emit_epilogue(asm, frame)?;
        return Ok(());
    }
    if let Some(_ty) = op.strip_prefix("ret_") {
        // Single source, load into x0, then epilogue.
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_operand(asm, alloc, Reg::X0, src)?;
        emit_epilogue(asm, frame)?;
        return Ok(());
    }

    // ---- mov_<ty> dest = src --------------------------------------------
    //
    // Trivial typed move.  With stack-spill regalloc this is just a
    // load + store; the type tag is informational (we always move
    // 64 bits).
    if let Some(_ty) = op.strip_prefix("mov_") {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_operand(asm, alloc, Reg::X0, src)?;
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // ---- const_<ty> v0 = <literal> ---------------------------------------
    if let Some(_ty) = op.strip_prefix("const_") {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        let imm = match src {
            CIROperand::Int(n)   => *n as u64,
            CIROperand::Bool(b)  => if *b { 1 } else { 0 },
            // An `f64` (ALGOL `real`, LANG-FULL E3) lives in its 8-byte stack
            // slot as raw IEEE-754 bits — identical to an integer slot — so we
            // materialise the bit pattern in X0 and `str` it. No FP register is
            // needed to *load a constant*; only arithmetic/compare use the D
            // registers (see `emit_fp_binop`/`emit_fp_cmp`).
            CIROperand::Float(f) => f.to_bits(),
            CIROperand::Var(_)   => return Err(BackendError::MalformedInstr(format!("{op} needs literal source"))),
        };
        asm.mov_imm64(Reg::X0, imm);
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // ---- LANG-FULL E8: int ⇄ real conversions ---------------------------
    //
    // These reach the backend with their bare IIR names (the `specialise`
    // pass passes unrecognised ops through unchanged), so they are matched
    // here rather than via a typed `_<ty>` suffix.
    //
    //   int_to_real        ldr x0,[src]; scvtf d0,x0;            str_d d0,[dest]
    //   real_to_int_*      ldr_d d0,[src]
    //                      frintm d0,d0 (floor) | frintz d0,d0 (trunc)
    //                      fcvtzs x0,d0
    //                      scvtf d1,x0 ; fcmp d0,d1      ; round-trip check
    //                      b.vs trap ; b.ne trap         ; NaN / out of range
    //                      mov x2,#i64::MAX ; cmp x0,x2 ; b.ne ok
    //               trap:  movz x0,#4 ; bl __twig_trap ; udf   ; Trap.ConvRange
    //                 ok:  str x0,[dest]
    //
    // `fcvtzs` does not trap. On NaN, ±∞ and out-of-range values it
    // *saturates* (NaN→0, too big→i64::MAX, too small→i64::MIN), which would
    // hand the program a wrong integer. The VM contract is a fail-closed trap,
    // as on the x86-64, JVM, LLVM, WASM and CLR backends, so the result is
    // turned back into a double and compared with the rounded input:
    //
    //   input               fcvtzs      scvtf back   outcome
    //   in range, integral  exact       == input     ok
    //   NaN                 0           unordered    b.vs → trap
    //   ±∞, |v| > 2^63      MAX / MIN   != input     b.ne → trap
    //   exactly 2^63        MAX         2^63 ==      i64::MAX check → trap
    //   exactly -2^63       MIN         -2^63 ==     ok (a real i64)
    //
    // The last check is needed because i64::MAX rounds to 2^63 as a double.
    // No in-range double truncates to i64::MAX (doubles near 2^63 are 1024
    // apart), so that result always means saturation.
    //
    // The trap is the LANG83 typed `Trap.ConvRange` (stable id 4) through the
    // shared `__twig_trap` call, as `Trap.DivZero` is: stdout is flushed and
    // the program reports `trap: Trap.ConvRange`, not a bare `udf` (SIGILL).
    if op == "int_to_real" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr("int_to_real needs srcs[0]".into()))?;
        load_operand(asm, alloc, Reg::X0, src)?; // i64 → X0
        asm.scvtf(Reg::X0, Reg::X0);             // D0 = (double) X0
        let slot = alloc.slot_of(dest);
        asm.str_d(Reg::X0, Reg::Sp, slot)?;      // store the double
        return Ok(());
    }
    if op == "real_to_int_trunc" || op == "real_to_int_floor" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_fp_operand(asm, alloc, Reg::X0, src)?; // f64 → D0
        // Round in place so the round-trip check compares integral values.
        if op == "real_to_int_floor" {
            asm.frintm(Reg::X0, Reg::X0);           // D0 = floor(D0)  (round to −∞)
        } else {
            asm.frintz(Reg::X0, Reg::X0);           // D0 = trunc(D0)  (round to zero)
        }
        asm.fcvtzs(Reg::X0, Reg::X0);               // X0 = (i64) D0, saturating
        asm.scvtf(Reg::X1, Reg::X0);                // D1 = (double) X0
        asm.fcmp(Reg::X0, Reg::X1);                 // D0 vs D1
        let trap = asm.create_label();
        let ok = asm.create_label();
        asm.b_cond(Cond::Vs, trap);                 // unordered: NaN input
        asm.b_cond(Cond::Ne, trap);                 // saturated: lost the value
        asm.mov_imm64(Reg::X2, i64::MAX as u64);
        asm.cmp(Reg::X0, Reg::X2);
        asm.b_cond(Cond::Ne, ok);                   // not the +2^63 saturation
        asm.bind(trap).map_err(BackendError::from)?;
        let conv_range = interpreter_ir::exception_kind::trap_kind_id(
            interpreter_ir::exception_kind::TRAP_CONV_RANGE,
        )
        .expect("Trap.ConvRange is a built-in kind");
        emit_trap_call(asm, conv_range)?;
        asm.bind(ok).map_err(BackendError::from)?;
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;          // store the integer
        return Ok(());
    }
    // LANG83 PR6c — IEEE-754 binary64 arithmetic that never traps, and the
    // sign bit. AArch64 FP exceptions are non-trapping by default (FPCR's
    // trap-enable bits are clear), so `FDIV` of 1 by 0 is `+inf`, 0 by 0 is
    // the default NaN, and an overflow is `±inf`:
    //
    //   f64_add d <- a, b   ldr d0,[a]; ldr d1,[b]; fadd d0,d0,d1; str d0,[d]
    //   (sub/mul/div likewise — the shared `emit_fp_binop`)
    //
    // Negation and the sign test only touch bit 63, so they run on the
    // integer side, on the raw bits the stack slot already holds:
    //
    //   f64_neg d <- a      ldr x0,[a]; mov x1,#0x8000000000000000; eor x0,x0,x1; str x0,[d]
    //   f64_signbit d <- a  ldr x0,[a]; mov x1,#63; lsr x0,x0,x1; str x0,[d]   (0 or 1)
    //
    // `eor` with the sign mask is exactly IEEE `negate` (`-0.0` from `0.0`;
    // a NaN stays a NaN) — never `0.0 - x`, which loses `-0.0`. `lsr` is the
    // LOGICAL shift, so the bit arrives as 0 or 1, never -1. Every source is
    // read before `[d]` is written, so `d == a` is safe.
    if let Some(kind) = match op {
        "f64_add" => Some(FpBin::Add),
        "f64_sub" => Some(FpBin::Sub),
        "f64_mul" => Some(FpBin::Mul),
        "f64_div" => Some(FpBin::Div),
        _ => None,
    } {
        return emit_fp_binop(asm, alloc, instr, kind);
    }
    if op == "f64_neg" || op == "f64_signbit" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_f64_bits(asm, alloc, Reg::X0, src)?;   // x0 = bits of a
        if op == "f64_neg" {
            asm.mov_imm64(Reg::X1, 1u64 << 63);      // the sign mask
            asm.eor(Reg::X0, Reg::X0, Reg::X1);      // flip bit 63
        } else {
            asm.mov_imm64(Reg::X1, 63);
            asm.lsr_reg(Reg::X0, Reg::X0, Reg::X1);  // bit 63 → 0/1
        }
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }
    // LANG83 PR7b — the language-neutral float primitives, on the raw bits.
    //
    // `f64_class` is branch-free: one compare of the magnitude (the bits with
    // bit 63 shifted out) against +Infinity's bits, and three `cset`s summed:
    //
    //   class = (mag != 0) + (mag >= 0x7FF0…0) + (mag > 0x7FF0…0)
    //           ±0 → 0   finite ≠ 0 → 1   ±Infinity → 2   NaN → 3
    //
    //   ldr x0,[a]; mov x1,#1; lsl x0,x0,x1; lsr x0,x0,x1   ; x0 = mag
    //   mov x2,#0;  cmp x0,x2; cset x3,ne                    ; x3 = mag != 0
    //   mov x1,#0x7FF0000000000000; cmp x0,x1
    //   cset x2,hs; add x3,x3,x2                             ; + (mag >= inf)
    //   cset x2,hi; add x3,x3,x2                             ; + (mag >  inf)
    //   str x3,[d]
    //
    // (`cset` and a plain `add` leave the flags alone, so one `cmp` feeds
    // both unsigned tests.)
    //
    // `f64_digits` / `f64_exp10` call the native runtime's shortest-digits
    // search (`twig_runtime.c`, the PR6a C digit core): the bits in `x0`, the
    // integer result back in `x0`:
    //
    //   ldr x0,[a]; bl __twig_f64_digits; str x0,[d]
    if op == "f64_class" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_f64_bits(asm, alloc, Reg::X0, src)?;   // x0 = bits of a
        asm.mov_imm64(Reg::X1, 1);
        asm.lsl_reg(Reg::X0, Reg::X0, Reg::X1);     // drop the sign bit…
        asm.lsr_reg(Reg::X0, Reg::X0, Reg::X1);     // …x0 = magnitude
        asm.mov_imm64(Reg::X2, 0);
        asm.cmp(Reg::X0, Reg::X2);
        asm.cset(Reg::X3, Cond::Ne);                // x3 = mag != 0
        asm.mov_imm64(Reg::X1, 0x7FF0_0000_0000_0000);
        asm.cmp(Reg::X0, Reg::X1);
        asm.cset(Reg::X2, Cond::Hs);                // unsigned >=
        asm.add(Reg::X3, Reg::X3, Reg::X2);
        asm.cset(Reg::X2, Cond::Hi);                // unsigned >
        asm.add(Reg::X3, Reg::X3, Reg::X2);
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X3, Reg::Sp, slot)?;
        return Ok(());
    }
    if op == "f64_digits" || op == "f64_exp10" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_f64_bits(asm, alloc, Reg::X0, src)?;   // x0 = bits of a
        asm.bl_external(format!("__twig_{op}"));
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }
    // AL8 sqrt — `FSQRT Dd, Dn` (single hardware FP instruction, no libm).
    //   f64_sqrt dest <- src  →  ldr_d D0,[src]; fsqrt D0,D0; str_d D0,[dest]
    // NaN propagates; negative input → NaN (IEEE-754 / matches VM `f64::sqrt`).
    if op == "f64_sqrt" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr("f64_sqrt needs srcs[0]".into()))?;
        load_fp_operand(asm, alloc, Reg::X0, src)?; // f64 → D0
        asm.fsqrt(Reg::X0, Reg::X0);               // D0 = sqrt(D0)
        let slot = alloc.slot_of(dest);
        asm.str_d(Reg::X0, Reg::Sp, slot)?;        // store the result as f64
        return Ok(());
    }
    // BA-pow — `BL pow` (libm two-argument power, no hardware opcode).
    //   f64_pow dest <- base, exp  →  ldr_d D0,[base]; ldr_d D1,[exp]; BL pow; str_d D0,[dest]
    // AAPCS64: first FP arg in D0, second in D1; result in D0.
    if op == "f64_pow" {
        let dest = require_dest(instr)?;
        let base = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr("f64_pow needs srcs[0]".into()))?;
        let exp_ = instr.srcs.get(1)
            .ok_or_else(|| BackendError::MalformedInstr("f64_pow needs srcs[1]".into()))?;
        load_fp_operand(asm, alloc, Reg::X0, base)?; // D0 = base
        load_fp_operand(asm, alloc, Reg::X1, exp_)?; // D1 = exp
        asm.bl_external("pow");                       // D0 = pow(D0, D1)
        let slot = alloc.slot_of(dest);
        asm.str_d(Reg::X0, Reg::Sp, slot)?;          // store the result as f64
        return Ok(());
    }

    // AL8 transcendentals — sin/cos/ln/exp via libm (AAPCS64: D0 → BL → D0).
    //
    // ALGOL 60 calls these `sin`, `cos`, `ln`, `exp` but libm uses `log` for
    // natural log.  The AAPCS64 FP calling convention passes the first f64
    // argument in D0 and returns the f64 result in D0, matching the ldr_d /
    // str_d pattern already used by f64_sqrt (but with a BL instead of fsqrt).
    //
    // libm is pre-linked on both macOS (`-lSystem` includes libm) and Linux
    // (`-lm`) — see twig-aot/src/lib.rs.  The BL placeholder is resolved by
    // the AOT cross-function linker at link time.
    if matches!(op, "f64_sin" | "f64_cos" | "f64_ln" | "f64_exp" | "f64_atan" | "f64_tan") {
        let libm_sym = match op {
            "f64_sin"  => "sin",
            "f64_cos"  => "cos",
            "f64_ln"   => "log",  // libm natural log is `log`, not `ln`
            "f64_exp"  => "exp",
            "f64_atan" => "atan",
            "f64_tan"  => "tan",
            _ => unreachable!(),
        };
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(
                format!("{op} needs srcs[0]")))?;
        load_fp_operand(asm, alloc, Reg::X0, src)?; // f64 argument → D0
        asm.bl_external(libm_sym);                   // BL sin/cos/log/exp
        let slot = alloc.slot_of(dest);
        asm.str_d(Reg::X0, Reg::Sp, slot)?;         // store f64 result
        return Ok(());
    }

    // ---- add/sub/mul (typed) --------------------------------------------
    for (prefix, kind) in &[("add_", BinKind::Add), ("sub_", BinKind::Sub), ("mul_", BinKind::Mul)] {
        if let Some(ty) = op.strip_prefix(*prefix) {
            return emit_binop(asm, alloc, instr, *kind, ty);
        }
    }

    // ---- comparisons -----------------------------------------------------
    if let Some(rest) = op.strip_prefix("cmp_") {
        let (rel, ty) = parse_cmp_suffix(rest)
            .ok_or_else(|| BackendError::MalformedInstr(format!("bad cmp mnemonic: {op}")))?;
        return emit_cmp(asm, alloc, instr, rel, ty);
    }

    // ---- call  callee_name, arg0, arg1, … ----------------------------------
    //
    // IIR/CIR `call` layout:
    //   op = "call", dest = Some(result_var), srcs = [Var(fn_name), Var(a0), …]
    //
    // AAPCS64 calling convention:
    //   1. Load each argument from its stack slot into x0..x7.
    //   2. Emit `BL <target_label>`.
    //   3. After the call returns, store x0 (return value) to dest's stack slot.
    //
    // The stack-spill allocator stores all values in fixed `[sp, #slot]`
    // locations, so there are no in-register live values to save around the
    // call.  The saved `fp` and `lr` are already on the stack (via `stp` in
    // the prologue) and therefore survive the callee's prologue/epilogue.
    //
    // Self-recursive calls (callee == current function) are supported by
    // resolving `fn_name` against the `labels` map (which includes a
    // binding for `fn_name` → the function body entry label, added in
    // `compile_inner`).
    //
    // Cross-function calls (callee != current function, i.e. mutual recursion
    // or calls to other module functions) are not yet supported in V1 because
    // each function is compiled independently into a separate byte buffer; the
    // relative offset to the callee is not known at instruction-emit time.
    if op == "call" {
        // srcs[0] = Var(callee_name), srcs[1..] = arguments
        let callee_name = match instr.srcs.first() {
            Some(CIROperand::Var(name)) => name.as_str(),
            _ => return Err(BackendError::MalformedInstr(
                "call: srcs[0] must be Var(function_name)".into()
            )),
        };
        let arg_srcs = &instr.srcs[1..];
        if arg_srcs.len() > 8 {
            return Err(BackendError::UnsupportedOp(format!(
                "call: too many arguments ({}) — AAPCS64 supports at most 8 register args",
                arg_srcs.len()
            )));
        }

        // Step 1 — load arguments into x0..x7.
        // We collect (arg_reg, stack_slot) pairs first to detect any overlap
        // between an argument's src slot and an earlier argument's destination
        // register.  With stack-spill allocation, all values are already on
        // the stack, so we can load them sequentially without aliasing issues
        // as long as we process them left-to-right.
        const ARG_REGS: [Reg; 8] = [
            Reg::X0, Reg::X1, Reg::X2, Reg::X3,
            Reg::X4, Reg::X5, Reg::X6, Reg::X7,
        ];
        for (i, src) in arg_srcs.iter().enumerate() {
            load_operand(asm, alloc, ARG_REGS[i], src)?;
        }

        // Step 2 — branch-with-link to the callee.
        //
        // Self-recursive calls: `fn_name` == the current function name, and
        // compile_inner bound `fn_name` as a label at the function body entry
        // (after the prologue parameter-spill) so BL re-enters the function.
        //
        // Cross-function calls: emit a placeholder `BL #0` and record an
        // `ExternalReloc` so the multi-function AOT linker can patch the offset
        // after all function binaries are concatenated.
        if callee_name == fn_name {
            let target_id = *labels.get(callee_name).ok_or_else(|| {
                BackendError::MalformedInstr(format!("call: no label for '{callee_name}'"))
            })?;
            asm.bl(target_id);
        } else {
            // Cross-function call: placeholder BL (offset will be patched by linker).
            asm.bl_external(callee_name);
        }

        // Step 3 — save return value from x0 to the destination stack slot.
        if let Some(dest) = &instr.dest {
            let slot = alloc.slot_of(dest);
            asm.str_(Reg::X0, Reg::Sp, slot)?;
        }

        return Ok(());
    }

    // ── LANG83 PR1b: floor division and `trap` ──────────────────────────────
    //
    // Type-first names (never `div_floor`), so the `div_` prefix arm below can
    // never claim them as a truncating SDIV.
    if op == "i64_div_floor" || op == "i64_mod_floor" {
        return emit_floor_divmod(asm, alloc, instr, op == "i64_mod_floor");
    }
    // ── LANG83 PR4: overflow-checked arithmetic ─────────────────────────────
    //
    // Matched by full name before the `add_`/`sub_`/`mul_`/`neg_` prefix arms
    // (which wrap); the type-first names keep those arms from claiming them.
    if matches!(op, "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf") {
        return emit_checked_arith(asm, alloc, instr);
    }
    if op == "trap" {
        // IIR `trap "<kind>"` arrives as `trap Var("<kind>")`; only a kind in
        // the closed table has a stable id.
        let kind = instr.srcs.first().and_then(CIROperand::as_var)
            .ok_or_else(|| BackendError::MalformedInstr("trap needs srcs[0]=kind".into()))?;
        let id = interpreter_ir::exception_kind::trap_kind_id(kind)
            .ok_or_else(|| BackendError::MalformedInstr(format!("trap: unregistered kind {kind:?}")))?;
        emit_trap_call(asm, id)?;
        return Ok(());
    }

    // ── LANG38 additions ─────────────────────────────────────────────────────

    // ---- div_<ty> dest = a / b -------------------------------------------
    //
    // Signed types (i*): SDIV.  Unsigned types (u*): UDIV.
    // Division by zero produces 0 per the ARM architecture spec — no trap.
    //
    // The type suffix drives signed/unsigned:
    //   "i64" → sdiv   "u64" → udiv   etc.
    if let Some(_ty) = op.strip_prefix("div_") {
        return emit_div(asm, alloc, instr, _ty, false);
    }

    // ---- mod_<ty> dest = a % b -------------------------------------------
    //
    // Modulo via divide-then-multiply-subtract:
    //   sdiv/udiv X2, X0, X1     ; X2 = a / b
    //   msub      X0, X2, X1, X0 ; X0 = X0 - X2*X1  =  a mod b
    //
    // This uses X2 as an additional scratch register.  With the stack-spill
    // allocator every value lives in a fixed stack slot, so X2 is never
    // "live" between instructions — borrowing it here is safe.
    if let Some(_ty) = op.strip_prefix("mod_") {
        return emit_div(asm, alloc, instr, _ty, true);
    }

    // ---- and_<ty> / or_<ty> / xor_<ty> dest = a OP b --------------------
    //
    // Logical binary operations — type suffix is informational only; the
    // operation is always 64-bit word-level (same as add/sub/mul).
    for (prefix, kind) in &[("and_", BitwiseKind::And), ("or_", BitwiseKind::Or), ("xor_", BitwiseKind::Xor)] {
        if let Some(ty) = op.strip_prefix(*prefix) {
            return emit_bitwise(asm, alloc, instr, *kind, ty);
        }
    }

    // ---- shl_<ty> / shr_<ty>  dest = a SHIFT b ---------------------------
    //
    // Variable-amount shifts.  `shr_<ty>` emits ASRV (arithmetic, sign-
    // extending) for signed types and LSRV (logical, zero-filling) for
    // unsigned ones.  Both clamp the shift amount to 0..63 per the ARM spec.
    if let Some(ty) = op.strip_prefix("shl_") {
        return emit_shift(asm, alloc, instr, ShiftKind::Lsl, ty);
    }
    if let Some(ty) = op.strip_prefix("shr_") {
        let kind = if is_signed_ty(ty) { ShiftKind::Asr } else { ShiftKind::Lsr };
        return emit_shift(asm, alloc, instr, kind, ty);
    }

    // ---- neg_f64 dest = -src  (flip the IEEE-754 sign bit) --------------
    //
    // An f64 sits in its stack slot as raw bits, so a two's-complement `NEG`
    // would corrupt it: 2.5 (0x4004…) would become 0xBFFC… = −1.75, and
    // +0.0 would stay +0.0 instead of becoming −0.0. IEEE negation flips only
    // bit 63: `LDR X0,[src]; MOV X1,#1<<63; EOR X0,X0,X1; STR X0,[dst]`.
    // X0/X1 are the same scratch registers the integer arms borrow.
    if op == "neg_f64" {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        match src {
            // A folded float constant: materialise its bits directly.
            CIROperand::Float(f) => asm.mov_imm64(Reg::X0, f.to_bits()),
            CIROperand::Var(_) => load_operand(asm, alloc, Reg::X0, src)?,
            other => return Err(BackendError::MalformedInstr(format!(
                "neg_f64 operand must be a Var or Float, got {other:?}"))),
        }
        asm.mov_imm64(Reg::X1, 1u64 << 63);
        asm.eor(Reg::X0, Reg::X0, Reg::X1);
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // ---- neg_<ty> dest = -src  (two's-complement negate) -----------------
    if let Some(ty) = op.strip_prefix("neg_") {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_operand(asm, alloc, Reg::X0, src)?;
        asm.neg_(Reg::X0, Reg::X0);
        mask_narrow_x0(asm, ty); // E2: -x mod 2ⁿ for narrow widths
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // ---- not_<ty> dest = ~src  (bitwise NOT) -----------------------------
    if let Some(ty) = op.strip_prefix("not_") {
        let dest = require_dest(instr)?;
        let src = instr.srcs.first()
            .ok_or_else(|| BackendError::MalformedInstr(format!("{op} needs srcs[0]")))?;
        load_operand(asm, alloc, Reg::X0, src)?;
        asm.mvn(Reg::X0, Reg::X0);
        mask_narrow_x0(asm, ty); // E2: ~x flips only the low n bits for a uⁿ
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // ---- global_load Str("name") → dest  (LANG39) -------------------------
    //
    // Materialise the address of `_twig_globals` via ADRP+ADD (to be patched
    // by the Mach-O linker), then load the 8-byte value at slot*8.
    //
    // CIR encoding after aot_specialise:
    //   srcs[0] = Var("name")  (Str("name") was lifted to Var by CIROperand::From)
    //   dest    = Some("%v")
    //
    // ARM64 sequence (4 instructions):
    //   ADRP X1, _twig_globals@PAGE    ; placeholder, patched by ld
    //   ADD  X1, X1, _twig_globals@PAGEOFF ; placeholder, patched by ld
    //   LDR  X0, [X1, #slot*8]         ; load value from global slot
    //   STR  X0, [SP, #dest_slot]      ; spill to stack frame
    if op == "global_load" {
        let name = instr.srcs.first().and_then(CIROperand::as_var)
            .ok_or_else(|| BackendError::MalformedInstr("global_load: srcs[0] must be Var(name)".into()))?;
        let slot = global_slots.get(name)
            .copied()
            .ok_or_else(|| BackendError::MalformedInstr(format!("global_load: unknown global '{name}'")))?;
        let dest = require_dest(instr)?;

        // ADRP X1, #0  (ARM64_RELOC_PAGE21 target)
        let adrp_word = asm.adrp_placeholder(Reg::X1);
        // ADD  X1, X1, #0  (ARM64_RELOC_PAGEOFF12 target)
        let add_word = asm.len_words();
        asm.add_imm(Reg::X1, Reg::X1, 0)?;
        global_relocs.push(GlobalWordReloc { adrp_word, add_word });

        // LDR X0, [X1, #slot*8]
        //
        // Guard against slot indices that would overflow the ARM64 12-bit
        // unsigned offset field.  For 64-bit (8-byte) accesses the LDR
        // immediate is encoded in units of 8, so the maximum representable
        // offset is 0xFFF * 8 = 32,760 bytes → 4,095 slots.  Silently
        // truncating a large slot to u32 would produce a machine instruction
        // that reads from the wrong address at runtime.
        const MAX_GLOBAL_SLOT: usize = 4_095;
        if slot > MAX_GLOBAL_SLOT {
            return Err(BackendError::MalformedInstr(format!(
                "global_load: slot index {slot} exceeds ARM64 12-bit LDR offset limit \
                 (max {MAX_GLOBAL_SLOT} slots)"
            )));
        }
        let byte_offset: u32 = (slot * 8)
            .try_into()
            .map_err(|_| BackendError::MalformedInstr(
                format!("global_load: slot byte offset overflows u32 (slot={slot})")
            ))?;
        asm.ldr(Reg::X0, Reg::X1, byte_offset)?;

        // Spill to dest's stack slot
        let d = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, d)?;
        return Ok(());
    }

    // ---- global_store Str("name"), src  (LANG39) --------------------------
    //
    // Load the value from the stack frame, then store it into the global slot.
    //
    // CIR encoding:
    //   srcs[0] = Var("name")   (global name, lifted from Str)
    //   srcs[1] = Var("%v")     (value to write)
    //
    // ARM64 sequence (4 instructions):
    //   LDR  X0, [SP, #val_slot]        ; load value from stack frame
    //   ADRP X1, _twig_globals@PAGE     ; placeholder, patched by ld
    //   ADD  X1, X1, _twig_globals@PAGEOFF ; placeholder, patched by ld
    //   STR  X0, [X1, #slot*8]          ; write to global slot
    if op == "global_store" {
        let name = instr.srcs.first().and_then(CIROperand::as_var)
            .ok_or_else(|| BackendError::MalformedInstr("global_store: srcs[0] must be Var(name)".into()))?;
        let slot = global_slots.get(name)
            .copied()
            .ok_or_else(|| BackendError::MalformedInstr(format!("global_store: unknown global '{name}'")))?;
        let val_src = instr.srcs.get(1)
            .ok_or_else(|| BackendError::MalformedInstr("global_store: needs srcs[1]=value".into()))?;

        // Load value from caller's stack slot into X0.
        load_operand(asm, alloc, Reg::X0, val_src)?;

        // ADRP X1, #0  (ARM64_RELOC_PAGE21 target)
        let adrp_word = asm.adrp_placeholder(Reg::X1);
        // ADD  X1, X1, #0  (ARM64_RELOC_PAGEOFF12 target)
        let add_word = asm.len_words();
        asm.add_imm(Reg::X1, Reg::X1, 0)?;
        global_relocs.push(GlobalWordReloc { adrp_word, add_word });

        // STR X0, [X1, #slot*8]
        //
        // Same 4,095-slot limit as global_load — ARM64 12-bit unsigned offset.
        const MAX_GLOBAL_SLOT_STORE: usize = 4_095;
        if slot > MAX_GLOBAL_SLOT_STORE {
            return Err(BackendError::MalformedInstr(format!(
                "global_store: slot index {slot} exceeds ARM64 12-bit STR offset limit \
                 (max {MAX_GLOBAL_SLOT_STORE} slots)"
            )));
        }
        let byte_offset: u32 = (slot * 8)
            .try_into()
            .map_err(|_| BackendError::MalformedInstr(
                format!("global_store: slot byte offset overflows u32 (slot={slot})")
            ))?;
        asm.str_(Reg::X0, Reg::X1, byte_offset)?;
        // global_store has no dest.
        return Ok(());
    }

    // ── LANG40 — io_out: print integer to stdout ──────────────────────────────
    //
    // CIR encoding:
    //   op    = "io_out"
    //   dest  = None  (void side-effect)
    //   srcs  = [Var(val_reg)]  (the i64 value to print)
    //
    // The backend emits:
    //   LDR X0, [SP, #val_slot]      ; load value → first AAPCS64 arg reg
    //   BL  __twig_print_i64         ; placeholder; patched by cross-fn linker
    //
    // `__twig_print_i64` is a self-contained helper injected into the text
    // section by `twig-aot::compile_module_to_text_raw` whenever this reloc
    // appears.  It converts x0 (i64) to decimal ASCII and writes to fd 1 via
    // the macOS write(2) syscall (x16=4, SVC #0x80), followed by '\n'.
    //
    // No dest register is written — io_out is a pure side-effecting call.
    if op == "io_out" {
        if instr.srcs.is_empty() {
            return Err(BackendError::MalformedInstr("io_out needs 1 src".into()));
        }
        // Load the integer value into X0 (first AAPCS64 argument register).
        load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
        // Emit a placeholder BL that the AOT linker resolves to the helper.
        asm.bl_external("__twig_print_i64");
        return Ok(());
    }

    // ── LANG75 — call_builtin "<name>", <args> ─────────────────────────────────
    //
    // Generic dispatch to runtime helpers.  Look `name` up in the V1
    // helper table, validate arg count, marshal args into x0..x7 per
    // AAPCS64, emit `BL __twig_<name>` (placeholder; linker patches).
    // If the helper returns, store x0 into the dest slot.
    //
    // `io_out v` is sugar for `call_builtin "print_i64", v` and stays
    // in the dispatch above for backwards compatibility with frontends
    // and existing tests that emit `io_out` directly.
    //
    // Unknown helper names → `BackendError::MalformedInstr` — the spec's
    // "BackendRefused" (soft refusal, not a panic).
    if op == "call_builtin" {
        let name = match instr.srcs.first() {
            Some(CIROperand::Var(s)) => s.as_str(),
            _ => return Err(BackendError::MalformedInstr(
                "call_builtin: srcs[0] must be Var(helper_name)".into(),
            )),
        };
        let sig = lookup_builtin(name).ok_or_else(|| {
            BackendError::MalformedInstr(format!(
                "call_builtin: unknown helper '{name}' (V1 table: {})",
                v1_builtin_names().join(", "),
            ))
        })?;
        let arg_srcs = &instr.srcs[1..];
        if arg_srcs.len() != sig.n_args {
            return Err(BackendError::MalformedInstr(format!(
                "call_builtin '{name}': expected {} arg(s), got {}",
                sig.n_args, arg_srcs.len(),
            )));
        }
        if sig.returns && instr.dest.is_none() {
            return Err(BackendError::MalformedInstr(format!(
                "call_builtin '{name}': returns a value but dest is None",
            )));
        }
        if !sig.returns && instr.dest.is_some() {
            return Err(BackendError::MalformedInstr(format!(
                "call_builtin '{name}': returns void but dest is Some",
            )));
        }
        // AAPCS64 supplies 8 GPR arg slots — every builtin's arity fits (max is 3, for
        // `gc_register_ref_array_kind`), so `ARG_REGS[i]` is always in range.
        const ARG_REGS: [Reg; 8] = [
            Reg::X0, Reg::X1, Reg::X2, Reg::X3,
            Reg::X4, Reg::X5, Reg::X6, Reg::X7,
        ];
        for (i, src) in arg_srcs.iter().enumerate() {
            load_operand(asm, alloc, ARG_REGS[i], src)?;
        }
        // Two runtime families share this dispatch, distinguished by name
        // prefix so the emitted linker symbol matches what the runtime exports:
        //   - the **twig** runtime (`twig_runtime.c`) exports `__twig_<name>`
        //     (`print_i64`, `getchar`, `str_eq`, `gc_alloc`, …).
        //   - the **dyn** value runtime (`dynval_runtime.c`) exports `__dyn_<name>`
        //     for the tagged-value builtins, whose IIR names already carry the
        //     `dyn_` namespace (`dyn_pair_new` → `__dyn_pair_new`, `dyn_tag` →
        //     `__dyn_tag`). So a `dyn_*` builtin is just `__` + name;
        //     everything else is `__twig_` + name.
        let symbol = match name {
            "alloc_bytes" => "__twig_alloc_byte_buffer".into(),
            _ if name.starts_with("dyn_") => format!("__{name}"),
            _ => format!("__twig_{name}"),
        };
        asm.bl_external(&symbol);
        if sig.returns {
            if let Some(dest) = &instr.dest {
                let slot = alloc.slot_of(dest);
                asm.str_(Reg::X0, Reg::Sp, slot)?;
            }
        }
        return Ok(());
    }

    // LANG76 byte buffers use the same checked runtime on both native ISAs.
    // Their handles and indices are plain machine words. Only the runtime can
    // validate the live allocation and its size before touching a byte.
    let (name, arity, returns) = match op {
        "alloc_bytes" => ("__twig_alloc_byte_buffer", 1, true),
        "load_byte" => ("__twig_load_byte", 2, true),
        "store_byte" => ("__twig_store_byte", 3, false),
        _ => ("", 0, false),
    };
    if arity != 0 {
        if instr.srcs.len() != arity || instr.dest.is_some() != returns {
            return Err(BackendError::MalformedInstr(format!(
                "{op}: expected {arity} operands and destination required = {returns}"
            )));
        }
        for (reg, src) in [Reg::X0, Reg::X1, Reg::X2].into_iter().zip(&instr.srcs) {
            load_operand(asm, alloc, reg, src)?;
        }
        asm.bl_external(name);
        if let Some(dest) = &instr.dest {
            asm.str_(Reg::X0, Reg::Sp, alloc.slot_of(dest))?;
        }
        return Ok(());
    }

    // ── LANG-FULL E5 — bounds-checked arrays (static, length-prefixed) ─────────
    //
    // An array is a single GC block laid out as `[i64 length]
    // [elem 0][elem 1]…`; the IIR *handle* is the block base. The native target
    // has no managed runtime, so `array_get`/`array_set` emit an EXPLICIT
    // unsigned bounds compare and trap with `udf` — the aarch64 twin of the LLVM
    // `icmp uge`+`llvm.trap` and WASM `i64.ge_u`+`unreachable` lowerings.

    // The runtime checks the signed count, allocates the full block, and writes
    // the header. Native elements are all 8 bytes wide. twig-aot selects
    // `alloc_ref_array` before type erasure when the element words need tracing.
    if op == "alloc_array" || op == "alloc_ref_array" {
        let dest = require_dest(instr)?;
        let count_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr(format!("{op}: needs srcs[0]=count"))
        })?;
        load_operand(asm, alloc, Reg::X0, count_src)?;
        let allocator = if op == "alloc_ref_array" {
            "__twig_alloc_ref_array"
        } else {
            asm.mov_imm64(Reg::X1, 8);
            "__twig_alloc_array"
        };
        asm.bl_external(allocator);
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // `array_len <handle> -> <dest>` — load the i64 length header at `[base+0]`.
    if op == "array_len" {
        let dest = require_dest(instr)?;
        let h_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr("array_len: needs srcs[0]=handle".into())
        })?;
        load_operand(asm, alloc, Reg::X0, h_src)?;
        asm.ldr(Reg::X0, Reg::X0, 0)?;
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // `array_get <handle>, <idx> -> <dest>` (ty = element). Bounds-check then load.
    //   x0=base ; x1=idx ; x2=[base] (len) ; cmp idx,len ; b.lo ok ; udf ; ok:
    //   x1 = idx<<3 ; x0 = base+x1 ; ldr x0,[x0,#8] ; str x0,[sp,dest]
    if op == "array_get" {
        let dest = require_dest(instr)?;
        let h_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr("array_get: needs srcs[0]=handle".into())
        })?;
        let i_src = instr.srcs.get(1).ok_or_else(|| {
            BackendError::MalformedInstr("array_get: needs srcs[1]=idx".into())
        })?;
        let elem_size = native_array_elem_size(&instr.ty)?;
        load_operand(asm, alloc, Reg::X0, h_src)?;
        load_operand(asm, alloc, Reg::X1, i_src)?;
        asm.ldr(Reg::X2, Reg::X0, 0)?; // length
        asm.cmp(Reg::X1, Reg::X2); // idx - len
        let ok = asm.create_label();
        asm.b_cond(Cond::Lo, ok); // idx <u len → in bounds, skip trap
        asm.udf(0xDEAD);
        asm.bind(ok).map_err(BackendError::from)?;
        asm.mov_imm64(Reg::X3, elem_size.trailing_zeros() as u64);
        asm.lsl_reg(Reg::X1, Reg::X1, Reg::X3); // idx*elem_size
        asm.add(Reg::X0, Reg::X0, Reg::X1); // base + idx*size
        asm.ldr(Reg::X0, Reg::X0, 8)?; // element (past the 8-byte header)
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // `array_set <handle>, <idx>, <val>` (no dest, ty = element). Bounds-check, store.
    //
    // Reload the original array handle and value for the write barrier.
    // The element address in X0 is interior to the array. The barrier
    // needs the exact allocation base and accepts arbitrary child words.
    if op == "array_set" {
        if instr.dest.is_some() {
            return Err(BackendError::MalformedInstr("array_set: must not have a dest".into()));
        }
        let h_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr("array_set: needs srcs[0]=handle".into())
        })?;
        let i_src = instr.srcs.get(1).ok_or_else(|| {
            BackendError::MalformedInstr("array_set: needs srcs[1]=idx".into())
        })?;
        let v_src = instr.srcs.get(2).ok_or_else(|| {
            BackendError::MalformedInstr("array_set: needs srcs[2]=val".into())
        })?;
        let elem_size = native_array_elem_size(&instr.ty)?;
        load_operand(asm, alloc, Reg::X0, h_src)?;
        load_operand(asm, alloc, Reg::X1, i_src)?;
        asm.ldr(Reg::X2, Reg::X0, 0)?; // length
        asm.cmp(Reg::X1, Reg::X2);
        let ok = asm.create_label();
        asm.b_cond(Cond::Lo, ok);
        asm.udf(0xDEAD);
        asm.bind(ok).map_err(BackendError::from)?;
        asm.mov_imm64(Reg::X3, elem_size.trailing_zeros() as u64);
        asm.lsl_reg(Reg::X1, Reg::X1, Reg::X3); // idx*elem_size
        asm.add(Reg::X0, Reg::X0, Reg::X1); // base + idx*size
        load_operand(asm, alloc, Reg::X2, v_src)?;
        asm.str_(Reg::X2, Reg::X0, 8)?; // store past the header
        // Reload the array's BASE handle (not the clobbered X0, now an interior
        // element address) and the stored value fresh from their stack slots —
        // see this op's own doc comment above for why an interior pointer here
        // would be unsound as the barrier's `parent` argument.
        load_operand(asm, alloc, Reg::X0, h_src)?;
        load_operand(asm, alloc, Reg::X1, v_src)?;
        asm.bl_external("__twig_gc_write_barrier");
        return Ok(());
    }

    // ---- Heap cons cells (lispy `ref<LispyPair>`) — L3b -------------------
    //
    // `iir_builtin_lowering::lower_heap_builtins` rewrites a Lisp frontend's
    // `call_builtin "cons"/"car"/"cdr"/"null?"` into these word-granular heap
    // ops.  A pair is a **2-word (16-byte) cell**: field 0 = car/head,
    // field 1 = cdr/tail.  It is allocated via the `alloc` op immediately
    // below — the GC-managed, movable `{0,8}` pair kind (`__twig_gc_alloc_pair`),
    // not the old `__twig_alloc_bytes` — and fields are read/written with plain
    // 64-bit loads/stores at byte offset `idx*8`.  Values are **raw 64-bit
    // words** — no NaN-boxing — so a cons-of-integers program round-trips
    // exactly: `(CAR (CONS 7 9))` allocates a cell, stores 7/9, loads field
    // 0, and returns the raw `7`.  Traced and reclaimed by gc-core (see the
    // `alloc` op's doc comment below for the allocator choice) — not leaked.

    // `alloc [<size>] -> <dest>` — allocate a GC-managed heap object.
    //
    // Pairs keep their precise two-word tracing layout. Other native
    // cells carry the same access class and keep conservative tracing.
    if op == "alloc" {
        let dest = require_dest(instr)?;
        let explicit_size: Option<u64> = match instr.srcs.first() {
            Some(CIROperand::Int(n)) if *n > 0 => Some(*n as u64),
            _ => None,
        };
        // The default (no explicit size) allocation is a **2-word LispyPair** —
        // the record/union constructor cell, always a pair of boxed `any` fields
        // (§ emit_record_def types its params `any`). Allocate it under the
        // MOVABLE `{0,8}` pair kind via `__twig_gc_alloc_pair` so the compacting
        // collector can relocate records precisely, instead of the kind-0
        // `__twig_gc_alloc` which pins them conservatively. An explicit non-pair
        // size keeps the conservative kind-0 path (its field layout is unknown
        // here, so a precise ref-map would be unsound).
        match explicit_size {
            None | Some(16) => {
                asm.bl_external("__twig_gc_alloc_pair"); // movable {0,8} pair, no arg
            }
            Some(size_bytes) => {
                asm.mov_imm64(Reg::X0, size_bytes);
                asm.bl_external("__twig_gc_alloc_cell");
            }
        }
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // The checked store owns both the write and the collector barrier.
    if op == "field_store" {
        if instr.dest.is_some() {
            return Err(BackendError::MalformedInstr(
                "field_store: must not have a dest".into(),
            ));
        }
        let ptr_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr("field_store: needs srcs[0]=ptr".into())
        })?;
        let index = field_index(instr, 1)?;
        let val_src = instr.srcs.get(2).ok_or_else(|| {
            BackendError::MalformedInstr("field_store: needs srcs[2]=value".into())
        })?;
        load_operand(asm, alloc, Reg::X0, ptr_src)?;
        asm.mov_imm64(Reg::X1, index);
        load_operand(asm, alloc, Reg::X2, val_src)?;
        asm.bl_external("__twig_store_field");
        return Ok(());
    }

    if op == "field_load" {
        let dest = require_dest(instr)?;
        let ptr_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr("field_load: needs srcs[0]=ptr".into())
        })?;
        let index = field_index(instr, 1)?;
        load_operand(asm, alloc, Reg::X0, ptr_src)?;
        asm.mov_imm64(Reg::X1, index);
        asm.bl_external("__twig_load_field");
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // `is_null <x> -> <dest>` — `dest = (x == 0)` (nil is the 0 word).
    if op == "is_null" {
        let dest = require_dest(instr)?;
        let x_src = instr.srcs.first().ok_or_else(|| {
            BackendError::MalformedInstr("is_null: needs srcs[0]".into())
        })?;
        load_operand(asm, alloc, Reg::X0, x_src)?;
        asm.mov_imm64(Reg::X1, 0);
        asm.cmp(Reg::X0, Reg::X1);
        asm.cset(Reg::X0, Cond::Eq);
        let slot = alloc.slot_of(dest);
        asm.str_(Reg::X0, Reg::Sp, slot)?;
        return Ok(());
    }

    // `safepoint` — IIR back-edge / function-entry GC check.
    //
    // Lowers to a call to `__twig_gc_safepoint()` which triggers a GC
    // cycle when gc_live_bytes >= gc_threshold.  No arguments, no return
    // value, no dest register — the call clobbers X0-X7 + X30 per AAPCS64,
    // but the callee-save convention means live slots on the stack are
    // unaffected.  We do not need to save/restore anything because the frame
    // allocator already spilled all live values before the safepoint.
    if op == "safepoint" {
        asm.bl_external("__twig_gc_safepoint");
        return Ok(());
    }

    // Anything else is unsupported — caller should fall back.
    Err(BackendError::UnsupportedOp(op.to_string()))
}

/// Validate the native lowerer's existing literal field-index form.
fn field_index(instr: &CIRInstr, i: usize) -> Result<u64, BackendError> {
    match instr.srcs.get(i) {
        Some(CIROperand::Int(n)) if (0..=4095).contains(n) => Ok(*n as u64),
        Some(CIROperand::Int(n)) if *n >= 0 => Err(BackendError::MalformedInstr(format!(
            "{}: field index {n} is out of range",
            instr.op
        ))),
        _ => Err(BackendError::MalformedInstr(format!(
            "{}: field index at srcs[{i}] must be a non-negative integer literal",
            instr.op
        ))),
    }
}

#[derive(Debug, Clone, Copy)]
enum BinKind { Add, Sub, Mul }

/// LANG-FULL E2 (native-AOT leg): the bit-width of a narrow **unsigned** type,
/// or `None` for full-width / signed / non-integer types.
///
/// Native registers are 64-bit, so a `u8` add of `200 + 100` computes `300` in
/// the register — the high bits are *not* dropped the way a real 8-bit machine
/// would.  To make narrow-width arithmetic *wrap* (mod 2ⁿ) like the other
/// backends already do (vm-core, jit-core, wasm, jvm, cil), we mask the result
/// down to its declared width with a follow-up `AND`.  Only unsigned widths are
/// masked here; signed narrow types (`i8`/`i16`/`i32`) need sign-extension, not
/// a plain mask, and no current frontend emits them — left out of scope.
fn narrow_unsigned_bits(ty: &str) -> Option<u32> {
    match ty {
        "u4"  => Some(4),
        "u8"  => Some(8),
        "u16" => Some(16),
        "u32" => Some(32),
        _ => None, // u64 / i* / f* / bool / void — no masking
    }
}

/// Mask the value in `X0` down to `ty`'s width, in place, when `ty` is a narrow
/// unsigned type.  Uses `X2` as a scratch register for the mask constant; with
/// the stack-spill allocator every live value lives in a fixed stack slot, so
/// `X2` is never live between instructions and is free to borrow.  A no-op for
/// full-width / signed / non-integer types.
fn mask_narrow_x0(asm: &mut Assembler, ty: &str) {
    if let Some(bits) = narrow_unsigned_bits(ty) {
        // bits is 4/8/16/32, so `1 << bits` never overflows u64 and the mask is
        // a valid positive constant (0xF / 0xFF / 0xFFFF / 0xFFFF_FFFF).
        let mask = (1u64 << bits) - 1;
        asm.mov_imm64(Reg::X2, mask);
        asm.and_(Reg::X0, Reg::X0, Reg::X2);
    }
}

fn emit_binop(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    kind: BinKind,
    ty: &str,
) -> Result<(), BackendError> {
    if ty == "f64" {
        // ALGOL `real` arithmetic (LANG-FULL E3): operands ride D0/D1, the op
        // is `fadd`/`fsub`/`fmul`, and the double result is `str`'d back. No
        // E2 width mask (that's integer-only).
        let fk = match kind {
            BinKind::Add => FpBin::Add,
            BinKind::Sub => FpBin::Sub,
            BinKind::Mul => FpBin::Mul,
        };
        return emit_fp_binop(asm, alloc, instr, fk);
    }
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;
    match kind {
        BinKind::Add => asm.add(Reg::X0, Reg::X0, Reg::X1),
        BinKind::Sub => asm.sub(Reg::X0, Reg::X0, Reg::X1),
        BinKind::Mul => asm.mul(Reg::X0, Reg::X0, Reg::X1),
    }
    mask_narrow_x0(asm, ty); // E2: wrap u8/u16/u32 results mod 2ⁿ
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

/// Which floating-point binary op (LANG-FULL E3).
#[derive(Debug, Clone, Copy)]
enum FpBin { Add, Sub, Mul, Div }

/// Load an `f64` operand into a D register (`Reg`'s `idx` names the D slot).
/// Frontends materialise constants into stack slots first, so an arithmetic/
/// compare operand is a `Var` — a `Float` *immediate* operand would need an
/// `fmov`/scratch-slot dance and isn't emitted on this slice.
fn load_fp_operand(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    dreg: Reg,
    op: &CIROperand,
) -> Result<(), BackendError> {
    match op {
        CIROperand::Var(name) => {
            let s = alloc.slot_of(name);
            asm.ldr_d(dreg, Reg::Sp, s)?;
            Ok(())
        }
        other => Err(BackendError::UnsupportedOp(format!(
            "f64 operand must be a Var (materialise the constant first), got {other:?}"
        ))),
    }
}

/// Load the raw 64-bit pattern of an `f64` operand into an X register
/// (LANG83 PR6c): a `Var`'s stack slot, or a float literal's `to_bits()`.
/// An integer literal is refused — reading `1` as float bits would be a
/// miscompile.
fn load_f64_bits(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    dst: Reg,
    op: &CIROperand,
) -> Result<(), BackendError> {
    match op {
        CIROperand::Var(name) => {
            let slot = alloc.slot_of(name);
            asm.ldr(dst, Reg::Sp, slot).map_err(BackendError::from)
        }
        CIROperand::Float(x) => {
            asm.mov_imm64(dst, x.to_bits());
            Ok(())
        }
        other => Err(BackendError::UnsupportedOp(format!(
            "f64 operand must be a Var or a float literal, got {other:?}"
        ))),
    }
}

/// Emit an `f64` `add`/`sub`/`mul`/`div`: `ldr d0,[a]; ldr d1,[b]; f<op> d0,d0,d1;
/// str d0,[dest]` (LANG-FULL E3). IEEE division by zero is `±inf`/`NaN` (no trap).
fn emit_fp_binop(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    kind: FpBin,
) -> Result<(), BackendError> {
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    load_fp_operand(asm, alloc, Reg::X0, &instr.srcs[0])?; // D0
    load_fp_operand(asm, alloc, Reg::X1, &instr.srcs[1])?; // D1
    match kind {
        FpBin::Add => asm.fadd(Reg::X0, Reg::X0, Reg::X1),
        FpBin::Sub => asm.fsub(Reg::X0, Reg::X0, Reg::X1),
        FpBin::Mul => asm.fmul(Reg::X0, Reg::X0, Reg::X1),
        FpBin::Div => asm.fdiv(Reg::X0, Reg::X0, Reg::X1),
    }
    let slot = alloc.slot_of(dest);
    asm.str_d(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

/// Emit an `f64` comparison: `ldr d0,[a]; ldr d1,[b]; fcmp d0,d1; cset x0,<cond>;
/// str x0,[dest]` (LANG-FULL E3). The boolean result is an `int` 0/1. FP
/// condition codes give IEEE *ordered* semantics — a NaN operand makes every
/// `<`/`<=`/`>`/`>=`/`==` false (and `!=` true).
fn emit_fp_cmp(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    rel: CmpRel,
) -> Result<(), BackendError> {
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    load_fp_operand(asm, alloc, Reg::X0, &instr.srcs[0])?; // D0
    load_fp_operand(asm, alloc, Reg::X1, &instr.srcs[1])?; // D1
    asm.fcmp(Reg::X0, Reg::X1);
    // After FCMP: less→N=1; equal→Z=1,C=1; greater→C=1; unordered→C=1,V=1.
    let cond = match rel {
        CmpRel::Eq => Cond::Eq, // Z=1
        CmpRel::Ne => Cond::Ne, // Z=0 (includes unordered)
        CmpRel::Lt => Cond::Mi, // N=1 — only ordered-less-than
        CmpRel::Le => Cond::Ls, // C=0 or Z=1 — ordered ≤
        CmpRel::Gt => Cond::Gt, // Z=0 && N==V — ordered >
        CmpRel::Ge => Cond::Ge, // N==V — ordered ≥
    };
    asm.cset(Reg::X0, cond);
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum CmpRel { Eq, Ne, Lt, Le, Gt, Ge }

/// Is a CIR type suffix compared, divided and shifted as a **signed** integer?
///
/// `i*` types are signed and `u*` types unsigned, as the names say.  `bool`
/// is signed too.  The suffix of a comparison is its *result* type when the
/// frontend gave one (`aot-core`'s `spec_type` prefers the type hint), and
/// Twig types every `<` / `string<?` result `bool` while its operands are
/// `i64`s.  Treating `bool` as unsigned made `cmp_lt_bool -1, 0` the unsigned
/// `LO` — `0xFFFF_FFFF_FFFF_FFFF < 0`, false — so natively `(< -5 0)` was
/// `#f` and `(string<? "a" "b")` (a `str_cmp` of -1 against 0) was `#f`
/// (#18453).  For genuine 0 / 1 booleans the signed and unsigned answers
/// agree, so this costs nothing there.
///
/// | suffix          | signed? | `cmp_lt -1, 0` |
/// |-----------------|---------|----------------|
/// | `i8` … `i64`    | yes     | 1 (`LT`)       |
/// | `bool`          | yes     | 1 (`LT`)       |
/// | `u8` … `u64`    | no      | 0 (`LO`)       |
fn is_signed_ty(ty: &str) -> bool {
    ty.starts_with('i') || ty == "bool"
}

fn parse_cmp_suffix(s: &str) -> Option<(CmpRel, &str)> {
    // "eq_u8" → (Eq, "u8"); "lt_i32" → (Lt, "i32"); etc.
    let (rel_str, ty) = s.split_once('_')?;
    let rel = match rel_str {
        "eq" => CmpRel::Eq, "ne" => CmpRel::Ne,
        "lt" => CmpRel::Lt, "le" => CmpRel::Le,
        "gt" => CmpRel::Gt, "ge" => CmpRel::Ge,
        _ => return None,
    };
    Some((rel, ty))
}

fn emit_cmp(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    rel: CmpRel,
    ty: &str,
) -> Result<(), BackendError> {
    if ty == "f64" {
        return emit_fp_cmp(asm, alloc, instr, rel);
    }
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;
    asm.cmp(Reg::X0, Reg::X1);

    let signed = is_signed_ty(ty);
    let cond = match (rel, signed) {
        (CmpRel::Eq, _)         => Cond::Eq,
        (CmpRel::Ne, _)         => Cond::Ne,
        (CmpRel::Lt, true)      => Cond::Lt,
        (CmpRel::Le, true)      => Cond::Le,
        (CmpRel::Gt, true)      => Cond::Gt,
        (CmpRel::Ge, true)      => Cond::Ge,
        (CmpRel::Lt, false)     => Cond::Lo, // unsigned <
        (CmpRel::Le, false)     => Cond::Ls, // unsigned ≤
        (CmpRel::Gt, false)     => Cond::Hi, // unsigned >
        (CmpRel::Ge, false)     => Cond::Hs, // unsigned ≥
    };
    asm.cset(Reg::X0, cond);
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

// ===========================================================================
// LANG38 helpers — division, bitwise, shift
// ===========================================================================

/// Emit `div_<ty>` or `mod_<ty>`.
///
/// Both division flavours share the same load sequence; the only difference
/// is what happens after the divide instruction:
/// - **div**: the quotient in X0 is the result.
/// - **mod**: a follow-up `MSUB X0, X2, X1, X0` computes `a − (a/b)×b`.
///
/// X2 is used as a scratch register for the intermediate quotient during
/// modulo.  The stack-spill allocator keeps every live value in a fixed
/// stack slot, so X2 is free between instructions.
fn emit_div(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    ty: &str,
    want_mod: bool,
) -> Result<(), BackendError> {
    if ty == "f64" {
        // ALGOL `real` division (LANG-FULL E3). `mod` is integer-only, so a
        // `mod_f64` would be a frontend bug.
        if want_mod {
            return Err(BackendError::UnsupportedOp("mod_f64 (real modulo is undefined)".into()));
        }
        return emit_fp_binop(asm, alloc, instr, FpBin::Div);
    }
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    // dividend → X0,  divisor → X1
    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;

    let signed = is_signed_ty(ty);

    if want_mod {
        // quotient into X2 (scratch), then msub to get remainder
        if signed { asm.sdiv(Reg::X2, Reg::X0, Reg::X1); }
        else       { asm.udiv(Reg::X2, Reg::X0, Reg::X1); }
        // X0 = X0 - X2 * X1 = dividend - quotient * divisor = remainder
        asm.msub(Reg::X0, Reg::X2, Reg::X1, Reg::X0);
    } else {
        if signed { asm.sdiv(Reg::X0, Reg::X0, Reg::X1); }
        else       { asm.udiv(Reg::X0, Reg::X0, Reg::X1); }
    }

    // E2: div/mod of in-range uⁿ operands already fits, so this mask is a no-op;
    // kept uniform with the other narrow ops.
    mask_narrow_x0(asm, ty);
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

// ===========================================================================
// LANG83 PR1b — floor division and traps
// ===========================================================================

/// The `udf` immediate after a `bl __twig_trap` — distinct from
/// `type_assert`'s `0xDEAD` so a crash dump says which kind of trap site it was.
const TRAP_UDF_IMM: u16 = 0x7EA9;

/// `movz w0, #kind_id; bl __twig_trap; udf #0x7EA9` — the native trap sequence.
///
/// `__twig_trap(int32_t)` (`twig-aot/runtime/twig_runtime.c`) flushes stdout,
/// writes `trap: <kind>` to stderr and aborts; it never returns, and the
/// trailing `udf` guarantees a fault rather than a fall-through regardless.
fn emit_trap_call(asm: &mut Assembler, kind_id: u32) -> Result<(), BackendError> {
    let id = u16::try_from(kind_id)
        .map_err(|_| BackendError::MalformedInstr(format!("trap kind id {kind_id} exceeds 16 bits")))?;
    asm.movz(Reg::X0, id, 0);
    asm.bl_external("__twig_trap");
    asm.udf(TRAP_UDF_IMM);
    Ok(())
}

/// `i64_div_floor` / `i64_mod_floor` (LANG83): floor quotient / remainder with
/// *defined* edges. AArch64's `SDIV` does not fault — it returns 0 for a zero
/// divisor and `MIN` for `MIN / -1` — so both edges are tested explicitly
/// before it, exactly as on x86-64 (where they would fault instead).
///
/// ```text
///         ldr  x0, [a]
///         ldr  x1, [b]
///         cbnz x1, nonzero
///         movz w0, #3 ; bl __twig_trap ; udf      ; Trap.DivZero
/// nonzero:
///         add  x9, x1, #1           ; x9 == 0  ⇔  b == -1
///         cbnz x9, divide
///   div:  mov  x9, #MIN ; cmp x0, x9 ; b.ne divide
///         movz w0, #5 ; bl __twig_trap ; udf      ; Trap.Overflow
///   mod:  movz x1, #1               ; a mod -1 == a mod 1 == 0
/// divide:
///         sdiv x2, x0, x1           ; q (truncating)
///         msub x10, x2, x1, x0      ; r = a - q*b
///         cbz  x10, done            ; exact → already floor
///         eor  x11, x10, x1
///         cmp  x11, #0
///         b.ge done                 ; sign(r) == sign(b) → already floor
///   div:  sub  x2, x2, #1
///   mod:  add  x10, x10, x1
/// done:
///         str  x2 | x10, [dest]
/// ```
///
/// X9–X11 are AAPCS64 temporaries (caller-saved) and never live across an
/// instruction under the stack-spill allocator.
fn emit_floor_divmod(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    want_mod: bool,
) -> Result<(), BackendError> {
    use interpreter_ir::exception_kind::{trap_kind_id, TRAP_DIV_ZERO, TRAP_OVERFLOW};
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    let div_zero = trap_kind_id(TRAP_DIV_ZERO).expect("Trap.DivZero is a built-in kind");
    let overflow = trap_kind_id(TRAP_OVERFLOW).expect("Trap.Overflow is a built-in kind");
    let nonzero = asm.create_label();
    let divide = asm.create_label();
    let done = asm.create_label();

    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;
    asm.cbnz(Reg::X1, nonzero);
    emit_trap_call(asm, div_zero)?;
    asm.bind(nonzero).map_err(BackendError::from)?;
    asm.add_imm(Reg::X9, Reg::X1, 1)?;
    asm.cbnz(Reg::X9, divide);
    if want_mod {
        asm.movz(Reg::X1, 1, 0);
    } else {
        asm.mov_imm64(Reg::X9, i64::MIN as u64);
        asm.cmp(Reg::X0, Reg::X9);
        asm.b_cond(Cond::Ne, divide);
        emit_trap_call(asm, overflow)?;
    }
    asm.bind(divide).map_err(BackendError::from)?;
    asm.sdiv(Reg::X2, Reg::X0, Reg::X1);
    asm.msub(Reg::X10, Reg::X2, Reg::X1, Reg::X0);
    asm.cbz(Reg::X10, done);
    asm.eor(Reg::X11, Reg::X10, Reg::X1);
    asm.cmp_imm(Reg::X11, 0)?;
    asm.b_cond(Cond::Ge, done);
    if want_mod {
        asm.add(Reg::X10, Reg::X10, Reg::X1);
    } else {
        asm.sub_imm(Reg::X2, Reg::X2, 1)?;
    }
    asm.bind(done).map_err(BackendError::from)?;
    let result = if want_mod { Reg::X10 } else { Reg::X2 };
    let slot = alloc.slot_of(dest);
    asm.str_(result, Reg::Sp, slot)?;
    Ok(())
}

// ===========================================================================
// LANG83 PR4 — overflow-checked arithmetic
// ===========================================================================

/// `i64_add_ovf` / `i64_sub_ovf` / `i64_mul_ovf` / `i64_neg_ovf` (LANG83 PR4):
/// the exact result, or `Trap.Overflow`.
///
/// Add, subtract and negate use the flag-setting forms, whose **V** flag is
/// set exactly when the signed result overflows; `b.vc` ("V clear") skips the
/// trap:
///
/// ```text
///         ldr  x0, [a]
///         ldr  x1, [b]               ; binary ops only
///         adds x2, x0, x1            ; | subs x2, x0, x1 | negs x2, x0
///         b.vc ok
///         movz w0, #5 ; bl __twig_trap ; udf     ; Trap.Overflow
/// ok:     str  x2, [dest]
/// ```
///
/// A multiply sets no flags, so the check compares the two halves of the full
/// 128-bit product: it fits in 64 bits exactly when the high half (`smulh`) is
/// the sign-extension of the low half (`low ASR #63` — all zeros for a
/// non-negative low half, all ones for a negative one):
///
/// ```text
///         mul   x2, x0, x1           ; low 64 bits
///         smulh x9, x0, x1           ; high 64 bits
///         cmp   x9, x2, asr #63
///         b.eq  ok
///         movz w0, #5 ; bl __twig_trap ; udf
/// ok:     str   x2, [dest]
/// ```
///
/// The result register is stored only after the check, so a wrapped value
/// never escapes. X9 is an AAPCS64 temporary that is never live across an
/// instruction under the stack-spill allocator.
fn emit_checked_arith(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
) -> Result<(), BackendError> {
    use interpreter_ir::exception_kind::{trap_kind_id, TRAP_OVERFLOW};
    let dest = require_dest(instr)?;
    let unary = instr.op == "i64_neg_ovf";
    let need = if unary { 1 } else { 2 };
    if instr.srcs.len() < need {
        return Err(BackendError::MalformedInstr(format!("{} needs {need} srcs", instr.op)));
    }
    let ok = asm.create_label();
    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    if unary {
        asm.negs(Reg::X2, Reg::X0);
        asm.b_cond(Cond::Vc, ok);
    } else {
        load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;
        match instr.op.as_str() {
            "i64_add_ovf" => {
                asm.adds(Reg::X2, Reg::X0, Reg::X1);
                asm.b_cond(Cond::Vc, ok);
            }
            "i64_sub_ovf" => {
                asm.subs(Reg::X2, Reg::X0, Reg::X1);
                asm.b_cond(Cond::Vc, ok);
            }
            _ => {
                asm.mul(Reg::X2, Reg::X0, Reg::X1);
                asm.smulh(Reg::X9, Reg::X0, Reg::X1);
                asm.cmp_asr(Reg::X9, Reg::X2, 63)?;
                asm.b_cond(Cond::Eq, ok);
            }
        }
    }
    emit_trap_call(asm, trap_kind_id(TRAP_OVERFLOW).expect("Trap.Overflow is a built-in kind"))?;
    asm.bind(ok).map_err(BackendError::from)?;
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X2, Reg::Sp, slot)?;
    Ok(())
}

/// Bitwise binary operation kinds (AND / OR / XOR).
#[derive(Debug, Clone, Copy)]
enum BitwiseKind { And, Or, Xor }

/// Emit a two-operand bitwise op: `dest = a OP b`.
fn emit_bitwise(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    kind: BitwiseKind,
    ty: &str,
) -> Result<(), BackendError> {
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;
    match kind {
        BitwiseKind::And => asm.and_(Reg::X0, Reg::X0, Reg::X1),
        BitwiseKind::Or  => asm.orr(Reg::X0, Reg::X0, Reg::X1),
        BitwiseKind::Xor => asm.eor(Reg::X0, Reg::X0, Reg::X1),
    }
    // E2: AND/OR/XOR of two already-masked uⁿ operands stays in range, so this
    // mask is provably redundant — but keeping it uniform with the other narrow
    // ops costs two instructions and guards against an unmasked operand.
    mask_narrow_x0(asm, ty);
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

/// Variable-shift operation kinds.
#[derive(Debug, Clone, Copy)]
enum ShiftKind { Lsl, Lsr, Asr }

/// Emit a shift: `dest = value SHIFT amount`.
fn emit_shift(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    instr: &CIRInstr,
    kind: ShiftKind,
    ty: &str,
) -> Result<(), BackendError> {
    let dest = require_dest(instr)?;
    if instr.srcs.len() < 2 {
        return Err(BackendError::MalformedInstr(format!("{} needs 2 srcs", instr.op)));
    }
    // value → X0,  shift amount → X1
    load_operand(asm, alloc, Reg::X0, &instr.srcs[0])?;
    load_operand(asm, alloc, Reg::X1, &instr.srcs[1])?;
    match kind {
        ShiftKind::Lsl => asm.lsl_reg(Reg::X0, Reg::X0, Reg::X1),
        ShiftKind::Lsr => asm.lsr_reg(Reg::X0, Reg::X0, Reg::X1),
        ShiftKind::Asr => asm.asr_reg(Reg::X0, Reg::X0, Reg::X1),
    }
    // E2: a left shift can push bits above the declared width (`1u8 << 8` must
    // be 0, not 256), so mask the result.  Right shifts only ever shrink the
    // value, so the mask is a no-op there — applied uniformly for simplicity.
    mask_narrow_x0(asm, ty);
    let slot = alloc.slot_of(dest);
    asm.str_(Reg::X0, Reg::Sp, slot)?;
    Ok(())
}

// ===========================================================================
// Helpers
// ===========================================================================

fn label_name(instr: &CIRInstr) -> Option<&str> {
    instr.srcs.first().and_then(CIROperand::as_var)
}

fn require_dest(instr: &CIRInstr) -> Result<&str, BackendError> {
    instr.dest.as_deref().ok_or_else(|| BackendError::MalformedInstr(format!("{} requires dest", instr.op)))
}

/// The byte size of an E5 array element type on the native backend. 64-bit
/// integer and `f64` elements share the same 8-byte memory representation here:
/// the backend copies raw bits between stack slots and array storage, while f64
/// arithmetic/comparisons load those bits through FP registers when needed.
/// Boolean elements use the same word cells, matching the backend's scalar
/// boolean representation and keeping the fixed allocation stride sound.
fn native_array_elem_size(elem: &str) -> Result<i32, BackendError> {
    match elem {
        // E4d-BA-arr: a `str` element (BASIC `DIM A$(n)`) is an 8-byte runtime
        // string handle — the address of a `[i64 len][bytes]` block — stored and
        // loaded as a plain word exactly like an i64, so no separate str load/store
        // path is needed (twig-aot already materialises the handle into the slot).
        "i64" | "u64" | "f64" | "bool" | "str" => Ok(8),
        other => Err(BackendError::MalformedInstr(format!(
            "array element {other:?} not supported on the native backend (i64/u64/f64/bool/str only)"
        ))),
    }
}

fn arg_reg(i: usize) -> Reg {
    match i {
        0 => Reg::X0, 1 => Reg::X1, 2 => Reg::X2, 3 => Reg::X3,
        4 => Reg::X4, 5 => Reg::X5, 6 => Reg::X6, 7 => Reg::X7,
        _ => unreachable!("checked at function entry"),
    }
}

fn load_operand(
    asm: &mut Assembler,
    alloc: &mut RegAlloc,
    dst: Reg,
    op: &CIROperand,
) -> Result<(), BackendError> {
    match op {
        CIROperand::Var(name) => {
            let slot = alloc.slot_of(name);
            asm.ldr(dst, Reg::Sp, slot).map_err(BackendError::from)
        }
        CIROperand::Int(n)  => { asm.mov_imm64(dst, *n as u64); Ok(()) }
        CIROperand::Bool(b) => { asm.mov_imm64(dst, if *b { 1 } else { 0 }); Ok(()) }
        CIROperand::Float(_) => Err(BackendError::UnsupportedOp("float operand".into())),
    }
}

fn emit_epilogue(asm: &mut Assembler, frame: u32) -> Result<(), BackendError> {
    // Mirror the prologue: small frames use the combined `LDP … [SP],#frame`
    // (post-indexed); large frames use two separate `LDR`s + `ADD SP,SP,#frame`.
    if frame <= 504 {
        asm.ldp_post(Reg::Fp, Reg::Lr, Reg::Sp, frame as i32)?;
    } else {
        asm.ldr(Reg::Fp, Reg::Sp, 0)?; // restore fp from [sp+0]
        asm.ldr(Reg::Lr, Reg::Sp, 8)?; // restore lr from [sp+8]
        asm.add_imm(Reg::Sp, Reg::Sp, frame)?; // sp += frame
    }
    asm.ret();
    Ok(())
}

// ===========================================================================
// (emit_print_helper removed in LANG41)
//
// The LANG40 `emit_print_helper()` function emitted a self-contained ARM64
// helper with macOS-specific `write(2)` syscall numbers (`x16=4`, `SVC #0x80`)
// hard-coded as ARM64 instruction words.  This was non-portable: the syscall
// ABI differs between macOS and Linux.
//
// LANG41 replaces it with a proper runtime library (`runtime/twig_runtime.c`,
// compiled by `twig-aot/build.rs`).  The `io_out` CIR opcode handler still
// emits `BL __twig_print_i64` via `bl_external` (unchanged), but:
//
//  - `twig-aot`'s two-pass linker now *collects* unresolved BL targets as
//    `ExternBranchReloc` entries instead of failing.
//  - `pack_object_with_globals_and_externals` emits `N_UNDF | N_EXT` symbol-
//    table entries and `ARM64_RELOC_BRANCH26` records for them.
//  - `invoke_ld` writes the embedded runtime archive to a temp file and
//    passes it to `ld`, which patches the BL offsets from `printf`-based code.
// ===========================================================================

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use jit_core::cir::{CIRInstr, CIROperand};

    // ---- GC stack maps -----------------------------------------------------

    /// Test shim: compile and keep only (code, stack map).
    fn sm_compile(
        ctx: &FunctionContext<'_>,
        ir: &[CIRInstr],
    ) -> Result<(Vec<u8>, Vec<StackMapRecord>), String> {
        compile_with_globals_and_stackmap(ctx, ir, &HashMap::new())
            .map(|(code, _ext, _glob, sm)| (code, sm))
    }

    /// **Regression for the erasure bug.** `aot_specialise` validates every type
    /// against its own allow-list, which does NOT contain `ref<…>`, so a heap
    /// allocation reaches this backend typed `"any"` — never `ref<…>`. An earlier
    /// draft keyed root-ness on `ref<…>` and therefore named *nothing* in production,
    /// and an empty record is authoritative: it suppresses the frame's conservative
    /// scan, freeing live objects. This uses the shape the real pipeline produces.
    #[test]
    fn any_typed_alloc_is_rooted_production_shape() {
        let ir = vec![
            // Exactly what `aot_specialise` emits for `p = alloc 16` — ty is "any".
            heap("alloc", Some("p"), vec![CIROperand::Int(16), CIROperand::Int(0)], "any"),
            const_u64("n", 7),
            CIRInstr {
                op: "call".into(),
                dest: Some("t".into()),
                srcs: vec![CIROperand::Var("callee".into()), CIROperand::Var("n".into())],
                ty: "u64".into(),
                deopt_to: None,
            },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let params: [(String, String); 0] = [];
        let (_code, records) = sm_compile(&ctx("dyn", &params, "void"), &ir).expect("compiles");
        assert!(!records.is_empty(), "the call is a safepoint");
        for rec in &records {
            assert!(
                !rec.slots.is_empty(),
                "the `any`-typed allocation MUST be rooted — an empty record here \
                 would suppress the conservative scan and free it"
            );
        }
    }

    /// The other half: statically-typed scalar slots are NOT rooted. This is the
    /// actual precision win — an integer that look-alikes a heap address stops
    /// pinning dead objects.
    #[test]
    fn scalar_typed_slots_are_not_rooted() {
        for ty in ["u8", "u64", "i32", "i64", "f32", "f64", "bool"] {
            assert!(is_definitely_not_ref(ty), "{ty} must not be a root");
            assert!(!is_gc_root_ty(ty), "{ty} must not be a root");
        }
        // Anything that may carry a heap value IS a root — including unknown types,
        // so a future type string fails safe.
        for ty in ["any", "str", "ref<any>", "ref<LispyPair>", "array<u8>", "brand_new_type"] {
            assert!(is_gc_root_ty(ty), "{ty} must be treated as a root");
        }
    }

    /// `call_return_offsets` finds the byte *after* each call — BL and BLR — and
    /// nothing else. Those are the PCs a precise stack walk sees at `[fp + 8]`.
    #[test]
    fn call_return_offsets_finds_bl_and_blr() {
        // word 0: NOP-ish (MOV X0,X0) · 1: BL · 2: ADD · 3: BLR X8 · 4: RET
        let words: [u32; 5] = [
            0xAA0003E0,          // not a call
            0x94000000,          // BL (imm26 = 0)
            0x8B010000,          // ADD — not a call
            0xD63F0100,          // BLR X8
            0xD65F03C0,          // RET
        ];
        let mut code = Vec::new();
        for w in words {
            code.extend_from_slice(&w.to_le_bytes());
        }
        // Return addresses are the *following* instruction: 2*4 and 4*4.
        assert_eq!(call_return_offsets(&code), vec![8, 16]);
    }

    /// A BL with a non-zero imm26 (a real, patched branch) is still recognised, and
    /// a truncated tail word is ignored rather than panicking.
    #[test]
    fn call_return_offsets_handles_patched_bl_and_ragged_tail() {
        let mut code = Vec::new();
        code.extend_from_slice(&0x94001234u32.to_le_bytes()); // BL +0x48d0
        code.extend_from_slice(&0xD65F03C0u32.to_le_bytes()); // RET
        code.extend_from_slice(&[0xAA, 0xBB]); // ragged partial word
        assert_eq!(call_return_offsets(&code), vec![4]);
    }

    /// End-to-end: a function that allocates a `ref<…>` and then calls gets a record
    /// at the call's return address naming that reference's frame slot — and the
    /// non-reference locals are NOT named (the whole point of precise roots).
    #[test]
    fn compile_with_stackmap_names_ref_slots_at_call_sites() {
        // r = alloc(...)            → ref<any>, gets a frame slot
        // n = const_u64 7           → u64, must NOT be named
        // print(n)                  → a call (BL __twig_print_i64) = a safepoint
        // ret_void
        let ir = vec![
            heap("alloc", Some("r"), vec![CIROperand::Int(16), CIROperand::Int(0)], "ref<any>"),
            const_u64("n", 7),
            CIRInstr {
                op: "call".into(),
                dest: Some("t".into()),
                srcs: vec![CIROperand::Var("callee".into()), CIROperand::Var("n".into())],
                ty: "u64".into(),
                deopt_to: None,
            },
            CIRInstr {
                op: "ret_void".into(),
                dest: None,
                srcs: vec![],
                ty: "void".into(),
                deopt_to: None,
            },
        ];
        let params: [(String, String); 0] = [];
        let (code, records) =
            sm_compile(&ctx("f", &params, "void"), &ir).expect("compiles");
        assert!(!code.is_empty());
        assert!(
            !records.is_empty(),
            "the function calls, so it must have at least one safepoint record"
        );
        // Exactly one reference slot exists (`r`), and every record names it.
        for rec in &records {
            assert_eq!(rec.slots.len(), 1, "only the ref<> slot is a root");
            assert!(rec.frame_size > 0);
        }
        // Every record's PC is a real return address inside the code.
        for rec in &records {
            assert!((rec.pc_offset as usize) <= code.len());
            assert_eq!(rec.pc_offset % 4, 0, "aarch64 PCs are word-aligned");
        }
    }

    /// A reference-typed **parameter** is named too — it arrives in a register and
    /// the prologue spills it, so it is a root like any other slot.
    #[test]
    fn compile_with_stackmap_names_ref_params() {
        let ir = vec![CIRInstr {
            op: "call".into(),
            dest: Some("t".into()),
            srcs: vec![CIROperand::Var("callee".into()), CIROperand::Var("p".into())],
            ty: "u64".into(),
            deopt_to: None,
        }];
        let params = [("p".to_string(), "ref<any>".to_string())];
        let (_code, records) =
            sm_compile(&ctx("g", &params, "void"), &ir).expect("compiles");
        assert!(!records.is_empty());
        assert_eq!(records[0].slots.len(), 1, "the ref param is a root");
    }

    /// A function with no reference-typed values still gets records (with empty slot
    /// lists) at its call sites — precisely stating "nothing here is a reference",
    /// which is strictly better than no record (that would force a conservative scan).
    #[test]
    fn compile_with_stackmap_emits_empty_records_for_ref_free_functions() {
        let ir = vec![
            const_u64("n", 7),
            CIRInstr {
                op: "call".into(),
                dest: Some("t".into()),
                srcs: vec![CIROperand::Var("callee".into()), CIROperand::Var("n".into())],
                ty: "u64".into(),
                deopt_to: None,
            },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let params: [(String, String); 0] = [];
        let (_code, records) =
            sm_compile(&ctx("h", &params, "void"), &ir).expect("compiles");
        assert!(!records.is_empty(), "the call still needs a record");
        assert!(
            records.iter().all(|r| r.slots.is_empty()),
            "no ref<> values → every record names nothing"
        );
    }

    /// `compile` and the stack-map entry point must produce byte-identical code — the
    /// stack map is pure metadata and must never perturb codegen.
    #[test]
    fn stackmap_does_not_change_emitted_code() {
        let ir = vec![
            heap("alloc", Some("r"), vec![CIROperand::Int(16), CIROperand::Int(0)], "ref<any>"),
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let params: [(String, String); 0] = [];
        let plain = compile(&ctx("k", &params, "void"), &ir).expect("compiles");
        let (with_map, _) =
            sm_compile(&ctx("k", &params, "void"), &ir).expect("compiles");
        assert_eq!(plain, with_map);
    }

    fn ctx<'a>(name: &'a str, params: &'a [(String, String)], ret: &'a str) -> FunctionContext<'a> {
        FunctionContext { name, params, return_type: ret }
    }

    fn const_u64(dest: &str, n: i64) -> CIRInstr {
        CIRInstr { op: "const_u64".into(), dest: Some(dest.into()),
                   srcs: vec![CIROperand::Int(n)], ty: "u64".into(), deopt_to: None }
    }

    fn add_u64(dest: &str, a: &str, b: &str) -> CIRInstr {
        CIRInstr { op: "add_u64".into(), dest: Some(dest.into()),
                   srcs: vec![CIROperand::Var(a.into()), CIROperand::Var(b.into())],
                   ty: "u64".into(), deopt_to: None }
    }

    fn ret_u64(src: &str) -> CIRInstr {
        CIRInstr { op: "ret_u64".into(), dest: None,
                   srcs: vec![CIROperand::Var(src.into())], ty: "void".into(), deopt_to: None }
    }

    fn heap(op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str) -> CIRInstr {
        CIRInstr { op: op.into(), dest: dest.map(Into::into), srcs, ty: ty.into(), deopt_to: None }
    }

    // L3b: the cons heap ops (`alloc`/`field_store`/`field_load`/`is_null`)
    // that `lower_heap_builtins` produces from `cons`/`car`/`cdr`/`null?`.

    // LANG-FULL E5 — bounds-checked arrays lower to a `__twig_alloc_array` call,
    // an explicit `cmp`+`b.lo`+`udf` bounds trap, and base+idx*8 loads/stores.
    #[test]
    fn array_ops_lower_with_bounds_trap() {
        let cir = vec![
            const_u64("n", 3),
            heap("alloc_array", Some("a"), vec![CIROperand::Var("n".into())], "any"),
            const_u64("i", 0),
            const_u64("v", 42),
            heap("array_set", None,
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i".into()), CIROperand::Var("v".into())], "i64"),
            heap("array_get", Some("r"),
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i".into())], "i64"),
            heap("array_len", Some("m"), vec![CIROperand::Var("a".into())], "i64"),
            ret_u64("r"),
        ];
        let bytes = compile(&ctx("arr", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("array ops must lower: {e}"));
        let words: Vec<u32> = bytes.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        // Two bounds checks (array_get + array_set) ⇒ at least two `udf #0xDEAD` traps.
        let traps = words.iter().filter(|&&w| w == 0x0000DEAD).count();
        assert!(traps >= 2, "expected ≥2 udf bounds traps, got {traps} in {words:?}");
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    /// Both array operations call the checked runtime with separate tracing kinds.
    #[test]
    fn alloc_ref_array_uses_the_reference_tracing_allocator() {
        let build = |op: &str| {
            vec![
                const_u64("n", 3),
                heap(op, Some("a"), vec![CIROperand::Var("n".into())], "any"),
                ret_u64("n"),
            ]
        };
        let (_plain, plain_ext) = compile_with_relocs(&ctx("arr", &[], "u64"), &build("alloc_array"))
            .unwrap_or_else(|e| panic!("alloc_array: {e}"));
        let (_refs, ref_ext) = compile_with_relocs(&ctx("arr", &[], "u64"), &build("alloc_ref_array"))
            .unwrap_or_else(|e| panic!("alloc_ref_array: {e}"));
        let syms = |ext: &[Reloc]| ext.iter().map(|r| r.symbol.clone()).collect::<Vec<_>>();
        assert_eq!(syms(&plain_ext), ["__twig_alloc_array"]);
        assert_eq!(syms(&ref_ext), ["__twig_alloc_ref_array"]);
    }

    /// AOT00-T8 follow-up: every `array_set` must also call the generational write
    /// barrier, unconditionally — see `array_set`'s own lowering comment for why
    /// (mirrors `field_store`'s identical fix). One `array_set` must produce exactly
    /// one `__twig_gc_write_barrier` relocation, alongside the store's own allocator
    /// relocation (`__twig_alloc_array`, from the preceding `alloc_array`).
    #[test]
    fn array_set_calls_the_generational_write_barrier() {
        let cir = vec![
            const_u64("n", 3),
            heap("alloc_array", Some("a"), vec![CIROperand::Var("n".into())], "any"),
            const_u64("i", 0),
            const_u64("v", 42),
            heap("array_set", None,
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i".into()), CIROperand::Var("v".into())], "i64"),
            ret_u64("i"),
        ];
        let (_bytes, ext) = compile_with_relocs(&ctx("arr_barrier", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("array_set must lower: {e}"));
        let count = ext.iter().filter(|r| r.symbol == "__twig_gc_write_barrier").count();
        assert_eq!(
            count, 1,
            "exactly one array_set must emit exactly one write-barrier relocation, got {count} in {ext:?}"
        );
    }

    /// Two `array_set`s in the same function must each get their own barrier call —
    /// proving the relocation isn't accidentally deduplicated (mirrors the same
    /// property proven for `field_store`).
    #[test]
    fn array_set_write_barrier_is_emitted_per_store_not_deduplicated() {
        let cir = vec![
            const_u64("n", 3),
            heap("alloc_array", Some("a"), vec![CIROperand::Var("n".into())], "any"),
            const_u64("i0", 0),
            const_u64("i1", 1),
            const_u64("v", 42),
            heap("array_set", None,
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i0".into()), CIROperand::Var("v".into())], "i64"),
            heap("array_set", None,
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i1".into()), CIROperand::Var("v".into())], "i64"),
            ret_u64("i0"),
        ];
        let (_bytes, ext) = compile_with_relocs(&ctx("arr_barrier_twice", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("array_set must lower: {e}"));
        let count = ext.iter().filter(|r| r.symbol == "__twig_gc_write_barrier").count();
        assert_eq!(count, 2, "two array_sets must emit two write-barrier relocations, got {count} in {ext:?}");
    }

    /// `f64` array elements lower as raw 8-byte loads/stores; f64 math reads
    /// the same bits from the destination slot through FP registers later.
    #[test]
    fn array_get_accepts_f64_element() {
        let cir = vec![
            const_u64("n", 1),
            heap("alloc_array", Some("a"), vec![CIROperand::Var("n".into())], "any"),
            const_u64("i", 0),
            heap("array_get", Some("r"),
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i".into())], "f64"),
            ret_u64("r"),
        ];
        assert!(compile(&ctx("arr", &[], "u64"), &cir).is_ok(),
            "f64 array element should lower as an 8-byte native load");
    }

    #[test]
    fn array_get_accepts_boolean_element() {
        let cir = vec![
            const_u64("n", 1),
            heap("alloc_array", Some("a"), vec![CIROperand::Var("n".into())], "any"),
            const_u64("i", 0),
            heap("array_get", Some("r"),
                 vec![CIROperand::Var("a".into()), CIROperand::Var("i".into())], "bool"),
            ret_u64("r"),
        ];
        assert!(compile(&ctx("arr", &[], "u64"), &cir).is_ok(),
            "boolean array element should lower as an 8-byte native load");
    }

    #[test]
    fn cons_car_heap_ops_lower() {
        // The CIR for `(CAR (CONS 7 9))`: allocate a 2-word cell, store 7
        // and 9 into fields 0 and 1, load field 0 back.
        let cir = vec![
            const_u64("h", 7),
            const_u64("t", 9),
            heap("alloc", Some("cell"), vec![], "any"),
            heap("field_store", None,
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(0), CIROperand::Var("h".into())], "void"),
            heap("field_store", None,
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(1), CIROperand::Var("t".into())], "void"),
            heap("field_load", Some("r"),
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(0)], "any"),
            ret_u64("r"),
        ];
        let bytes = compile(&ctx("cons_car", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("cons/car heap ops must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    // L3b-2b (LANG77): the *runtime-call* form of `(CAR (CONS 7 9))` —
    // cons/car are `call_builtin "dyn_*"` dispatching to `__dyn_*`,
    // the alternative to the structural ops above (see `RUNTIME_RENAMES`).

    fn call_builtin(dest: Option<&str>, name: &str, args: &[&str]) -> CIRInstr {
        let mut srcs = vec![CIROperand::Var(name.into())];
        srcs.extend(args.iter().map(|a| CIROperand::Var((*a).into())));
        CIRInstr { op: "call_builtin".into(), dest: dest.map(Into::into),
                   srcs, ty: "any".into(), deopt_to: None }
    }

    /// A default (2-word pair) `alloc` — the record/union constructor cell — lowers
    /// to a `BL __twig_gc_alloc_pair`, the MOVABLE `{0,8}` allocator, not the kind-0
    /// `__twig_gc_alloc`. So a Twig record is a precise, relocatable heap object.
    #[test]
    fn pair_alloc_uses_movable_pair_allocator() {
        let cir = vec![
            heap("alloc", Some("cell"), vec![], "ref<LispyPair>"),
            heap("field_store", None,
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(0), CIROperand::Int(0)], "void"),
            ret_u64("cell"),
        ];
        let (_bytes, ext) = compile_with_relocs(&ctx("rec", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("record alloc must lower: {e}"));
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        assert!(symbols.contains(&"__twig_gc_alloc_pair"),
                "default-pair alloc must use the movable pair allocator, got {symbols:?}");
        assert!(!symbols.contains(&"__twig_gc_alloc"),
                "must NOT use the kind-0 conservative allocator for a pair: {symbols:?}");
    }

    #[test]
    fn field_store_calls_checked_runtime() {
        let cir = vec![
            heap("alloc", Some("cell"), vec![], "ref<LispyPair>"),
            const_u64("v", 42),
            heap("field_store", None,
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(0), CIROperand::Var("v".into())], "void"),
            ret_u64("cell"),
        ];
        let (_bytes, ext) = compile_with_relocs(&ctx("fs_barrier", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("field_store must lower: {e}"));
        let count = ext.iter().filter(|r| r.symbol == "__twig_store_field").count();
        assert_eq!(
            count, 1,
            "exactly one field_store must emit exactly one checked store relocation, got {count} in {ext:?}"
        );
    }

    #[test]
    fn field_store_emits_one_checked_call_per_instruction() {
        let cir = vec![
            heap("alloc", Some("cell"), vec![], "ref<LispyPair>"),
            const_u64("h", 7),
            const_u64("t", 9),
            heap("field_store", None,
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(0), CIROperand::Var("h".into())], "void"),
            heap("field_store", None,
                 vec![CIROperand::Var("cell".into()), CIROperand::Int(1), CIROperand::Var("t".into())], "void"),
            ret_u64("cell"),
        ];
        let (_bytes, ext) = compile_with_relocs(&ctx("fs_barrier_twice", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("field_store must lower: {e}"));
        let count = ext.iter().filter(|r| r.symbol == "__twig_store_field").count();
        assert_eq!(count, 2, "two field_stores must emit two checked store relocations, got {count} in {ext:?}");
    }

    /// AOT00-T8 follow-up: the two new test-only builtins (`gc_set_auto_minor`,
    /// `gc_collect_minor_precise`) lower via the fully generic `call_builtin` dispatch —
    /// a table entry, no per-name codegen (mirrors `str_concat`'s own doc comment on
    /// that same dispatcher). Proves both resolve to the `__twig_gc_*` symbols
    /// `gc-core-capi`'s `twig_compat` already exports.
    #[test]
    fn gc_set_auto_minor_and_collect_minor_precise_resolve_generic_dispatch() {
        let cir = vec![
            const_u64("on", 1),
            CIRInstr {
                op: "call_builtin".into(),
                dest: None,
                srcs: vec![CIROperand::Var("gc_set_auto_minor".into()), CIROperand::Var("on".into())],
                ty: "void".into(),
                deopt_to: None,
            },
            CIRInstr {
                op: "call_builtin".into(),
                dest: Some("freed".into()),
                srcs: vec![CIROperand::Var("gc_collect_minor_precise".into())],
                ty: "u64".into(),
                deopt_to: None,
            },
            ret_u64("freed"),
        ];
        let (_bytes, ext) = compile_with_relocs(&ctx("minor_seams", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("gc_set_auto_minor/gc_collect_minor_precise must lower: {e}"));
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        assert!(symbols.contains(&"__twig_gc_set_auto_minor"), "got {symbols:?}");
        assert!(symbols.contains(&"__twig_gc_collect_minor_precise"), "got {symbols:?}");
    }

    #[test]
    fn dynval_runtime_cons_car_emit_external_calls() {
        // `(CAR (CONS 7 9))` via the runtime path: two BLs to the C lisp
        // runtime, recorded as external relocations the linker resolves from
        // the runtime archive.
        let cir = vec![
            const_u64("h", 7),
            const_u64("t", 9),
            call_builtin(Some("cell"), "dyn_pair_new", &["h", "t"]),
            call_builtin(Some("r"), "dyn_pair_first", &["cell"]),
            ret_u64("r"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("lispy", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("lispy runtime calls must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0);
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        assert!(symbols.contains(&"__dyn_pair_new"), "missing cons call: {symbols:?}");
        assert!(symbols.contains(&"__dyn_pair_first"), "missing car call: {symbols:?}");
    }

    #[test]
    fn str_cmp_emits_external_twig_call() {
        let cir = vec![
            const_u64("left", 1),
            const_u64("right", 2),
            call_builtin(Some("ord"), "str_cmp", &["left", "right"]),
            ret_u64("ord"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("str_cmp", &[], "u64"), &cir)
            .unwrap_or_else(|err| panic!("str_cmp must lower through the native runtime: {err}"));
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
        let symbols: Vec<&str> = ext.iter().map(|reloc| reloc.symbol.as_str()).collect();
        assert!(
            symbols.contains(&"__twig_str_cmp"),
            "missing runtime ordering call: {symbols:?}"
        );
    }

    /// `call_builtin "gc_collect_compacting" -> freed` lowers to a `BL` to the linker
    /// symbol `__twig_gc_collect_compacting` (the moving-collector C-ABI entry, spec
    /// AOT00-T3 §5), via the generic `__twig_<name>` builtin dispatch — the same path
    /// `gc_collect_precise` uses. Proves a native frontend can trigger a compaction.
    #[test]
    fn gc_collect_compacting_emits_external_twig_call() {
        let cir = vec![
            call_builtin(Some("freed"), "gc_collect_compacting", &[]),
            ret_u64("freed"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("gc_compact", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("gc_collect_compacting must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0);
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        assert!(
            symbols.contains(&"__twig_gc_collect_compacting"),
            "missing compacting-collect call: {symbols:?}",
        );
    }

    /// The incremental-collector builtin trio (`gc_collect_incremental_{start,step,finish}`,
    /// spec AOT00-T4 §6) lowers each to a `BL` to its `__twig_gc_collect_incremental_*` linker
    /// symbol via the generic `__twig_<name>` dispatch — `step` takes a budget arg. Proves a
    /// native frontend can drive a bounded-pause collection.
    #[test]
    fn gc_collect_incremental_emits_external_twig_calls() {
        let cir = vec![
            call_builtin(None, "gc_collect_incremental_start", &[]),
            const_u64("budget", 1_000_000),
            call_builtin(Some("done"), "gc_collect_incremental_step", &["budget"]),
            call_builtin(Some("freed"), "gc_collect_incremental_finish", &[]),
            ret_u64("freed"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("gc_incr", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("gc_collect_incremental_* must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0);
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        for want in [
            "__twig_gc_collect_incremental_start",
            "__twig_gc_collect_incremental_step",
            "__twig_gc_collect_incremental_finish",
        ] {
            assert!(symbols.contains(&want), "missing {want}: {symbols:?}");
        }
    }

    /// `call_builtin "gc_register_ref_array_kind" (fixed, fixed_count, tail_from) -> kind`
    /// lowers to a `BL` to `__twig_gc_register_ref_array_kind` (the C-ABI seam a language
    /// frontend's array type calls, spec AOT00-T5) via the generic `__twig_<name>` dispatch —
    /// three args marshalled into x0/x1/x2. `(0, 0, 0)` declares a pure reference array.
    #[test]
    fn gc_register_ref_array_kind_emits_external_twig_call() {
        let cir = vec![
            const_u64("fixed", 0), // null fixed-offsets pointer
            const_u64("fcount", 0), // no fixed ref fields
            const_u64("tail", 0), // tail region from offset 0 — every word is a reference
            call_builtin(Some("kind"), "gc_register_ref_array_kind", &["fixed", "fcount", "tail"]),
            ret_u64("kind"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("gc_refarray", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("gc_register_ref_array_kind must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0);
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        assert!(
            symbols.contains(&"__twig_gc_register_ref_array_kind"),
            "missing ref-array-kind registration call: {symbols:?}",
        );
    }

    #[test]
    fn dyn_pair_new_wrong_arity_is_rejected() {
        // dyn_pair_new takes exactly 2 args — one arg must be a soft refusal.
        let cir = vec![
            const_u64("h", 7),
            call_builtin(Some("cell"), "dyn_pair_new", &["h"]),
            ret_u64("cell"),
        ];
        assert!(compile(&ctx("bad_cons", &[], "u64"), &cir).is_err());
    }

    #[test]
    fn dyn_full_boxed_cons_car_unbox_lowers() {
        // The complete L3b-2c-1 CIR for `(CAR (CONS 7 9))`: boxed atoms
        // (7<<3, 9<<3), cons, car, then unbox the result for the exit code.
        let cir = vec![
            const_u64("h", 7 << 3),
            const_u64("t", 9 << 3),
            call_builtin(Some("cell"), "dyn_pair_new", &["h", "t"]),
            call_builtin(Some("boxed"), "dyn_pair_first", &["cell"]),
            call_builtin(Some("r"), "dyn_unbox_int", &["boxed"]),
            ret_u64("r"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("full", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("boxed cons/car/unbox must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0);
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        for want in ["__dyn_pair_new", "__dyn_pair_first", "__dyn_unbox_int"] {
            assert!(symbols.contains(&want), "missing {want}: {symbols:?}");
        }
    }

    #[test]
    fn dyn_pair_test_tag_and_nil_lower() {
        // L3b-2c-2 / LANG83 PR7f: the pair test, the tag number and nil are
        // runtime calls (`BL __dyn_is_pair`, `__dyn_tag`, `__dyn_nil`).
        let cir = vec![
            const_u64("x", 5 << 3),
            call_builtin(Some("p"), "dyn_is_pair", &["x"]),
            call_builtin(Some("t"), "dyn_tag", &["p"]),
            call_builtin(Some("n"), "dyn_nil", &[]),
            ret_u64("t"),
        ];
        let (bytes, ext) = compile_with_relocs(&ctx("preds", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("predicates must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0);
        let symbols: Vec<&str> = ext.iter().map(|r| r.symbol.as_str()).collect();
        for want in ["__dyn_is_pair", "__dyn_tag", "__dyn_nil"] {
            assert!(symbols.contains(&want), "missing {want}: {symbols:?}");
        }
    }

    /// LANG83 PR7f-2: Lisp's truthiness, `not`, `equal?` and exit coercion
    /// are no longer runtime calls (each Lisp-family compiler writes them as
    /// IIR), so this backend no longer knows their names.
    #[test]
    fn lisp_semantic_builtins_are_not_in_the_table() {
        for name in ["dyn_truthy", "dyn_not", "dyn_equal", "dyn_to_exit_code"] {
            assert!(lookup_builtin(name).is_none(), "{name} must not be a builtin");
        }
    }

    #[test]
    fn is_null_lowers() {
        let cir = vec![
            const_u64("x", 0),
            heap("is_null", Some("r"), vec![CIROperand::Var("x".into())], "bool"),
            ret_u64("r"),
        ];
        let bytes = compile(&ctx("isnull", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("is_null must lower: {e}"));
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn field_store_rejects_dest_and_non_literal_index() {
        // field_store must not carry a dest.
        let bad_dest = vec![heap("field_store", Some("oops"),
            vec![CIROperand::Var("cell".into()), CIROperand::Int(0), CIROperand::Var("h".into())], "void")];
        assert!(compile(&ctx("bad", &[], "u64"), &bad_dest).is_err());
        // a non-literal field index is rejected.
        let bad_idx = vec![heap("field_load", Some("r"),
            vec![CIROperand::Var("cell".into()), CIROperand::Var("i".into())], "any")];
        assert!(compile(&ctx("bad2", &[], "u64"), &bad_idx).is_err());
        // an out-of-range field index is rejected (no wrap, no OOB).
        let huge = vec![heap("field_load", Some("r"),
            vec![CIROperand::Var("cell".into()), CIROperand::Int(1 << 40)], "any")];
        assert!(compile(&ctx("bad3", &[], "u64"), &huge).is_err());
    }

    #[test]
    fn backend_name_is_aarch64() {
        assert_eq!(AArch64Backend.name(), "aarch64");
    }

    #[test]
    fn empty_function_emits_prologue_and_epilogue() {
        // fn() { return; }   (well-formed though weird)
        let cir: Vec<CIRInstr> = vec![
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("noop", &[], "void"), &cir).expect("ok");
        // Expect at least: stp, mov_fp, ldp, ret  (+ defensive trailing
        // epilogue) → 5+ instructions.
        assert!(bytes.len() >= 5 * 4, "got {} bytes", bytes.len());
        assert_eq!(bytes.len() % 4, 0);
    }

    #[test]
    fn add_two_constants_returns_sum() {
        // fn() -> u64 { let a = 3; let b = 4; return a + b; }
        let cir = vec![
            const_u64("a", 3),
            const_u64("b", 4),
            add_u64("v0", "a", "b"),
            ret_u64("v0"),
        ];
        let bytes = compile(&ctx("addc", &[], "u64"), &cir).expect("ok");
        // 4-byte-aligned, non-empty.
        assert!(!bytes.is_empty());
        assert_eq!(bytes.len() % 4, 0);
    }

    #[test]
    fn function_with_two_params_and_add() {
        // fn(a: u64, b: u64) -> u64 { return a + b; }
        let params = vec![("a".into(), "u64".into()), ("b".into(), "u64".into())];
        let cir = vec![
            add_u64("v0", "a", "b"),
            ret_u64("v0"),
        ];
        let bytes = compile(&ctx("add", &params, "u64"), &cir).expect("ok");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn rejects_more_than_8_params() {
        let params: Vec<(String, String)> = (0..9).map(|i| (format!("p{i}"), "u64".into())).collect();
        let err = compile(&ctx("toomany", &params, "u64"), &[]).unwrap_err();
        assert!(err.contains("TooManyParams"), "got: {err}");
    }

    #[test]
    fn label_jmp_and_back() {
        // fn() { L: jmp L; }   (infinite loop; valid encoding)
        let cir = vec![
            CIRInstr { op: "label".into(), dest: None,
                       srcs: vec![CIROperand::Var("L".into())], ty: "void".into(), deopt_to: None },
            CIRInstr { op: "jmp".into(), dest: None,
                       srcs: vec![CIROperand::Var("L".into())], ty: "void".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("loop", &[], "void"), &cir).expect("ok");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn jmp_if_true_lowers() {
        // fn(x: u64) { if (x) jmp L; L: ret_void }
        let params = vec![("x".into(), "u64".into())];
        let cir = vec![
            CIRInstr { op: "jmp_if_true".into(), dest: None,
                       srcs: vec![CIROperand::Var("x".into()), CIROperand::Var("L".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "label".into(), dest: None,
                       srcs: vec![CIROperand::Var("L".into())], ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("br", &params, "void"), &cir).expect("ok");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn cmp_lt_u32_emits_cset() {
        let params = vec![("a".into(), "u32".into()), ("b".into(), "u32".into())];
        let cir = vec![
            CIRInstr { op: "cmp_lt_u32".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                       ty: "bool".into(), deopt_to: None },
            ret_u64("v0"),
        ];
        let bytes = compile(&ctx("lt", &params, "u64"), &cir).expect("ok");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn bool_typed_compare_is_signed() {
        // #18453: Twig types `(< a b)` and `(string<? a b)` results `bool`
        // over `i64` operands, so `cmp_lt_bool -1, 0` must use the signed
        // `LT` condition (1), not the unsigned `LO` (0).  A `bool` compare
        // emits exactly what the `i64` one does, for every relation.
        let params = vec![("a".into(), "i64".into()), ("b".into(), "i64".into())];
        let body = |op: &str| {
            let cir = vec![
                CIRInstr { op: op.into(), dest: Some("v0".into()),
                           srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                           ty: "bool".into(), deopt_to: None },
                ret_u64("v0"),
            ];
            compile(&ctx("lt", &params, "u64"), &cir).expect("ok")
        };
        for rel in ["lt", "le", "gt", "ge"] {
            assert_eq!(body(&format!("cmp_{rel}_bool")), body(&format!("cmp_{rel}_i64")), "{rel}");
            assert_ne!(body(&format!("cmp_{rel}_bool")), body(&format!("cmp_{rel}_u64")), "{rel}");
        }
        // `cset x0, lt` is CSINC x0, xzr, xzr, ge = 0x9A9FA7E0; the unsigned
        // `cset x0, lo` would be 0x9A9F27E0.
        let lt = body("cmp_lt_bool");
        let words: Vec<u32> = lt.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        assert!(words.contains(&0x9A9F_A7E0), "expected cset lt in {words:08X?}");
        assert!(!words.contains(&0x9A9F_27E0), "unexpected cset lo in {words:08X?}");
        assert!(is_signed_ty("bool") && is_signed_ty("i64") && !is_signed_ty("u64"));
    }

    #[test]
    fn unsupported_op_returns_none_via_trait() {
        // An opcode not in the V1 set — the trait method must return None
        // so callers fall back to the interpreter.
        let cir = vec![
            CIRInstr { op: "send".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Var("recv".into())],
                       ty: "any".into(), deopt_to: None },
        ];
        let result = AArch64Backend.compile_function(&ctx("x", &[], "any"), &cir);
        assert!(result.is_none());
    }

    // ---- LANG38: division, modulo, logical, shift, unary ----

    fn make_binop_cir(op: &str, dest: &str, a: &str, b: &str, ty: &str) -> CIRInstr {
        CIRInstr {
            op: op.into(),
            dest: Some(dest.into()),
            srcs: vec![CIROperand::Var(a.into()), CIROperand::Var(b.into())],
            ty: ty.into(),
            deopt_to: None,
        }
    }

    fn make_unop_cir(op: &str, dest: &str, src: &str, ty: &str) -> CIRInstr {
        CIRInstr {
            op: op.into(),
            dest: Some(dest.into()),
            srcs: vec![CIROperand::Var(src.into())],
            ty: ty.into(),
            deopt_to: None,
        }
    }

    // Helper: compile a tiny function [prologue, instr, ret] and assert it
    // succeeds and produces valid-length ARM64 output.
    fn compile_with_binop(
        op: &str,
        ty: &str,
        signed: bool,
    ) -> Vec<u8> {
        let param_ty = if signed { "i64" } else { "u64" };
        let params = vec![("a".into(), param_ty.into()), ("b".into(), param_ty.into())];
        let ret_ty = format!("ret_{param_ty}");
        let cir = vec![
            make_binop_cir(op, "v0", "a", "b", ty),
            CIRInstr {
                op: ret_ty,
                dest: None,
                srcs: vec![CIROperand::Var("v0".into())],
                ty: param_ty.into(),
                deopt_to: None,
            },
        ];
        compile(&ctx(&format!("f_{op}"), &params, param_ty), &cir)
            .unwrap_or_else(|e| panic!("{op} compile failed: {e}"))
    }

    #[test]
    fn div_i64_lowers() {
        let bytes = compile_with_binop("div_i64", "i64", true);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn div_u64_lowers() {
        let bytes = compile_with_binop("div_u64", "u64", false);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn mod_i64_lowers() {
        let bytes = compile_with_binop("mod_i64", "i64", true);
        // mod expands to sdiv + msub = 2 extra instructions vs div
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn mod_u64_lowers() {
        let bytes = compile_with_binop("mod_u64", "u64", false);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn and_i64_lowers() {
        let bytes = compile_with_binop("and_i64", "i64", true);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn or_i64_lowers() {
        let bytes = compile_with_binop("or_i64", "i64", true);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn xor_i64_lowers() {
        let bytes = compile_with_binop("xor_i64", "i64", true);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn shl_i64_lowers() {
        let bytes = compile_with_binop("shl_i64", "i64", true);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn shr_i64_lowers_asr() {
        // Signed shift right → ASRV
        let bytes = compile_with_binop("shr_i64", "i64", true);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn shr_u64_lowers_lsr() {
        // Unsigned shift right → LSRV
        let bytes = compile_with_binop("shr_u64", "u64", false);
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    #[test]
    fn neg_i64_lowers() {
        let params = vec![("x".into(), "i64".into())];
        let cir = vec![
            make_unop_cir("neg_i64", "v0", "x", "i64"),
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("v0".into())], ty: "i64".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("fneg", &params, "i64"), &cir).expect("neg_i64");
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    /// `neg_f64` flips bit 63 with `EOR X0, X0, X1` (X1 = 1<<63) and must
    /// never emit the integer `NEG X0, X0`, which turns 2.5 into −1.75.
    #[test]
    fn neg_f64_flips_the_sign_bit_not_twos_complement() {
        let params = vec![("x".into(), "f64".into())];
        let cir = vec![
            make_unop_cir("neg_f64", "v0", "x", "f64"),
            CIRInstr { op: "ret_f64".into(), dest: None,
                srcs: vec![CIROperand::Var("v0".into())], ty: "f64".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("nf", &params, "f64"), &cir).expect("neg_f64");
        let words: Vec<u32> = bytes.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let encode = |f: &dyn Fn(&mut Assembler)| {
            let mut a = Assembler::new();
            f(&mut a);
            a.finish().unwrap()
        };
        let word_of = |b: Vec<u8>| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let eor = word_of(encode(&|a: &mut Assembler| a.eor(Reg::X0, Reg::X0, Reg::X1)));
        let neg = word_of(encode(&|a: &mut Assembler| a.neg_(Reg::X0, Reg::X0)));
        assert!(words.contains(&eor), "EOR X0, X0, X1 missing");
        assert!(!words.contains(&neg), "neg_f64 must not emit NEG X0, X0");
    }

    #[test]
    fn not_i64_lowers() {
        let params = vec![("x".into(), "i64".into())];
        let cir = vec![
            make_unop_cir("not_i64", "v0", "x", "i64"),
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("v0".into())], ty: "i64".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("fnot", &params, "i64"), &cir).expect("not_i64");
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
    }

    // ---- LANG39: global_load / global_store ----

    #[test]
    fn global_store_emits_four_instructions() {
        // global_store Var("x"), Var("v0")
        // Sequence: LDR X0, [SP, #val_slot]; ADRP X1; ADD X1, X1, #0; STR X0, [X1, #0]
        let mut slots: HashMap<String, usize> = HashMap::new();
        slots.insert("x".into(), 0);

        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Int(42)], ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "global_store".into(), dest: None,
                       srcs: vec![CIROperand::Var("x".into()), CIROperand::Var("v0".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let (bytes, _ext, g_relocs) = compile_with_globals(
            &ctx("f_gs", &[], "void"), &cir, &slots
        ).expect("global_store must compile");
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0, "byte-aligned output");
        assert_eq!(g_relocs.len(), 1, "one global_store → one GlobalWordReloc");
        let r = g_relocs[0];
        assert_eq!(r.add_word, r.adrp_word + 1, "ADD immediately follows ADRP");
    }

    #[test]
    fn global_load_emits_four_instructions() {
        // global_load Var("x") → v1
        // Sequence: ADRP X1; ADD X1, X1, #0; LDR X0, [X1, #0]; STR X0, [SP, #dest_slot]
        let mut slots: HashMap<String, usize> = HashMap::new();
        slots.insert("x".into(), 0);

        let cir = vec![
            CIRInstr { op: "global_load".into(), dest: Some("v1".into()),
                       srcs: vec![CIROperand::Var("x".into())],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                       srcs: vec![CIROperand::Var("v1".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (bytes, _ext, g_relocs) = compile_with_globals(
            &ctx("f_gl", &[], "i64"), &cir, &slots
        ).expect("global_load must compile");
        assert!(!bytes.is_empty() && bytes.len() % 4 == 0, "byte-aligned output");
        assert_eq!(g_relocs.len(), 1, "one global_load → one GlobalWordReloc");
        let r = g_relocs[0];
        assert_eq!(r.add_word, r.adrp_word + 1, "ADD immediately follows ADRP");
    }

    #[test]
    fn global_load_stores_slot_offset_in_ldr() {
        // Slot 2 → offset 16 bytes.  The LDR instruction word should have
        // imm12=2 (16/8=2) in the [21:10] field of an F9400000-class instruction.
        let mut slots: HashMap<String, usize> = HashMap::new();
        slots.insert("y".into(), 2);

        let cir = vec![
            CIRInstr { op: "global_load".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Var("y".into())],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                       srcs: vec![CIROperand::Var("v0".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (bytes, _, g_relocs) = compile_with_globals(
            &ctx("f_slot", &[], "i64"), &cir, &slots
        ).expect("compile ok");

        let r = g_relocs[0];
        // The LDR instruction is immediately after the ADD (r.add_word + 1).
        let ldr_byte = (r.add_word + 1) * 4;
        let ldr_word = u32::from_le_bytes(bytes[ldr_byte..ldr_byte+4].try_into().unwrap());
        // LDR X0, [X1, #16]: 0xF9400000 | (imm12=2 << 10) | (X1=1 << 5) | X0=0
        //   = 0xF9400000 | 0x800 | 0x20 | 0 = 0xF9400820
        assert_eq!(ldr_word, 0xF9400820, "LDR X0,[X1,#16] for slot 2");
    }

    #[test]
    fn global_store_unknown_name_errors() {
        let slots: HashMap<String, usize> = HashMap::new(); // empty!
        let cir = vec![
            CIRInstr { op: "global_store".into(), dest: None,
                       srcs: vec![CIROperand::Var("z".into()), CIROperand::Int(0)],
                       ty: "void".into(), deopt_to: None },
        ];
        let result = compile_with_globals(&ctx("f_err", &[], "void"), &cir, &slots);
        assert!(result.is_err(), "unknown global should error");
    }

    #[test]
    fn two_globals_produce_two_relocs() {
        let mut slots: HashMap<String, usize> = HashMap::new();
        slots.insert("a".into(), 0);
        slots.insert("b".into(), 1);

        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Int(1)], ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "global_store".into(), dest: None,
                       srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("v0".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "global_load".into(), dest: Some("v1".into()),
                       srcs: vec![CIROperand::Var("b".into())],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                       srcs: vec![CIROperand::Var("v1".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (_, _, g_relocs) = compile_with_globals(
            &ctx("f_two", &[], "i64"), &cir, &slots
        ).expect("compile ok");
        assert_eq!(g_relocs.len(), 2, "one reloc per global access");
    }

    #[test]
    fn type_assert_emits_udf() {
        let cir = vec![
            CIRInstr { op: "type_assert".into(), dest: None,
                       srcs: vec![CIROperand::Var("x".into()), CIROperand::Var("u8".into())],
                       ty: "void".into(), deopt_to: Some(0) },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let params = vec![("x".into(), "any".into())];
        let bytes = compile(&ctx("guard", &params, "void"), &cir).expect("ok");
        // udf #0xDEAD has the bit pattern 0xDEAD.  Search for it.
        let words: Vec<u32> = bytes.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        assert!(words.contains(&0x0000DEAD), "expected udf #0xDEAD in {words:?}");
    }

    // ---- LANG83 PR1b: floor division, trap, write_i64 (structural) ----
    //
    // No AArch64 execution on the x86-64 CI/dev hosts, so these compare the
    // emitted words against the *encoder's own* encoding of each expected
    // instruction (the encoder is separately tested against the ARM ARM).

    /// The encoder's word for one instruction.
    fn word_of(emit: impl FnOnce(&mut Assembler)) -> u32 {
        let mut a = Assembler::new();
        emit(&mut a);
        let bytes = a.finish().expect("single instruction encodes");
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    fn words(bytes: &[u8]) -> Vec<u32> {
        bytes.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    fn floor_fn(op: &str) -> (Vec<u32>, Vec<ExternalReloc>) {
        let params = vec![("a".into(), "i64".into()), ("b".into(), "i64".into())];
        let cir = vec![
            make_binop_cir(op, "q", "a", "b", "i64"),
            CIRInstr { op: "ret_i64".into(), dest: None, srcs: vec![CIROperand::Var("q".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (bytes, relocs) = compile_with_relocs(&ctx("f", &params, "i64"), &cir)
            .unwrap_or_else(|e| panic!("{op}: {e}"));
        (words(&bytes), relocs)
    }

    fn pos(ws: &[u32], w: u32) -> usize {
        ws.iter().position(|x| *x == w).unwrap_or_else(|| panic!("{w:#010x} not in {ws:08x?}"))
    }

    #[test]
    fn i64_div_floor_guards_both_edges_before_sdiv_then_fixes_up() {
        let (ws, relocs) = floor_fn("i64_div_floor");
        let trap_div_zero = pos(&ws, word_of(|a| a.movz(Reg::X0, 3, 0)));
        let minus_one = pos(&ws, word_of(|a| a.add_imm(Reg::X9, Reg::X1, 1).unwrap()));
        let min_cmp = pos(&ws, word_of(|a| a.cmp(Reg::X0, Reg::X9)));
        let trap_overflow = pos(&ws, word_of(|a| a.movz(Reg::X0, 5, 0)));
        let sdiv = pos(&ws, word_of(|a| a.sdiv(Reg::X2, Reg::X0, Reg::X1)));
        assert!(trap_div_zero < minus_one && minus_one < min_cmp && min_cmp < trap_overflow && trap_overflow < sdiv,
            "both edges are tested before the hardware divide");
        let msub = pos(&ws, word_of(|a| a.msub(Reg::X10, Reg::X2, Reg::X1, Reg::X0)));
        let eor = pos(&ws, word_of(|a| a.eor(Reg::X11, Reg::X10, Reg::X1)));
        let dec = pos(&ws, word_of(|a| a.sub_imm(Reg::X2, Reg::X2, 1).unwrap()));
        assert!(sdiv < msub && msub < eor && eor < dec);
        assert_eq!(relocs.iter().filter(|r| r.symbol == "__twig_trap").count(), 2);
        assert_eq!(ws.iter().filter(|w| **w == u32::from(TRAP_UDF_IMM)).count(), 2, "udf after each trap call");
    }

    #[test]
    fn i64_mod_floor_divides_by_one_for_minus_one_and_adds_the_divisor() {
        let (ws, relocs) = floor_fn("i64_mod_floor");
        assert_eq!(relocs.iter().filter(|r| r.symbol == "__twig_trap").count(), 1, "only Trap.DivZero");
        assert!(!ws.contains(&word_of(|a| a.movz(Reg::X0, 5, 0))), "no Trap.Overflow");
        let one = pos(&ws, word_of(|a| a.movz(Reg::X1, 1, 0)));
        let sdiv = pos(&ws, word_of(|a| a.sdiv(Reg::X2, Reg::X0, Reg::X1)));
        let add = pos(&ws, word_of(|a| a.add(Reg::X10, Reg::X10, Reg::X1)));
        assert!(one < sdiv && sdiv < add);
    }

    // ---- LANG83 PR4: overflow-checked arithmetic (structural) ----

    fn checked_fn(op: &str) -> (Vec<u32>, Vec<ExternalReloc>) {
        let params = vec![("a".into(), "i64".into()), ("b".into(), "i64".into())];
        let srcs = if op == "i64_neg_ovf" {
            vec![CIROperand::Var("a".into())]
        } else {
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())]
        };
        let cir = vec![
            CIRInstr { op: op.into(), dest: Some("r".into()), srcs, ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None, srcs: vec![CIROperand::Var("r".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (bytes, relocs) = compile_with_relocs(&ctx("f", &params, "i64"), &cir)
            .unwrap_or_else(|e| panic!("{op}: {e}"));
        (words(&bytes), relocs)
    }

    /// `b.cond` forward by `n` words: `0x54000000 | imm19 << 5 | cond`.
    fn b_cond_word(cond: Cond, n: u32) -> u32 {
        0x5400_0000 | (n << 5) | cond as u32
    }

    /// add/sub/neg: the flag-setting instruction, then `b.vc` over exactly the
    /// three-word trap (`movz w0, #5; bl __twig_trap; udf`), then the store.
    #[test]
    fn checked_add_sub_neg_branch_on_v_clear_over_the_overflow_trap() {
        for (op, arith) in [
            ("i64_add_ovf", word_of(|a| a.adds(Reg::X2, Reg::X0, Reg::X1))),
            ("i64_sub_ovf", word_of(|a| a.subs(Reg::X2, Reg::X0, Reg::X1))),
            ("i64_neg_ovf", word_of(|a| a.negs(Reg::X2, Reg::X0))),
        ] {
            let (ws, relocs) = checked_fn(op);
            let at = pos(&ws, arith);
            assert_eq!(ws[at + 1], b_cond_word(Cond::Vc, 4), "{op}: b.vc over the trap");
            assert_eq!(ws[at + 2], word_of(|a| a.movz(Reg::X0, 5, 0)), "{op}: Trap.Overflow id");
            assert_eq!(ws[at + 3] & 0xFC00_0000, 0x9400_0000, "{op}: bl");
            assert_eq!(ws[at + 4], u32::from(TRAP_UDF_IMM), "{op}: udf after the noreturn call");
            assert_eq!(relocs.len(), 1, "{op}");
            assert_eq!((relocs[0].symbol.as_str(), relocs[0].word_idx), ("__twig_trap", at + 3), "{op}");
            // The result is stored after the check (str x2, [sp, #slot]).
            assert_eq!(ws[at + 5] & 0xFFC0_001F, 0xF900_0002, "{op}: str x2 after the trap");
        }
    }

    #[test]
    fn checked_mul_compares_smulh_with_the_low_half_sign() {
        let (ws, relocs) = checked_fn("i64_mul_ovf");
        let mul = pos(&ws, word_of(|a| a.mul(Reg::X2, Reg::X0, Reg::X1)));
        assert_eq!(ws[mul + 1], word_of(|a| a.smulh(Reg::X9, Reg::X0, Reg::X1)));
        assert_eq!(ws[mul + 2], word_of(|a| a.cmp_asr(Reg::X9, Reg::X2, 63).unwrap()));
        assert_eq!(ws[mul + 3], b_cond_word(Cond::Eq, 4), "b.eq over the trap");
        assert_eq!(ws[mul + 4], word_of(|a| a.movz(Reg::X0, 5, 0)));
        assert_eq!(ws[mul + 6], u32::from(TRAP_UDF_IMM));
        assert_eq!(relocs.iter().filter(|r| r.symbol == "__twig_trap").count(), 1);
    }

    // ── LANG83 PR6c: IEEE f64 arithmetic and the sign bit ──────────────────

    fn pr6c_fn(op: &str, srcs: Vec<CIROperand>) -> Vec<u32> {
        let cir = |op: &str, dest: Option<&str>, srcs: Vec<CIROperand>| CIRInstr {
            op: op.into(), dest: dest.map(Into::into), srcs, ty: "f64".into(), deopt_to: None,
        };
        let params: [(String, String); 0] = [];
        let body = vec![
            cir("const_f64", Some("a"), vec![CIROperand::Float(1.5)]),
            cir("const_f64", Some("b"), vec![CIROperand::Float(0.0)]),
            cir(op, Some("r"), srcs),
            cir("ret_void", None, vec![]),
        ];
        let (bytes, _) = compile_with_relocs(&ctx("f", &params, "void"), &body).unwrap_or_else(|e| panic!("{op}: {e}"));
        words(&bytes)
    }

    /// The four binops are one FP instruction on d0, d1, then the store from
    /// d0 — no compare, no trap (FPCR trap enables are clear).
    #[test]
    fn ieee_binops_are_one_fp_instruction() {
        let ab = || vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())];
        for (op, word) in [
            ("f64_add", word_of(|a| a.fadd(Reg::X0, Reg::X0, Reg::X1))),
            ("f64_sub", word_of(|a| a.fsub(Reg::X0, Reg::X0, Reg::X1))),
            ("f64_mul", word_of(|a| a.fmul(Reg::X0, Reg::X0, Reg::X1))),
            ("f64_div", word_of(|a| a.fdiv(Reg::X0, Reg::X0, Reg::X1))),
        ] {
            let ws = pr6c_fn(op, ab());
            pos(&ws, word);
            assert!(!ws.contains(&u32::from(TRAP_UDF_IMM)), "{op}: no trap");
        }
    }

    /// `f64_neg` flips bit 63 with an integer `eor` (exact IEEE negate);
    /// `f64_signbit` is a LOGICAL `lsr` by 63 (0 or 1, never -1).
    #[test]
    fn ieee_neg_and_signbit_work_on_the_raw_bits() {
        let ws = pr6c_fn("f64_neg", vec![CIROperand::Var("b".into())]);
        let mask = pos(&ws, word_of(|a| a.movz(Reg::X1, 0x8000, 3)));
        assert_eq!(ws[mask + 1], word_of(|a| a.eor(Reg::X0, Reg::X0, Reg::X1)));
        let ws = pr6c_fn("f64_signbit", vec![CIROperand::Var("a".into())]);
        let shift = pos(&ws, word_of(|a| a.movz(Reg::X1, 63, 0)));
        assert_eq!(ws[shift + 1], word_of(|a| a.lsr_reg(Reg::X0, Reg::X0, Reg::X1)));
        // A propagated float literal is materialised as its bits (-0.0 is
        // just the sign bit), an integer literal is refused.
        let ws = pr6c_fn("f64_signbit", vec![CIROperand::Float(-0.0)]);
        pos(&ws, word_of(|a| a.movz(Reg::X0, 0x8000, 3)));
        let params: [(String, String); 0] = [];
        let bad = vec![CIRInstr { op: "f64_neg".into(), dest: Some("r".into()),
                                  srcs: vec![CIROperand::Int(1)], ty: "f64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "void"), &bad).is_err());
    }

    // ── LANG83 PR7b: the neutral float primitives ────────────────────────────

    /// `f64_class` is the magnitude compared once against +Infinity's bits
    /// and three `cset`s summed — inline, no call.
    #[test]
    fn f64_class_is_three_csets_on_the_magnitude() {
        let ws = pr6c_fn("f64_class", vec![CIROperand::Var("a".into())]);
        let one = pos(&ws, word_of(|a| a.movz(Reg::X1, 1, 0)));
        assert_eq!(ws[one + 1], word_of(|a| a.lsl_reg(Reg::X0, Reg::X0, Reg::X1)));
        assert_eq!(ws[one + 2], word_of(|a| a.lsr_reg(Reg::X0, Reg::X0, Reg::X1)));
        pos(&ws, word_of(|a| a.cset(Reg::X3, Cond::Ne)));
        let hs = pos(&ws, word_of(|a| a.cset(Reg::X2, Cond::Hs)));
        assert_eq!(ws[hs + 1], word_of(|a| a.add(Reg::X3, Reg::X3, Reg::X2)));
        assert_eq!(ws[hs + 2], word_of(|a| a.cset(Reg::X2, Cond::Hi)));
        assert_eq!(ws[hs + 3], word_of(|a| a.add(Reg::X3, Reg::X3, Reg::X2)));
        let params: [(String, String); 0] = [];
        let bad = vec![CIRInstr { op: "f64_class".into(), dest: Some("r".into()),
                                  srcs: vec![CIROperand::Int(1)], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "void"), &bad).is_err(), "an integer literal is not float bits");
    }

    /// `f64_digits` / `f64_exp10` are `bl __twig_f64_*` with the bits in x0,
    /// and the result is stored from x0 right after the call.
    #[test]
    fn f64_digits_and_exp10_call_the_runtime_with_the_bits() {
        for op in ["f64_digits", "f64_exp10"] {
            let cir = |op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str| CIRInstr {
                op: op.into(), dest: dest.map(Into::into), srcs, ty: ty.into(), deopt_to: None,
            };
            let params: [(String, String); 0] = [];
            let body = vec![
                cir("const_f64", Some("a"), vec![CIROperand::Float(1.5)], "f64"),
                cir(op, Some("d"), vec![CIROperand::Var("a".into())], "i64"),
                cir("ret_void", None, vec![], "void"),
            ];
            let (bytes, relocs) = compile_with_relocs(&ctx("f", &params, "void"), &body).unwrap();
            let ws = words(&bytes);
            let call = relocs.iter().find(|r| r.symbol == format!("__twig_{op}")).expect(op).word_idx;
            assert_eq!(ws[call] & 0xFC00_0000, 0x9400_0000, "{op}: bl");
            // The word after the call stores x0 (STR Xt, Rt = 0).
            assert_eq!(ws[call + 1] & 0xFFC0_001F, 0xF900_0000, "{op}: str x0, [sp, #slot]");
        }
    }

    /// P0 #24339 slice 1: `f64_sqrt` emits one `FSQRT D0, D0` over the
    /// loaded operand, and the missing-operand arms fail closed.
    #[test]
    fn f64_sqrt_emits_fsqrt() {
        let ws = pr6c_fn("f64_sqrt", vec![CIROperand::Var("a".into())]);
        let fsqrt = word_of(|a| a.fsqrt(Reg::X0, Reg::X0));
        assert!(ws.contains(&fsqrt), "f64_sqrt must emit FSQRT D0, D0");
        let params: [(String, String); 0] = [];
        let no_dest = vec![CIRInstr { op: "f64_sqrt".into(), dest: None,
            srcs: vec![CIROperand::Var("a".into())], ty: "f64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "void"), &no_dest).is_err());
        let no_src = vec![CIRInstr { op: "f64_sqrt".into(), dest: Some("r".into()),
            srcs: vec![], ty: "f64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "void"), &no_src).is_err());
    }

    /// **Executed** on real Apple-Silicon hardware: `FSQRT` follows IEEE —
    /// an exact root is exact, a negative input is NaN (never a trap).
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn f64_sqrt_executes() {
        let module = |x: f64| {
            let cir = vec![
                CIRInstr { op: "const_f64".into(), dest: Some("a".into()),
                    srcs: vec![CIROperand::Float(x)], ty: "f64".into(), deopt_to: None },
                CIRInstr { op: "f64_sqrt".into(), dest: Some("v0".into()),
                    srcs: vec![CIROperand::Var("a".into())], ty: "f64".into(), deopt_to: None },
                ret_u64("v0"),
            ];
            compile(&ctx("f", &[], "u64"), &cir).expect("f64_sqrt should compile")
        };
        assert_eq!(run_u64(&module(6.25)), 2.5_f64.to_bits());
        assert!(f64::from_bits(run_u64(&module(-1.0))).is_nan());
    }

    /// P0 #24339 slice 1: `f64_pow` is a `bl pow` with both operands
    /// loaded, and the missing-operand arms fail closed.
    #[test]
    fn f64_pow_calls_libm_pow() {
        let cir = |op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str| CIRInstr {
            op: op.into(), dest: dest.map(Into::into), srcs, ty: ty.into(), deopt_to: None,
        };
        let params: [(String, String); 0] = [];
        let body = vec![
            cir("const_f64", Some("a"), vec![CIROperand::Float(2.0)], "f64"),
            cir("const_f64", Some("b"), vec![CIROperand::Float(10.0)], "f64"),
            cir("f64_pow", Some("d"), vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "f64"),
            cir("ret_void", None, vec![], "void"),
        ];
        let (bytes, relocs) = compile_with_relocs(&ctx("f", &params, "void"), &body).expect("f64_pow");
        let ws = words(&bytes);
        let call = relocs.iter().find(|r| r.symbol == "pow").expect("pow reloc").word_idx;
        assert_eq!(ws[call] & 0xFC00_0000, 0x9400_0000, "f64_pow: bl");
        let one_src = vec![cir("f64_pow", Some("d"), vec![CIROperand::Var("a".into())], "f64")];
        assert!(compile(&ctx("f", &params, "void"), &one_src).is_err());
        let no_dest = vec![cir("f64_pow", None,
            vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())], "f64")];
        assert!(compile(&ctx("f", &params, "void"), &no_dest).is_err());
    }

    /// P0 #24339 slice 1: each libm trig/log/exp op calls its own symbol
    /// (`ln` maps to libm `log`), and a missing source fails closed.
    #[test]
    fn f64_libm_ops_call_their_symbols() {
        let cir = |op: &str, dest: Option<&str>, srcs: Vec<CIROperand>, ty: &str| CIRInstr {
            op: op.into(), dest: dest.map(Into::into), srcs, ty: ty.into(), deopt_to: None,
        };
        let params: [(String, String); 0] = [];
        for (op, sym) in [("f64_sin", "sin"), ("f64_cos", "cos"), ("f64_ln", "log"),
                          ("f64_exp", "exp"), ("f64_atan", "atan"), ("f64_tan", "tan")] {
            let body = vec![
                cir("const_f64", Some("a"), vec![CIROperand::Float(0.5)], "f64"),
                cir(op, Some("d"), vec![CIROperand::Var("a".into())], "f64"),
                cir("ret_void", None, vec![], "void"),
            ];
            let (bytes, relocs) = compile_with_relocs(&ctx("f", &params, "void"), &body)
                .unwrap_or_else(|e| panic!("{op} should compile: {e}"));
            let ws = words(&bytes);
            let call = relocs.iter().find(|r| r.symbol == sym).unwrap_or_else(|| panic!("{op}: {sym} reloc")).word_idx;
            assert_eq!(ws[call] & 0xFC00_0000, 0x9400_0000, "{op}: bl");
            let no_src = vec![cir(op, Some("d"), vec![], "f64")];
            assert!(compile(&ctx("f", &params, "void"), &no_src).is_err(), "{op}: missing src");
        }
    }

    /// P0 #24339 slice 1: the `f64`-suffix integer-mnemonic path
    /// (`add_f64` etc. through `emit_binop`, `div_f64` through
    /// `emit_div`) emits the floating-point opcodes, and short operand
    /// lists fail closed.
    #[test]
    fn f64_suffix_binops_emit_float_opcodes() {
        for op in ["add", "sub", "mul"] {
            let bytes = f64_binop_module(op, 2.5, 2.0);
            assert!(!bytes.is_empty(), "{op}_f64 should compile");
        }
        let params: [(String, String); 0] = [];
        let one_src = |op: &str| vec![CIRInstr { op: op.into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Var("a".into())], ty: "f64".into(), deopt_to: None }];
        for op in ["add_f64", "sub_f64", "mul_f64", "div_f64", "f64_add", "cmp_eq_f64"] {
            assert!(compile(&ctx("f", &params, "void"), &one_src(op)).is_err(), "{op}: one src");
            let no_dest = vec![CIRInstr { op: op.into(), dest: None,
                srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                ty: "f64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params, "void"), &no_dest).is_err(), "{op}: no dest");
        }
    }

    /// P0 #24339 slice 1: the binary overflow-checked emissions
    /// (`adds`/`subs` with `b.vc`, `mul`+`smulh`+compare) and the
    /// `Trap.Overflow` call they share.
    #[test]
    fn checked_binary_ops_emit_overflow_branches() {
        let adds = word_of(|a| a.adds(Reg::X2, Reg::X0, Reg::X1));
        let subs = word_of(|a| a.subs(Reg::X2, Reg::X0, Reg::X1));
        let mul = word_of(|a| a.mul(Reg::X2, Reg::X0, Reg::X1));
        let smulh = word_of(|a| a.smulh(Reg::X9, Reg::X0, Reg::X1));
        let params = [("x".into(), "i64".into()), ("y".into(), "i64".into())];
        for (op, probe) in [("i64_add_ovf", adds), ("i64_sub_ovf", subs)] {
            let cir = vec![
                CIRInstr { op: op.into(), dest: Some("v0".into()),
                    srcs: vec![CIROperand::Var("x".into()), CIROperand::Var("y".into())],
                    ty: "i64".into(), deopt_to: None },
                CIRInstr { op: "ret_i64".into(), dest: None,
                    srcs: vec![CIROperand::Var("v0".into())], ty: "i64".into(), deopt_to: None },
            ];
            let bytes = compile(&ctx("f", &params, "i64"), &cir).expect(op);
            let ws = words(&bytes);
            assert!(ws.contains(&probe), "{op}: expected its flag-setting opcode");
        }
        let cir = vec![
            CIRInstr { op: "i64_mul_ovf".into(), dest: Some("v0".into()),
                srcs: vec![CIROperand::Var("x".into()), CIROperand::Var("y".into())],
                ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("v0".into())], ty: "i64".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("f", &params, "i64"), &cir).expect("i64_mul_ovf");
        let ws = words(&bytes);
        assert!(ws.contains(&mul), "mul_ovf: mul");
        assert!(ws.contains(&smulh), "mul_ovf: smulh high-word check");
    }

    /// P0 #24339 slice 1: hostile inputs to the small-integer helpers —
    /// short operand lists fail closed, and `mod_f64` (undefined over
    /// reals) refuses instead of emitting an integer `msub` chain.
    #[test]
    fn small_int_helpers_reject_malformed_input() {
        let params: [(String, String); 0] = [];
        for op in ["cmp_eq_u8", "div_u8", "mod_u8", "and_u8", "shl_u8", "i64_div_floor"] {
            let one_src = vec![CIRInstr { op: op.into(), dest: Some("v0".into()),
                srcs: vec![CIROperand::Var("a".into())], ty: "i64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params, "void"), &one_src).is_err(), "{op}: one src");
        }
        // Single-source ops fail on zero sources (one undeclared Var would
        // simply allocate a slot and compile).
        for op in ["int_to_real", "real_to_int_trunc", "real_to_int_floor", "neg_f64", "f64_neg"] {
            let no_src = vec![CIRInstr { op: op.into(), dest: Some("v0".into()),
                srcs: vec![], ty: "f64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params, "void"), &no_src).is_err(), "{op}: no src");
        }
        let mod_f64 = vec![CIRInstr { op: "mod_f64".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
            ty: "f64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "void"), &mod_f64).is_err(), "mod_f64 refuses");
        let int_src = vec![CIRInstr { op: "neg_f64".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Int(1)], ty: "f64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "void"), &int_src).is_err(), "neg_f64: Int is not bits");
    }

    /// P0 #24339 slice 1b: labels and jumps resolve through the pre-pass
    /// (forward references included), and a malformed label fails closed.
    #[test]
    fn label_and_forward_jump_resolve() {
        let params = [("c".into(), "i64".into())];
        let body = vec![
            CIRInstr { op: "jmp_if_true".into(), dest: None,
                srcs: vec![CIROperand::Var("c".into()), CIROperand::Var("done".into())],
                ty: "void".into(), deopt_to: None },
            CIRInstr { op: "label".into(), dest: None,
                srcs: vec![CIROperand::Var("done".into())], ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                ty: "void".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("f", &params, "void"), &body).expect("label+jmp");
        let ws = words(&bytes);
        // CBNZ X0, #0 with a bound-then-finished label (offset 0).
        let cbnz = {
            let mut a = Assembler::new();
            let l = a.create_label();
            a.cbnz(Reg::X0, l);
            a.bind(l).expect("bind");
            u32::from_le_bytes(a.finish().expect("asm")[0..4].try_into().expect("word"))
        };
        assert!(ws.contains(&cbnz), "cbnz for jmp_if_true");
        let bad_label = vec![CIRInstr { op: "label".into(), dest: None,
            srcs: vec![CIROperand::Int(0)], ty: "void".into(), deopt_to: None }];
        let params0: [(String, String); 0] = [];
        assert!(compile(&ctx("f", &params0, "void"), &bad_label).is_err());
    }

    /// P0 #24339 slice 1b: calls — a non-Var callee and >8 args fail
    /// closed; self-recursion emits a linked `bl`, a cross-function call
    /// records an external reloc for the AOT linker.
    #[test]
    fn calls_emit_bl_or_external_reloc() {
        let params0: [(String, String); 0] = [];
        let bad_callee = vec![CIRInstr { op: "call".into(), dest: Some("r".into()),
            srcs: vec![CIROperand::Int(0)], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "i64"), &bad_callee).is_err());
        let mut many: Vec<CIROperand> = vec![CIROperand::Var("g".into())];
        for i in 0..9 {
            many.push(CIROperand::Var(format!("a{i}")));
        }
        let too_many = vec![CIRInstr { op: "call".into(), dest: Some("r".into()),
            srcs: many, ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "i64"), &too_many).is_err());
        // Self-recursion: `call f` links against the pre-created entry label.
        let params = [("x".into(), "i64".into())];
        let body = vec![
            CIRInstr { op: "call".into(), dest: Some("r".into()),
                srcs: vec![CIROperand::Var("f".into()), CIROperand::Var("x".into())],
                ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("r".into())], ty: "i64".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("f", &params, "i64"), &body).expect("self call");
        assert!(words(&bytes).iter().any(|w| w & 0xFC000000 == 0x94000000), "self call: bl");
        // Cross-function: placeholder `bl` plus an external reloc.
        let body = vec![
            CIRInstr { op: "call".into(), dest: Some("r".into()),
                srcs: vec![CIROperand::Var("g".into()), CIROperand::Var("x".into())],
                ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("r".into())], ty: "i64".into(), deopt_to: None },
        ];
        let (bytes, relocs) = compile_with_relocs(&ctx("f", &params, "i64"), &body).expect("cross call");
        let ws = words(&bytes);
        let call = relocs.iter().find(|r| r.symbol == "g").expect("g reloc").word_idx;
        assert_eq!(ws[call] & 0xFC000000, 0x94000000, "cross call: bl placeholder");
    }

    /// P0 #24339 slice 1b: frame limits fail closed (`FrameTooLarge`
    /// past 508 slots) and large frames take the split epilogue
    /// (`ldr fp; ldr lr; add sp` instead of one post-indexed `ldp`).
    #[test]
    fn frame_limits_and_large_epilogue() {
        let params0: [(String, String); 0] = [];
        let mut huge = vec![];
        for i in 0..510 {
            huge.push(CIRInstr { op: "const_i64".into(), dest: Some(format!("v{i}")),
                srcs: vec![CIROperand::Int(i)], ty: "i64".into(), deopt_to: None });
        }
        huge.push(CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
            ty: "void".into(), deopt_to: None });
        match compile(&ctx("f", &params0, "void"), &huge) {
            Err(e) if e.contains("FrameTooLarge") => {},
            Err(e) => panic!("expected FrameTooLarge, got {e}"),
            Ok(_) => panic!("510 slots must not fit the frame"),
        }
        let mut wide = vec![];
        for i in 0..70 {
            wide.push(CIRInstr { op: "const_i64".into(), dest: Some(format!("v{i}")),
                srcs: vec![CIROperand::Int(i)], ty: "i64".into(), deopt_to: None });
        }
        wide.push(CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
            ty: "void".into(), deopt_to: None });
        let bytes = compile(&ctx("f", &params0, "void"), &wide).expect("wide frame");
        let ws = words(&bytes);
        let ldr_fp = word_of(|a| { a.ldr(Reg::Fp, Reg::Sp, 0).expect("ldr"); });
        let ldr_lr = word_of(|a| { a.ldr(Reg::Lr, Reg::Sp, 8).expect("ldr"); });
        assert!(ws.contains(&ldr_fp), "large frame restores fp separately");
        assert!(ws.contains(&ldr_lr), "large frame restores lr separately");
    }

    /// P0 #24339 slice 1b: a folded float constant negates through the
    /// bits path, and integer suffixes reject missing operands.
    #[test]
    fn neg_variants_cover_const_and_errors() {
        let folded = vec![
            CIRInstr { op: "neg_f64".into(), dest: Some("v0".into()),
                srcs: vec![CIROperand::Float(2.5)], ty: "f64".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                ty: "void".into(), deopt_to: None },
        ];
        let params0: [(String, String); 0] = [];
        let bytes = compile(&ctx("f", &params0, "void"), &folded).expect("neg_f64 of a constant");
        let mask = word_of(|a| { a.mov_imm64(Reg::X1, 1u64 << 63); });
        assert!(words(&bytes).contains(&mask), "sign mask materialised");
        for op in ["neg_u8", "not_u8"] {
            let no_dest = vec![CIRInstr { op: op.into(), dest: None,
                srcs: vec![CIROperand::Var("a".into())], ty: "i64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params0, "void"), &no_dest).is_err(), "{op}: no dest");
            let no_src = vec![CIRInstr { op: op.into(), dest: Some("v0".into()),
                srcs: vec![], ty: "i64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params0, "void"), &no_src).is_err(), "{op}: no src");
        }
        // An integer-mnemonic op fed float bits refuses: reading `1.0`
        // as an integer would be a miscompile.
        let float_src = vec![CIRInstr { op: "add_u8".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Float(1.0), CIROperand::Var("b".into())],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &float_src).is_err(), "float into add_u8");
    }

    /// P0 #24339 slice 1c: the reference/array/field helpers fail closed
    /// on short operand lists (every missing handle/index/value arm).
    #[test]
    fn memory_helpers_reject_short_operand_lists() {
        let params0: [(String, String); 0] = [];
        let bad = |op: &str, n_srcs: usize| {
            let srcs = (0..n_srcs).map(|i| CIROperand::Var(format!("v{i}"))).collect();
            vec![CIRInstr { op: op.into(), dest: Some("r".into()),
                srcs, ty: "i64".into(), deopt_to: None }]
        };
        for (op, have) in [("alloc_array", 0), ("array_len", 0),
                            ("array_get", 0), ("array_get", 1),
                            ("field_load", 0), ("is_null", 0)] {
            assert!(compile(&ctx("f", &params0, "void"), &bad(op, have)).is_err(), "{op} with {have} srcs");
        }
        // array_set and field_store carry no dest; a dest fails before
        // any operand arm, so destless shapes pin the operand arms.
        for (op, have) in [("array_set", 0), ("array_set", 1), ("array_set", 2)] {
            let srcs = (0..have).map(|i| CIROperand::Var(format!("v{i}"))).collect();
            let body = vec![CIRInstr { op: (*op).into(), dest: None,
                srcs, ty: "i64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params0, "void"), &body).is_err(), "{op} with {have} srcs");
        }
        // field_store reads its index from srcs[1] as an integer literal,
        // so a Var index would fail before the missing-value arm.
        let store_no_value = vec![CIRInstr { op: "field_store".into(), dest: None,
            srcs: vec![CIROperand::Var("p".into()), CIROperand::Int(0)],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &store_no_value).is_err(), "field_store: no value");
        let no_dest = vec![CIRInstr { op: "mov_u8".into(), dest: None,
            srcs: vec![CIROperand::Var("a".into())], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &no_dest).is_err(), "mov_u8: no dest");
        assert!(compile(&ctx("f", &params0, "void"), &bad("mov_u8", 0)).is_err(), "mov_u8: no src");
        // A bare `ret` with no source fails closed instead of loading garbage.
        let bare_ret = vec![CIRInstr { op: "ret_i64".into(), dest: None,
            srcs: vec![], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &bare_ret).is_err(), "ret_i64: no src");
        // The happy paths: a typed move and an `i64` modulo reach the epilogue.
        let params = [("a".into(), "i64".into()), ("b".into(), "i64".into())];
        let body = vec![
            CIRInstr { op: "mov_u8".into(), dest: Some("v0".into()),
                srcs: vec![CIROperand::Var("a".into())], ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "mod_u8".into(), dest: Some("v1".into()),
                srcs: vec![CIROperand::Var("v0".into()), CIROperand::Var("b".into())],
                ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("v1".into())], ty: "i64".into(), deopt_to: None },
        ];
        assert!(!compile(&ctx("f", &params, "i64"), &body).expect("mov+mod").is_empty());
    }

    /// P0 #24339 slice 2: globals fail closed on unknown names, non-Var
    /// names, and slot indices past the 12-bit LDR/STR offset reach.
    #[test]
    fn globals_reject_bad_names_and_far_slots() {
        let params0: [(String, String); 0] = [];
        let empty: HashMap<String, usize> = HashMap::new();
        // Unknown global on both sides.
        let load_unknown = vec![CIRInstr { op: "global_load".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Var("nope".into())], ty: "i64".into(), deopt_to: None }];
        assert!(compile_with_globals(&ctx("f", &params0, "void"), &load_unknown, &empty).is_err());
        let store_unknown = vec![CIRInstr { op: "global_store".into(), dest: None,
            srcs: vec![CIROperand::Var("nope".into()), CIROperand::Var("v".into())],
            ty: "void".into(), deopt_to: None }];
        assert!(compile_with_globals(&ctx("f", &params0, "void"), &store_unknown, &empty).is_err());
        // Non-Var names and missing values.
        let load_int = vec![CIRInstr { op: "global_load".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Int(0)], ty: "i64".into(), deopt_to: None }];
        assert!(compile_with_globals(&ctx("f", &params0, "void"), &load_int, &empty).is_err());
        let store_short = vec![CIRInstr { op: "global_store".into(), dest: None,
            srcs: vec![CIROperand::Var("x".into())], ty: "void".into(), deopt_to: None }];
        let mut slots: HashMap<String, usize> = HashMap::new();
        slots.insert("x".into(), 0);
        assert!(compile_with_globals(&ctx("f", &params0, "void"), &store_short, &slots).is_err());
        // Slot 4096 needs byte offset 32768, past the 12-bit LDR/STR reach.
        let mut far: HashMap<String, usize> = HashMap::new();
        far.insert("g".into(), 4096);
        let load_far = vec![CIRInstr { op: "global_load".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Var("g".into())], ty: "i64".into(), deopt_to: None }];
        assert!(compile_with_globals(&ctx("f", &params0, "void"), &load_far, &far).is_err());
        let store_far = vec![CIRInstr { op: "global_store".into(), dest: None,
            srcs: vec![CIROperand::Var("g".into()), CIROperand::Var("v".into())],
            ty: "void".into(), deopt_to: None }];
        assert!(compile_with_globals(&ctx("f", &params0, "void"), &store_far, &far).is_err());
    }

    /// P0 #24339 slice 2: `i64_mod_floor` lowers through the same
    /// MIN/−1-guarded path as `i64_div_floor` (remainder instead of quotient).
    #[test]
    fn mod_floor_lowers_guarded_remainder() {
        let params = [("a".into(), "i64".into()), ("b".into(), "i64".into())];
        let body = vec![
            CIRInstr { op: "i64_mod_floor".into(), dest: Some("v0".into()),
                srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("b".into())],
                ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                srcs: vec![CIROperand::Var("v0".into())], ty: "i64".into(), deopt_to: None },
        ];
        let bytes = compile(&ctx("f", &params, "i64"), &body).expect("mod_floor");
        let ws = words(&bytes);
        let msub = word_of(|a| a.msub(Reg::X10, Reg::X2, Reg::X1, Reg::X0));
        assert!(ws.contains(&msub), "mod_floor: msub remainder");
    }

    /// P0 #24339 slice 3: `call_builtin` validates name, arity, and the
    /// dest/returns contract before emitting anything.
    #[test]
    fn call_builtin_rejects_bad_signatures() {
        let params0: [(String, String); 0] = [];
        let builtin = |name: &str, dest: Option<&str>, args: Vec<CIROperand>| {
            let mut srcs = vec![CIROperand::Var(name.into())];
            srcs.extend(args);
            vec![CIRInstr { op: "call_builtin".into(), dest: dest.map(Into::into),
                srcs, ty: "void".into(), deopt_to: None }]
        };
        let v = |n: &str| CIROperand::Var(n.into());
        // Unknown builtin.
        assert!(compile(&ctx("f", &params0, "void"), &builtin("nope", None, vec![v("a")])).is_err());
        // putchar takes exactly 1 arg.
        assert!(compile(&ctx("f", &params0, "void"), &builtin("putchar", None, vec![])).is_err());
        assert!(compile(&ctx("f", &params0, "void"), &builtin("putchar", None, vec![v("a"), v("b")])).is_err());
        // gc_alloc returns a value: a dest is mandatory.
        assert!(compile(&ctx("f", &params0, "void"), &builtin("gc_alloc", None, vec![v("a")])).is_err());
        // putchar returns void: a dest is forbidden.
        assert!(compile(&ctx("f", &params0, "void"), &builtin("putchar", Some("r"), vec![v("a")])).is_err());
    }

    /// P0 #24339 slice 3: `alloc_ref_array` takes the tracing-allocator
    /// branch (no inline element-size move), and a bad element type for
    /// `array_get` fails in `native_array_elem_size` before any load.
    #[test]
    fn ref_array_and_bad_elem_ty() {
        let params0: [(String, String); 0] = [];
        let body = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("n".into()),
                srcs: vec![CIROperand::Int(3)], ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "alloc_ref_array".into(), dest: Some("a".into()),
                srcs: vec![CIROperand::Var("n".into())], ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                ty: "void".into(), deopt_to: None },
        ];
        let (bytes, relocs) = compile_with_relocs(&ctx("f", &params0, "void"), &body)
            .expect("alloc_ref_array");
        assert!(relocs.iter().any(|r| r.symbol == "__twig_alloc_ref_array"));
        assert!(!bytes.is_empty());
        // f32 is not a native element width.
        let bad_elem = vec![CIRInstr { op: "array_get".into(), dest: Some("r".into()),
            srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("i".into())],
            ty: "f32".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &bad_elem).is_err());
        // A float handle is not address bits: the first load refuses.
        let float_handle = vec![CIRInstr { op: "array_get".into(), dest: Some("r".into()),
            srcs: vec![CIROperand::Float(1.0), CIROperand::Var("i".into())],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &float_handle).is_err());
    }

    /// P0 #24339 slice 3b: force the callee failures behind each `?` —
    /// a bad element width, a float where address bits belong — so the
    /// error-propagation regions fail closed instead of staying dark.
    #[test]
    fn callee_failures_propagate_fail_closed() {
        let params0: [(String, String); 0] = [];
        // array_set with a dest fails before any operand arm.
        let with_dest = vec![CIRInstr { op: "array_set".into(), dest: Some("r".into()),
            srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("i".into()), CIROperand::Var("v".into())],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &with_dest).is_err(), "array_set: no dest allowed");
        // f32 is not a native element width: elem_size fails first.
        let set_bad_elem = vec![CIRInstr { op: "array_set".into(), dest: None,
            srcs: vec![CIROperand::Var("a".into()), CIROperand::Var("i".into()), CIROperand::Var("v".into())],
            ty: "f32".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &set_bad_elem).is_err(), "array_set f32");
        // Floats are not address bits or indices.
        for (slot, frame) in [(0, "handle"), (1, "index")] {
            let mut srcs = vec![CIROperand::Var("a".into()), CIROperand::Var("i".into()), CIROperand::Var("v".into())];
            srcs[slot] = CIROperand::Float(1.0);
            let body = vec![CIRInstr { op: "array_set".into(), dest: None,
                srcs, ty: "i64".into(), deopt_to: None }];
            assert!(compile(&ctx("f", &params0, "void"), &body).is_err(), "array_set float {frame}");
        }
        // field_store through a float pointer refuses in the first load.
        let float_ptr = vec![CIRInstr { op: "field_store".into(), dest: None,
            srcs: vec![CIROperand::Float(1.0), CIROperand::Int(0), CIROperand::Var("v".into())],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &float_ptr).is_err(), "field_store float ptr");
        // Byte buffers: arity/dest contract plus float-operand refusal.
        let byte_op = |op: &str, dest: Option<&str>, n: usize| {
            let srcs = (0..n).map(|i| CIROperand::Var(format!("v{i}"))).collect();
            vec![CIRInstr { op: op.into(), dest: dest.map(Into::into),
                srcs, ty: "i64".into(), deopt_to: None }]
        };
        assert!(compile(&ctx("f", &params0, "void"), &byte_op("load_byte", Some("r"), 1)).is_err());
        assert!(compile(&ctx("f", &params0, "void"), &byte_op("store_byte", Some("r"), 3)).is_err());
        let float_byte = vec![CIRInstr { op: "load_byte".into(), dest: Some("r".into()),
            srcs: vec![CIROperand::Float(1.0), CIROperand::Var("i".into())],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &float_byte).is_err(), "load_byte float");
    }

    /// P0 #24339 slice 4: jumps, returns, and float loads fail closed on
    /// missing targets, unknown labels, and wrong-kind operands.
    #[test]
    fn jumps_returns_and_float_loads_reject() {
        let params0: [(String, String); 0] = [];
        let jmp = |op: &str, srcs: Vec<CIROperand>| {
            vec![CIRInstr { op: op.into(), dest: None, srcs, ty: "void".into(), deopt_to: None }]
        };
        // A bare `jmp` names no target; an unknown label resolves nowhere.
        assert!(compile(&ctx("f", &params0, "void"), &jmp("jmp", vec![])).is_err());
        assert!(compile(&ctx("f", &params0, "void"),
            &jmp("jmp", vec![CIROperand::Var("nope".into())])).is_err());
        // `jmp_if_true` needs a condition AND a label.
        assert!(compile(&ctx("f", &params0, "void"),
            &jmp("jmp_if_true", vec![CIROperand::Var("c".into())])).is_err());
        // A return with no source, and a float where address bits belong.
        // (`ret_void` takes no source by design; `ret_i64` must have one.)
        let bare_ret = vec![CIRInstr { op: "ret_i64".into(), dest: None,
            srcs: vec![], ty: "void".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &bare_ret).is_err(), "ret_i64: no src");
        let float_ret = vec![CIRInstr { op: "ret_i64".into(), dest: None,
            srcs: vec![CIROperand::Float(1.0)], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &float_ret).is_err(), "ret_i64: float");
        // `f64_neg` loads float bits directly: an integer is not bits.
        let int_neg = vec![CIRInstr { op: "f64_neg".into(), dest: Some("v0".into()),
            srcs: vec![CIROperand::Int(1)], ty: "f64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &int_neg).is_err(), "f64_neg: Int");
        // `field_store` without even a pointer fails on the first arm.
        let no_ptr = vec![CIRInstr { op: "field_store".into(), dest: None,
            srcs: vec![], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &no_ptr).is_err(), "field_store: no ptr");
        // A non-literal index fails in field_index before the value arm.
        let var_idx = vec![CIRInstr { op: "field_store".into(), dest: None,
            srcs: vec![CIROperand::Var("p".into()), CIROperand::Var("i".into())],
            ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params0, "void"), &var_idx).is_err(), "field_store: Var index");
    }

    #[test]
    fn checked_ops_need_their_operands() {
        let params: [(String, String); 0] = [];
        let one_src = vec![CIRInstr { op: "i64_mul_ovf".into(), dest: Some("r".into()),
                                      srcs: vec![CIROperand::Var("a".into())], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "i64"), &one_src).is_err());
        let no_dest = vec![CIRInstr { op: "i64_neg_ovf".into(), dest: None,
                                      srcs: vec![CIROperand::Var("a".into())], ty: "i64".into(), deopt_to: None }];
        assert!(compile(&ctx("f", &params, "i64"), &no_dest).is_err());
    }

    #[test]
    fn trap_moves_the_kind_id_into_w0_and_calls_the_runtime() {
        let cir = vec![
            CIRInstr { op: "trap".into(), dest: None, srcs: vec![CIROperand::Var("Trap.User".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let params: [(String, String); 0] = [];
        let (bytes, relocs) = compile_with_relocs(&ctx("t", &params, "void"), &cir).expect("trap lowers");
        let ws = words(&bytes);
        let mov = pos(&ws, word_of(|a| a.movz(Reg::X0, 6, 0)));
        assert_eq!(ws[mov + 1] & 0xFC00_0000, 0x9400_0000, "BL follows");
        assert_eq!(ws[mov + 2], u32::from(TRAP_UDF_IMM), "udf after the noreturn call");
        assert_eq!(relocs.len(), 1);
        assert_eq!(relocs[0].symbol, "__twig_trap");
        assert_eq!(relocs[0].word_idx, mov + 1);
        let bad = vec![CIRInstr { op: "trap".into(), dest: None, srcs: vec![CIROperand::Var("Nope".into())],
                                  ty: "void".into(), deopt_to: None }];
        assert!(compile(&ctx("t", &params, "void"), &bad).is_err());
    }

    #[test]
    fn write_i64_calls_the_runtime_helper() {
        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("n".into()), srcs: vec![CIROperand::Int(-5)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "call_builtin".into(), dest: None,
                       srcs: vec![CIROperand::Var("write_i64".into()), CIROperand::Var("n".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let params: [(String, String); 0] = [];
        let (_bytes, relocs) = compile_with_relocs(&ctx("w", &params, "void"), &cir).unwrap();
        assert_eq!(relocs.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(), ["__twig_write_i64"]);
    }

    // ---- LANG40/LANG41: io_out handler (BL __twig_print_i64 external reloc) ----

    #[test]
    fn io_out_emits_bl_reloc() {
        // io_out with a single source should compile without error and emit
        // exactly one ExternalReloc targeting "__twig_print_i64".
        //
        // CIR:
        //   const_i64 v0 = 42
        //   io_out v0
        //   ret_void
        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Int(42)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "io_out".into(), dest: None,
                       srcs: vec![CIROperand::Var("v0".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None,
                       srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let (bytes, ext_relocs, _) = compile_with_globals(
            &ctx("print_42", &[], "void"), &cir, &HashMap::new()
        ).expect("io_out should compile");

        assert!(!bytes.is_empty(), "should produce machine code");
        assert_eq!(ext_relocs.len(), 1, "exactly one external reloc (the BL placeholder)");
        assert_eq!(ext_relocs[0].symbol, "__twig_print_i64",
                   "reloc target must be the print helper");
    }

    #[test]
    fn io_out_missing_src_errors() {
        // io_out with no sources should return an error, not panic.
        let cir = vec![
            CIRInstr { op: "io_out".into(), dest: None,
                       srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let result = compile_with_globals(
            &ctx("bad_io", &[], "void"), &cir, &HashMap::new()
        );
        assert!(result.is_err(), "io_out with no srcs should error");
    }

    // ── LANG75 — call_builtin lowering ────────────────────────────────────────

    #[test]
    fn call_builtin_putchar_emits_bl_reloc() {
        // CIR:
        //   const_i32 v0 = 65
        //   call_builtin "putchar", v0
        //   ret_void
        let cir = vec![
            CIRInstr { op: "const_i32".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Int(65)],
                       ty: "i32".into(), deopt_to: None },
            CIRInstr { op: "call_builtin".into(), dest: None,
                       srcs: vec![CIROperand::Var("putchar".into()),
                                  CIROperand::Var("v0".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None,
                       srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let (_bytes, ext_relocs, _) = compile_with_globals(
            &ctx("emit_A", &[], "void"), &cir, &HashMap::new()
        ).expect("call_builtin should compile");
        // Exactly one BL placeholder to __twig_putchar.
        let putc_relocs: Vec<_> = ext_relocs.iter()
            .filter(|r| r.symbol == "__twig_putchar").collect();
        assert_eq!(putc_relocs.len(), 1,
                   "expected exactly one __twig_putchar BL placeholder");
    }

    #[test]
    fn call_builtin_getchar_stores_x0_to_dest() {
        // CIR: call_builtin "getchar" → r; ret_i32 r
        let cir = vec![
            CIRInstr { op: "call_builtin".into(), dest: Some("r".into()),
                       srcs: vec![CIROperand::Var("getchar".into())],
                       ty: "i32".into(), deopt_to: None },
            CIRInstr { op: "ret_i32".into(), dest: None,
                       srcs: vec![CIROperand::Var("r".into())],
                       ty: "i32".into(), deopt_to: None },
        ];
        let (_bytes, ext_relocs, _) = compile_with_globals(
            &ctx("read_one", &[], "i32"), &cir, &HashMap::new()
        ).expect("call_builtin should compile");
        // One BL placeholder to __twig_getchar.
        assert_eq!(ext_relocs.iter().filter(|r| r.symbol == "__twig_getchar").count(), 1);
    }

    #[test]
    fn call_builtin_print_string_records_two_arg_loads() {
        // CIR: const_i64 p=0; const_i64 n=0; call_builtin "print_string", p, n
        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("p".into()),
                       srcs: vec![CIROperand::Int(0)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "const_i64".into(), dest: Some("n".into()),
                       srcs: vec![CIROperand::Int(0)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "call_builtin".into(), dest: None,
                       srcs: vec![CIROperand::Var("print_string".into()),
                                  CIROperand::Var("p".into()),
                                  CIROperand::Var("n".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None,
                       srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let (_bytes, ext_relocs, _) = compile_with_globals(
            &ctx("emit_str", &[], "void"), &cir, &HashMap::new()
        ).expect("call_builtin should compile");
        assert_eq!(ext_relocs.iter().filter(|r| r.symbol == "__twig_print_string").count(), 1);
    }

    #[test]
    fn call_builtin_unknown_name_refuses() {
        let cir = vec![
            CIRInstr { op: "call_builtin".into(), dest: None,
                       srcs: vec![CIROperand::Var("frobnicate".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let result = compile_with_globals(
            &ctx("bad_name", &[], "void"), &cir, &HashMap::new()
        );
        assert!(result.is_err(), "unknown builtin name should error");
    }

    /// LANG83 PR7e: the PR6a float writers are gone from the helper table,
    /// so a module that still calls one is refused, never linked against a
    /// runtime symbol that no longer exists.
    #[test]
    fn retired_float_writers_are_unknown_builtins() {
        for name in ["write_f64_py", "write_f64_js"] {
            let cir = vec![
                const_f64("x", 1.5),
                CIRInstr { op: "call_builtin".into(), dest: None,
                           srcs: vec![CIROperand::Var(name.into()), CIROperand::Var("x".into())],
                           ty: "void".into(), deopt_to: None },
                CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![], ty: "void".into(), deopt_to: None },
            ];
            let result = compile_with_globals(&ctx("f", &[], "void"), &cir, &HashMap::new());
            assert!(result.is_err(), "{name}");
        }
    }

    #[test]
    fn call_builtin_wrong_arity_refuses() {
        // putchar expects 1 arg; supplying 0 should be rejected.
        let cir = vec![
            CIRInstr { op: "call_builtin".into(), dest: None,
                       srcs: vec![CIROperand::Var("putchar".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let result = compile_with_globals(
            &ctx("bad_arity", &[], "void"), &cir, &HashMap::new()
        );
        assert!(result.is_err(), "wrong arity should error");
    }

    // ── LANG76 — byte memory ops + heap allocation ────────────────────────────

    #[test]
    fn alloc_bytes_emits_bl_to_runtime() {
        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("n".into()),
                       srcs: vec![CIROperand::Int(16)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "alloc_bytes".into(), dest: Some("buf".into()),
                       srcs: vec![CIROperand::Var("n".into())],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                       srcs: vec![CIROperand::Var("buf".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (_bytes, ext_relocs, _) = compile_with_globals(
            &ctx("a", &[], "i64"), &cir, &HashMap::new()
        ).expect("alloc_bytes should compile");
        assert_eq!(ext_relocs.iter().filter(|r| r.symbol == "__twig_alloc_byte_buffer").count(), 1);
    }

    #[test]
    fn load_byte_compiles() {
        // CIR: load_byte ptr, off -> v; ret_i64 v
        let params = vec![("ptr".into(), "i64".into()),
                          ("off".into(), "i64".into())];
        let cir = vec![
            CIRInstr { op: "load_byte".into(), dest: Some("v".into()),
                       srcs: vec![CIROperand::Var("ptr".into()),
                                  CIROperand::Var("off".into())],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                       srcs: vec![CIROperand::Var("v".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        let (_, relocs, _) = compile_with_globals(
            &ctx("lb", &params, "i64"), &cir, &HashMap::new(),
        ).expect("compile ok");
        assert_eq!(relocs.len(), 1);
        assert_eq!(relocs[0].symbol, "__twig_load_byte");
    }

    #[test]
    fn store_byte_compiles() {
        // CIR: store_byte ptr, off, val
        let params = vec![("ptr".into(), "i64".into()),
                          ("off".into(), "i64".into()),
                          ("val".into(), "i64".into())];
        let cir = vec![
            CIRInstr { op: "store_byte".into(), dest: None,
                       srcs: vec![CIROperand::Var("ptr".into()),
                                  CIROperand::Var("off".into()),
                                  CIROperand::Var("val".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None,
                       srcs: vec![], ty: "void".into(), deopt_to: None },
        ];
        let (_, relocs, _) = compile_with_globals(
            &ctx("sb", &params, "void"), &cir, &HashMap::new(),
        ).expect("compile ok");
        assert_eq!(relocs.len(), 1);
        assert_eq!(relocs[0].symbol, "__twig_store_byte");
    }

    #[test]
    fn load_byte_missing_offset_refuses() {
        let params = vec![("ptr".into(), "i64".into())];
        let cir = vec![
            CIRInstr { op: "load_byte".into(), dest: Some("v".into()),
                       srcs: vec![CIROperand::Var("ptr".into())],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "ret_i64".into(), dest: None,
                       srcs: vec![CIROperand::Var("v".into())],
                       ty: "i64".into(), deopt_to: None },
        ];
        assert!(compile(&ctx("bad", &params, "i64"), &cir).is_err());
    }

    #[test]
    fn store_byte_with_dest_refuses() {
        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("p".into()),
                       srcs: vec![CIROperand::Int(0)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "const_i64".into(), dest: Some("o".into()),
                       srcs: vec![CIROperand::Int(0)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "const_i64".into(), dest: Some("v".into()),
                       srcs: vec![CIROperand::Int(0)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "store_byte".into(), dest: Some("r".into()),  // illegal!
                       srcs: vec![CIROperand::Var("p".into()),
                                  CIROperand::Var("o".into()),
                                  CIROperand::Var("v".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        assert!(compile(&ctx("bad", &[], "void"), &cir).is_err());
    }

    #[test]
    fn call_builtin_print_i64_matches_io_out() {
        // call_builtin "print_i64", v should produce the same BL target.
        let cir = vec![
            CIRInstr { op: "const_i64".into(), dest: Some("v0".into()),
                       srcs: vec![CIROperand::Int(42)],
                       ty: "i64".into(), deopt_to: None },
            CIRInstr { op: "call_builtin".into(), dest: None,
                       srcs: vec![CIROperand::Var("print_i64".into()),
                                  CIROperand::Var("v0".into())],
                       ty: "void".into(), deopt_to: None },
            CIRInstr { op: "ret_void".into(), dest: None, srcs: vec![],
                       ty: "void".into(), deopt_to: None },
        ];
        let (_bytes, ext_relocs, _) = compile_with_globals(
            &ctx("p", &[], "void"), &cir, &HashMap::new()
        ).expect("call_builtin should compile");
        assert_eq!(ext_relocs.iter().filter(|r| r.symbol == "__twig_print_i64").count(), 1);
    }

    // =======================================================================
    // LANG-FULL E2 (native-AOT leg): narrow-width unsigned masking
    // =======================================================================
    //
    // A native 64-bit register holds the full result of `add_u8 200, 100`
    // (= 300); to make a `uⁿ` type *wrap* mod-2ⁿ like the other backends, the
    // codegen appends a `mov X2, #mask; and X0, X0, X2` after each narrow op.
    // The structural tests below prove the mask bytes are emitted (every host);
    // the executed tests prove the *value* wraps (Apple-Silicon macOS only,
    // where we can install and call the generated code via `jit-loader-macos`).

    /// Build `const_<ty> a; const_<ty> b; <op>_<ty> v0 = a,b; ret_u64 v0`.
    fn narrow_binop_module(op: &str, ty: &str, a: i64, b: i64) -> Vec<u8> {
        let mk_const = |dest: &str, n: i64| CIRInstr {
            op: format!("const_{ty}"), dest: Some(dest.into()),
            srcs: vec![CIROperand::Int(n)], ty: ty.into(), deopt_to: None,
        };
        let cir = vec![
            mk_const("a", a),
            mk_const("b", b),
            make_binop_cir(&format!("{op}_{ty}"), "v0", "a", "b", ty),
            ret_u64("v0"),
        ];
        compile(&ctx("f", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("{op}_{ty} compile failed: {e}"))
    }

    /// Build `const_<ty> a; <op>_<ty> v0 = a; ret_u64 v0`.
    fn narrow_unop_module(op: &str, ty: &str, a: i64) -> Vec<u8> {
        let cir = vec![
            CIRInstr { op: format!("const_{ty}"), dest: Some("a".into()),
                       srcs: vec![CIROperand::Int(a)], ty: ty.into(), deopt_to: None },
            make_unop_cir(&format!("{op}_{ty}"), "v0", "a", ty),
            ret_u64("v0"),
        ];
        compile(&ctx("f", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("{op}_{ty} compile failed: {e}"))
    }

    #[test]
    fn narrow_add_emits_two_extra_mask_instructions() {
        // add_u64 (no mask) vs add_u8 (mask) differ ONLY by `mov X2,#mask`
        // + `and X0,X0,X2` = two 4-byte ARM64 instructions = 8 bytes.
        let wide = narrow_binop_module("add", "u64", 200, 100);
        let narrow = narrow_binop_module("add", "u8", 200, 100);
        assert_eq!(narrow.len(), wide.len() + 8,
            "u8 add must emit a 2-instruction width mask the u64 add does not");
    }

    #[test]
    fn narrow_not_emits_mask() {
        let wide = narrow_unop_module("not", "u64", 0);
        let narrow = narrow_unop_module("not", "u8", 0);
        assert_eq!(narrow.len(), wide.len() + 8);
    }

    #[test]
    fn i64_ops_are_never_masked() {
        // i64 is full-width — no mask, identical length to u64.
        assert_eq!(
            narrow_binop_module("add", "i64", 1, 2).len(),
            narrow_binop_module("add", "u64", 1, 2).len(),
        );
    }

    // ---- Executed proofs: install the bytes and call them. ----
    // Gated to Apple-Silicon macOS, the only host where `jit-loader-macos`
    // installs MAP_JIT pages.  Linux-aarch64 / x86 hosts run the structural
    // tests above; the lang-aot matrix provides the end-to-end executed proof
    // once a frontend emits narrow `type_hint`s (LANG-FULL N6).
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    fn run_narrow_binop(op: &str, ty: &str, a: i64, b: i64) -> u64 {
        let bytes = narrow_binop_module(op, ty, a, b);
        let page = jit_loader_macos::CodePage::new(&bytes).expect("install code page");
        let f: extern "C" fn() -> u64 = unsafe { page.as_function() };
        f()
    }

    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    fn run_narrow_unop(op: &str, ty: &str, a: i64) -> u64 {
        let bytes = narrow_unop_module(op, ty, a);
        let page = jit_loader_macos::CodePage::new(&bytes).expect("install code page");
        let f: extern "C" fn() -> u64 = unsafe { page.as_function() };
        f()
    }

    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn u8_arithmetic_wraps_when_executed() {
        assert_eq!(run_narrow_binop("add", "u8", 200, 100), 44);  // 300 & 0xFF
        assert_eq!(run_narrow_binop("mul", "u8", 16, 16), 0);     // 256 & 0xFF
        assert_eq!(run_narrow_binop("sub", "u8", 0, 1), 255);     // -1 & 0xFF
        assert_eq!(run_narrow_binop("add", "u8", 255, 1), 0);     // cell wrap
        // i64 at full width does NOT wrap.
        assert_eq!(run_narrow_binop("add", "i64", 200, 100), 300);
    }

    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn u8_not_and_shift_wrap_when_executed() {
        assert_eq!(run_narrow_unop("not", "u8", 0), 255);   // ~0 over a byte
        assert_eq!(run_narrow_binop("shl", "u8", 1, 7), 128);
        assert_eq!(run_narrow_binop("shl", "u8", 1, 8), 0); // shifted past the byte
    }

    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn u16_u32_widths_wrap_when_executed() {
        assert_eq!(run_narrow_binop("add", "u16", 60000, 10000), 70000 & 0xFFFF);
        // u32: a 64-bit register does NOT wrap a u32 add for free, so the mask
        // is what makes this correct (unlike wasm, where the i32 op wraps).
        assert_eq!(run_narrow_binop("mul", "u32", 0x1_0000, 0x1_0000), 0);
    }

    // ---- f64 (ALGOL `real`) — LANG-FULL E3 ----

    fn const_f64(dest: &str, v: f64) -> CIRInstr {
        CIRInstr { op: "const_f64".into(), dest: Some(dest.into()),
                   srcs: vec![CIROperand::Float(v)], ty: "f64".into(), deopt_to: None }
    }

    /// `const a; const b; <op>_f64 v0 = a,b; ret_u64 v0` → returns the f64 result's
    /// raw bits (the value rides its 8-byte stack slot).
    fn f64_binop_module(op: &str, a: f64, b: f64) -> Vec<u8> {
        let cir = vec![
            const_f64("a", a),
            const_f64("b", b),
            make_binop_cir(&format!("{op}_f64"), "v0", "a", "b", "f64"),
            ret_u64("v0"),
        ];
        compile(&ctx("f", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("{op}_f64 compile failed: {e}"))
    }

    /// `const a; const b; cmp_<rel>_f64 v0 = a,b; ret_u64 v0` → returns 0/1.
    fn f64_cmp_module(rel: &str, a: f64, b: f64) -> Vec<u8> {
        let cir = vec![
            const_f64("a", a),
            const_f64("b", b),
            make_binop_cir(&format!("cmp_{rel}_f64"), "v0", "a", "b", "f64"),
            ret_u64("v0"),
        ];
        compile(&ctx("f", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("cmp_{rel}_f64 compile failed: {e}"))
    }

    /// f64 arithmetic and comparisons compile on every host (structural — runs on
    /// the x86 CI box too, where the executed proofs below are `cfg`'d out).
    #[test]
    fn f64_ops_compile() {
        for op in ["add", "sub", "mul", "div"] {
            assert!(!f64_binop_module(op, 2.5, 2.0).is_empty(), "{op}_f64 should compile");
        }
        for rel in ["eq", "ne", "lt", "le", "gt", "ge"] {
            assert!(!f64_cmp_module(rel, 2.5, 2.0).is_empty(), "cmp_{rel}_f64 should compile");
        }
    }

    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    fn run_u64(bytes: &[u8]) -> u64 {
        let page = jit_loader_macos::CodePage::new(bytes).expect("install code page");
        let f: extern "C" fn() -> u64 = unsafe { page.as_function() };
        f()
    }

    /// **Executed** on real Apple-Silicon hardware: f64 arithmetic returns the
    /// exact IEEE-754 result bits (LANG-FULL E3).
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn f64_arithmetic_executes() {
        assert_eq!(run_u64(&f64_binop_module("mul", 2.5, 2.0)), 5.0_f64.to_bits());
        assert_eq!(run_u64(&f64_binop_module("add", 2.5, 0.25)), 2.75_f64.to_bits());
        assert_eq!(run_u64(&f64_binop_module("sub", 2.5, 0.25)), 2.25_f64.to_bits());
        assert_eq!(run_u64(&f64_binop_module("div", 7.0, 2.0)), 3.5_f64.to_bits());
    }

    /// **Executed**: f64 comparisons return the right 0/1 boolean.
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn f64_comparisons_execute() {
        assert_eq!(run_u64(&f64_cmp_module("eq", 5.0, 5.0)), 1);
        assert_eq!(run_u64(&f64_cmp_module("eq", 5.0, 4.0)), 0);
        assert_eq!(run_u64(&f64_cmp_module("lt", 3.5, 4.0)), 1);
        assert_eq!(run_u64(&f64_cmp_module("lt", 4.0, 3.5)), 0);
        assert_eq!(run_u64(&f64_cmp_module("gt", 4.0, 3.5)), 1);
        assert_eq!(run_u64(&f64_cmp_module("le", 5.0, 5.0)), 1);
        assert_eq!(run_u64(&f64_cmp_module("ge", 5.0, 5.0)), 1);
        assert_eq!(run_u64(&f64_cmp_module("ne", 5.0, 4.0)), 1);
    }

    // ---- LANG-FULL E8: int ⇄ real conversions ----

    /// A single-source conversion CIR instruction (`int_to_real`,
    /// `real_to_int_trunc`, `real_to_int_floor`).
    fn make_unary_cir(op: &str, dest: &str, src: &str, ty: &str) -> CIRInstr {
        CIRInstr { op: op.into(), dest: Some(dest.into()),
                   srcs: vec![CIROperand::Var(src.into())], ty: ty.into(), deopt_to: None }
    }

    /// `const i = a; r = int_to_real i; const c = b; d = r − c; o = <round> d;
    /// ret_u64 o` — the round op is `real_to_int_trunc`/`real_to_int_floor`.
    /// Returns the i64 result as a u64 bit pattern.
    fn e8_round_module(round_op: &str, a: i64, b: f64) -> Vec<u8> {
        let cir = vec![
            const_u64("i", a),
            make_unary_cir("int_to_real", "r", "i", "f64"),
            const_f64("c", b),
            make_binop_cir("sub_f64", "d", "r", "c", "f64"),
            make_unary_cir(round_op, "o", "d", "i64"),
            ret_u64("o"),
        ];
        compile(&ctx("f", &[], "u64"), &cir)
            .unwrap_or_else(|e| panic!("{round_op} compile failed: {e}"))
    }

    /// The conversion ops compile on every host (structural — the executed
    /// proof below is `cfg`'d to Apple Silicon only).
    #[test]
    fn e8_conversions_compile() {
        assert!(!e8_round_module("real_to_int_trunc", 45, 0.0).is_empty(), "trunc should compile");
        assert!(!e8_round_module("real_to_int_floor", 45, 0.0).is_empty(), "floor should compile");
    }

    /// Narrowing fails closed: each conversion rounds with the matching
    /// `frint*`, round-trips through `scvtf` + `fcmp`, and reaches the typed
    /// `Trap.ConvRange` trap (`movz x0, #4; bl __twig_trap; udf #0x7EA9`)
    /// instead of storing a saturated integer.
    #[test]
    fn e8_narrowing_traps_instead_of_saturating() {
        const MOVZ_X0_4: u32 = 0xD280_0080; // movz x0, #4
        let trap_udf = u32::from(TRAP_UDF_IMM);
        const FRINTZ_D0: u32 = 0x1E65_C000;
        const FRINTM_D0: u32 = 0x1E65_4000;
        const SCVTF_D1_X0: u32 = 0x9E62_0001;
        let words = |bytes: Vec<u8>| -> Vec<u32> {
            bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
        };
        for (op, frint) in [("real_to_int_trunc", FRINTZ_D0), ("real_to_int_floor", FRINTM_D0)] {
            let w = words(e8_round_module(op, 45, 0.0));
            assert!(w.contains(&frint), "{op}: expected its frint* rounding");
            assert!(w.contains(&SCVTF_D1_X0), "{op}: expected the scvtf round trip");
            let at = w.iter().position(|x| *x == MOVZ_X0_4)
                .unwrap_or_else(|| panic!("{op}: expected movz x0, #4 (Trap.ConvRange)"));
            assert_eq!(w[at + 2], trap_udf, "{op}: udf after the noreturn bl __twig_trap");
        }
    }

    /// **Executed** on real Apple-Silicon hardware: the full conversion chain
    /// (`scvtf` → `fsub` → optional `frintm` → `fcvtzs`) produces the right i64.
    /// `floor(int_to_real(45) − 2.7) = floor(42.3) = 42` matches the
    /// LLVM/WASM/VM/JVM/CLR matrix-cell value.
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn e8_conversions_execute() {
        // floor(45.0 − 2.7) = floor(42.3) = 42
        assert_eq!(run_u64(&e8_round_module("real_to_int_floor", 45, 2.7)), 42);
        // trunc(45.0 − 2.7) = trunc(42.3) = 42 (toward zero drops the .3)
        assert_eq!(run_u64(&e8_round_module("real_to_int_trunc", 45, 2.7)), 42);
        // Sign sensitivity: floor(2.0 − 4.7) = floor(−2.7) = −3, but
        // trunc(−2.7) = −2. Verifies frintm rounds toward −∞, not toward zero.
        assert_eq!(run_u64(&e8_round_module("real_to_int_floor", 2, 4.7)) as i64, -3);
        assert_eq!(run_u64(&e8_round_module("real_to_int_trunc", 2, 4.7)) as i64, -2);
        // Round-trip identity: int_to_real(45) − 0.0 → 45.0 → 45.
        assert_eq!(run_u64(&e8_round_module("real_to_int_trunc", 45, 0.0)), 45);
    }
}
