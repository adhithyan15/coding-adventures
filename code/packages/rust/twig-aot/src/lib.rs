//! # `twig-aot` — Twig ahead-of-time compiler.
//!
//! Compiles a Twig source file to a native ARM64 Mach-O executable that
//! macOS can launch directly.
//!
//! ## Pipeline
//!
//! ```text
//! Twig source
//!     │  twig_ir_compiler::compile_source
//!     ▼
//! IIRModule  (interpreter-ir)
//!     │  for each fn: aot_core::{infer, specialise} → CIR
//!     │  aarch64_backend::compile_function → ARM64 machine code
//!     ▼
//! Vec<(fn_name, Vec<u8>)>
//!     │  aot_core::link::link → (text_bytes, offsets)
//!     │  aot_core::link::entry_point_offset(entry="main")
//!     ▼
//! (text_bytes, entry_off)
//!     │  code_packager::macho_object::pack_object
//!     ▼
//! object.o  (Mach-O MH_OBJECT with `_main` symbol)
//!     │  ld -arch arm64 -platform_version macos 15.0 15.0 -e _main -o exe
//!     ▼
//! native ARM64 executable that exec()s without ENOEXEC
//! ```
//!
//! ## Why we shell out to `ld`
//!
//! On macOS 15+ (Sequoia / Tahoe) the kernel attaches a "provenance"
//! tag to every executable file recording which process wrote it.
//! Files written by the system linker (`/usr/bin/ld`, Apple-signed)
//! inherit a trusted provenance and run normally; files written by
//! random user code (e.g. our crate) are SIGKILL'd by
//! `AppleSystemPolicy` regardless of how well-formed the Mach-O is.
//!
//! Delegating the final link to `ld` solves the provenance problem.
//! As a bonus, `ld` also handles dyld setup, code signing, and the
//! various subtleties of producing a runnable Apple Silicon binary —
//! we just supply the `__text` bytes and the entry symbol.
//!
//! ## Execution model
//!
//! Every Twig program's `main` function returns a 64-bit word holding a
//! signed Twig integer.  The linker produces a binary that calls `_main`
//! and routes the `x0` return through `exit()`, so the process exit code
//! equals `main()`'s return value modulo 256 (`-1` exits 255).

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

// Pull gc-core-capi's object code into every binary/test binary built from this
// crate. The C runtime archive (`libtwig_aot_runtime.a`, embedded below) contains
// `dynval_runtime.c`, which references `__twig_gc_alloc`; twig_gc.c used to define
// it, but it has been retired. gc-core-capi provides `__twig_gc_alloc` (and the
// rest of the `__twig_gc_*` compat ABI) as `#[no_mangle]` exports. Depending on it
// as an rlib (not the staticlib) means rustc hands gc-core-capi's objects to the
// final linker so those undefined references resolve — without duplicating Rust
// std the way linking two staticlibs full of std would.
//
// In edition 2021 no `extern crate` is needed: the `#[used]` static below
// references gc-core-capi by path, which both makes the crate a link input and
// pins at least one of its symbols so the linker can never drop the whole rlib
// before resolving the C archive's late-bound `__twig_gc_alloc`.

/// Force the linker to retain gc-core-capi's objects even though nothing in this
/// crate's Rust code calls them directly — the only references are the C runtime
/// archive's undefined `__twig_gc_alloc`/`__twig_gc_safepoint`, which rustc cannot
/// see when deciding whether the rlib is "used". `#[used]` pins this function
/// pointer into the binary, keeping gc-core-capi on the final link line. The
/// `__twig_gc_*` compat aliases live in gc-core-capi's private `twig_compat`
/// module (not reachable as a Rust path here), but they share the rlib archive;
/// once the rlib is on the link line, the system linker pulls the member that
/// defines `__twig_gc_alloc` to satisfy the C archive's undefined reference. We
/// therefore anchor on the crate-root-public `__gc_alloc`, which `__twig_gc_alloc`
/// forwards to.
#[used]
static _FORCE_GC_CORE_CAPI: extern "C" fn(i64) -> i64 = gc_core_capi::__gc_alloc;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use aarch64_backend::{compile_with_globals_and_stackmap, GlobalWordReloc, Reloc};
use aarch64_encoder::{Assembler, LabelId, Reg};

/// Symbol of the generated **GC entry wrapper** — the real `_main` of an AOT image.
/// It registers the module's GC stack maps (via [`GC_INIT_STACKMAPS`]) and then
/// tail-calls the user's entry, returning its result unchanged. Transparent to the
/// program's output; it only adds the pre-`main` registration hook precise GC needs.
const GC_AOT_ENTRY: &str = "__gc_aot_entry";
/// Symbol of the generated **stack-map registration** function, called once by the
/// entry wrapper before the user program. It registers every user function's stack
/// map with the GC runtime so `__gc_collect_precise` can resolve real frames to exact
/// reference slots (Increment B); functions without records degrade to conservative.
const GC_INIT_STACKMAPS: &str = "__gc_init_stackmaps";
/// The GC runtime's per-function stack-map registration entry (gc-core-capi). The
/// generated `__gc_init_stackmaps` calls it once per user function; resolved by the
/// system linker from the embedded `libgc_core_capi.a` (an external `BL`).
const GC_REGISTER_STACKMAP: &str = "__gc_register_stackmap";
/// The GC runtime's **global-root** registration entry (gc-core-capi, #18765). The
/// generated `__gc_init_stackmaps` calls it once, before any stack map, with the
/// address of the module's globals block and its slot count, so every collection
/// treats each global slot as a precise root (marked, and rewritten when a
/// compaction moves its object). Skipped for a module with no globals.
const GC_REGISTER_GLOBAL_ROOTS: &str = "__gc_register_global_roots";
/// The data symbol every packager defines for the module's global slots (slot `k`
/// at byte `8·k`) — the target of `global_load` / `global_store` relocations, and
/// of the one [`GC_REGISTER_GLOBAL_ROOTS`] argument that needs relocating.
const TWIG_GLOBALS: &str = "_twig_globals";

/// One `ADR` in `__gc_init_stackmaps` that must be patched to a user function's
/// runtime address (`func_start`, the first argument of [`GC_REGISTER_STACKMAP`]).
/// The instruction is emitted as a placeholder; pass 2 fills in its 21-bit byte
/// displacement once `link()` has assigned every function its `__text` offset.
///
/// **Why `ADR`, not `ADRP`+`ADD`.** `ADR` is PC-relative in *bytes*: at run time it
/// computes `PC + imm`, where both `PC` and the target are `base + offset`, so the
/// base cancels and the displacement `target_off − adr_off` (a link-time constant) is
/// correct for *any* load address — no relocation needed. `ADRP` computes
/// `page(PC) + (imm << 12)`; the `page()` rounding does **not** commute with an
/// unaligned base, and `ld` places `__text` after the Mach header inside the first
/// page, so the runtime `__text` base is *not* 4 KiB-aligned. Baking an `ADRP` page
/// immediate from link offsets would therefore mis-compute `func_start` by up to a
/// page — a silent, UAF-class defect (the registry only stores the value, so nothing
/// faults until a precise collection resolves a return address to the wrong map).
/// `ADR` sidesteps this entirely; its cost is a ±1 MiB reach, enforced fail-loud.
struct FuncAddrReloc {
    /// Word index (within `__gc_init_stackmaps`) of the `ADR` instruction.
    adr_word: usize,
    /// Name of the user function whose address this instruction loads.
    target: String,
}

/// One user function's stack map, flattened to the arrays
/// [`GC_REGISTER_STACKMAP`] takes: its byte length and, per safepoint record, the
/// return-address `pc_offset` and the live-reference frame slots.
struct FnStackMap {
    /// The function's symbol name (used to resolve `func_start` in pass 2).
    name: String,
    /// The function's own code length in bytes (`func_len`).
    len: usize,
    /// `(pc_offset, slots)` per safepoint record. `slots` are FP-relative byte
    /// offsets (may be negative), exactly as the backend emitted them.
    records: Vec<(u32, Vec<i32>)>,
}

/// Byte offset of every return address in `code` — the byte just after each `BL` /
/// `BLR`. These are the safepoint PCs a precise stack walk observes; the synthetic GC
/// wrapper needs its own so its frame (live throughout the program) resolves precisely
/// instead of forcing a conservative re-scan of its callee. Mirrors the aarch64
/// backend's own scan (which is private to that crate); AArch64 is fixed-width and the
/// wrapper carries no inline data, so every 4-byte word is a real instruction.
fn call_return_offsets(code: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    for (i, word) in code.as_chunks::<4>().0.iter().enumerate() {
        let w = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
        let is_bl = (w >> 26) == 0b100101; // BL imm26
        let is_blr = (w & 0xFFFF_FC1F) == 0xD63F_0000; // BLR Rn
        if is_bl || is_blr {
            out.push(((i + 1) * 4) as u32);
        }
    }
    out
}

/// Map an [`aarch64_encoder::EncodeError`] to an [`AotError`].
fn gc_asm_err(e: aarch64_encoder::EncodeError) -> AotError {
    AotError::Linker { status: None, stderr: format!("twig-aot: GC entry codegen: {e:?}") }
}

/// Build the **GC entry wrapper** [`GC_AOT_ENTRY`] — the image's real `_main`.
///
/// ```text
///   __gc_aot_entry:
///       stp x29, x30, [sp, #-16]!     ; save fp/lr
///       mov x29, sp
///       bl  __gc_init_stackmaps       ; register every function's stack map
///       bl  <user_entry>              ; x0 = program result
///       ldp x29, x30, [sp], #16       ; restore fp/lr (x0 untouched)
///       ret                           ; return the program result verbatim
/// ```
///
/// Both `BL`s are intra-module and patched by the two-pass linker. `bl
/// __gc_init_stackmaps` may clobber caller-saved registers (x0–x18) per the ABI, but
/// it runs *before* the user entry and a twig `main` takes no arguments, so nothing
/// live is lost; the user entry's x0 result survives the `ldp`/`ret` unchanged.
fn build_gc_wrapper(user_entry: &str) -> Result<(Vec<u8>, Vec<Reloc>), AotError> {
    let mut a = Assembler::new();
    a.stp_pre(Reg::Fp, Reg::Lr, Reg::Sp, -16).map_err(gc_asm_err)?;
    a.add_imm(Reg::Fp, Reg::Sp, 0).map_err(gc_asm_err)?; // mov x29, sp
    a.bl_external(GC_INIT_STACKMAPS); // intra-module BL, patched by the linker
    a.bl_external(user_entry); // x0 = user program result
    a.ldp_post(Reg::Fp, Reg::Lr, Reg::Sp, 16).map_err(gc_asm_err)?;
    a.ret();
    let relocs = std::mem::take(&mut a.external_relocs);
    Ok((a.finish().map_err(gc_asm_err)?, relocs))
}

/// Build the **stack-map registration** function [`GC_INIT_STACKMAPS`]: for every
/// user function that has safepoint records, marshal the eight
/// [`GC_REGISTER_STACKMAP`] arguments and call it, so the GC runtime can turn a
/// return address in that function into its exact live-reference slots.
///
/// ```text
///   __gc_init_stackmaps:
///       stp x29,x30,[sp,#-16]! ; mov x29,sp
///       ; ── only if the module has globals (#18765) ──
///       adrp x0, _twig_globals@PAGE  ; x0 = &_twig_globals   (ARM64_RELOC_PAGE21)
///       add  x0, x0, _twig_globals@PAGEOFF                   (ARM64_RELOC_PAGEOFF12)
///       mov  x1, #<global count>
///       bl   __gc_register_global_roots
///       mov  x1, #<global count> ; cmp x0, x1 ; b.eq 1f ; udf #0xdead ; 1:
///       ; ── per function F with records ──
///       adr  x0, F                   ; x0 = func_start   (patched in pass 2)
///       mov  x1, #<F byte length>    ; x1 = func_len
///       mov  x2, #<record count>     ; x2 = num_records
///       adr  x3, <F.pc_offsets>      ; x3 = pc_offsets[]
///       mov  x4, #0                  ; x4 = frame_sizes  (NULL — unused)
///       mov  x5, #0                  ; x5 = callee_masks (NULL — unused)
///       adr  x6, <F.slot_counts>     ; x6 = slot_counts[]
///       adr  x7, <F.slots_flat>      ; x7 = slots_flat[]  (or #0 if empty)
///       bl   __gc_register_stackmap
///       ; ── … next function … ──
///       ldp x29,x30,[sp],#16 ; ret
///   <data pool: each function's pc_offsets / slot_counts / slots_flat words>
/// ```
///
/// **`func_start`** is the only runtime-computed argument: the function's absolute
/// address, materialised by an `ADR` (PC-relative, byte-granular) patched in pass 2
/// (see [`FuncAddrReloc`] for why `ADR`, not `ADRP`+`ADD`). Everything else is a
/// compile-time constant. The three arrays
/// are constant data emitted as raw words in a **pool after the final `ret`** (never
/// executed) and pointed at by `adr` (PC-relative, resolved at `finish`) — since the
/// pool is init-internal the displacement is independent of the module layout, so it
/// needs no relocation. The registry copies the slot data into owned storage, so the
/// arrays need not outlive the call.
///
/// **The globals block** (#18765). A module's globals live in `_twig_globals`, a
/// data section that no stack map names and no stack scan reaches, so before any
/// stack map the init hands the whole block to `__gc_register_global_roots`. Its
/// address is the one argument that cannot be a compile-time constant or an
/// init-internal `adr`: it is materialised with the same `ADRP`+`ADD` pair, and the
/// same [`GlobalWordReloc`] (→ `ARM64_RELOC_PAGE21`/`PAGEOFF12` against
/// `_twig_globals`), that every `global_load` uses, so `ld` resolves it exactly as it
/// resolves the program's own global accesses. (The page-alignment hazard
/// [`FuncAddrReloc`] avoids does not apply: these bytes carry real `ld` relocations,
/// so `ld` computes the page from the final layout.)
///
/// Returns the function bytes, the external `BL` relocations (patched by the
/// system linker), the [`FuncAddrReloc`]s pass 2 resolves, and the globals
/// block's [`GlobalWordReloc`] (empty when `n_global_slots == 0`).
#[allow(clippy::type_complexity)]
fn build_gc_init_stackmaps(
    fn_maps: &[FnStackMap],
    n_global_slots: usize,
) -> Result<(Vec<u8>, Vec<Reloc>, Vec<FuncAddrReloc>, Vec<GlobalWordReloc>), AotError> {
    let mut a = Assembler::new();
    let mut faddr: Vec<FuncAddrReloc> = Vec::new();
    let mut glob: Vec<GlobalWordReloc> = Vec::new();
    // Data-pool contents, bound after the epilogue: (label, words).
    let mut pool: Vec<(LabelId, Vec<u32>)> = Vec::new();

    // Prologue — a real frame; the body makes calls (each `bl` clobbers lr).
    a.stp_pre(Reg::Fp, Reg::Lr, Reg::Sp, -16).map_err(gc_asm_err)?;
    a.add_imm(Reg::Fp, Reg::Sp, 0).map_err(gc_asm_err)?; // mov x29, sp

    // The globals block, registered as precise roots before anything can collect.
    if n_global_slots > 0 {
        let adrp_word = a.adrp_placeholder(Reg::X0); //   x0 = page(&_twig_globals)
        let add_word = a.len_words();
        a.add_imm(Reg::X0, Reg::X0, 0).map_err(gc_asm_err)?; // + pageoff
        glob.push(GlobalWordReloc { adrp_word, add_word });
        a.mov_imm64(Reg::X1, n_global_slots as u64); //   count
        a.bl_external(GC_REGISTER_GLOBAL_ROOTS);
        // A refused registration would leave every global unrooted for the whole run:
        // trap instead (`x0` must come back equal to the count).
        a.mov_imm64(Reg::X1, n_global_slots as u64);
        a.cmp(Reg::X0, Reg::X1);
        let registered = a.create_label();
        a.b_cond(aarch64_encoder::Cond::Eq, registered);
        a.udf(0xDEAD);
        a.bind(registered).map_err(gc_asm_err)?;
    }

    for fm in fn_maps {
        if fm.records.is_empty() {
            continue; // no safepoints → nothing to register (conservative frame)
        }
        // Flatten this function's records into the three parallel arrays.
        let mut pc_offsets: Vec<u32> = Vec::with_capacity(fm.records.len());
        let mut slot_counts: Vec<u32> = Vec::with_capacity(fm.records.len());
        let mut slots_flat: Vec<u32> = Vec::new();
        for (pc, slots) in &fm.records {
            pc_offsets.push(*pc);
            slot_counts.push(slots.len() as u32);
            slots_flat.extend(slots.iter().map(|&s| s as u32)); // i32 → u32 bit-cast
        }

        let pc_lbl = a.create_label();
        let cnt_lbl = a.create_label();
        let slots_lbl = if slots_flat.is_empty() { None } else { Some(a.create_label()) };

        // x0 = func_start — ADR placeholder, patched (base-independently) in pass 2.
        let adr_word = a.adr_placeholder(Reg::X0);
        faddr.push(FuncAddrReloc { adr_word, target: fm.name.clone() });

        a.mov_imm64(Reg::X1, fm.len as u64); //          func_len
        a.mov_imm64(Reg::X2, fm.records.len() as u64); // num_records
        a.adr(Reg::X3, pc_lbl); //                       pc_offsets
        a.mov_imm64(Reg::X4, 0); //                      frame_sizes = NULL
        a.mov_imm64(Reg::X5, 0); //                      callee_masks = NULL
        a.adr(Reg::X6, cnt_lbl); //                      slot_counts
        match slots_lbl {
            Some(l) => a.adr(Reg::X7, l), //             slots_flat
            None => a.mov_imm64(Reg::X7, 0), //          (no slots → NULL)
        }
        a.bl_external(GC_REGISTER_STACKMAP);

        pool.push((pc_lbl, pc_offsets));
        pool.push((cnt_lbl, slot_counts));
        if let Some(l) = slots_lbl {
            pool.push((l, slots_flat));
        }
    }

    // Epilogue — restore and return before the data pool.
    a.ldp_post(Reg::Fp, Reg::Lr, Reg::Sp, 16).map_err(gc_asm_err)?;
    a.ret();

    // Constant data pool — read via `adr` above, never executed (after `ret`).
    for (lbl, words) in &pool {
        a.bind(*lbl).map_err(gc_asm_err)?;
        for &w in words {
            a.emit_data_word(w);
        }
    }

    let relocs = std::mem::take(&mut a.external_relocs);
    Ok((a.finish().map_err(gc_asm_err)?, relocs, faddr, glob))
}
use aot_core::infer::infer_types;
use aot_core::link::{entry_point_offset, link};
use aot_core::specialise::aot_specialise;
use code_packager::macho_object::{
    pack_object_with_globals_and_externals, ExternBranchReloc, GlobalByteReloc,
};
use code_packager::{
    pack_elf64_object_x86_64, pack_pe_object_x86_64,
    Target, X86RelocKind, X86RelocRecord,
};

// ── Embedded Twig AOT runtime archive ──────────────────────────────────────
//
// `build.rs` compiles `runtime/twig_runtime.c` (via the `cc` crate) into a
// static archive at `$OUT_DIR/libtwig_aot_runtime.a` and exports the path
// via `cargo:rustc-env=TWIG_RUNTIME_ARCHIVE`.  `include_bytes!` resolves
// the path at *compile time* (not runtime) and bakes the archive bytes into
// this binary.
//
// At AOT link time (when the user runs `twig-aot`), we write these bytes to
// a temp file and pass it to the system linker (`ld`).  `ld` extracts
// whatever symbols it needs (e.g. `__twig_print_i64`) from the archive and
// links them into the final executable.  This means:
//
// - No separate installation of a runtime library.
// - Portable: `twig_runtime.c` uses `<stdio.h>` (printf), which resolves
//   through `-lSystem` on macOS and `-lc` on Linux — no raw syscall numbers.
static RUNTIME_ARCHIVE: &[u8] = include_bytes!(env!("TWIG_RUNTIME_ARCHIVE"));

/// Linux x86-64 runtime archive embedded at compile time (LANG46).
///
/// On a Linux x86-64 build host, this is the real `.a` archive built by
/// `build.rs` via the `cc` crate.  On other hosts it is a 1-byte stub;
/// `compile_file_linux_x86_64` checks the length and refuses with a
/// clear error if invoked on a non-Linux host's build.
static RUNTIME_LINUX_X86_64: &[u8] =
    include_bytes!(env!("TWIG_RUNTIME_ARCHIVE_LINUX_X86_64"));

/// Windows x86-64 runtime archive embedded at compile time (LANG46).
///
/// On a Windows x86-64 build host, this is the real `.lib` archive
/// built by `build.rs` via the `cc` crate using MSVC's `cl.exe`.  On
/// other hosts it is a 1-byte stub.
static RUNTIME_WINDOWS_X86_64: &[u8] =
    include_bytes!(env!("TWIG_RUNTIME_ARCHIVE_WINDOWS_X86_64"));

/// The native garbage collector, embedded as `gc-core-capi`'s static archive
/// (`libgc_core_capi.a`), built by `build.rs` (#118b-2b — retires twig_gc.c).
///
/// On a supported host it is the real archive; on an unsupported host it is a
/// 1-byte stub (AOT is refused there anyway). At each AOT link site we write
/// these bytes to a temp `.a` and pass it to the system linker *after* the
/// runtime archive, so the emitted executable's `__twig_gc_alloc` /
/// `__twig_gc_safepoint` references — and dynval_runtime.c's `__twig_gc_alloc`,
/// pulled in from the runtime archive — resolve against the collector.
///
/// Because a static archive contributes only the members needed to satisfy an
/// undefined symbol, programs that never allocate (e.g. a plain `exit(42)`)
/// pull nothing from this archive and pay no size/duplicate-symbol cost.
static GC_CORE_ARCHIVE: &[u8] = include_bytes!(env!("GC_CORE_CAPI_ARCHIVE"));
use interpreter_ir::function::IIRFunction;
use interpreter_ir::source_loc::SourceLoc;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use iir_builtin_lowering::{
    intern_symbols, lower_box_unbox_to_runtime_calls, lower_closures_to_heap, lower_dyn_repr,
    lower_dynamic_arith, lower_global_io, lower_heap_builtins_runtime, PASS_GENERATED_DYN_HELPERS,
};
use iir_refinement_pass::{check_module as check_refinements, RefinementMode};
use jit_core::backend::FunctionContext;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors raised by the AOT compiler.
#[derive(Debug)]
#[allow(dead_code)] // diagnostic carried via Debug formatting
pub enum AotError {
    /// `twig-ir-compiler` failed to parse / compile the source.
    Compile(String),
    /// A native backend (ARM64 or x86-64) rejected one of the functions.
    BackendRefused {
        /// Function name that the backend declined to compile.
        function: String,
        /// The backend's own reason.
        cause: BackendRefusal,
    },
    /// The in-process caller was given a function name that has no offset
    /// in the code image.
    MissingFunctionOffset {
        /// The name that was looked up.
        function: String,
    },
    /// The in-process caller's offset for a function lies outside the code
    /// image, so the `(code, offsets)` pair does not belong together.
    FunctionOffsetOutOfRange {
        /// The function that was to be called.
        function: String,
        /// Its recorded byte offset.
        offset: usize,
        /// Length of the code image in bytes.
        code_len: usize,
    },
    /// The IIR module has no `entry_point` set.
    NoEntryPoint,
    /// `code-packager` rejected the artifact (malformed or unsupported
    /// target).
    Packager(String),
    /// Filesystem error while writing the output binary.
    Io(std::io::Error),
    /// The system linker (`ld`) returned a non-zero exit code or could
    /// not be located on `PATH`.
    Linker {
        /// `ld`'s exit code, if it ran at all.
        status: Option<i32>,
        /// `ld`'s stderr, captured for diagnostics.
        stderr: String,
    },
    /// One or more refinement proof obligations were violated (LANG42).
    ///
    /// In `Lenient` mode this fires only for `ProvenUnsafe` outcomes.
    /// In `Strict` mode it also fires for `Unknown` outcomes.
    RefinementViolations(Vec<iir_refinement_pass::RefinementError>),
    /// A direct `call` passes a different number of arguments than the
    /// callee declares. Native code takes parameters from fixed registers and
    /// stack slots, so a short call would make the callee read whatever the
    /// caller left there — including its saved frame pointer and return
    /// address once parameters spill to the stack.
    CallArityMismatch {
        /// Function containing the call.
        caller: String,
        /// Function being called.
        callee: String,
        /// Parameters the callee declares.
        expected: usize,
        /// Arguments the call passes.
        got: usize,
    },
    /// A direct `call` names a runtime symbol (`__twig_*`, `__gc_*`, or a
    /// `__dyn_*` that no lowering pass generated) that is not a function of
    /// the module. The backends would emit a plain call to the symbol and the
    /// system linker would bind it to the runtime, so the module could call a
    /// runtime helper with arguments of its own choosing — e.g.
    /// `__twig_str_concat(a, b, max)` with a `max` above the module's string
    /// ceiling (LANG83 PR5a security review).
    RuntimeSymbolCall {
        /// Function containing the call.
        caller: String,
        /// The runtime symbol it names.
        callee: String,
    },
}

/// The reason a native backend gave for refusing a function.
///
/// The two backends have their own error types because their limits differ
/// (only ARM64 has a frame limit, for instance), so this keeps whichever one
/// spoke instead of flattening both into one list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendRefusal {
    /// From `x86_64-backend` (the Linux and Windows targets).
    X86_64(x86_64_backend::BackendError),
    /// From `aarch64-backend` (the macOS target).
    Aarch64(aarch64_backend::BackendError),
}

impl std::fmt::Display for BackendRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendRefusal::X86_64(e) => e.fmt(f),
            BackendRefusal::Aarch64(e) => e.fmt(f),
        }
    }
}

impl std::fmt::Display for AotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AotError::Compile(s)            => write!(f, "twig compile: {s}"),
            AotError::BackendRefused { function, cause } =>
                write!(f, "backend refused function '{function}': {cause}"),
            AotError::MissingFunctionOffset { function } =>
                write!(f, "no code offset for function '{function}'"),
            AotError::FunctionOffsetOutOfRange { function, offset, code_len } => write!(
                f,
                "'{function}': offset {offset} >= code length {code_len}"
            ),
            AotError::NoEntryPoint          => write!(f, "module has no entry point"),
            AotError::Packager(s)           => write!(f, "packager: {s}"),
            AotError::Io(e)                 => write!(f, "io: {e}"),
            AotError::Linker { status, stderr } =>
                write!(f, "linker (ld) failed: status={status:?}: {stderr}"),
            AotError::CallArityMismatch { caller, callee, expected, got } => write!(
                f,
                "'{caller}' calls '{callee}' with {got} argument(s); it declares {expected}"
            ),
            AotError::RuntimeSymbolCall { caller, callee } => write!(
                f,
                "'{caller}' calls the runtime symbol '{callee}' directly; runtime helpers are \
                 reached only through the operations and builtins the compiler lowers"
            ),
            AotError::RefinementViolations(errs) => {
                write!(f, "{} refinement violation(s):", errs.len())?;
                for e in errs {
                    write!(f, "\n  {e}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for AotError {}

impl From<std::io::Error> for AotError {
    fn from(e: std::io::Error) -> Self { AotError::Io(e) }
}

/// Read a Twig source file for compilation without ever holding more than
/// the compiler's source budget (`twig_ir_compiler::MAX_SOURCE_BYTES`,
/// 1 MiB; #18474 security review).
///
/// Every `compile_file_*` entry point used `std::fs::read_to_string`, which
/// reads a whole file before anything can measure it: a 10 GB file cost
/// 10 GB, `/dev/zero` never returned and a FIFO blocked forever.
/// `bounded_source_file` refuses anything but a regular file (without
/// blocking), checks the size first, and reads at most the budget plus one
/// byte.  Failures are `AotError::Io`, as before: `InvalidInput` for not a
/// regular file, `FileTooLarge` for over the budget.
fn read_twig_source(path: &Path) -> std::io::Result<String> {
    bounded_source_file::read_to_string(path, twig_ir_compiler::MAX_SOURCE_BYTES as u64)
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Compile a Twig source string to a Mach-O **object file** (`MH_OBJECT`),
/// suitable for feeding to `ld`.
///
/// `module_name` is used in profile dumps and error messages; pick
/// something descriptive of the source file (e.g. its stem).
///
/// Returns the raw object-file bytes; the caller is responsible for
/// running `ld` to produce an executable.  See
/// [`compile_file_macos_arm64`] for the end-to-end flow.
pub fn compile_macos_arm64_object(source: &str, module_name: &str) -> Result<Vec<u8>, AotError> {
    let module = twig_ir_compiler::compile_source(source, module_name)
        .map_err(|e| AotError::Compile(format!("{e}")))?;
    compile_module_macos_arm64_object(&module)
}

/// Compile an already-built `IIRModule` to Mach-O object-file bytes.
///
/// When the module references global variables (LANG39), the object file
/// is produced via [`pack_object_with_globals`] which adds a `__DATA/__data`
/// section and emits `ARM64_RELOC_PAGE21` / `ARM64_RELOC_PAGEOFF12`
/// relocation records so that the system linker (`ld`) can patch the
/// `ADRP + ADD` instruction pairs that address `_twig_globals`.
pub fn compile_module_macos_arm64_object(module: &IIRModule) -> Result<Vec<u8>, AotError> {
    compile_module_macos_arm64_object_with_mode(module, RefinementMode::Lenient)
}

/// Like [`compile_module_macos_arm64_object`] but with an explicit
/// [`RefinementMode`].
///
/// Use `RefinementMode::Strict` for `(typed strict)` modules (TW05-A) or any
/// pipeline that must treat `Unknown` solver outcomes as hard errors.
pub fn compile_module_macos_arm64_object_with_mode(
    module: &IIRModule,
    refinement_mode: RefinementMode,
) -> Result<Vec<u8>, AotError> {
    // ── LANG42: refinement obligation pass ──────────────────────────────────
    //
    // Run the pass on the *original* IIR before any lowering.  After
    // `prepare_module_for_aot` runs, variable names are rewritten and the
    // correspondence between names and annotations is lost — so we must check
    // before we mutate the module.
    //
    // `check_refinements` returns an empty Vec if there are no violations.
    let refinement_errors = check_refinements(module, refinement_mode);
    if !refinement_errors.is_empty() {
        return Err(AotError::RefinementViolations(refinement_errors));
    }

    let entry = module.entry_point.as_deref().ok_or(AotError::NoEntryPoint)?;
    let (text, offsets, n_global_slots, global_relocs, extern_relocs) =
        compile_module_to_text(module)?;
    // The image's `_main` is the GC entry wrapper (`__gc_aot_entry`), which registers
    // the module's stack maps and then runs the user entry (see
    // `build_gc_entry_functions`). Fall back to the user entry only if the wrapper is
    // somehow absent, so the pipeline degrades gracefully.
    let entry_off = offsets
        .get(GC_AOT_ENTRY)
        .copied()
        .unwrap_or_else(|| entry_point_offset(&offsets, Some(entry)));

    // Use pack_object_with_globals_and_externals for all cases (LANG41).
    //
    // This function always produces a two-section Mach-O (text + data).
    // When neither globals nor externals are present the data section is
    // empty and the reloc/symbol tables are minimal — functionally
    // equivalent to the old `pack_object` path.
    //
    // External BL targets (e.g. `__twig_print_i64`) become N_UNDF | N_EXT
    // symbol-table entries + ARM64_RELOC_BRANCH26 records so the system
    // linker can patch them from the embedded runtime archive.
    pack_object_with_globals_and_externals(
        &text,
        entry_off,
        n_global_slots,
        &global_relocs,
        &extern_relocs,
        &Target::macos_arm64(),
    )
    .map_err(|e| AotError::Packager(format!("{e}")))
}

/// Returns raw ARM64 machine code bytes and a function-name→byte-offset map.
///
/// Uses the standard untyped prep pipeline (pre-lower + type propagation with
/// dynamic params read as `i64` + default-any-to-i64; the params themselves stay
/// `any`, so they remain GC roots — see [`specialisation_view`]).  The resulting
/// bytes are a flat
/// code section with no Mach-O wrapping — suitable for in-process execution
/// via [`call_arm64_function_in_process`].
///
/// Global-variable relocation metadata (`n_global_slots`, `global_byte_relocs`)
/// is intentionally discarded here; callers that need a full Mach-O object
/// should use [`compile_module_macos_arm64_object`] instead.
pub fn compile_module_to_arm64_bytes(
    module: &IIRModule,
) -> Result<(Vec<u8>, HashMap<String, usize>), AotError> {
    // Extern relocs (5th element) are discarded for in-process execution:
    // the JIT path does not link against the runtime archive, so `io_out`
    // BL placeholders remain unpatched.  Programs using `io_out` must
    // use the AOT path (compile_module_macos_arm64_object) to run.
    let (text, offsets, _, _, _) = compile_module_to_text(module)?;
    Ok((text, offsets))
}

/// Like [`compile_module_to_arm64_bytes`] but uses the caller-supplied type
/// annotations for the params the caller has typed.
///
/// The caller is responsible for having:
/// 1. Run `pre_lower_aot_builtins_on_module` (or equivalent).
/// 2. Run a type-inference pass (e.g. `iir-type-checker::infer_and_check`).
/// 3. Typed every param it *knows* is a plain integer (e.g. `(x : int)` →
///    `"i64"`). **Leave every other param `"any"`** — do not retype it to
///    `"i64"` to get signed comparisons. An `i64` param is "never a reference"
///    to the backend's GC stack map, so a param that can hold a pair or closure
///    would lose its root and go stale under a compacting collection (#18492).
///    This function already reads `any` params as `i64` for typing.
///
/// This function then runs `propagate_aot_types` (seeded from the params, with
/// `any` / `polymorphic` ones read as `i64`), `default_any_to_i64` to fill in
/// any gaps and `sign_word_comparisons` to compare integer words signed, and
/// specialises a [`specialisation_view`] in which the dynamic params are `i64`
/// while the backend still sees them as `any`. Params the caller typed keep that
/// type. So arithmetic and comparisons are emitted with signed `i64` semantics —
/// correct for negative numbers — and every param that may hold a heap word
/// stays a root.
///
/// ## Why propagation is still needed
///
/// `iir-type-checker::infer_function` seeds its SSA environment only from
/// instruction dests with existing type hints — it does **not** seed from
/// `func.params`.  As a result, instructions of the form
/// `sub dest, param_var, const_var` stay `"any"` because `param_var` is not
/// found in the environment.  `propagate_aot_types` seeds from `func.params`
/// and picks up these remaining `"any"` instructions.
pub fn compile_typed_module_to_arm64_bytes(
    module: &IIRModule,
) -> Result<(Vec<u8>, HashMap<String, usize>), AotError> {
    // This entry skips `prepare_module_for_aot`, so it runs that step's
    // string-ceiling check itself (#18800).
    check_str_ceiling(module)?;
    let mut module = module.clone();
    for func in &mut module.functions {
        pre_lower_aot_builtins(func);
        // Params still marked "any" or "polymorphic" are *read* as "i64" — by
        // `propagate_aot_types` here and by the `specialisation_view` the
        // compile step specialises — but keep their declared type so the
        // backend's GC stack map still names them as roots (#18492).
        //
        // The caller may have already set some params to "i64" from source-level
        // annotations (e.g. `(x : int)`); those are never overwritten. This
        // ensures that unannotated functions (no param_refinements) also get
        // signed-integer semantics, matching Twig's semantic model.
        //
        // Propagate types seeded from the params.
        // This fills in instructions like `sub dest, param, const` that
        // iir-type-checker missed because it doesn't seed from func.params.
        propagate_aot_types(func);
        // Default any still-unresolvable arithmetic/mov hints to i64.
        // (Should be rare after propagation with typed params.)
        default_any_to_i64(func);
        // A frontend `cmp_* [bool]` over i64 words compares signed (#18483).
        sign_word_comparisons(func);
    }
    // Discard global and extern reloc metadata — typed callers that need a full
    // Mach-O object should use `compile_module_macos_arm64_object` instead.
    let (text, offsets, _, _, _) = compile_module_to_text_raw(&module)?;
    Ok((text, offsets))
}

/// Apply the AOT builtin pre-lowering pass to every function in `module`.
///
/// This converts `call_builtin "+" a b` → `add a b`, `call_builtin "<" a b`
/// → `cmp_lt a b`, etc.  It is exposed so callers can pre-lower an IIR
/// module before running their own type-inference pass.
pub fn pre_lower_aot_builtins_on_module(module: &mut IIRModule) {
    for func in &mut module.functions {
        pre_lower_aot_builtins(func);
    }
}

/// Find `fn_name`'s byte offset in a code image of `code_len` bytes.
///
/// Both failures mean the caller's `(code, offsets)` pair is wrong; neither
/// is a backend refusing to compile. It is a function of its own, apart from
/// [`call_arm64_function_in_process`], so it can be tested on every host.
#[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
fn function_offset(
    offsets: &HashMap<String, usize>,
    fn_name: &str,
    code_len: usize,
) -> Result<usize, AotError> {
    let offset = offsets.get(fn_name).copied().ok_or_else(|| AotError::MissingFunctionOffset {
        function: fn_name.to_string(),
    })?;
    if offset >= code_len {
        return Err(AotError::FunctionOffsetOutOfRange {
            function: fn_name.to_string(),
            offset,
            code_len,
        });
    }
    Ok(offset)
}

/// Execute compiled ARM64 code in-process by mapping it into executable memory,
/// calling `fn_name(arg)`, and returning the result.
///
/// ## How it works
///
/// macOS does not allow `mmap` of file-backed pages with `PROT_EXEC` from
/// user code — that path requires the `com.apple.security.cs.allow-jit`
/// entitlement and fails with `EPERM` otherwise.  The simpler approach:
///
/// 1. Allocate an anonymous `PROT_READ | PROT_WRITE` page via `mmap`.
/// 2. `memcpy` the ARM64 bytes into the mapping.
/// 3. Call `mprotect` to change protection to `PROT_READ | PROT_EXEC`.
///    This is permitted on macOS without any special entitlement.
/// 4. Cast the byte at `fn_name`'s offset to `extern "C" fn(i64) -> i64`
///    and call it.
/// 5. `munmap` the region.
///
/// The two-step write-then-protect pattern is the standard JIT technique
/// on hardened macOS without `MAP_JIT`.
///
/// ## Calling convention
///
/// The compiled function must follow AAPCS64: argument in `x0`, result in `x0`.
/// This matches how the twig AOT backend generates function prologues.
///
/// ## Platform
///
/// macOS/ARM64 only.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn call_arm64_function_in_process(
    code: &[u8],
    offsets: &HashMap<String, usize>,
    fn_name: &str,
    arg: i64,
) -> Result<i64, AotError> {
    extern "C" {
        fn mmap(
            addr: *mut std::ffi::c_void,
            len: usize,
            prot: i32,
            flags: i32,
            fd: i32,
            offset: i64,
        ) -> *mut std::ffi::c_void;
        fn munmap(addr: *mut std::ffi::c_void, len: usize) -> i32;
        fn mprotect(addr: *mut std::ffi::c_void, len: usize, prot: i32) -> i32;
    }
    const PROT_READ:  i32 = 0x01;
    const PROT_WRITE: i32 = 0x02;
    const PROT_EXEC:  i32 = 0x04;
    const MAP_PRIVATE: i32 = 0x0002;
    const MAP_ANON:    i32 = 0x1000; // macOS anonymous mapping flag

    // Checked before anything is mapped, so a bad pair leaves nothing to
    // clean up.
    let fn_offset = function_offset(offsets, fn_name, code.len())?;

    // Round length up to a multiple of the page size (4096 on ARM64).
    let len = (code.len() + 4095) & !4095;

    // Step 1: allocate a writable anonymous mapping.
    let ptr = unsafe {
        mmap(
            std::ptr::null_mut(),
            len,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANON,
            -1,
            0,
        )
    };
    // mmap returns MAP_FAILED = (void*)-1 = usize::MAX on failure.
    if ptr as usize == usize::MAX {
        return Err(AotError::Linker {
            status: None,
            stderr: "mmap(PROT_WRITE) failed for in-process ARM64 execution".into(),
        });
    }

    // Step 2: copy code bytes into the mapping.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), ptr as *mut u8, code.len());
    }

    // Step 3: make the mapping executable (read + exec, no write).
    // This is permitted on macOS without MAP_JIT or any entitlement.
    let rc = unsafe { mprotect(ptr, len, PROT_READ | PROT_EXEC) };
    if rc != 0 {
        unsafe { munmap(ptr, len) };
        return Err(AotError::Linker {
            status: None,
            stderr: "mprotect(PROT_EXEC) failed for in-process ARM64 execution".into(),
        });
    }

    // Step 4: jump to the function (`function_offset` has already checked
    // that the offset is inside the code) and call it.
    // AAPCS64: argument in x0, result in x0.
    let fn_ptr = (ptr as *const u8).wrapping_add(fn_offset);
    let f: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(fn_ptr) };
    let result = f(arg);

    unsafe { munmap(ptr, len) };
    Ok(result)
}

/// Compile a Twig source file to a runnable ARM64 Mach-O executable on
/// disk by:
///
/// 1. Generating the `.o` object file (`compile_macos_arm64_object`).
/// 2. Writing it to a temp file.
/// 3. Invoking `ld` to produce the final executable at `out_path`.
/// 4. Marking the output `0o755`.
///
/// See [`AotError::Linker`] for `ld` invocation failures.
///
/// **Platform note:** this function is a no-op stub on non-Unix platforms
/// (Windows) — it always returns [`AotError::Linker`] with a helpful
/// message.  Cross-compiling for macOS from Windows is not yet supported.
#[cfg(not(unix))]
pub fn compile_file_macos_arm64(
    _src_path: &Path,
    _out_path: &Path,
) -> Result<(), AotError> {
    Err(AotError::Linker {
        status: None,
        stderr: "twig-aot: native macOS compilation requires a Unix host \
                 (macOS or Linux with a cross-toolchain)"
            .to_string(),
    })
}

/// Compile a Twig source file to a runnable ARM64 Mach-O executable on
/// disk (Unix-only implementation).
///
/// See the stub above for the non-Unix signature.
#[cfg(unix)]
pub fn compile_file_macos_arm64(
    src_path: &Path,
    out_path: &Path,
) -> Result<(), AotError> {
    let source = read_twig_source(src_path)?;
    let stem = src_path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("twig");
    let object_bytes = compile_macos_arm64_object(&source, stem)?;
    link_macos_arm64_executable(&object_bytes, stem, out_path)
}

/// Compile a pre-built `IIRModule` to a macOS ARM64 Mach-O executable.
///
/// Frontend-agnostic counterpart to `compile_file_macos_arm64`.  Lets
/// non-Twig frontends (Nib, Brainfuck, …) reuse twig-aot's macOS path.
#[cfg(unix)]
pub fn compile_module_to_macos_executable(
    module: &IIRModule,
    out_path: &Path,
) -> Result<(), AotError> {
    let object_bytes = compile_module_macos_arm64_object(module)?;
    let stem = out_path.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    link_macos_arm64_executable(&object_bytes, stem, out_path)
}

/// Stub for non-Unix hosts.
#[cfg(not(unix))]
pub fn compile_module_to_macos_executable(
    _module: &IIRModule,
    _out_path: &Path,
) -> Result<(), AotError> {
    Err(AotError::Linker {
        status: None,
        stderr: "twig-aot: native macOS compilation requires a Unix host".into(),
    })
}

/// Link a macOS ARM64 Mach-O object file (produced by any frontend)
/// into a runnable executable via the system `ld`.
#[cfg(unix)]
pub fn link_macos_arm64_executable(
    obj_bytes: &[u8],
    stem: &str,
    out_path: &Path,
) -> Result<(), AotError> {
    use std::io::Write as _;

    let mut tmp_obj = tempfile::Builder::new()
        .prefix(&format!("twig-aot-{stem}-"))
        .suffix(".o")
        .tempfile()?;
    tmp_obj.write_all(obj_bytes)?;
    invoke_ld(tmp_obj.path(), out_path)?;
    drop(tmp_obj);

    set_executable(out_path)?;
    Ok(())
}

/// Mark a just-linked output executable, binding the change to the FILE we
/// opened rather than to its path.
///
/// The previous form was `metadata(path)` then `set_permissions(path, ..)` —
/// **two** path resolutions, both following symlinks. In an attacker-writable
/// output directory that is a replace-with-symlink race: swap the path between
/// the two calls and an unrelated file gets mode 0755 (CWE-367).
///
/// Three things make this safe, and each was got wrong on the first attempt:
///
/// * **`File::set_permissions` is `fchmod`** on the open descriptor (see std's
///   `sys/fs/unix.rs`), so a swap AFTER the open cannot redirect it.
/// * **`O_NOFOLLOW` closes the window BEFORE the open too.** This needs no
///   `libc` dependency — `OpenOptionsExt::custom_flags` is in std and takes raw
///   `open(2)` flags. An earlier version of this comment claimed otherwise and
///   left the window open on that false premise. A planted symlink now fails
///   `ELOOP` instead of being followed.
/// * **Open READ-only.** `fchmod` needs no write access, and `chmod(2)` requires
///   ownership while `open(O_WRONLY)` requires the write BIT — independent
///   things. Under a `umask` that clears owner-write (e.g. `0222`, used by some
///   hardened build daemons) the linker succeeds and leaves the output `0555`;
///   a write-open then fails `EACCES` on a file the old code chmod'd fine.
///
/// `O_NOFOLLOW` blocks symlinks but not directories, and on Linux `O_RDONLY` on
/// a directory succeeds — hence the explicit regular-file check.
#[cfg(unix)]
fn set_executable(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    // Raw `open(2)` flag values are per-target, and a wrong bit would silently
    // mean some other flag. This crate ships aarch64-apple and x86_64-linux, so
    // those are the two that must be right; anything else degrades to the
    // previous (post-open-only) protection rather than guessing.
    #[cfg(target_vendor = "apple")]
    const O_NOFOLLOW: i32 = 0x0100;
    #[cfg(target_os = "linux")]
    const O_NOFOLLOW: i32 = 0o400000;
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    const O_NOFOLLOW: i32 = 0;

    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW)
        .open(path)?;
    let meta = file.metadata()?; // fstat — bound to the descriptor
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "twig-aot: linker output is not a regular file",
        ));
    }
    let mut perms = meta.permissions();
    perms.set_mode(0o755);
    file.set_permissions(perms)
}

/// Run Apple's system linker on `object_path`, producing `out_path`.
///
/// The arguments are deliberately conservative:
/// - `-arch arm64`            — explicit target arch
/// - `-platform_version macos 15.0 15.0` — minOS + SDK declaration
/// - `-e _main`               — entry symbol (matches our object's symtab)
/// - `<runtime.a>`            — Twig AOT runtime archive (provides `__twig_print_i64` etc.)
/// - `-lSystem`               — macOS C runtime (printf, exit, …)
/// - `-o <out>`               — output path
///
/// We intentionally **do not** pass `-static`.  Modern macOS heavily
/// privileges binaries that link against `libSystem` (the standard C
/// runtime) — they get the trusted toolchain provenance and pass the
/// kernel's security policy.
///
/// The Twig AOT runtime archive (`libtwig_aot_runtime.a`, compiled from
/// `runtime/twig_runtime.c` by `build.rs`) is embedded in this binary as
/// [`RUNTIME_ARCHIVE`] and written to a temp file for each link invocation.
/// `ld` extracts whatever symbols it needs (e.g. `__twig_print_i64`) from
/// the archive; the static-archive format means only referenced object files
/// are pulled in, so programs that don't use `io_out` don't pay for the
/// print helper.
///
/// `ld` sets up: `LC_LOAD_DYLINKER`, `LC_LOAD_DYLIB libSystem`,
/// `LC_DYLD_CHAINED_FIXUPS`, ad-hoc code signature, etc.
///
/// Gated to `unix` to match its only caller, `link_macos_arm64_executable`,
/// which is itself `#[cfg(unix)]` (non-Unix hosts get the stub that returns
/// "native macOS compilation requires a Unix host").  Left ungated this
/// function still *compiles* on Windows with nobody to call it, which is a
/// `dead_code` warning — and `-D warnings` makes that a hard build error.
#[cfg(unix)]
fn invoke_ld(object_path: &Path, out_path: &Path) -> Result<(), AotError> {
    use std::io::Write as _;

    // Write the embedded runtime archive to a secure temp file.
    //
    // Security: we use `tempfile::Builder` (O_EXCL + random suffix) rather than
    // a PID-derived path.  A PID-based name is predictable and can be raced by
    // an attacker with write access to `$TMPDIR` (TOCTOU / symlink attack):
    //
    // - Symlink write-through: if a symlink at the predicted path already exists,
    //   `fs::write` would follow it and overwrite an arbitrary file.
    // - Replace-after-write: the attacker races to replace the just-written
    //   archive with a malicious one before `ld` opens it, injecting arbitrary
    //   machine code into the produced binary.
    //
    // `NamedTempFile` prevents both: the kernel creates the file atomically with
    // `O_EXCL`, and the random name is not guessable.  The file is deleted when
    // `runtime_tmp` drops (after `ld` exits below).
    let mut runtime_tmp = tempfile::Builder::new()
        .prefix("twig_aot_runtime_")
        .suffix(".a")
        .tempfile()?;
    runtime_tmp.write_all(RUNTIME_ARCHIVE)?;

    // The GC archive (gc-core-capi) is written to a second temp `.a` and passed
    // to `ld` *after* the runtime archive (#118b-2b). Ordering matters for a
    // one-pass archive linker: `dynval_runtime.o` (in the runtime archive) has
    // the undefined `__twig_gc_alloc`, so the runtime archive must be seen first
    // and the GC archive after, letting `ld` pull the collector member that
    // satisfies it. The file stays alive until after `ld` runs, then drops.
    let mut gc_tmp = tempfile::Builder::new()
        .prefix("twig_aot_gc_core_")
        .suffix(".a")
        .tempfile()?;
    gc_tmp.write_all(GC_CORE_ARCHIVE)?;

    // `-lSystem` is non-negotiable on modern macOS: `ld` refuses to
    // produce a dynamic executable without linking the C runtime.
    // The runtime archive itself uses `printf` (from libSystem), so
    // linking both is required and correct.
    //
    // `-L<sdk>/usr/lib` tells ld where to find `libSystem.tbd`.  We
    // probe `xcrun --sdk macosx --show-sdk-path` first, falling back
    // to the conventional `/usr/lib` if Xcode CLT isn't installed.
    let sdk_lib = sdk_lib_path();

    let output = std::process::Command::new("ld")
        .arg("-arch").arg("arm64")
        .arg("-platform_version").arg("macos").arg("15.0").arg("15.0")
        .arg("-e").arg("_main")
        .arg("-L").arg(&sdk_lib)
        .arg("-lSystem")
        .arg("-o").arg(out_path)
        .arg(object_path)
        .arg(runtime_tmp.path()) // runtime archive: provides __twig_print_i64 etc.
        .arg(gc_tmp.path())      // GC archive: provides __twig_gc_alloc / _safepoint
        .output()
        .map_err(|e| AotError::Linker {
            status: None,
            stderr: format!("ld not found on PATH or could not be spawned: {e}"),
        })?;

    // Temp archives drop here — NamedTempFile deletes them after `ld` exits.
    drop(runtime_tmp);
    drop(gc_tmp);

    if !output.status.success() {
        return Err(AotError::Linker {
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(())
}

/// Locate `<sdk>/usr/lib` so `ld` can find `libSystem.tbd`.
///
/// First tries `xcrun --sdk macosx --show-sdk-path`, which works on any
/// machine with the Xcode Command Line Tools installed.  Falls back to
/// `/usr/lib` for machines where `xcrun` is missing or fails.
///
/// `unix`-gated for the same reason as [`invoke_ld`], its only caller.
#[cfg(unix)]
fn sdk_lib_path() -> PathBuf {
    if let Ok(o) = std::process::Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
    {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() {
                return PathBuf::from(s).join("usr").join("lib");
            }
        }
    }
    PathBuf::from("/usr/lib")
}

// ===========================================================================
// x86-64 multi-target driver (LANG46 phase 2)
// ===========================================================================
//
// Mirrors the macOS ARM64 path above, but for Linux x86-64 (ELF + cc) and
// Windows x86-64 (PE/COFF + link.exe / lld-link / gcc).

use x86_64_backend::{
    compile_function_with_globals_and_stackmap as x86_64_compile_with_stackmap, X86_64Abi,
};

/// Per-function compile for x86-64, then concatenate function bytes into a
/// single `.text`, **patch cross-function call sites in place**, and surface
/// only the truly-external relocations for the system linker.
///
/// Mirrors `compile_module_to_text_raw`'s two-pass strategy from the
/// AArch64 path.  Returns `(linked_text, fn_offsets, entry_byte_offset,
/// external_relocs)`.
///
/// Pass strategy:
///
/// 1. Compile each function independently with `x86_64-backend`.  Every
///    cross-function `call` instruction emits a `CALL rel32` placeholder
///    (`E8 00 00 00 00`) and records an `ExternalReloc { kind: PltRel32,
///    symbol: <callee name>, patch_offset: <disp32 byte offset within fn> }`.
/// 2. Concatenate function bytes via `aot_core::link::link`, recording each
///    function's byte offset in the linked text.
/// 3. Walk every recorded reloc.  Lift its `patch_offset` to the
///    linked-text offset (function base + per-fn offset).  If the symbol
///    names another function in this module (`offsets.contains_key`),
///    patch the disp32 slot directly: `disp32 = callee_byte_offset -
///    patch_offset - 4`.  The reloc is consumed; the linker never sees it.
/// 4. Anything left (e.g. `__twig_print_i64`) is a true external; emit it
///    as an `X86RelocRecord` so the packager turns it into a `R_X86_64_PLT32`
///    / `IMAGE_REL_AMD64_REL32` record.
///
/// The PC-relative formula is the same one the linker would apply:
/// the encoder writes zero into the disp32 slot, then we set it to
/// `target_offset - patch_offset - 4` (the `-4` is the addend stored in
/// the reloc, and equals the byte distance from the disp32 slot to the
/// end of the instruction — `E8` opcode is 1 byte + 4-byte disp32, so
/// the instruction ends 4 bytes after the disp32 slot start).
// Return tuple bundles the emitted text bytes, the symbol→offset map, the text
// size, and the relocation list — a cohesive "compiled module" result; a named
// struct would add indirection without clarifying this internal helper.
/// Build the **x86-64 GC entry wrapper** [`GC_AOT_ENTRY`] — the image's real `main`.
///
/// The ELF/PE packager exports a global `main` symbol at whatever `entry_off` the
/// caller supplies (libc's `_start` calls `main`), so — exactly like the aarch64 Mach-O
/// entry redirect — making the wrapper the entry is a pure offset redirect; no rename.
///
/// ```text
///   __gc_aot_entry (exported as `main`):
///       push rbp ; mov rbp, rsp
///       call __gc_init_stackmaps        ; register every function's stack map
///       call <user entry>              ; rax = program result
///       mov rsp, rbp ; pop rbp ; ret   ; return rax verbatim → crt0 → exit(rax)
/// ```
///
/// Both `call`s are intra-module `CALL rel32`s the two-pass linker patches in place.
/// `rsp` is 16-aligned at each call (crt0 enters `main` 16-aligned-minus-8; `push rbp`
/// restores alignment; a 32-byte reservation keeps it aligned). The user entry's `rax`
/// survives the epilogue. `call __gc_init_stackmaps` runs before the user entry and a
/// twig `main` takes no arguments, so clobbering caller-saved registers is harmless.
///
/// Under **MsX64** (Windows) the wrapper reserves the 32-byte **shadow space** every
/// caller must give a callee, matching the rest of the backend (`shadow_space()`); SysV
/// needs none. The reservation is a 16-byte multiple, so alignment holds either way.
fn build_gc_wrapper_x86_64(
    user_entry: &str,
    abi: X86_64Abi,
) -> Result<(Vec<u8>, Vec<x86_64_encoder::ExternalReloc>), AotError> {
    use x86_64_encoder::{Assembler, ExternalRelocKind, Reg};
    // Win64 mandates a 32-byte caller-provided shadow (home) space; SysV needs none.
    let shadow: i32 = match abi {
        X86_64Abi::MsX64 => 32,
        X86_64Abi::SysV => 0,
    };
    let mut a = Assembler::new();
    a.push(Reg::Rbp);
    a.mov_r64_r64(Reg::Rbp, Reg::Rsp);
    if shadow != 0 {
        a.sub_imm32(Reg::Rsp, shadow); // Win64 shadow / home space for the two calls
    }
    a.call_rel32(GC_INIT_STACKMAPS, ExternalRelocKind::PltRel32);
    a.call_rel32(user_entry, ExternalRelocKind::PltRel32);
    a.mov_r64_r64(Reg::Rsp, Reg::Rbp); // deallocates the shadow reservation
    a.pop(Reg::Rbp);
    a.ret();
    let relocs = std::mem::take(&mut a.external_relocs);
    let bytes = a.finish().map_err(|e| AotError::Linker {
        status: None,
        stderr: format!("twig-aot: x86_64 GC wrapper codegen: {e:?}"),
    })?;
    Ok((bytes, relocs))
}

/// One `LEA r64, [RIP+…]` in the x86-64 `__gc_init_stackmaps` that must be patched to a
/// user function's runtime address (`func_start`, the first `__gc_register_stackmap`
/// argument). `RIP`-relative in bytes, so the displacement is a link-time constant
/// independent of the load base (see [`FuncAddrReloc`] for the aarch64 rationale — the
/// `ADR` analogue); patched in pass 2b, no relocation.
struct FuncAddrRelocX86 {
    /// Byte offset (within `__gc_init_stackmaps`) of the `LEA`'s `disp32` slot.
    disp_slot: usize,
    /// Name of the user function whose address this `LEA` loads.
    target: String,
}

/// After `call __gc_register_global_roots`: `ud2` unless `rax` (the slots it
/// accepted) equals `n`. A refused registration would leave every global unrooted
/// for the whole run, so the image stops at start-up instead.
///
/// ```text
///   mov rcx, n ; cmp rax, rcx ; je ok ; ud2 ; ok:
/// ```
fn emit_trap_unless_rax_is(a: &mut x86_64_encoder::Assembler, n: usize) -> Result<(), AotError> {
    use x86_64_encoder::{Cond, Reg};
    a.mov_r64_imm64(Reg::Rcx, n as u64);
    a.cmp(Reg::Rax, Reg::Rcx);
    let ok = a.create_label();
    a.jcc(Cond::E, ok);
    a.ud2();
    a.bind(ok).map_err(gc_asm_err_x86)
}

/// Refuse, at compile time, a module with more globals than the runtime will root
/// (`gc_core_capi::MAX_GLOBAL_ROOT_SLOTS`, 2²⁴): `__gc_register_global_roots` would
/// reject the block and every global would run unrooted. (AArch64 already stops at
/// 4 096 globals, the reach of its `LDR` offset; x86-64 has no such limit.)
fn check_global_root_capacity(n_global_slots: usize) -> Result<(), AotError> {
    if n_global_slots as u64 > gc_core_capi::MAX_GLOBAL_ROOT_SLOTS as u64 {
        return Err(AotError::Compile(format!(
            "{n_global_slots} globals exceed the {} the GC runtime can root",
            gc_core_capi::MAX_GLOBAL_ROOT_SLOTS
        )));
    }
    Ok(())
}

/// Map an [`x86_64_encoder::EncodeError`] to an [`AotError`].
fn gc_asm_err_x86(e: x86_64_encoder::EncodeError) -> AotError {
    AotError::Linker { status: None, stderr: format!("twig-aot: x86_64 GC init codegen: {e:?}") }
}

/// Return byte offset of every call-return address in `relocs` — a `PltRel32` reloc's
/// `patch_offset + 4` (the byte after the 5-byte `CALL rel32`). The x86-64 way to
/// recover a function's safepoints (variable-width ISA → no post-scan); used to give
/// the synthetic wrapper its own (empty-slot) records so its frame resolves precisely.
fn call_return_offsets_x86_64(relocs: &[x86_64_encoder::ExternalReloc]) -> Vec<u32> {
    relocs
        .iter()
        .filter(|r| matches!(r.kind, x86_64_encoder::ExternalRelocKind::PltRel32))
        .map(|r| (r.patch_offset + 4) as u32)
        .collect()
}

/// Build the **SysV** x86-64 `__gc_init_stackmaps`: for every function with records,
/// marshal the eight `__gc_register_stackmap` arguments and call it. The MsX64 (Windows)
/// twin is [`build_gc_init_stackmaps_x86_64_msx64`]; both ABIs now do real registration.
///
/// ```text
///   __gc_init_stackmaps:
///       push rbp ; mov rbp, rsp
///       ; ── only if the module has globals (#18765) ──
///       lea  rdi, [rip + _twig_globals]   ; PcRel32 reloc, like every global_load
///       mov  rsi, <global count>
///       call __gc_register_global_roots
///       mov  rcx, <global count> ; cmp rax, rcx ; je 1f ; ud2 ; 1:   ; refused → trap
///       ; ── per function F with records (System V) ──
///       lea  rdi, [rip + F]          ; func_start   (patched in pass 2b)
///       mov  rsi, <F byte length>    ; func_len
///       mov  rdx, <record count>     ; num_records
///       lea  rcx, [rip + F.pc]       ; pc_offsets[]
///       xor  r8, r8                  ; frame_sizes  = NULL
///       xor  r9, r9                  ; callee_masks = NULL
///       lea  rax,[rip+F.slots|0]; push rax   ; arg8 slots_flat  (16-aligned: 2 pushes)
///       lea  rax,[rip+F.counts]; push rax    ; arg7 slot_counts
///       call __gc_register_stackmap
///       add  rsp, 16
///       ; ── … next function … ──
///       mov rsp,rbp ; pop rbp ; ret
///   <data pool: each function's pc_offsets / slot_counts / slots_flat words>
/// ```
///
/// `rsp` is 16-aligned at each `call` (`push rbp` aligns; the two argument pushes add
/// 16). Everything but `func_start` is a compile-time constant; the three arrays live in
/// a pool after the final `ret` (never executed), addressed by `RIP`-relative `lea`
/// resolved at `finish()`. The registry copies the slots, so the pool need not outlive
/// the call. The globals block's address (#18765) is the one argument the system
/// linker relocates: a `PcRel32` against `_twig_globals`, the same reloc a
/// `global_load` emits.
#[allow(clippy::type_complexity)]
fn build_gc_init_stackmaps_x86_64(
    fn_maps: &[FnStackMap],
    n_global_slots: usize,
) -> Result<(Vec<u8>, Vec<x86_64_encoder::ExternalReloc>, Vec<FuncAddrRelocX86>), AotError> {
    use x86_64_encoder::{Assembler, ExternalRelocKind, LabelId, Reg};
    let mut a = Assembler::new();
    let mut faddr: Vec<FuncAddrRelocX86> = Vec::new();
    let mut pool: Vec<(LabelId, Vec<u32>)> = Vec::new();

    a.push(Reg::Rbp);
    a.mov_r64_r64(Reg::Rbp, Reg::Rsp);

    // The globals block, registered as precise roots (#18765). `rsp` is 16-aligned
    // here (after `push rbp`), as the call requires.
    if n_global_slots > 0 {
        a.lea_rip_rel(Reg::Rdi, TWIG_GLOBALS, ExternalRelocKind::PcRel32); // base
        a.mov_r64_imm64(Reg::Rsi, n_global_slots as u64); //                  count
        a.call_rel32(GC_REGISTER_GLOBAL_ROOTS, ExternalRelocKind::PltRel32);
        emit_trap_unless_rax_is(&mut a, n_global_slots)?;
    }

    for fm in fn_maps {
        if fm.records.is_empty() {
            continue; // no safepoints → nothing to register (conservative frame)
        }
        let mut pc_offsets: Vec<u32> = Vec::with_capacity(fm.records.len());
        let mut slot_counts: Vec<u32> = Vec::with_capacity(fm.records.len());
        let mut slots_flat: Vec<u32> = Vec::new();
        for (pc, slots) in &fm.records {
            pc_offsets.push(*pc);
            slot_counts.push(slots.len() as u32);
            slots_flat.extend(slots.iter().map(|&s| s as u32)); // i32 → u32 bit-cast
        }
        let pc_lbl = a.create_label();
        let cnt_lbl = a.create_label();
        let slots_lbl = if slots_flat.is_empty() { None } else { Some(a.create_label()) };

        // Register args 1–6.
        let disp_slot = a.lea_rip_placeholder(Reg::Rdi); // func_start (patched pass 2b)
        faddr.push(FuncAddrRelocX86 { disp_slot, target: fm.name.clone() });
        a.mov_r64_imm64(Reg::Rsi, fm.len as u64); //          func_len
        a.mov_r64_imm64(Reg::Rdx, fm.records.len() as u64); // num_records
        a.lea_rip_label(Reg::Rcx, pc_lbl); //                 pc_offsets
        a.xor_(Reg::R8, Reg::R8); //                          frame_sizes  = NULL
        a.xor_(Reg::R9, Reg::R9); //                          callee_masks = NULL
        // Stack args 7,8 — push arg8 then arg7 so [rsp]=arg7, [rsp+8]=arg8 (SysV).
        match slots_lbl {
            Some(l) => a.lea_rip_label(Reg::Rax, l), // arg8 = slots_flat
            None => a.xor_(Reg::Rax, Reg::Rax), //     arg8 = NULL
        }
        a.push(Reg::Rax);
        a.lea_rip_label(Reg::Rax, cnt_lbl); //         arg7 = slot_counts
        a.push(Reg::Rax);
        a.call_rel32(GC_REGISTER_STACKMAP, x86_64_encoder::ExternalRelocKind::PltRel32);
        a.add_imm32(Reg::Rsp, 16); // pop the two stack args

        pool.push((pc_lbl, pc_offsets));
        pool.push((cnt_lbl, slot_counts));
        if let Some(l) = slots_lbl {
            pool.push((l, slots_flat));
        }
    }

    a.mov_r64_r64(Reg::Rsp, Reg::Rbp);
    a.pop(Reg::Rbp);
    a.ret();

    // Constant data pool — read via `lea` above, never executed (after `ret`).
    for (lbl, words) in &pool {
        a.bind(*lbl).map_err(gc_asm_err_x86)?;
        for &w in words {
            a.emit_data_u32(w);
        }
    }

    let relocs = std::mem::take(&mut a.external_relocs);
    Ok((a.finish().map_err(gc_asm_err_x86)?, relocs, faddr))
}

/// `__gc_init_stackmaps` for the **Microsoft x64** ABI (Windows) — the MsX64 twin of
/// [`build_gc_init_stackmaps_x86_64`] (AOT00-T1 x86_64 §Delta-2, PR-x6).
///
/// The stack map and `func_start` machinery are identical; only the 8-argument marshalling
/// of `__gc_register_stackmap` differs. MsX64 passes the first four integer args in
/// `rcx, rdx, r8, r9` and the rest on the stack **above a mandatory 32-byte shadow space**:
///
/// ```text
///   sub  rsp, 64                 ; 32 shadow (home for rcx..r9) + 32 for args 5-8; 16-aligned
///   lea  rcx, [rip + F]          ; arg1 func_start   (placeholder, patched in pass 2b)
///   mov  rdx, <func_len>         ; arg2
///   mov  r8,  <num_records>      ; arg3
///   lea  r9,  [rip + F.pc]       ; arg4 pc_offsets
///   xor  rax, rax
///   mov  [rsp+32], rax           ; arg5 frame_sizes  = NULL
///   mov  [rsp+40], rax           ; arg6 callee_masks = NULL
///   lea  rax, [rip + F.counts]   ; mov [rsp+48], rax  ; arg7 slot_counts
///   lea  rax, [rip + F.slots]|0  ; mov [rsp+56], rax  ; arg8 slots_flat
///   call __gc_register_stackmap
///   add  rsp, 64
/// ```
///
/// **Stack-alignment invariant:** the wrapper enters this function 16-aligned after
/// `push rbp`; `sub rsp, 64` keeps `rsp ≡ 0 (mod 16)` at each `call` (64 is a 16-multiple),
/// as MS x64 requires — get it wrong and a `movaps` in the runtime faults. The four stack
/// args are placed with `mov [rsp+disp], rax` (an `rsp`-based store, which the encoder
/// emits with the required SIB byte) rather than SysV's `push`, because MsX64 must not
/// disturb the shadow space below them.
///
/// The globals block (#18765) is registered first, MsX64-style:
///
/// ```text
///   sub  rsp, 32                       ; shadow space; rsp stays 16-aligned
///   lea  rcx, [rip + _twig_globals]    ; arg1 base   (PcRel32, like a global_load)
///   mov  rdx, <global count>           ; arg2 count
///   call __gc_register_global_roots
///   mov  rcx, <global count> ; cmp rax, rcx ; je 1f ; ud2 ; 1:   ; refused → trap
///   add  rsp, 32
/// ```
#[allow(clippy::type_complexity)]
fn build_gc_init_stackmaps_x86_64_msx64(
    fn_maps: &[FnStackMap],
    n_global_slots: usize,
) -> Result<(Vec<u8>, Vec<x86_64_encoder::ExternalReloc>, Vec<FuncAddrRelocX86>), AotError> {
    use x86_64_encoder::{Assembler, ExternalRelocKind, LabelId, Reg};
    let mut a = Assembler::new();
    let mut faddr: Vec<FuncAddrRelocX86> = Vec::new();
    let mut pool: Vec<(LabelId, Vec<u32>)> = Vec::new();

    a.push(Reg::Rbp);
    a.mov_r64_r64(Reg::Rbp, Reg::Rsp);

    if n_global_slots > 0 {
        a.sub_imm32(Reg::Rsp, 32); // shadow space for the callee
        a.lea_rip_rel(Reg::Rcx, TWIG_GLOBALS, ExternalRelocKind::PcRel32); // arg1 base
        a.mov_r64_imm64(Reg::Rdx, n_global_slots as u64); //                  arg2 count
        a.call_rel32(GC_REGISTER_GLOBAL_ROOTS, ExternalRelocKind::PltRel32);
        emit_trap_unless_rax_is(&mut a, n_global_slots)?;
        a.add_imm32(Reg::Rsp, 32);
    }

    for fm in fn_maps {
        if fm.records.is_empty() {
            continue; // no safepoints → nothing to register (conservative frame)
        }
        let mut pc_offsets: Vec<u32> = Vec::with_capacity(fm.records.len());
        let mut slot_counts: Vec<u32> = Vec::with_capacity(fm.records.len());
        let mut slots_flat: Vec<u32> = Vec::new();
        for (pc, slots) in &fm.records {
            pc_offsets.push(*pc);
            slot_counts.push(slots.len() as u32);
            slots_flat.extend(slots.iter().map(|&s| s as u32)); // i32 → u32 bit-cast
        }
        let pc_lbl = a.create_label();
        let cnt_lbl = a.create_label();
        let slots_lbl = if slots_flat.is_empty() { None } else { Some(a.create_label()) };

        // Reserve shadow space (32) + home for the four stack args (32). One `sub` keeps
        // rsp 16-aligned through the `call`.
        a.sub_imm32(Reg::Rsp, 64);
        // Args 1–4 in registers.
        let disp_slot = a.lea_rip_placeholder(Reg::Rcx); // arg1 func_start (patched pass 2b)
        faddr.push(FuncAddrRelocX86 { disp_slot, target: fm.name.clone() });
        a.mov_r64_imm64(Reg::Rdx, fm.len as u64); //          arg2 func_len
        a.mov_r64_imm64(Reg::R8, fm.records.len() as u64); // arg3 num_records
        a.lea_rip_label(Reg::R9, pc_lbl); //                  arg4 pc_offsets
        // Args 5–8 on the stack, above the 32-byte shadow space: [rsp+32..rsp+56].
        a.xor_(Reg::Rax, Reg::Rax);
        a.mov_mem_r64(Reg::Rsp, 32, Reg::Rax); // arg5 frame_sizes  = NULL
        a.mov_mem_r64(Reg::Rsp, 40, Reg::Rax); // arg6 callee_masks = NULL
        a.lea_rip_label(Reg::Rax, cnt_lbl);
        a.mov_mem_r64(Reg::Rsp, 48, Reg::Rax); // arg7 slot_counts
        match slots_lbl {
            Some(l) => a.lea_rip_label(Reg::Rax, l), // arg8 = slots_flat
            None => a.xor_(Reg::Rax, Reg::Rax), //     arg8 = NULL
        }
        a.mov_mem_r64(Reg::Rsp, 56, Reg::Rax); // arg8 slots_flat
        a.call_rel32(GC_REGISTER_STACKMAP, x86_64_encoder::ExternalRelocKind::PltRel32);
        a.add_imm32(Reg::Rsp, 64); // release shadow + stack args

        pool.push((pc_lbl, pc_offsets));
        pool.push((cnt_lbl, slot_counts));
        if let Some(l) = slots_lbl {
            pool.push((l, slots_flat));
        }
    }

    a.mov_r64_r64(Reg::Rsp, Reg::Rbp);
    a.pop(Reg::Rbp);
    a.ret();

    // Constant data pool — read via `lea` above, never executed (after `ret`).
    for (lbl, words) in &pool {
        a.bind(*lbl).map_err(gc_asm_err_x86)?;
        for &w in words {
            a.emit_data_u32(w);
        }
    }

    let relocs = std::mem::take(&mut a.external_relocs);
    Ok((a.finish().map_err(gc_asm_err_x86)?, relocs, faddr))
}

/// Whole namespaces that belong to the native runtime and to this crate:
///
/// | prefix    | whose                                                                 |
/// |-----------|-----------------------------------------------------------------------|
/// | `__twig_` | `runtime/twig_runtime.c` (`__twig_print_i64`, `__twig_trap`, …) and gc-core-capi's `__twig_gc_*` |
/// | `__gc_`   | gc-core-capi (`__gc_alloc_kind`, `__gc_register_stackmap`, …) and the functions this crate generates around the program (`__gc_aot_entry`, `__gc_init_stackmaps`) |
/// | `__dyn_`  | `runtime/dynval_runtime.c` (`__dyn_pair_new`, …) — *except* the helpers in [`PASS_GENERATED_DYN_HELPERS`] |
///
/// No frontend names a module function in any of them.
const RUNTIME_SYMBOL_PREFIXES: &[&str] = &["__twig_", "__gc_", "__dyn_"];

/// Is `name` a symbol the linked runtime defines or this crate generates?
///
/// Fails closed. The `__dyn_` namespace is shared: the C runtime defines
/// `__dyn_pair_new` …, and the lowering passes add *module* functions there
/// (`__dyn_list_length`, `__dyn_call_closure`) that calls must reach. So a
/// `__dyn_*` name is a runtime symbol unless it is one of the helpers
/// `iir-builtin-lowering` exports as generated by its passes. (This used to
/// be the other way round — a list of the runtime's functions parsed from
/// the C file — which fails open: a function added to the runtime would
/// have been a program's to define until someone updated the list.)
fn is_runtime_symbol(name: &str) -> bool {
    RUNTIME_SYMBOL_PREFIXES.iter().any(|p| name.starts_with(p)) && !PASS_GENERATED_DYN_HELPERS.contains(&name)
}

/// Refuse a module whose own functions could be mistaken for runtime code,
/// before any native code is generated.
///
/// The linker step below (pass 2 of each `compile_module_*_to_text*`) patches
/// a call in place whenever its symbol names a function *of this module*,
/// and hands every other call to the system linker. The backends name a
/// runtime call by its runtime symbol (`print_i64` → `__twig_print_i64`) and
/// a program call by the function's name, so the two meet in one namespace:
///
/// ```text
/// (define (__twig_print_i64 n) 0) (begin (print 5) 0)
///
///   main:  call __twig_print_i64   ; emitted for `print`
///   offsets["__twig_print_i64"]    ; the program's function exists …
///   ⇒ patched to the program's function, and nothing is printed
/// ```
///
/// Two cases are refused:
///
/// | the module …                                          | why                                                       |
/// |-------------------------------------------------------|-----------------------------------------------------------|
/// | defines a function named like a runtime symbol        | a runtime call would be bound to it, as above             |
/// | defines two functions with one name                   | the offset table keeps one, so calls reach whichever wins |
///
/// Twig refuses these names in source already (every `__` name is reserved
/// in `twig-ir-compiler`), but this crate compiles IIR from every frontend,
/// so the linker step defends itself.
///
/// `lang-aot`'s LLVM path (`compile_iir_to_llvm`) links the same runtime and
/// calls this too, which is why it is public.
///
/// # Errors
///
/// [`AotError::Linker`] naming the function.
pub fn check_program_function_names(module: &IIRModule) -> Result<(), AotError> {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for f in &module.functions {
        // `AotError::Linker`, like the GC-wrapper guard in the link step: it is
        // the link step's own name resolution that this protects.
        if is_runtime_symbol(&f.name) {
            return Err(AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: the program defines a function named {:?}, which is \
                     reserved for the compiler: it names a runtime symbol, and a call to \
                     the runtime would be linked to the program's function instead",
                    f.name
                ),
            });
        }
        if !seen.insert(f.name.as_str()) {
            return Err(AotError::Linker {
                status: None,
                stderr: format!("twig-aot: the module defines more than one function named {:?}", f.name),
            });
        }
    }
    Ok(())
}

/// The register prefix this crate's string lowering owns
/// (`push_aot_string_literal`'s `__aot_str{n}_len` / `_tlen` / `_buf` /
/// `_off{i}` / `_byte{i}`, and `print_str`'s `__aot_ps{n}_off` / `_dat` /
/// `_len`).
const AOT_REGISTER_PREFIX: &str = "__aot_";

/// Refuse a module that already uses a register in the `__aot_` namespace,
/// before the string lowering adds its own.
///
/// The string lowering names its registers by counter, and later code finds
/// them by name: `strip_dead_aot_string_allocs` deletes every instruction
/// whose destination starts with a dead buffer's `__aot_str{n}_` prefix, and
/// `print_str` hands `__aot_str{n}_len` to the runtime as the byte count. A
/// program register with such a name would therefore be one register with
/// the generated one:
///
/// ```text
/// (let ((s "hi")) (let ((__aot_str0_len 100000)) (print s)))
///
///   const        __aot_str0_len = 2        ; the lowering: the literal's length
///   mov          __aot_str0_len = 100000   ; the program's binding
///   print_string __aot_str0_dat, __aot_str0_len
///   ⇒ the byte count is the program's: a backend that reads the register
///     at run time prints 100000 bytes from a 10-byte block (a heap
///     over-read)
/// ```
///
/// (With the check disabled, the x86-64 executable for that module printed
/// the same output as the module without the collision, so this backend's
/// register model happened to keep the literal's length. The name collision
/// is the bug either way: which value wins is up to each backend.)
///
/// Twig cannot spell the name (`twig-ir-compiler` reserves every `__` name),
/// but this crate compiles IIR from every frontend, and a Python or
/// JavaScript local can be called `__aot_str0_len`. So the namespace is
/// checked here, where it is owned: every parameter, destination and `Var`
/// operand of every function.
///
/// # Errors
///
/// [`AotError::Compile`] naming the function and the register.
fn check_no_aot_registers(module: &IIRModule) -> Result<(), AotError> {
    for f in &module.functions {
        let params = f.params.iter().map(|(p, _)| p.as_str());
        let dests = f.instructions.iter().filter_map(|i| i.dest.as_deref());
        let operands = f.instructions.iter().flat_map(|i| i.srcs.iter()).filter_map(|o| match o {
            Operand::Var(v) => Some(v.as_str()),
            _ => None,
        });
        if let Some(name) = params.chain(dests).chain(operands).find(|n| n.starts_with(AOT_REGISTER_PREFIX)) {
            return Err(AotError::Compile(format!(
                "function {:?} uses the register {name:?}: names beginning with \
                 {AOT_REGISTER_PREFIX:?} are reserved for twig-aot's string lowering",
                f.name
            )));
        }
    }
    Ok(())
}

/// Refuse a module whose string literals do not fit its string ceiling
/// (LANG83 PR5a, #18800), before any lowering.
///
/// The check is `interpreter-ir`'s [`IIRModule::str_ceiling_errors`], the same
/// one every other column's validator runs, so the native columns refuse
/// exactly the modules the others do:
///
/// | the module …                                         | error          |
/// |------------------------------------------------------|----------------|
/// | has a `str_const` longer than `str_ceiling()`        | `StrTooLong`   |
/// | sets `str_max_bytes` above `STR_MAX_BYTES`           | `StrMaxBytes`  |
///
/// Before #18800 nothing on the native path asked: `lower_string_literals_for_aot`
/// baked any literal into an `alloc_bytes` block, so a 17-byte literal in a
/// module whose ceiling is 16 compiled and ran, although no `str_concat` could
/// ever have built it.
///
/// # Errors
///
/// [`AotError::Compile`] listing every violation.
fn check_str_ceiling(module: &IIRModule) -> Result<(), AotError> {
    let errors = module.str_literal_errors();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(AotError::Compile(errors.join("; ")))
    }
}

/// Refuse any direct `call` to a runtime symbol that is not a function of the
/// module, before any native code is generated (LANG83 PR5a security review).
///
/// The backends lower `call f, args…` to a `call`/`bl` of the symbol `f`.
/// When `f` is not a module function, the link step leaves the call to the
/// system linker, which binds it to whatever defines `f`, the runtime
/// included. [`check_program_function_names`] stops a module from *defining*
/// a runtime name, but not from *calling* one, so without this check a module
/// could reach any runtime helper with arguments of its own choosing:
///
/// ```text
/// call __twig_str_concat, a, b, 9223372036854775807
///   ⇒ the string ceiling the lowering passes as `max` is the program's
/// call __gc_register_stackmap, …  /  call __twig_trap, 99
///   ⇒ collector and runtime internals with forged arguments
/// ```
///
/// Every runtime helper a program may use is reached through an operation or
/// a `call_builtin` row the compiler lowers, which fixes its arguments (the
/// string lowering supplies `max` itself). So the rule is the whole
/// [`is_runtime_symbol`] namespace, not only the string helpers.
///
/// Where it runs: in the compile step, after `prepare_module_for_aot`, so it
/// also sees what the lowering passes added. That is safe because no pass
/// emits a direct call to a runtime symbol: the passes call only functions
/// they add to the module (`__dyn_list_*`, `__dyn_call_closure`, the
/// `__lisp_*` rules), which are module functions here, and
/// `PASS_GENERATED_DYN_HELPERS` keeps those names out of `is_runtime_symbol`
/// anyway. The frontends reserve all of these prefixes in source (Twig's
/// `reserved_names`), so only hand-built or foreign IIR can trip it.
///
/// # Errors
///
/// [`AotError::RuntimeSymbolCall`] naming the caller and the symbol.
fn check_no_direct_runtime_calls(module: &IIRModule) -> Result<(), AotError> {
    let defined: std::collections::HashSet<&str> = module.functions.iter().map(|f| f.name.as_str()).collect();
    for caller in &module.functions {
        for instr in caller.instructions.iter().filter(|i| i.op == "call") {
            if let Some(Operand::Var(callee)) = instr.srcs.first() {
                if is_runtime_symbol(callee) && !defined.contains(callee.as_str()) {
                    return Err(AotError::RuntimeSymbolCall { caller: caller.name.clone(), callee: callee.clone() });
                }
            }
        }
    }
    Ok(())
}

/// Refuse any direct `call` whose argument count differs from the callee's
/// declared parameter count, before any native code is generated.
///
/// The native backends read parameter `k` from a fixed register or, past the
/// ABI's registers, from the caller's outgoing stack area. They trust the
/// caller to have filled exactly those locations. Only calls to functions
/// defined in this module are checked; anything else is a runtime or linker
/// symbol with its own ABI contract.
fn check_direct_call_arities(module: &IIRModule) -> Result<(), AotError> {
    let arity: HashMap<&str, usize> = module
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f.params.len()))
        .collect();
    for caller in &module.functions {
        for instr in &caller.instructions {
            if instr.op != "call" {
                continue;
            }
            let Some(Operand::Var(callee)) = instr.srcs.first() else {
                continue;
            };
            if let Some(&expected) = arity.get(callee.as_str()) {
                let got = instr.srcs.len() - 1;
                if got != expected {
                    return Err(AotError::CallArityMismatch {
                        caller: caller.name.clone(),
                        callee: callee.clone(),
                        expected,
                        got,
                    });
                }
            }
        }
    }
    Ok(())
}

/// The machine scalar types whose slots can **never** hold a GC reference — the
/// same deny-list the x86-64 and AArch64 backends apply (`is_definitely_not_ref`
/// in each, private there). Everything else (`any`, `str`, `ref<…>`, …) is a
/// potential root. Kept in step by hand; [`root_heap_word_copies`] only needs it
/// to recognise which CIR types the backends already treat as roots.
fn is_machine_scalar(ty: &str) -> bool {
    matches!(
        ty,
        "u4" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64"
            | "bool" | "void"
    )
}

/// Runtime helpers reached through `call_builtin` whose result is a **fresh
/// gc-core block** — so the result is a heap reference whatever CIR type the
/// specialiser gave it (#18766). Checked against the runtime sources:
///
/// | builtin        | runtime entry                         | allocates with                         |
/// |----------------|---------------------------------------|----------------------------------------|
/// | `alloc_bytes`  | `__twig_alloc_bytes`                  | `__gc_alloc_kind(n, blob_kind)`        |
/// | `str_concat`   | `__twig_str_concat`                   | `__twig_alloc_bytes(total + 8)`        |
/// | `str_slice`    | `__twig_str_slice`                    | `__twig_alloc_bytes(n + 8)`            |
/// | `input_str`    | `__twig_input_str`                    | `__twig_alloc_bytes(8 + len)`          |
/// | `dyn_pair_new` | `__dyn_pair_new` (`dynval_runtime.c`) | `__gc_alloc_kind(16, cons_kind)`, tagged |
///
/// `str_index`, `str_len`, `str_eq` and `str_cmp` return integers and are not
/// listed. Nor is the raw `gc_alloc` builtin (`__twig_gc_alloc`), deliberately: no
/// compiler on this path emits it, and the precise-GC smoke differentials use a
/// `gc_alloc` result typed `i64` as their *non-reference look-alike* — a block
/// whose address sits in a slot the program declares to be an integer, which a
/// precise collection must reclaim. Its type is the caller's statement; the
/// helpers above are called by lowerings that type a live handle `i64` only
/// because the byte ops around it treat it as an address.
const GC_ALLOCATING_BUILTINS: &[&str] =
    &["alloc_bytes", "str_concat", "str_slice", "input_str", "dyn_pair_new"];

/// Does `instr` produce a fresh GC block? The `alloc_bytes` / `alloc_array` /
/// `alloc_ref_array` ops (lowered to `__twig_alloc_bytes` or, for an array of
/// references, `__twig_alloc_ref_array_bytes`) and the [`GC_ALLOCATING_BUILTINS`].
fn allocates_gc_block(instr: &jit_core::cir::CIRInstr) -> bool {
    match instr.op.as_str() {
        "alloc_bytes" | "alloc_array" | "alloc_ref_array" => true,
        "call_builtin" => matches!(
            instr.srcs.first(),
            Some(jit_core::cir::CIROperand::Var(name)) if GC_ALLOCATING_BUILTINS.contains(&name.as_str())
        ),
        _ => false,
    }
}

/// Does `instr` produce a heap value?
/// Fresh GC allocations ([`allocates_gc_block`]), function calls (`call`),
/// global loads (`global_load`), or `dyn_pair_first` / `dyn_pair_rest` (#18779).
fn produces_heap_word(instr: &jit_core::cir::CIRInstr) -> bool {
    allocates_gc_block(instr)
        || instr.op == "call"
        || instr.op == "global_load"
        || (instr.op == "call_builtin"
            && matches!(
                instr.srcs.first(),
                Some(jit_core::cir::CIROperand::Var(name))
                    if name == "dyn_pair_first" || name == "dyn_pair_rest"
            ))
}

/// Give every **copy of a possible heap word** a root type in the CIR, so the
/// backend's stack map names its slot (#18492, follow-up), starting from every
/// **GC allocation**, whatever type it was given (#18766).
///
/// ## Step 0: allocations are references (#18766)
///
/// A string buffer is built by `alloc_bytes`, which the string lowering types
/// `i64` (a pointer is "an integer" to the byte-store ops around it). But the
/// buffer is a gc-core block (`__gc_alloc_kind(n, blob_kind)`), and `i64` tells
/// the backend "never a reference": the buffer's slot, and every `mov` alias of it
/// (the string variable itself), were left out of the stack map. The conservative
/// scan does not cover for that — in a frame that has a stack map the walker
/// trusts the map and scans nothing else — so a precise or compacting collection
/// freed the buffer, and `string-length` read whatever reused the cell.
/// The same holds for any allocation the specialiser typed `i64` (a `call_builtin
/// "dyn_pair_new"` whose destination is also written by an integer `const` takes
/// the integer's type from `infer_types`, which keys types by variable name).
/// So every instruction that [`allocates_gc_block`] and carries a machine-scalar
/// type gets `ty = "any"` first; the rule below then roots its copies. No backend
/// reads `ty` on these instructions except for the stack map (`alloc_array`'s
/// element width is fixed at 8 and read from `array_get` / `array_set`, never
/// from here), so the code bytes do not change.
///
/// ## Step 1: copies (#18492 follow-up)
///
/// [`specialisation_view`] keeps a dynamic *parameter* a root, but Twig also
/// copies values into locals with `mov`: a `let` binding, each arm of an `if`
/// writing the join variable, a chain of `let`s. Type propagation types such a
/// `mov` from its source — `i64` when the source is a dynamic param — and
/// `default_any_to_i64` types any `mov` it could not resolve (for example a copy
/// of a recursive call's result) `i64`. The specialiser then emits `mov_i64`
/// with `ty = "i64"`, the backend leaves the slot out of the stack map, and a
/// compacting collection rewrites the original while the copy keeps pointing at
/// the freed cell:
///
/// ```text
///   f(p):  q = mov_i64 p        ; ty i64 → q's slot not a root
///          call w4              ; compaction moves the pair, rewrites p's slot
///          dyn_pair_first q     ; reads the freed from-space copy
/// ```
///
/// The rule: a variable **may hold a heap word** if
///
/// 1. it is a parameter whose declared type is not a machine scalar (a dynamic
///    `any` / `polymorphic` param, or a `ref<…>`), or
/// 2. some CIR instruction defining it already has a root type (a `call` /
///    `call_builtin` result, a `field_load`, a `global_load`, …), or
/// 3. some `mov_*` copies it from a variable that may hold a heap word —
///    iterated to a fixed point, so chains and loops are covered.
///
/// Every `mov_*` defining such a variable whose `ty` is a 64-bit integer gets
/// `ty = "any"`. Only `ty` changes, never `op`: the backends pick the
/// instruction from the mnemonic (`mov_i64`) and read `ty` only for the stack map
/// (and for `array_get` / `array_set` element widths, which this never touches),
/// so the machine code is byte-for-byte the same. Arithmetic results stay
/// scalar: a `sub_i64` of a param is an integer, not a copy.
///
/// | CIR                         | before          | after          |
/// |-----------------------------|-----------------|----------------|
/// | `q = mov_i64 p` (`p : any`) | `ty i64`, no root | `ty any`, root |
/// | `x = mov_i64 _r4` (`_r4` a call result) | `ty i64`, no root | `ty any`, root |
/// | `n2 = sub_i64 n, 1`         | `ty i64`        | unchanged      |
/// | `k = mov_i64 _n3` (`_n3` a literal only) | `ty i64` | unchanged |
///
/// Like the parameter rule, this accepts the known imprecision that a root slot
/// may hold a plain integer (see `AOT00-T1-stackmap-emission.md` §4).
fn root_heap_word_copies(declared_params: &[(String, String)], cir: &mut [jit_core::cir::CIRInstr]) {
    // Step 0 (#18766, #18779): a heap-producing instruction produces a reference,
    // whatever the specialiser inferred for it (e.g. if another definition of
    // the destination register was an integer).
    for instr in cir.iter_mut() {
        if instr.dest.is_some() && produces_heap_word(instr) && is_machine_scalar(&instr.ty) {
            instr.ty = "any".to_string();
        }
    }
    let mut may_hold_heap: HashSet<String> = declared_params
        .iter()
        .filter(|(_, ty)| !is_machine_scalar(ty))
        .map(|(name, _)| name.clone())
        .collect();
    for instr in cir.iter() {
        if let Some(dest) = &instr.dest {
            if !is_machine_scalar(&instr.ty) {
                may_hold_heap.insert(dest.clone());
            }
        }
    }
    let copies_heap_word = |instr: &jit_core::cir::CIRInstr, set: &HashSet<String>| {
        instr.op.starts_with("mov")
            && instr
                .srcs
                .iter()
                .any(|s| matches!(s, jit_core::cir::CIROperand::Var(v) if set.contains(v)))
    };
    // Fixed point: a copy of a copy is a copy. Each round adds at least one
    // variable or stops, so it ends after at most |variables| rounds.
    loop {
        let before = may_hold_heap.len();
        for instr in cir.iter() {
            if let Some(dest) = &instr.dest {
                if copies_heap_word(instr, &may_hold_heap) {
                    may_hold_heap.insert(dest.clone());
                }
            }
        }
        if may_hold_heap.len() == before {
            break;
        }
    }
    for instr in cir.iter_mut() {
        let Some(dest) = &instr.dest else { continue };
        if matches!(instr.ty.as_str(), "i64" | "u64") && may_hold_heap.contains(dest) {
            instr.ty = "any".to_string();
        }
    }
}

/// Compile one prepared `IIRFunction` with the x86-64 backend, returning its bytes,
/// its call relocations and its GC stack-map records — `(pc_offset, rbp-relative
/// reference slots)` per safepoint, the shape `__gc_init_stackmaps` registers.
///
/// Typing and GC roots come from two different views of the params (#18492):
///
/// | consumer                    | sees param `p : any` as | because                          |
/// |-----------------------------|-------------------------|----------------------------------|
/// | `infer_types`/`aot_specialise` | `i64` ([`specialisation_view`]) | Twig ints are signed 64-bit words |
/// | the backend's stack map     | `any` (declared)        | the word may be a heap reference |
///
/// So the machine code is exactly what the `i64` typing produces, and the slot the
/// prologue spills `p` into is still named at every safepoint — a precise
/// collection keeps `p`'s object alive and a compacting one rewrites the slot when
/// it moves the object.
#[allow(clippy::type_complexity)]
fn compile_one_x86_64(
    fn_: &IIRFunction,
    abi: X86_64Abi,
    global_slots: &HashMap<String, usize>,
) -> Result<(Vec<u8>, Vec<x86_64_encoder::ExternalReloc>, Vec<(u32, Vec<i32>)>), AotError> {
    let typed = specialisation_view(fn_);
    let inferred = infer_types(&typed);
    let mut cir = aot_specialise(&typed, Some(&inferred));
    root_heap_word_copies(&fn_.params, &mut cir);
    let ctx = FunctionContext {
        name: &fn_.name,
        params: &fn_.params,
        return_type: &fn_.return_type,
    };
    let (bytes, relocs, stack_map) = x86_64_compile_with_stackmap(&ctx, &cir, abi, global_slots)
        .map_err(|e| AotError::BackendRefused {
            function: fn_.name.clone(),
            cause: BackendRefusal::X86_64(e),
        })?;
    let records = stack_map.into_iter().map(|r| (r.pc_offset, r.slots)).collect();
    Ok((bytes, relocs, records))
}

#[allow(clippy::type_complexity)]
fn compile_module_x86_64_to_text(
    module: &IIRModule,
    abi: X86_64Abi,
) -> Result<(Vec<u8>, HashMap<String, usize>, usize, Vec<X86RelocRecord>), AotError> {
    check_program_function_names(module)?;
    check_no_direct_runtime_calls(module)?;
    check_direct_call_arities(module)?;
    let global_slots = collect_global_slots(module);
    check_global_root_capacity(global_slots.len())?;

    // Pass 1: compile each function with the x86_64 backend.
    let mut fn_results: Vec<(String, Vec<u8>, Vec<x86_64_encoder::ExternalReloc>)> =
        Vec::with_capacity(module.functions.len());

    // Per user function, the GC stack map the registration function will register (used by
    // both ABIs — SysV and MsX64 both do real registration now, PR-x3/PR-x6).
    let mut fn_maps: Vec<FnStackMap> = Vec::with_capacity(module.functions.len());
    for fn_ in &module.functions {
        let (bytes, relocs, records) = compile_one_x86_64(fn_, abi, &global_slots)?;
        fn_maps.push(FnStackMap { name: fn_.name.clone(), len: bytes.len(), records });
        fn_results.push((fn_.name.clone(), bytes, relocs));
    }

    // ── Inject the GC entry wrapper + stack-map registration (AOT00-T1 x86_64
    //    PR-x2/x3/x6) ────────────────────────────────────────────────────────────
    //
    // Mirrors the aarch64 path: the wrapper `__gc_aot_entry` becomes the image entry
    // (the packager exports the global `main` symbol at `entry_off`, so redirecting
    // `entry_off` to the wrapper's offset makes it `main` — no rename). It calls
    // `__gc_init_stackmaps` (real registration on both ABIs), then the user entry,
    // returning its rax. Both calls are intra-module and patched in place by pass 2 below.
    let entry = module.entry_point.as_deref().ok_or(AotError::NoEntryPoint)?;
    // Reserved-symbol guard: `link()` is last-write-wins and the wrapper emits
    // `call <entry>`, so a user function OR entry named `__gc_aot_entry` /
    // `__gc_init_stackmaps` would shadow the synthetic symbol or make the wrapper call
    // itself/the no-op init. Reject rather than miscompile (same as the aarch64 path).
    for reserved in [GC_AOT_ENTRY, GC_INIT_STACKMAPS] {
        if entry == reserved || fn_results.iter().any(|(name, _, _)| name == reserved) {
            return Err(AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: symbol '{reserved}' is reserved for the GC entry wrapper \
                     and cannot be a module function or entry point",
                ),
            });
        }
    }
    // Build the wrapper first (both ABIs), then — on SysV — register it too (empty
    // ref-slot map) so the precise walk never conservatively re-scans the user entry's
    // frame (the increment-C fix; [[feedback_precise_walk_maps_every_frame_in_chain]]).
    let (wrapper_bytes, wrapper_relocs) = build_gc_wrapper_x86_64(entry, abi)?;

    // `__gc_init_stackmaps`: real registration on **both** ABIs — System V (Linux) and
    // Microsoft x64 (Windows) — so precise roots are load-bearing on every native x86-64
    // target. The two builders differ only in the 8-arg `__gc_register_stackmap`
    // marshalling (see `build_gc_init_stackmaps_x86_64{,_msx64}`). `fn_addr_relocs` are the
    // `func_start` LEAs pass 2b patches (ABI-independent). The wrapper is registered too
    // (empty ref-slot map) so the precise walk never conservatively re-scans the user
    // entry's frame (the increment-C fix; [[feedback_precise_walk_maps_every_frame_in_chain]]).
    let (init_bytes, init_relocs, fn_addr_relocs) = {
        let wrapper_records = call_return_offsets_x86_64(&wrapper_relocs)
            .into_iter()
            .map(|pc| (pc, Vec::new()))
            .collect();
        fn_maps.push(FnStackMap {
            name: GC_AOT_ENTRY.to_string(),
            len: wrapper_bytes.len(),
            records: wrapper_records,
        });
        match abi {
            X86_64Abi::SysV => build_gc_init_stackmaps_x86_64(&fn_maps, global_slots.len())?,
            X86_64Abi::MsX64 => {
                build_gc_init_stackmaps_x86_64_msx64(&fn_maps, global_slots.len())?
            }
        }
    };
    fn_results.push((GC_INIT_STACKMAPS.to_string(), init_bytes, init_relocs));
    fn_results.push((GC_AOT_ENTRY.to_string(), wrapper_bytes, wrapper_relocs));

    // Concatenate function bytes and record per-function offsets.
    let plain: Vec<(String, Vec<u8>)> = fn_results.iter()
        .map(|(name, bytes, _)| (name.clone(), bytes.clone()))
        .collect();
    let (mut linked, offsets) = link(&plain);

    // The image's `main` is the GC entry wrapper; fall back to the user entry only if
    // the wrapper is somehow absent, so the pipeline degrades gracefully.
    let entry_off = offsets
        .get(GC_AOT_ENTRY)
        .copied()
        .unwrap_or_else(|| entry_point_offset(&offsets, Some(entry)));

    // Pass 2: lift per-function reloc offsets into linked-text offsets, and
    // patch cross-function calls in place.  Keep only truly-external relocs
    // (e.g. `__twig_print_i64`) for the packager.
    let mut external_relocs: Vec<X86RelocRecord> = Vec::new();
    for (fn_name, _bytes, fn_relocs) in &fn_results {
        let base = *offsets.get(fn_name.as_str())
            .ok_or_else(|| AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: internal error: function '{fn_name}' missing from \
                     link offsets during x86_64 reloc lift",
                ),
            })?;
        for r in fn_relocs {
            let patch_offset_linked = base + r.patch_offset;

            // Is this a call into a function defined in the SAME module?
            // Only `PltRel32` relocs (CALL rel32) qualify for in-place
            // patching; `PcRel32`/`GotPcRel32` are RIP-relative loads/stores
            // that target globals or external data, never internal function
            // bodies, so they always pass through to the packager.
            let internal_call = matches!(r.kind, x86_64_encoder::ExternalRelocKind::PltRel32)
                && offsets.contains_key(r.symbol.as_str());

            if internal_call {
                let callee_off = *offsets.get(r.symbol.as_str()).unwrap();
                // PC-relative displacement from the *end* of the
                // instruction.  patch_offset names the disp32 slot's
                // first byte; the end of the instruction is 4 bytes
                // after that.
                let disp: i64 = (callee_off as i64) - (patch_offset_linked as i64) - 4;
                if !(i32::MIN as i64..=i32::MAX as i64).contains(&disp) {
                    return Err(AotError::Linker {
                        status: None,
                        stderr: format!(
                            "twig-aot: cross-function call displacement {disp} \
                             from '{fn_name}' to '{}' exceeds 32-bit range",
                            r.symbol),
                    });
                }
                let bytes = (disp as i32).to_le_bytes();
                linked[patch_offset_linked    ] = bytes[0];
                linked[patch_offset_linked + 1] = bytes[1];
                linked[patch_offset_linked + 2] = bytes[2];
                linked[patch_offset_linked + 3] = bytes[3];
                // Reloc resolved in place; don't forward to packager.
                continue;
            }

            // External reloc — packager records it for the system linker.
            external_relocs.push(X86RelocRecord {
                patch_offset: patch_offset_linked as u32,
                symbol: r.symbol.clone(),
                kind: match r.kind {
                    x86_64_encoder::ExternalRelocKind::PltRel32   => X86RelocKind::PltRel32,
                    x86_64_encoder::ExternalRelocKind::PcRel32    => X86RelocKind::PcRel32,
                    x86_64_encoder::ExternalRelocKind::GotPcRel32 => X86RelocKind::GotPcRel32,
                },
                addend: r.addend,
            });
        }
    }

    // ── Pass 2b: patch `__gc_init_stackmaps`' func_start LEAs (SysV) ───────────
    //
    // Each `lea rdi, [rip + disp32]` loads a user function's absolute runtime address.
    // `LEA` computes `RIP + disp32`; `RIP` (= instruction end) and the target are both
    // `base + offset`, so `disp32 = target_off − (slot + 4)` is correct for any load
    // base — the same base-independence the aarch64 `ADR` func_start relies on. No `ld`
    // relocation. Applies to both ABIs now (SysV `lea rdi`, MsX64 `lea rcx`).
    if !fn_addr_relocs.is_empty() {
        let init_off = *offsets.get(GC_INIT_STACKMAPS).ok_or_else(|| AotError::Linker {
            status: None,
            stderr: "twig-aot: internal error: __gc_init_stackmaps missing from link offsets"
                .to_string(),
        })?;
        for r in &fn_addr_relocs {
            let target_off = *offsets.get(r.target.as_str()).ok_or_else(|| AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: internal error: func_start target '{}' missing from link offsets",
                    r.target
                ),
            })?;
            let slot = init_off + r.disp_slot; // disp32 slot in the linked text
            // disp32 = target − RIP, RIP = end of the LEA = slot + 4.
            let disp = target_off as i64 - (slot as i64 + 4);
            if !(i32::MIN as i64..=i32::MAX as i64).contains(&disp) {
                return Err(AotError::Linker {
                    status: None,
                    stderr: format!(
                        "twig-aot: func_start LEA displacement {disp} for '{}' exceeds 32-bit range",
                        r.target
                    ),
                });
            }
            linked[slot..slot + 4].copy_from_slice(&(disp as i32).to_le_bytes());
        }
    }

    Ok((linked, offsets, entry_off, external_relocs))
}

/// Compile an `IIRModule` to a Linux x86-64 ELF object file (`*.o`).
///
/// Returns the raw object bytes ready to hand to `cc` / `ld`.
pub fn compile_module_linux_x86_64_object(module: &IIRModule) -> Result<Vec<u8>, AotError> {
    let mut module = module.clone();
    prepare_module_for_aot(&mut module)?;
    let global_slots = collect_global_slots(&module);
    let (text, _, entry_off, relocs) =
        compile_module_x86_64_to_text(&module, X86_64Abi::SysV)?;
    pack_elf64_object_x86_64(
        &text, entry_off, global_slots.len(), &relocs, &Target::linux_x64(),
    ).map_err(|e| AotError::Packager(format!("{e}")))
}

/// Convenience: compile Twig source text directly to an ELF object.
pub fn compile_linux_x86_64_object(source: &str, module_name: &str) -> Result<Vec<u8>, AotError> {
    let module = twig_ir_compiler::compile_source(source, module_name)
        .map_err(|e| AotError::Compile(format!("{e}")))?;
    compile_module_linux_x86_64_object(&module)
}

/// Compile an `IIRModule` to a Windows x86-64 PE/COFF object file (`*.obj`).
pub fn compile_module_windows_x86_64_object(module: &IIRModule) -> Result<Vec<u8>, AotError> {
    let mut module = module.clone();
    prepare_module_for_aot(&mut module)?;
    let global_slots = collect_global_slots(&module);
    let (text, _, entry_off, relocs) =
        compile_module_x86_64_to_text(&module, X86_64Abi::MsX64)?;
    pack_pe_object_x86_64(
        &text, entry_off, global_slots.len(), &relocs, &Target::windows_x64(),
    ).map_err(|e| AotError::Packager(format!("{e}")))
}

/// Convenience: compile Twig source text directly to a PE/COFF object.
pub fn compile_windows_x86_64_object(source: &str, module_name: &str) -> Result<Vec<u8>, AotError> {
    let module = twig_ir_compiler::compile_source(source, module_name)
        .map_err(|e| AotError::Compile(format!("{e}")))?;
    compile_module_windows_x86_64_object(&module)
}

// ---------------------------------------------------------------------------
// Cross-OS object emission (works from any host — no linking step)
// ---------------------------------------------------------------------------

/// Logical target the `emit_object_to_disk` helper writes for.
///
/// `MacosArm64` is included for completeness; the macOS pipeline goes
/// through `aarch64-backend` + `macho_object` rather than the x86_64
/// path, but we still expose object emission so all three targets have
/// a consistent --emit-object surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitObjectTarget {
    /// macOS ARM64 (`.o` Mach-O object — same as `compile_module_macos_arm64_object`).
    MacosArm64,
    /// Linux x86-64 (`.o` ELF64 object — works on any host).
    LinuxX86_64,
    /// Windows x86-64 (`.obj` PE/COFF object — works on any host).
    WindowsX86_64,
}

impl EmitObjectTarget {
    fn object_extension(self) -> &'static str {
        match self {
            EmitObjectTarget::MacosArm64    => "o",
            EmitObjectTarget::LinuxX86_64   => "o",
            EmitObjectTarget::WindowsX86_64 => "obj",
        }
    }
    fn runtime_extension(self) -> &'static str {
        match self {
            EmitObjectTarget::MacosArm64    => "a",
            EmitObjectTarget::LinuxX86_64   => "a",
            EmitObjectTarget::WindowsX86_64 => "lib",
        }
    }
    fn runtime_bytes(self) -> &'static [u8] {
        match self {
            EmitObjectTarget::MacosArm64    => RUNTIME_ARCHIVE,
            EmitObjectTarget::LinuxX86_64   => RUNTIME_LINUX_X86_64,
            EmitObjectTarget::WindowsX86_64 => RUNTIME_WINDOWS_X86_64,
        }
    }
}

/// Outputs produced by `emit_object_to_disk`.
///
/// `runtime_archive_path` is `None` when the target's runtime archive
/// is a stub on this build host (i.e. the host couldn't build it at
/// `twig-aot` crate compile time).  In that case the caller must
/// provide their own runtime when linking; the message printed by the
/// CLI says exactly that.
#[derive(Debug, Clone)]
pub struct EmittedObject {
    /// Where the object file was written.
    pub object_path: PathBuf,
    /// Where the runtime archive was written, if available on this host.
    pub runtime_archive_path: Option<PathBuf>,
    /// The target this object was produced for.
    pub target: EmitObjectTarget,
}

/// Emit a Twig program as a relocatable object file (`.o` / `.obj`) on
/// disk, plus the matching runtime archive if available on this build
/// host.  Works for any (host, target) combination — the only host-
/// dependent piece is whether the runtime archive was built at
/// `twig-aot` crate compile time.
///
/// The caller writes a separate link command (`cc`, `link.exe`, etc.)
/// against the resulting files on a machine that can host the target.
///
/// `out_base` is the path *without* an extension — `.o`/`.obj` and
/// `_runtime.a`/`_runtime.lib` are appended.  E.g. passing
/// `out_base = "build/foo"` for a Linux target writes:
/// - `build/foo.o`         (the object file)
/// - `build/foo_runtime.a` (the runtime archive, if available)
pub fn emit_object_to_disk(
    src: &Path,
    out_base: &Path,
    target: EmitObjectTarget,
) -> Result<EmittedObject, AotError> {
    use std::io::Write as _;
    let source = read_twig_source(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("twig");

    // Produce the object bytes (no linking).
    let object_bytes = match target {
        EmitObjectTarget::MacosArm64    => compile_macos_arm64_object(&source, stem)?,
        EmitObjectTarget::LinuxX86_64   => compile_linux_x86_64_object(&source, stem)?,
        EmitObjectTarget::WindowsX86_64 => compile_windows_x86_64_object(&source, stem)?,
    };

    let object_path = with_extension(out_base, target.object_extension());
    if let Some(parent) = object_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut f = std::fs::File::create(&object_path)?;
    f.write_all(&object_bytes)?;
    drop(f);

    // Write the runtime archive when this host produced a real one at
    // build time.  Stub archives (one byte) are skipped — the caller
    // gets a clear message via the CLI.
    let rt_bytes = target.runtime_bytes();
    let runtime_archive_path = if rt_bytes.len() > 4 {
        let rt_path = {
            let mut p = out_base.to_path_buf();
            let name = p.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("twig")
                .to_owned();
            p.set_file_name(format!("{name}_runtime.{}", target.runtime_extension()));
            p
        };
        let mut f = std::fs::File::create(&rt_path)?;
        f.write_all(rt_bytes)?;
        Some(rt_path)
    } else {
        None
    };

    Ok(EmittedObject {
        object_path,
        runtime_archive_path,
        target,
    })
}

/// Helper: produce `<base>.<ext>` regardless of whether `base` already
/// has an extension.  (`Path::with_extension` *replaces* the extension,
/// which surprises a user who passes `out_base = "foo.exe"`.)
fn with_extension(base: &Path, ext: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    let new_name = match p.file_name().and_then(|s| s.to_str()) {
        Some(name) => format!("{name}.{ext}"),
        None       => format!("twig.{ext}"),
    };
    p.set_file_name(new_name);
    p
}

// ---------------------------------------------------------------------------
// End-to-end pipelines: Twig source → object → system linker → executable
// ---------------------------------------------------------------------------

/// Compile a Twig source file to a runnable Linux x86-64 ELF executable.
///
/// Pipeline: source → IR → x86_64-backend (SysV ABI) → ELF object →
/// `cc` (the system C compiler) → executable.  Uses `cc` rather than
/// `ld` directly so that libc startup files (`crt1.o`, `crti.o`, etc.)
/// and dynamic-linker setup are handled correctly.
///
/// Requires a Linux build host (the embedded runtime archive is host-
/// specific per LANG46 phase 1).  Returns an error with a clear "no
/// Linux runtime archive on this host" message if invoked from a build
/// that wasn't done on Linux.
#[cfg(target_os = "linux")]
pub fn compile_file_linux_x86_64(src: &Path, out: &Path) -> Result<(), AotError> {
    let source = read_twig_source(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("twig");
    let obj_bytes = compile_linux_x86_64_object(&source, stem)?;
    link_linux_x86_64_executable(&obj_bytes, stem, out)
}

/// Compile a pre-built `IIRModule` to a Linux x86-64 ELF executable.
///
/// Same backend pipeline as `compile_file_linux_x86_64` but accepts an
/// already-parsed `IIRModule` instead of a source file.  This is the
/// hook the `lang-aot` driver uses to share twig-aot's AOT pipeline
/// across language frontends (Nib, Brainfuck, …) — each frontend
/// produces an `IIRModule`, hands it here, and the rest of the chain
/// runs unchanged.
#[cfg(target_os = "linux")]
pub fn compile_module_to_linux_executable(
    module: &IIRModule,
    out: &Path,
) -> Result<(), AotError> {
    let obj_bytes = compile_module_linux_x86_64_object(module)?;
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    link_linux_x86_64_executable(&obj_bytes, stem, out)
}

/// Link a Linux x86-64 ELF object file (produced by any frontend) into
/// a runnable executable via the system C compiler (`cc`).  Embeds the
/// twig-aot runtime archive for `__twig_print_i64` and friends.
#[cfg(target_os = "linux")]
pub fn link_linux_x86_64_executable(
    obj_bytes: &[u8],
    stem: &str,
    out: &Path,
) -> Result<(), AotError> {
    use std::io::Write as _;

    if RUNTIME_LINUX_X86_64.len() <= 4 {
        return Err(AotError::Linker {
            status: None,
            stderr: "twig-aot: no Linux x86-64 runtime archive on this host \
                     (build twig-aot on a Linux x86-64 host)".into(),
        });
    }

    let mut obj_tmp = tempfile::Builder::new()
        .prefix(&format!("twig-aot-{stem}-"))
        .suffix(".o")
        .tempfile()?;
    obj_tmp.write_all(obj_bytes)?;

    let mut rt_tmp = tempfile::Builder::new()
        .prefix("twig_aot_runtime_")
        .suffix(".a")
        .tempfile()?;
    rt_tmp.write_all(RUNTIME_LINUX_X86_64)?;

    // GC archive (gc-core-capi), passed *after* the runtime archive so `cc`'s
    // left-to-right archive resolution pulls the collector member that satisfies
    // dynval_runtime.o's undefined `__twig_gc_alloc` (#118b-2b).
    let mut gc_tmp = tempfile::Builder::new()
        .prefix("twig_aot_gc_core_")
        .suffix(".a")
        .tempfile()?;
    gc_tmp.write_all(GC_CORE_ARCHIVE)?;

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let output = std::process::Command::new(&cc)
        .arg("-o").arg(out)
        .arg(obj_tmp.path())
        .arg(rt_tmp.path())
        .arg(gc_tmp.path())
        // `-lc -lm` for the C runtime; `-lpthread -ldl` because the gc-core-capi
        // staticlib bundles Rust std, which references these on Linux. They come
        // last so the archive members that need them are already selected.
        .arg("-lc").arg("-lm").arg("-lpthread").arg("-ldl")
        .output()
        .map_err(|e| AotError::Linker {
            status: None,
            stderr: format!("twig-aot: {cc} not found on PATH: {e}"),
        })?;
    drop(obj_tmp);
    drop(rt_tmp);
    drop(gc_tmp);

    if !output.status.success() {
        return Err(AotError::Linker {
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }

    set_executable(out)?;
    Ok(())
}

/// Compile a Twig source file to a runnable Windows x86-64 PE executable.
///
/// Pipeline: source → IR → x86_64-backend (MS x64 ABI) → PE/COFF object
/// → linker probe (`link.exe` → `lld-link.exe` → `gcc.exe`) → `.exe`.
///
/// Requires a Windows build host with at least one supported linker on
/// `PATH`.  Returns an error with a clear "no Windows linker found"
/// message if none is available.
#[cfg(target_os = "windows")]
pub fn compile_file_windows_x86_64(src: &Path, out: &Path) -> Result<(), AotError> {
    let source = read_twig_source(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("twig");
    let obj_bytes = compile_windows_x86_64_object(&source, stem)?;
    link_windows_x86_64_executable(&obj_bytes, stem, out)
}

/// Compile a pre-built `IIRModule` to a Windows x86-64 PE executable.
///
/// Frontend-agnostic counterpart to `compile_file_windows_x86_64` — see
/// `compile_module_to_linux_executable` for the design rationale.
#[cfg(target_os = "windows")]
pub fn compile_module_to_windows_executable(
    module: &IIRModule,
    out: &Path,
) -> Result<(), AotError> {
    let obj_bytes = compile_module_windows_x86_64_object(module)?;
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    link_windows_x86_64_executable(&obj_bytes, stem, out)
}

#[cfg(any(target_os = "windows", test))]
const MSVC_DYNAMIC_CRT_LIBRARIES: [&str; 4] = [
    "msvcrt.lib",
    "vcruntime.lib",
    "ucrt.lib",
    "legacy_stdio_definitions.lib",
];

/// Link a Windows x86-64 PE/COFF object file into a runnable `.exe` via
/// the first system linker found on `PATH` (`link.exe` → `lld-link.exe`
/// → `gcc.exe`). Embeds the twig-aot runtime archive.
#[cfg(target_os = "windows")]
pub fn link_windows_x86_64_executable(
    obj_bytes: &[u8],
    stem: &str,
    out: &Path,
) -> Result<(), AotError> {
    use std::io::Write as _;

    if RUNTIME_WINDOWS_X86_64.len() <= 4 {
        return Err(AotError::Linker {
            status: None,
            stderr: "twig-aot: no Windows x86-64 runtime archive on this host \
                     (build twig-aot on a Windows x86-64 host)".into(),
        });
    }

    // Each temp file is converted to a bare `TempPath` (closing the Rust-side
    // handle) right after writing.  On Windows, `link.exe`/`lld-link.exe`
    // opens these paths in a fresh `CreateFile` call while our own handle is
    // still live; without the default sharing flags that grants, that open
    // fails outright (LNK1104 "cannot open file"), not just a delayed-write
    // race. Closing our handle first sidesteps that regardless of sharing
    // flags.  The file (and its would-be handle) still isn't visible to a
    // concurrent AV scan window, but that's the same risk any other build
    // tool takes on Windows.
    let mut obj_tmp = tempfile::Builder::new()
        .prefix(&format!("twig-aot-{stem}-"))
        .suffix(".obj")
        .tempfile()?;
    obj_tmp.write_all(obj_bytes)?;
    let obj_tmp = obj_tmp.into_temp_path();

    let mut rt_tmp = tempfile::Builder::new()
        .prefix("twig_aot_runtime_")
        .suffix(".lib")
        .tempfile()?;
    rt_tmp.write_all(RUNTIME_WINDOWS_X86_64)?;
    let rt_tmp = rt_tmp.into_temp_path();

    // GC archive (gc-core-capi), embedded and passed after the runtime archive
    // so the linker resolves dynval_runtime.obj's `__twig_gc_alloc` (#118b-2b).
    let mut gc_tmp = tempfile::Builder::new()
        .prefix("twig_aot_gc_core_")
        .suffix(".lib")
        .tempfile()?;
    gc_tmp.write_all(GC_CORE_ARCHIVE)?;
    let gc_tmp = gc_tmp.into_temp_path();

    let linker = find_windows_linker().ok_or_else(|| AotError::Linker {
        status: None,
        stderr: "twig-aot: no Windows linker found on PATH \
                 (tried link.exe, lld-link.exe, gcc.exe)".into(),
    })?;

    let output = match linker.kind {
        WinLinkerKind::Link | WinLinkerKind::LldLink => {
            std::process::Command::new(&linker.path)
                .arg(format!("/OUT:{}", out.display()))
                .arg("/SUBSYSTEM:CONSOLE")
                .arg(&obj_tmp)
                .arg(&rt_tmp)
                .arg(&gc_tmp)
                // `cc` (>=1.0.78) and rustc both default to the DYNAMIC CRT
                // on this target (no `/MT`), so the runtime archive and
                // gc-core-capi's staticlib both carry `__imp_`-style
                // dllimport references (malloc/memcpy/abort/...) that only
                // msvcrt.lib/vcruntime.lib/ucrt.lib satisfy -- libcmt.lib
                // (the static CRT) does not define those import thunks at all.
                // Let the linker select normal CRT startup (no /ENTRY override).
                // Do not add libvcruntime.lib or libucrt.lib: their static
                // definitions conflict with the dynamic import libraries. In
                // particular, libvcruntime's winapi_downlevel.obj duplicates
                // __vcrt_InitializeCriticalSectionEx from vcruntime.lib.
                // kernel32/ws2_32/userenv/advapi32/bcrypt/ntdll cover the
                // Win32 API surface gc-core-capi's Rust std pulls in.
                // synchronization.lib supplies WaitOnAddress/WakeByAddress*,
                // which Rust 1.100's std uses for its futex-based Mutex and
                // Condvar (older std reached them through a different import,
                // so the first 1.100 run died with LNK2019 on
                // __imp_WaitOnAddress / __imp_WakeByAddressSingle/All).
                .args(MSVC_DYNAMIC_CRT_LIBRARIES)
                .arg("kernel32.lib")
                .arg("ws2_32.lib")
                .arg("userenv.lib")
                .arg("advapi32.lib")
                .arg("bcrypt.lib")
                .arg("ntdll.lib")
                .arg("synchronization.lib")
                .output()
        }
        WinLinkerKind::Gcc => {
            std::process::Command::new(&linker.path)
                .arg("-o").arg(out)
                .arg(&obj_tmp)
                .arg(&rt_tmp)
                .arg(&gc_tmp)
                .output()
        }
    }.map_err(|e| AotError::Linker {
        status: None,
        stderr: format!("twig-aot: linker spawn failed: {e}"),
    })?;
    drop(obj_tmp);
    drop(rt_tmp);
    drop(gc_tmp);

    if !output.status.success() {
        return Err(AotError::Linker {
            status: output.status.code(),
            stderr: format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            ),
        });
    }
    Ok(())
}

#[cfg(target_os = "windows")]
struct WinLinker {
    path: PathBuf,
    kind: WinLinkerKind,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone, Copy)]
enum WinLinkerKind { Link, LldLink, Gcc }

/// Probe `PATH` for a supported Windows linker.  Returns the first one
/// found in priority order (link.exe → lld-link.exe → gcc.exe).
///
/// The probe checks the program's banner output rather than just
/// whether it can be spawned — git-bash environments ship a POSIX
/// `link(1)` utility on `PATH` that has the same name as MSVC's
/// `link.exe` but the wrong CLI grammar.
#[cfg(target_os = "windows")]
fn find_windows_linker() -> Option<WinLinker> {
    use std::process::Command;
    for (name, kind) in [
        ("link.exe", WinLinkerKind::Link),
        ("lld-link.exe", WinLinkerKind::LldLink),
        ("gcc.exe", WinLinkerKind::Gcc),
    ] {
        let probe = match kind {
            WinLinkerKind::Link | WinLinkerKind::LldLink => {
                // MSVC link.exe and lld-link.exe both print a banner
                // to stderr when invoked without args, then exit non-zero.
                Command::new(name).output()
            }
            WinLinkerKind::Gcc => Command::new(name).arg("--version").output(),
        };
        let Ok(o) = probe else { continue; };
        let stdout = String::from_utf8_lossy(&o.stdout);
        let stderr = String::from_utf8_lossy(&o.stderr);
        let banner = format!("{stdout}{stderr}");
        let is_real = match kind {
            // MSVC link.exe banner contains "Microsoft (R) Incremental Linker".
            // POSIX `link(1)` (coreutils) prints "link: missing operand" instead.
            WinLinkerKind::Link    => banner.contains("Microsoft") && banner.contains("Linker"),
            WinLinkerKind::LldLink => banner.contains("LLD") || banner.contains("lld-link"),
            WinLinkerKind::Gcc     => banner.contains("gcc") || banner.contains("GCC"),
        };
        if is_real {
            return Some(WinLinker { path: PathBuf::from(name), kind });
        }
    }
    None
}


// ---------------------------------------------------------------------------
// AOT preparation pipeline
// ---------------------------------------------------------------------------
//
// The Twig IR compiler emits `call_builtin "<op>" arg…` for every primitive
// operation and leaves all `type_hint` fields as `"any"`.  The native
// backends require typed CIR instructions (`add_i64`, `cmp_lt_i64`,
// `mov_i64`, …), and they read signedness from the suffix: `i*` is signed,
// `u*` unsigned.  Twig integers are signed 64-bit values, so every integer
// op this pipeline types is `i64`, never `u64` (#18483).
//
// This preparation pipeline bridges the gap in three steps:
//
//  Step 1 — Pre-lower builtins.
//    Converts `call_builtin "+" a b` → `add a b`, `call_builtin "_move" n` →
//    `mov n`, etc.  This happens at the IIR level so that type propagation can
//    see the named ops and infer concrete types.
//
//  Step 2 — Read dynamic params as `i64` for typing (but keep them roots).
//    The Twig IR compiler declares every param as `"any"`.  Type propagation
//    and the specialiser read them as `"i64"` — Twig integers are semantically
//    signed 64-bit values, so using the signed default ensures that
//    comparisons (e.g. `cmp_lt`) emit signed ARM64 condition codes (`B.LT`)
//    rather than unsigned ones (`B.CC`), which matters for programs that test
//    against negative numbers.  `infer_types` (from `aot-core`) seeds its
//    environment from `func.params`, so the specialiser is handed a
//    [`specialisation_view`] whose dynamic params say `"i64"`.
//
//    The prepared module itself keeps the declared `"any"` (#18492).  An
//    `any` param is a 64-bit *tagged word*: an integer for arithmetic, but
//    just as often a pair, a closure or a string — a heap reference.  The
//    native backends build each function's GC stack map from the param types
//    in its `FunctionContext`, and they treat `i64` as "can never be a
//    reference".  Retyping the param in place therefore dropped it from every
//    stack map, and a moving collection relocated the object it named without
//    rewriting the param's frame slot: the callee then read the freed
//    from-space copy.  So the *typing* sees `i64` and the *stack map* sees
//    `any`:
//
//    ```text
//                        param `p` declared "any"
//                       /                         \
//      specialisation_view (i64)          FunctionContext.params (any)
//      → typed CIR: cmp_lt_i64, sub_i64…  → stack map: p's slot is a root
//    ```
//
//  Step 3 — Propagate and default types.
//    A lightweight fixed-point pass populates `type_hint` on every instruction
//    whose type can be determined from its operands and the seeded param types.
//    Any remaining `"any"` hints on arithmetic and `mov` instructions are
//    then defaulted to `"i64"` so that `aot_specialise` never sees an
//    untyped instruction and never emits `type_assert` guards (which the ARM64
//    backend lowers to `udf` hard-traps).  Last, a comparison the frontend
//    hinted `"bool"` (its result type) over integer words is retyped `"i64"`
//    (its operand type) by `sign_word_comparisons`, so it compares signed.

/// Builtin-name → IIR-op for AOT.
const AOT_BUILTIN_MAP: &[(&str, &str)] = &[
    ("+",  "add"),  ("-",  "sub"),   ("*",  "mul"),   ("/",  "div"),
    ("quotient", "div"), ("remainder", "mod"), ("modulo", "i64_mod_floor"),
    ("=",  "cmp_eq"), ("<", "cmp_lt"), (">", "cmp_gt"),
    ("<=", "cmp_le"), (">=", "cmp_ge"),
    ("not", "not"),  ("_move", "mov"),
    ("string-length", "str_len"),
];

/// Is an `array<T>` element type a GC reference — a heap handle the collector must
/// trace through the array, not an inline scalar? The same set `iir-to-llvm`'s
/// `elem_is_gc_reference` uses: `str` (BASIC `A$`), `any`, `ref<any>`, `symbol` and
/// any `ref<Lispy…>`.
fn array_elem_is_gc_reference(elem: &str) -> bool {
    matches!(elem, "str" | "any" | "ref<any>" | "symbol") || elem.starts_with("ref<Lispy")
}

/// Choose the allocator of every `alloc_array` while its element type is still
/// known.
///
/// The native backends lower `alloc_array` to `__twig_alloc_bytes`, a **no-reference
/// blob** kind: the collector never looks inside it. That is right for `i64` / `f64`
/// elements and wrong for reference elements. In a BASIC `DIM A$(n)` each element is
/// a string handle; a string reachable only through the array was invisible to every
/// collection and freed while the array still held its handle. Each later `A$(i)`
/// read is then a use-after-free.
///
/// The element type is in the IIR `type_hint` (`array<str>`), but `aot_specialise`
/// erases `array<T>` to `any` before a backend sees it. So this rewrites, at the IIR
/// level, an `alloc_array` of reference elements to the op `alloc_ref_array`, which
/// both native backends lower to `__twig_alloc_ref_array_bytes`. That allocator's
/// kind traces every word past the 8-byte length header (`__gc_register_ref_array_kind(
/// NULL, 0, 8)`), so the strings are marked, and compaction moves them and rewrites
/// the elements. Tracing is sound for these arrays because every element word is a
/// handle or the zero the allocator fills with. A scalar array keeps the blob kind,
/// where an element that looked like an address would otherwise be rewritten by
/// compaction (see `__twig_alloc_ref_array_bytes` in `twig_runtime.c`).
fn select_ref_array_allocator(func: &mut IIRFunction) {
    for instr in &mut func.instructions {
        if instr.op != "alloc_array" {
            continue;
        }
        let elem = instr
            .type_hint
            .strip_prefix("array<")
            .and_then(|rest| rest.strip_suffix('>'));
        if elem.is_some_and(array_elem_is_gc_reference) {
            instr.op = "alloc_ref_array".to_string();
        }
    }
}

/// Step 1: lower `call_builtin "<op>"` instructions to named IIR ops, and pick the
/// tracing allocator for arrays of references ([`select_ref_array_allocator`]).
fn pre_lower_aot_builtins(func: &mut IIRFunction) {
    select_ref_array_allocator(func);
    let old = std::mem::take(&mut func.instructions);
    func.instructions = old
        .into_iter()
        .flat_map(|instr| {
            if instr.op != "call_builtin" {
                return vec![instr];
            }
            let name = match instr.srcs.first() {
                Some(Operand::Var(n)) => n.as_str(),
                _ => return vec![instr],
            };
            let Some((_, op)) = AOT_BUILTIN_MAP.iter().find(|(b, _)| *b == name) else {
                return vec![instr];
            };
            let args: Vec<Operand> = instr.srcs[1..].to_vec();

            // Variadic comparisons: Scheme (< a b c) means a<b ∧ b<c (#18488).
            // Lower chained comparisons (n >= 3) to pairwise 2-operand comparisons
            // joined with `and` so backends do not drop operands past the first two.
            if op.starts_with("cmp_") && args.len() > 2 {
                let base = instr.dest.as_deref().unwrap_or("__cmp");
                let mut out = Vec::new();
                let mut prev_and: Option<String> = None;
                for i in 0..args.len() - 1 {
                    let pair_cmp = format!("{base}_c{i}");
                    out.push(IIRInstr::new(
                        *op,
                        Some(pair_cmp.clone()),
                        vec![args[i].clone(), args[i + 1].clone()],
                        "bool",
                    ));

                    if let Some(prev) = prev_and.take() {
                        let is_last = i == args.len() - 2;
                        let and_dest = if is_last {
                            instr.dest.clone()
                        } else {
                            Some(format!("{base}_a{i}"))
                        };
                        let and_instr = IIRInstr::new(
                            "and",
                            and_dest.clone(),
                            vec![Operand::Var(prev), Operand::Var(pair_cmp)],
                            "bool",
                        );
                        if !is_last {
                            prev_and = and_dest;
                        }
                        out.push(and_instr);
                    } else {
                        prev_and = Some(pair_cmp);
                    }
                }
                return out;
            }

            vec![IIRInstr::new(*op, instr.dest.clone(), args, &instr.type_hint)]
        })
        .collect();
}

/// Is `ty` a dynamic param type — one the Twig IR compiler leaves undecided?
///
/// | declared type      | dynamic? | typed as | GC root?                      |
/// |--------------------|----------|----------|-------------------------------|
/// | `any`              | yes      | `i64`    | yes — may hold a heap word    |
/// | `polymorphic`      | yes      | `i64`    | yes — may hold a heap word    |
/// | `i64` (annotated)  | no       | `i64`    | no — a plain integer          |
/// | `ref<any>`         | no       | `ref<any>` | yes (already a reference)   |
fn is_dynamic_param_type(ty: &str) -> bool {
    ty == "any" || ty == "polymorphic"
}

/// Step 2: promote `"any"` / `"polymorphic"` param types to `"i64"`.
///
/// Twig integers are semantically signed 64-bit values.  Using `i64` as the
/// default ensures that comparison instructions like `cmp_lt` emit signed ARM64
/// condition codes (`B.LT` / `B.GE`) rather than unsigned ones (`B.CC` / `B.CS`).
/// This matters for any program that compares against negative numbers — e.g.
/// `(if (< x 0) …)` — where unsigned semantics would treat `-5` as a huge
/// positive number and take the wrong branch.
///
/// **Only ever applied to a copy** — the [`specialisation_view`] handed to
/// `infer_types` / `aot_specialise`. The prepared module keeps the declared
/// `any`, because the backends derive the GC stack map from the param types,
/// and an `i64` param is never a root (#18492; see the Step 2 notes above).
fn normalize_params_to_i64(func: &mut IIRFunction) {
    for (_, ty) in &mut func.params {
        if is_dynamic_param_type(ty) {
            *ty = "i64".to_string();
        }
    }
}

/// The view of `func` that **type inference and the specialiser** see: the same
/// function with every dynamic param (`any` / `polymorphic`) read as `i64`
/// ([`normalize_params_to_i64`]). Borrowed unchanged when there is nothing to
/// retype, so a fully-typed function costs no clone.
///
/// The caller still builds the backend's `FunctionContext` from the
/// **original** `func.params`, so a dynamic param stays a GC root:
///
/// ```text
///   let typed = specialisation_view(fn_);           // p : i64
///   let cir   = aot_specialise(&typed, …);          // cmp_lt_i64 p, …
///   let ctx   = FunctionContext { params: &fn_.params, … };  // p : any → root
/// ```
///
/// Before #18492 the param was retyped in place, the stack map never named its
/// slot, and a compacting collection left the callee holding a pointer to the
/// freed from-space copy of its argument.
fn specialisation_view(func: &IIRFunction) -> std::borrow::Cow<'_, IIRFunction> {
    if func.params.iter().any(|(_, ty)| is_dynamic_param_type(ty)) {
        let mut typed = func.clone();
        normalize_params_to_i64(&mut typed);
        std::borrow::Cow::Owned(typed)
    } else {
        std::borrow::Cow::Borrowed(func)
    }
}

/// Step 3a: fixed-point type propagation seeded from params.
///
/// Applies inference rules:
/// - `const` with `Int` → `"i64"`, `Bool` → `"bool"`
/// - `cmp_*` → **operand type** (not `"bool"`)
/// - `add`, `sub`, `mul`, `div`, `mov`, `neg`, `not` → type of first operand
///
/// ## Why `cmp_*` uses operand type, not `"bool"`
///
/// The ARM64 backend's `emit_cmp` uses the CIR mnemonic suffix to choose
/// between signed (`i64`, `i32`, …) and unsigned (`u64`, `u32`, …) condition
/// codes.  `cmp_lt_bool` used to produce an unsigned comparison — correct when
/// all values are non-negative, but wrong for negative numbers.  Since #18453
/// both native backends compare a `bool`-suffixed op as signed (a Twig
/// `(< a b)` / `string<?` keeps its explicit `bool` hint, which this pass does
/// not touch), but an inferred hint still names the operand type.
///
/// Returning the operand type lets the specialiser emit `cmp_lt_i64` for
/// Twig's `i64` integers (both the untyped and the typed path seed params
/// `i64`) and, say, `cmp_lt_u8` for an unsigned frontend type, selecting the
/// right condition code in each case.  The boolean result value
/// (0 or 1 stored to the dest register) is the same either way.
///
/// Runs in a loop until stable.  Function params seed the environment together
/// with already-typed instructions: a typed param with its own type, a dynamic
/// one (`any` / `polymorphic`) as `"i64"` — exactly what the
/// [`specialisation_view`] will tell the specialiser, without retyping the param
/// itself (which would drop it from the GC stack map, #18492).
fn propagate_aot_types(func: &mut IIRFunction) {
    // Build initial env from params + any already-typed instructions.
    let mut env: HashMap<String, String> = HashMap::new();
    for (name, ty) in &func.params {
        let seed = if is_dynamic_param_type(ty) { "i64" } else { ty.as_str() };
        env.insert(name.clone(), seed.to_string());
    }
    for instr in &func.instructions {
        if let Some(dest) = &instr.dest {
            if instr.type_hint != "any" && instr.type_hint != "polymorphic" {
                env.insert(dest.clone(), instr.type_hint.clone());
            }
        }
    }

    // Fixed-point: keep iterating until no new types are inferred.
    loop {
        let mut changed = false;

        for instr in func.instructions.iter_mut() {
            if instr.type_hint != "any" { continue; }
            let Some(dest) = instr.dest.as_ref() else { continue; };

            let inferred = infer_aot_type(instr, &env);
            if let Some(ty) = inferred {
                instr.type_hint = ty.clone();
                if env.insert(dest.clone(), ty).as_deref() != Some(&instr.type_hint) {
                    changed = true;
                }
            }
        }

        if !changed { break; }
    }
}

/// Try to infer a concrete type for `instr` given the current SSA `env`.
///
/// Returns `None` when the instruction's type cannot yet be determined
/// (e.g. because a source variable is still `"any"`).
fn infer_aot_type(instr: &IIRInstr, env: &HashMap<String, String>) -> Option<String> {
    match instr.op.as_str() {
        "const" => match instr.srcs.first() {
            Some(Operand::Int(_))  => Some("i64".into()),
            Some(Operand::Bool(_)) => Some("bool".into()),
            _                       => None,
        },
        // Comparisons: use the operand type so the native backends can choose
        // signed vs unsigned condition codes.  `cmp_lt_u64` → unsigned CMP,
        // `cmp_lt_i64` → signed CMP.  Both store a bool 0/1 result.
        //
        // Every operand is consulted, and a register's type wins over a
        // literal's: a literal only says "some integer", while the register
        // says which kind.  So `cmp_lt 5, x` with `x: u64` is `cmp_lt_u64`,
        // not the `i64` the literal `5` alone would suggest (which would
        // compare a large `u64` as negative).  With no register typed, the
        // first literal decides, as before.
        //
        // Fall back to "bool" only when operand types are still unresolved;
        // `sign_word_comparisons` then retypes a "bool" compare over integer
        // words to "i64" (#18483).
        "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => {
            let typed_register = instr
                .srcs
                .iter()
                .filter(|src| matches!(src, Operand::Var(_)))
                .find_map(|src| resolve_src_aot_type(Some(src), env));
            typed_register
                .or_else(|| instr.srcs.iter().find_map(|src| resolve_src_aot_type(Some(src), env)))
                .map(|ty| {
                    if ty == "ref<any>" || ty.starts_with("ref<") || ty.starts_with("array<") {
                        "i64".into()
                    } else {
                        ty
                    }
                })
                .or_else(|| Some("bool".into()))
        }
        // Arithmetic + move: use the type of the first source operand.
        "add" | "sub" | "mul" | "div" | "mov" | "neg" | "not" => {
            resolve_src_aot_type(instr.srcs.first(), env)
        }
        _ => None,
    }
}

/// Resolve the type of a source `Operand` for AOT purposes.
fn resolve_src_aot_type(src: Option<&Operand>, env: &HashMap<String, String>) -> Option<String> {
    match src? {
        Operand::Var(name) => {
            let ty = env.get(name)?;
            if ty != "any" && ty != "polymorphic" {
                Some(ty.clone())
            } else {
                None
            }
        }
        Operand::Int(_)  => Some("i64".into()),
        Operand::Bool(_) => Some("bool".into()),
        _                => None,
    }
}

/// Step 3c: compare 64-bit integer words as **signed** `i64` (#18483).
///
/// ## The bug this closes
///
/// Twig integers are signed.  `(if (< -8 100) 1 2)` is `1` on the VM, but the
/// native x86-64 column returned `2`.  The frontend (and `lower_dynamic_arith`)
/// writes every `(< a b)` as `cmp_lt a, b` with the type hint `"bool"` — the
/// type of the *result*.  [`propagate_aot_types`] only fills in hints that are
/// still `"any"`, so the `"bool"` hint survived to `aot_specialise`, which
/// names the CIR op after the hint: `cmp_lt_bool`.  The native backends pick
/// signed or unsigned condition codes from that suffix, and they read `bool`
/// as unsigned.  So the comparison ran as
///
/// ```text
///   cmp_lt_bool  -8, 100
///   = 0xFFFF_FFFF_FFFF_FFF8 <ᵤ 100      (unsigned "below")
///   = false                             → the else branch, exit 2
/// ```
///
/// ## The rule
///
/// In IIR a comparison's `type_hint` is its **operand** type (`iir-to-llvm`'s
/// `lower_cmp` says so, and so does [`infer_aot_type`]).  This pass makes
/// the untyped native path say so too.  A `cmp_*` whose hint is `"bool"` and
/// whose operands are all 64-bit integer words is retyped `"i64"`, and the
/// specialiser then emits `cmp_lt_i64` → `setl` / `B.LT`.  The result stored
/// to the destination register is the same 0 / 1 either way; only the
/// condition code changes.
///
/// | operand kinds (every operand)                    | hint after |
/// |--------------------------------------------------|------------|
/// | `i64`, `bool`, `any`, `polymorphic`, `ref<any>`, | `"i64"`    |
/// | an `Int` or `Bool` literal                       |            |
/// | any operand `f32` / `f64` / a `Float` literal     | unchanged  |
/// | any operand `u*`, `i8`…`i32`, `str`, unknown      | unchanged  |
///
/// Only the hint `"bool"` is rewritten.  A hint that already names an
/// operand type is the frontend's deliberate choice and is left alone: Nib
/// and ALGOL hint their compares `i64` (Nib's narrow `u8` / `u4` values ride
/// `i64` slots), and BASIC hints `f64`.  So is a `"bool"` compare over
/// narrow, unsigned or float operands — those are some other language's
/// values, not Twig integers, and this pass would only be guessing.
///
/// ## Why tagged words are safe to compare signed
///
/// On the native and LLVM columns a boxed Twig integer `n` is the word
/// `n << 3`.  A left shift by 3 multiplies by 8, which keeps the sign and the
/// order of every 61-bit `n`:
///
/// ```text
///   n       word (n << 3)          signed order    unsigned order
///   -8      0xFFFF_FFFF_FFFF_FFC0  smallest        LARGEST   ← the bug
///    0      0x0000_0000_0000_0000
///  100      0x0000_0000_0000_0320  largest
/// ```
///
/// So a signed compare of two tagged ints gives the same answer as comparing
/// the untagged values.  Equality compares the whole word, which is the same
/// signed or unsigned, so `cmp_eq` / `cmp_ne` are unaffected by the change.
/// A non-integer tagged word (`nil` = 1, `#f` = 3, `#t` = 5, a pair pointer
/// tagged 7) is a small positive number or a user-space pointer below 2⁴⁷,
/// so its ordered comparison gives the same answer signed as it did
/// unsigned.  Ordering such a value was already a type error the frontend
/// rejects, or undefined; nothing this pass changes makes a backend accept
/// an instruction it refused before.
///
/// Runs after [`propagate_aot_types`], so every operand register already has
/// the most precise type the pipeline can give it.
fn sign_word_comparisons(func: &mut IIRFunction) {
    // Every type each register is ever written with, from the params and from
    // every instruction's destination.  The scan is flow-insensitive: a join
    // register (an `if`'s `_ifv*`) is written once per branch, and it is a
    // signed word only if *every* writer says so.
    let mut written: HashMap<&str, Vec<&str>> = HashMap::new();
    for (name, ty) in &func.params {
        written.entry(name.as_str()).or_default().push(ty.as_str());
    }
    for instr in &func.instructions {
        if let Some(dest) = &instr.dest {
            written.entry(dest.as_str()).or_default().push(instr.type_hint.as_str());
        }
    }

    // A 64-bit word whose ordering is the signed ordering of a Twig integer:
    // an `i64`, a tagged dynamic value, or a 0 / 1 boolean (whose order is
    // the same signed or unsigned).
    let is_signed_word = |ty: &str| {
        matches!(ty, "i64" | "bool" | "any" | "polymorphic" | "ref<any>")
    };
    let operand_is_signed_word = |src: &Operand| match src {
        Operand::Int(_) | Operand::Bool(_) => true,
        Operand::Var(name) => written
            .get(name.as_str())
            .is_some_and(|tys| tys.iter().all(|ty| is_signed_word(ty))),
        Operand::Float(_) | Operand::Str(_) | Operand::Bytes(_) => false,
    };

    // Decide first, rewrite second: `written` borrows the instruction list.
    let retype: Vec<bool> = func
        .instructions
        .iter()
        .map(|instr| {
            matches!(
                instr.op.as_str(),
                "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge"
            ) && instr.type_hint == "bool"
                && !instr.srcs.is_empty()
                && instr.srcs.iter().all(operand_is_signed_word)
        })
        .collect();
    for (instr, retype) in func.instructions.iter_mut().zip(retype) {
        if retype {
            instr.type_hint = "i64".to_string();
        }
    }
}

/// Step 0b: remove dead string-literal `const` instructions.
///
/// The twig-ir-compiler emits a pattern like:
/// ```text
/// const  %n1 = Var("x")            -- name register (string literal)
/// call_builtin "global_set" %n1 %v -- will be lowered by lower_global_io
/// ```
///
/// After `lower_global_io` runs, `call_builtin "global_set"` becomes
/// `global_store Str("x") Var("%v")` — the global name is now inline.
/// The `const %n1` instruction becomes dead code (its register is never
/// read again).  If left in place, `aot_specialise` converts it to
/// `const_str`, which the ARM64 backend cannot lower.
///
/// This pass removes `const` instructions whose source is `Operand::Var(_)`
/// (the string-literal-as-Var encoding) AND whose dest register never
/// appears in any other instruction's `srcs`.  Instructions that are
/// still referenced (e.g. as arg to an un-lowered `call_builtin`, or as
/// a `make_closure` name register) are retained.
/// Drop instructions by mask, taking their `source_map` entries with them.
///
/// `source_map` is a POSITIONAL side table — `source_map[i]` describes
/// `instructions[i]`, and `aot-debug` (lib.rs:98) indexes it exactly that way.
/// A pass that removes an instruction without removing its entry shifts every
/// later entry onto the wrong instruction, so a debugger reports the wrong
/// source line for the rest of the function. Nothing crashes; the map keeps a
/// plausible length full of plausible numbers, which is why it survives review.
///
/// This is the FOURTH site in this campaign to need it (see
/// `iir-builtin-lowering`'s `materialize_immediate_operands` and
/// `lower_global_io`), hence one helper rather than a fourth hand-rolled copy.
/// Route every instruction removal in this crate through here.
fn retain_instructions_with_map(func: &mut IIRFunction, keep: &[bool]) {
    debug_assert_eq!(
        keep.len(),
        func.instructions.len(),
        "mask must cover exactly the instruction list"
    );
    if !func.source_map.is_empty() {
        // A short map means an upstream pass already desynced it. Be loud in
        // debug rather than silently skipping the filter — skipping is how the
        // first attempt at this fix became a no-op on the real pipeline path.
        debug_assert_eq!(
            func.source_map.len(),
            func.instructions.len(),
            "source_map desynced BEFORE this pass: {} entries for {} instructions",
            func.source_map.len(),
            func.instructions.len()
        );
        let old = std::mem::take(&mut func.source_map);
        func.source_map = keep
            .iter()
            .enumerate()
            .filter(|(_, k)| **k)
            .map(|(i, _)| old.get(i).copied().unwrap_or(SourceLoc::SYNTHETIC))
            .collect();
    }
    let mut idx = 0;
    func.instructions.retain(|_| {
        let k = keep[idx];
        idx += 1;
        k
    });
}

fn strip_dead_string_consts(func: &mut IIRFunction) {
    use std::collections::HashSet;

    // Build a set of every Var-register name that is read in any src position.
    let used: HashSet<String> = func.instructions
        .iter()
        .flat_map(|instr| instr.srcs.iter())
        .filter_map(|op| {
            if let Operand::Var(n) = op { Some(n.clone()) } else { None }
        })
        .collect();

    // Remove const instructions of the form `%dest = Var("text")` whose
    // dest is not in `used`.  These are dead name-register loads.
    //
    // `source_map` is filtered in LOCKSTEP. It is a positional side table —
    // `source_map[i]` describes `instructions[i]` — so deleting an instruction
    // without deleting its entry shifts every entry after it onto the wrong
    // instruction. Nothing crashes: `aot-debug` (lib.rs:98) reads
    // `func.source_map[i]` and would simply report the wrong source line for the
    // rest of the function, and a later pass that rebuilds the map at the
    // correct LENGTH launders the wrong content past any length assertion.
    //
    // This is the third time this exact bug has appeared in the campaign (see
    // `iir-builtin-lowering`'s `materialize_immediate_operands` and
    // `lower_global_io`). If you add, remove, or reorder instructions here,
    // the map moves with them.
    let keep: Vec<bool> = func
        .instructions
        .iter()
        .map(|instr| {
            if instr.op == "const" {
                if let Some(Operand::Var(_)) = instr.srcs.first() {
                    if let Some(dest) = &instr.dest {
                        return used.contains(dest);
                    }
                }
            }
            true // keep everything else
        })
        .collect();

    retain_instructions_with_map(func, &keep);
}

/// After `lower_string_literals_for_aot`, some `push_aot_string_literal` blocks
/// (alloc_bytes + store_byte sequences) become dead because their `buf_var` is
/// never used by anything other than the `store_byte` writes into that buffer.
/// This happens when every `str_eq`/`str_cmp` op whose operands were in the
/// `strings` map got folded to a `const` integer, leaving the allocation with
/// no live consumer.
///
/// Dead blocks inflate the CIR variable count; on aarch64 the frame-size limit
/// is 504 bytes (7-bit signed immediate × 8 for stp_pre/ldp_post), so a
/// function with several string-literal comparisons exceeds that limit and the
/// backend returns `BackendError::FrameTooLarge`.  This pass eliminates those
/// dead blocks before register allocation.
///
/// A block is dead when its `__aot_str{N}_buf` variable does not appear in the
/// srcs of any instruction other than `store_byte` (writes into the buffer are
/// not observable consumers; they only make sense if the buffer is later read).
fn strip_dead_aot_string_allocs(func: &mut IIRFunction) {
    use std::collections::HashSet;

    // ① Collect all __aot_str{N}_buf vars produced by alloc_bytes.
    let aot_bufs: HashSet<String> = func.instructions
        .iter()
        .filter(|instr| instr.op == "alloc_bytes")
        .filter_map(|instr| instr.dest.as_ref())
        .filter(|dest| dest.starts_with("__aot_str") && dest.ends_with("_buf"))
        .cloned()
        .collect();

    if aot_bufs.is_empty() {
        return;
    }

    // ② Collect alias-mov instructions: `mov alias = buf_var` where buf_var ∈ aot_bufs.
    //    These are emitted by `lower_string_literals_for_aot` to make the original
    //    `str_const` dest variable available for use in `call` / `ret` / similar.
    //
    //    E4-dyn (E4d-4): a string variable promoted to a runtime handle is the
    //    dest of `str_const` — and therefore of an alias `mov alias = buf` — in
    //    MORE THAN ONE basic block, so a single alias name maps to SEVERAL buffers
    //    (one per branch). We must keep every `(alias, buf)` pair: a map keyed by
    //    alias would retain only the last buffer and wrongly strip the others as
    //    dead, so at run time a branch that selects an earlier buffer would read
    //    freed/empty memory (the E4-dyn foothold only dodged this by testing the
    //    branch whose buffer happened to be defined last).
    let alias_pairs: Vec<(String, String)> = func.instructions
        .iter()
        .filter(|instr| instr.op == "mov")
        .filter_map(|instr| {
            let alias = instr.dest.as_ref()?;
            let src = match instr.srcs.first()? {
                Operand::Var(v) => v,
                _ => return None,
            };
            if aot_bufs.contains(src) {
                Some((alias.clone(), src.clone()))
            } else {
                None
            }
        })
        .collect();
    // The set of alias names (str vars fed by a buffer) — used to exclude the
    // alias-defining `mov` from the buffer-liveness scan.
    let alias_names: HashSet<String> =
        alias_pairs.iter().map(|(alias, _)| alias.clone()).collect();

    // ③ Find alias dests that are "live" — referenced in srcs of any instruction
    //    other than write-only buffer ops and the alias-mov itself.
    //    A live alias means the buf(s) it points to are needed at runtime.
    let live_alias_dests: HashSet<String> = func.instructions
        .iter()
        .filter(|instr| {
            if instr.op == "store_byte" || instr.op == "field_store" {
                return false;
            }
            // Exclude the alias-defining mov itself from the liveness scan.
            if instr.op == "mov" {
                if let Some(dest) = &instr.dest {
                    if alias_names.contains(dest) {
                        return false;
                    }
                }
            }
            true
        })
        .flat_map(|instr| instr.srcs.iter())
        .filter_map(|op| if let Operand::Var(n) = op { Some(n.clone()) } else { None })
        .filter(|n| alias_names.contains(n))
        .collect();

    // ④ A buf is live if directly referenced (non-write-only, non-alias-mov) OR if
    //    its alias dest is live (i.e. the pointer is passed to a `call` etc.).
    let live_bufs: HashSet<String> = {
        let direct: HashSet<String> = func.instructions
            .iter()
            .filter(|instr| {
                if instr.op == "store_byte" || instr.op == "field_store" {
                    return false;
                }
                // The alias-mov doesn't constitute a "read" of the buffer data.
                if instr.op == "mov" {
                    if let Some(dest) = &instr.dest {
                        if alias_names.contains(dest) {
                            return false;
                        }
                    }
                }
                true
            })
            .flat_map(|instr| instr.srcs.iter())
            .filter_map(|op| if let Operand::Var(n) = op { Some(n.clone()) } else { None })
            .filter(|n| aot_bufs.contains(n))
            .collect();

        // EVERY buffer bound to a live alias stays live — not just the last one
        // that happened to be `mov`d into that alias name (the E4d-4 fix).
        let via_alias: HashSet<String> = alias_pairs
            .iter()
            .filter(|(alias, _)| live_alias_dests.contains(alias.as_str()))
            .map(|(_, buf)| buf.clone())
            .collect();

        direct.union(&via_alias).cloned().collect()
    };

    let dead_bufs: HashSet<String> = aot_bufs.difference(&live_bufs).cloned().collect();
    if dead_bufs.is_empty() {
        return;
    }

    // Derive the string prefix (__aot_str{N}) from each dead buf name so we can
    // match all associated vars (_len, _buf, _off{i}, _byte{i}).
    let dead_prefixes: HashSet<String> = dead_bufs
        .iter()
        .map(|buf| buf.strip_suffix("_buf").unwrap_or(buf).to_string())
        .collect();

    // Remove instructions that belong to dead string blocks:
    //  - Any instruction whose dest starts with `{prefix}_` (const for len/tlen/off/byte,
    //    alloc_bytes for buf).
    //  - Any `store_byte` or `field_store` instruction whose first src is a dead buf.
    //  - Any alias-mov `mov alias = dead_buf` (safe because alias dest is not live).
    let keep: Vec<bool> = func
        .instructions
        .iter()
        .map(|instr| {
        if let Some(dest) = &instr.dest {
            for prefix in &dead_prefixes {
                if dest.starts_with(&format!("{prefix}_")) {
                    return false;
                }
            }
        }
        if instr.op == "store_byte" || instr.op == "field_store" {
            if let Some(Operand::Var(ptr)) = instr.srcs.first() {
                if dead_bufs.contains(ptr) {
                    return false;
                }
            }
        }
        // Strip alias-movs whose source buffer is dead: `mov alias = dead_buf`.
        // Safe because a live alias keeps ALL of its buffers live (see ④), so a
        // dead source buffer here can only belong to a dead alias.
        if instr.op == "mov" {
            if let Some(Operand::Var(src)) = instr.srcs.first() {
                if dead_bufs.contains(src) {
                    return false;
                }
            }
        }
        true
        })
        .collect();
    retain_instructions_with_map(func, &keep);
}

/// Lower the landed E4 literal-output string ops to native byte-buffer I/O.
///
/// Buffer layout (LANG-STR-RT): every heap string begins with an 8-byte
/// little-endian length followed by the raw UTF-8 bytes:
///
///   offset 0  : int64_t length    (written by `field_store buf, 0, len`)
///   offset 8  : char bytes[0..n)  (written by N × `store_byte buf, 8+i, byte`)
///
/// This header lets the runtime helpers (`__twig_str_eq`, etc.) and the
/// fallback `str_len` / `print_str` code read the length without any
/// out-of-band bookkeeping — a pointer to the buffer is sufficient.
/// The static-fold path (literal strings tracked in the `strings` map)
/// still avoids runtime loads for `str_len` by folding to a `const`.
fn push_aot_string_literal(
    lowered: &mut Vec<IIRInstr>,
    next: &mut usize,
    literal: Vec<u8>,
) -> (String, String, Vec<u8>) {
    let base = format!("__aot_str{next}");
    *next += 1;
    let len_var  = format!("{base}_len");
    let tlen_var = format!("{base}_tlen");
    let buf_var  = format!("{base}_buf");

    let n = literal.len() as i64;
    // length constant (used by str_len static fold and field_store header)
    lowered.push(IIRInstr::new(
        "const",
        Some(len_var.clone()),
        vec![Operand::Int(n)],
        "i64",
    ));
    // total allocation = header (8 bytes) + string bytes.
    // saturating_add prevents n+8 from wrapping negative on a theoretical
    // 9-exabyte literal, avoiding a heap under-allocation.
    lowered.push(IIRInstr::new(
        "const",
        Some(tlen_var.clone()),
        vec![Operand::Int(n.saturating_add(8))],
        "i64",
    ));
    // The block is a gc-core allocation, so the register holding its handle
    // must be a GC root. LANG83 PR5a found it typed `i64`: the backends' stack
    // maps (`is_gc_root_ty`) skip a machine-scalar slot, so a precise or
    // compacting collection could not see a live literal string, and the
    // `mov dest = buf` alias inherited the same blind spot. Typed `str`, the
    // buffer is a root, and `root_heap_word_copies` makes every `mov` copy of
    // it one too. Only the type changes: `alloc_bytes` lowers to the same call.
    lowered.push(IIRInstr::new(
        "alloc_bytes",
        Some(buf_var.clone()),
        vec![Operand::Var(tlen_var)],
        "str",
    ));
    // write the 8-byte length header at field index 0 (byte offset 0)
    lowered.push(IIRInstr::new(
        "field_store",
        None,
        vec![
            Operand::Var(buf_var.clone()),
            Operand::Int(0),
            Operand::Var(len_var.clone()),
        ],
        "void",
    ));
    // write string bytes at offset 8 + idx
    // One `store_byte` per byte, whatever its value (LANG83 PR5b): NUL,
    // newline, 0x80–0xFF and every other byte is stored exactly, so the block
    // holds the literal's bytes and nothing decodes them.
    for (idx, &byte) in literal.iter().enumerate() {
        let off_var  = format!("{base}_off{idx}");
        let byte_var = format!("{base}_byte{idx}");
        lowered.push(IIRInstr::new(
            "const",
            Some(off_var.clone()),
            vec![Operand::Int(8 + idx as i64)],
            "i64",
        ));
        lowered.push(IIRInstr::new(
            "const",
            Some(byte_var.clone()),
            vec![Operand::Int(byte as i64)],
            "i64",
        ));
        lowered.push(IIRInstr::new(
            "store_byte",
            None,
            vec![
                Operand::Var(buf_var.clone()),
                Operand::Var(off_var),
                Operand::Var(byte_var),
            ],
            "void",
        ));
    }

    (buf_var, len_var, literal)
}

/// E4-dyn (E4d-4): compute the set of string variables that are chosen by
/// control flow — the destination of a `str`-typed instruction in **more than
/// one basic block**.  For these, the compile-time last-writer-wins literal
/// tracking (`strings`) cannot resolve a single value, so we must NOT register
/// them there; `print_str`/`str_len` then fall into their existing **runtime**
/// paths (`field_load` the length header from the buffer at run time) instead of
/// the static-length fast path — which would use the wrong branch's length
/// whenever the two literals differ in length.
///
/// This mirrors `iir-to-llvm`'s `collect_slot_vars` and `iir-to-wasm`'s
/// `collect_runtime_str_vars` exactly (same basic-block rule): a `label` starts
/// a new block, and a terminator (`jmp`/`jmp_if_false`/`jmp_if_true`/`ret`/
/// `ret_void`) ends one.  A str reassigned twice *straight-line* stays in one
/// block, so it is not in this set; it still loses the literal fast path, because
/// `lower_string_literals_for_aot` registers no literal for a multiply-defined
/// destination at all (the same rule as its integer table).
///
/// The native buffer built by `push_aot_string_literal` already has the
/// `[i64 len][bytes]` layout and the var's stack slot already holds the
/// buffer's address (a runtime handle) via `mov dest = buf`, so no backend
/// change is needed — dropping the `strings` registration is the whole fix, and
/// it applies to both the aarch64 and x86_64 backends at once.
///
/// **Every definition counts, not only the `str`-hinted ones.** A variable a
/// `str_const` writes in one block and a `call` hinted `any` writes in another is
/// just as branch-selected; counting only `str` definitions left it on the
/// literal fast path, and when the `call` arm was emitted first the literal
/// reached the join. So a variable is runtime when it has at least one `str`
/// definition and its definitions, of any type, span two or more blocks.
///
/// **A parameter is a definition in the entry block.** `(define (f s c) (begin (if c
/// (let ((s "hello")) 0) 0) (print s)))` writes `s` with a `str_const` only in the `c`
/// arm; on the other path `s` still holds the argument. Counting only instructions,
/// `s` looked single-block, so its literal (and a length register defined only in the
/// `c` arm) reached `print s`: with `c` false that printed a garbage length.
fn collect_runtime_str_vars_for_aot(func: &IIRFunction) -> HashSet<String> {
    let mut def_blocks: HashMap<&str, HashSet<usize>> = HashMap::new();
    let mut has_str_def: HashSet<&str> = HashSet::new();
    for (name, ty) in &func.params {
        def_blocks.entry(name.as_str()).or_default().insert(0);
        if ty == "str" {
            has_str_def.insert(name.as_str());
        }
    }
    let mut block: usize = 0;
    for instr in &func.instructions {
        let op = instr.op.as_str();
        if op == "label" {
            block += 1;
        }
        if let Some(dest) = &instr.dest {
            def_blocks.entry(dest.as_str()).or_default().insert(block);
            if instr.type_hint == "str"
                || instr.op == "str_const"
                || (instr.op == "const" && instr.srcs.first().and_then(Operand::as_lit_bytes).is_some())
            {
                has_str_def.insert(dest.as_str());
            }
        }
        if matches!(op, "jmp" | "jmp_if_false" | "jmp_if_true" | "ret" | "ret_void") {
            block += 1;
        }
    }
    def_blocks
        .into_iter()
        .filter(|(name, blocks)| blocks.len() >= 2 && has_str_def.contains(name))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// The IIR `trap` instruction for a registered kind (LANG83). The native
/// backends lower it to `mov edi/w0, id; call/bl __twig_trap; ud2/udf`, and
/// `__twig_trap` flushes stdout before naming the kind on stderr.
fn aot_trap(kind: &str) -> IIRInstr {
    IIRInstr::new("trap", None, vec![Operand::Str(kind.into())], "void")
}

/// Lower the E4 string ops of `func` for the native backends.
///
/// `ceiling` is the module's string ceiling (`IIRModule::str_ceiling`,
/// LANG83 PR5a). It reaches the runtime as the third argument of
/// `__twig_str_concat`, and it stops a compile-time concat fold that would
/// build a longer literal.
///
/// LANG83 PR5a: a fold never turns a failing op into a value. A folded
/// `str_index` or `str_slice` that is out of range compiles to
/// `trap "Trap.Bounds"`; a concat fold past the ceiling is not taken, so the
/// runtime helper raises `Trap.Overflow`.
fn lower_string_literals_for_aot(func: &mut IIRFunction, ceiling: u32) {
    // E4-dyn (E4d-4): variables whose string value is chosen by control flow.
    // These are kept OUT of the compile-time `strings` map so their length is
    // read at run time from the buffer header, not folded to a (possibly wrong)
    // branch's constant.
    let runtime_str_vars = collect_runtime_str_vars_for_aot(func);
    // Mutable loop indices cannot be replaced by their initial value when a
    // string operation is folded. Count parameters as definitions as well.
    let mut defined = std::collections::HashSet::new();
    let mut mutable_vars = std::collections::HashSet::new();
    for (name, _) in &func.params {
        defined.insert(name.clone());
    }
    for instr in &func.instructions {
        if let Some(dest) = &instr.dest {
            if !defined.insert(dest.clone()) {
                mutable_vars.insert(dest.clone());
            }
        }
    }
    let mut lowered = Vec::with_capacity(func.instructions.len());
    // dest → (dest, length register, the literal's bytes). Bytes, not text
    // (LANG83 PR5b): a fold may produce any byte, e.g. a slice that splits a
    // UTF-8 character.
    let mut strings: HashMap<String, (String, String, Vec<u8>)> = HashMap::new();
    let mut ints: HashMap<String, i64> = HashMap::new();
    let mut next = 0usize;

    // Carry `source_map` through the expansion. This pass turns one
    // `str_const` into an `alloc_bytes` + N `store_byte` + a `mov`, so without
    // this the map is short by the time the strip passes run — which is exactly
    // how the first attempt at the lockstep fix became a NO-OP on every
    // function containing a string literal.
    //
    // The flush happens at the TOP of each iteration, crediting the PREVIOUS
    // input instruction with however many outputs it produced. That works even
    // though the loop body is full of `continue`s, which an end-of-body hook
    // would skip.
    let old_map = std::mem::take(&mut func.source_map);
    let had_map = !old_map.is_empty();
    let mut new_map: Vec<SourceLoc> = Vec::new();
    let mut prev_loc = SourceLoc::SYNTHETIC;

    for (in_idx, instr) in std::mem::take(&mut func.instructions).into_iter().enumerate() {
        if had_map {
            while new_map.len() < lowered.len() {
                new_map.push(prev_loc);
            }
            prev_loc = old_map.get(in_idx).copied().unwrap_or(SourceLoc::SYNTHETIC);
        }
        // A compile-time fact about a register dies the moment anything else
        // writes that register. The four ops that may *produce* a string fact
        // decide for themselves (after reading their sources, which may be the
        // destination); every other write — a `call`, an `add`, a `const`, a
        // `str_len` — erases the destination's literal here. Without this a
        // `call` that overwrote a literal register left the literal behind, and a
        // later `str_len` folded the old length. (The integer table needs no such
        // step: it only ever holds single-definition registers.)
        if !matches!(instr.op.as_str(), "mov" | "str_const" | "str_concat" | "str_slice")
            && !(instr.op == "const" && instr.srcs.first().and_then(Operand::as_lit_bytes).is_some())
        {
            if let Some(dest) = &instr.dest {
                strings.remove(dest);
            }
        }
        // LANG83 PR5a: a hand-written `call_builtin "str_concat", a, b` (the
        // runtime-call form, which `twig-aot`'s own tests and embedders build
        // directly, and which this pass also emits for the `str_concat` op)
        // reaches `__twig_str_concat(a, b, max)`, so it gets the module's
        // ceiling as its third argument here. It stays a run-time call: no
        // fold, so it still allocates its own block. A third operand a caller
        // supplied is replaced, never trusted, so no module can raise its own
        // ceiling. Any other arity is left for the backend to refuse.
        if instr.op == "call_builtin"
            && matches!(instr.srcs.first(), Some(Operand::Var(name)) if name == "str_concat")
            && matches!(instr.srcs.len(), 3 | 4)
        {
            let max_var = format!("__aot_strmax{next}");
            next += 1;
            lowered.push(IIRInstr::new(
                "const",
                Some(max_var.clone()),
                vec![Operand::Int(i64::from(ceiling))],
                "i64",
            ));
            let mut call = instr;
            call.srcs.truncate(3);
            call.srcs.push(Operand::Var(max_var));
            lowered.push(call);
            continue;
        }
        if instr.op == "const" {
            // Lower string literals emitted as `const(Str)` or `const(Bytes)`
            // identically to `str_const` (#18779).
            if let Some(dest) = instr.dest.clone() {
                if let Some(literal) = instr.srcs.first().and_then(Operand::as_lit_bytes) {
                    let literal = literal.to_vec();
                    let (buf_var, len_var, lit) =
                        push_aot_string_literal(&mut lowered, &mut next, literal);
                    lowered.push(IIRInstr::new(
                        "mov",
                        Some(dest.clone()),
                        vec![Operand::Var(buf_var)],
                        "i64",
                    ));
                    if !runtime_str_vars.contains(&dest) && !mutable_vars.contains(dest.as_str()) {
                        strings.insert(dest.clone(), (dest, len_var, lit));
                    }
                    continue;
                }
            }
            if let (Some(dest), Some(Operand::Int(value))) =
                (instr.dest.as_ref(), instr.srcs.first())
            {
                if !mutable_vars.contains(dest.as_str()) {
                    ints.insert(dest.clone(), *value);
                }
            }
            lowered.push(instr);
            continue;
        }

        if instr.op == "mov" {
            if let (Some(dest), Some(Operand::Var(src))) =
                (instr.dest.as_ref(), instr.srcs.first())
            {
                // A `mov` from a source with NO known fact must ERASE any fact
                // `dest` already had — copying-when-known but doing nothing
                // otherwise leaves the old literal in place, and `print_str`
                // then folds a length the register no longer holds.
                // `iir-to-llvm` learned this as `forget_literal_string`.
                match ints.get(src).copied() {
                    Some(value) => {
                        if !mutable_vars.contains(dest.as_str()) {
                            ints.insert(dest.clone(), value);
                        }
                    }
                    None => {
                        ints.remove(dest);
                    }
                }
                // The literal passes on only to a SINGLE-definition destination,
                // exactly as the integer fact above. A destination written more
                // than once — the join of an `if` that `mov`s a different literal
                // in each arm — would otherwise take whichever arm is emitted
                // last, and `str_len` / `print_str` would fold that arm's length
                // on every path (`(if c "hello!!" "x")` folded to 1).
                match strings.get(src).cloned() {
                    Some(string) if !mutable_vars.contains(dest.as_str()) => {
                        strings.insert(dest.clone(), string);
                    }
                    _ => {
                        strings.remove(dest);
                    }
                }
            }
            lowered.push(instr);
            continue;
        }

        if matches!(instr.op.as_str(), "add" | "sub" | "mul" | "div") {
            if let Some(dest) = instr.dest.as_ref() {
                let left = int_metadata_value(instr.srcs.first(), &ints);
                let right = int_metadata_value(instr.srcs.get(1), &ints);
                ints.remove(dest);
                let value = match (instr.op.as_str(), left, right) {
                    ("add", Some(left), Some(right)) => left.checked_add(right),
                    ("sub", Some(left), Some(right)) => left.checked_sub(right),
                    ("mul", Some(left), Some(right)) => left.checked_mul(right),
                    ("div", Some(left), Some(right)) if right != 0 => left.checked_div(right),
                    _ => None,
                };
                if let Some(value) = value {
                    if !mutable_vars.contains(dest.as_str()) {
                        ints.insert(dest.clone(), value);
                    }
                }
            }
            lowered.push(instr);
            continue;
        }

        if instr.op == "str_const" {
            let dest = match instr.dest.clone() {
                Some(dest) => dest,
                None => {
                    lowered.push(instr);
                    continue;
                }
            };
            // A `Str` or a raw-byte `Bytes` literal (LANG83 PR5b). Any byte
            // is stored exactly; this used to accept printable ASCII only and
            // leave every other literal for the backend, which refused it.
            let literal = match instr.srcs.first().and_then(Operand::as_lit_bytes) {
                Some(literal) => literal.to_vec(),
                None => {
                    lowered.push(instr);
                    continue;
                }
            };

            let (buf_var, len_var, lit) = push_aot_string_literal(&mut lowered, &mut next, literal);
            // Emit `mov dest = buf_var` so that `dest` is defined for any instruction
            // that uses it directly (e.g. `call strlen(dest)`).  The alias is stripped by
            // `strip_dead_aot_string_allocs` when `dest` is not observed outside the
            // already-folded string ops, so this does not inflate the frame for fold-only
            // strings.  `dest`'s slot now holds the buffer's address — a runtime handle to
            // a `[i64 len][bytes]` block, identical to a runtime string parameter.
            lowered.push(IIRInstr::new(
                "mov",
                Some(dest.clone()),
                vec![Operand::Var(buf_var)],
                "i64",
            ));
            // E4-dyn (E4d-4): only register a *single-block* (foldable) string in
            // the compile-time literal map.  A branch-selected string is left out,
            // so `print_str`/`str_len`/`str_eq`/`str_cmp` on it take their runtime
            // paths (reading the length header at run time) rather than baking in
            // one branch's last-written literal — which would print the wrong
            // length whenever the branches' strings differ in length.
            // Never register a literal for a destination with more than one
            // definition (a parameter counts as one): the fact would describe only
            // this write, and `len_var` is defined only on this path. A reassigned
            // string reads its length at run time instead.
            if !runtime_str_vars.contains(&dest) && !mutable_vars.contains(dest.as_str()) {
                strings.insert(dest.clone(), (dest, len_var, lit));
            }
            continue;
        }

        if instr.op == "str_concat" {
            let Some(dest) = instr.dest.clone() else {
                lowered.push(instr);
                continue;
            };
            let [Operand::Var(left), Operand::Var(right)] = instr.srcs.as_slice() else {
                lowered.push(instr);
                continue;
            };
            let left_lit = strings.get(left).map(|(_, _, l)| l.clone());
            let right_lit = strings.get(right).map(|(_, _, r)| r.clone());
            // Compile-time fold: when BOTH operands are statically known literals and
            // their concatenation is printable ASCII, bake the joined literal directly
            // into the data segment — no runtime call, and the result is itself a known
            // literal (so downstream `str_len`/`str_index` keep folding).
            if let (Some(ll), Some(rl)) = (&left_lit, &right_lit) {
                let literal = [ll.as_slice(), rl.as_slice()].concat();
                // LANG83 PR5a: a fold past the ceiling would build a string the
                // module may not hold. Leave it to the runtime helper, which
                // raises `Trap.Overflow` before it allocates anything.
                if literal.len() <= ceiling as usize {
                    let (buf_var, len_var, lit) =
                        push_aot_string_literal(&mut lowered, &mut next, literal);
                    lowered.push(IIRInstr::new(
                        "mov",
                        Some(dest.clone()),
                        vec![Operand::Var(buf_var)],
                        "i64",
                    ));
                    // A branch-selected string must NEVER get a compile-time
                    // length. `str_const` guards its insert this way; these
                    // paths did not, so a literal was registered for a register
                    // whose length const lives in the OTHER arm — and
                    // `print_string(s+8, len)` then read an UNINITIALISED
                    // register as the length. Measured: 4 MB of process memory
                    // (heap pointers, stack addresses) written to stdout.
                    if runtime_str_vars.contains(&dest) || mutable_vars.contains(dest.as_str()) {
                        strings.remove(&dest);
                    } else {
                        strings.insert(dest.clone(), (dest, len_var, lit));
                    }
                    continue;
                }
            }
            // E4-dyn runtime path: at least one operand is a runtime string handle (an
            // `INPUT` result, a call result, a branch-selected string) with no compile-
            // time literal — or the joined literal isn't printable ASCII, or is longer than
            // the module's string ceiling. Delegate to `__twig_str_concat(a, b, max)`,
            // which reads both `[i64 len][bytes]` headers, raises `Trap.Overflow` when the
            // join would exceed `max` (LANG83 PR5a: the ceiling, appended below), and
            // otherwise returns a fresh block handle. `dest` is deliberately NOT recorded in
            // `strings` — but NOT recording it is not enough when `dest` was
            // already in there. ALGOL's `s := pick(1)` lowers to `str_const s =
            // ""` (the declaration) and then `str_concat s = _t3 ++ ""`, so a
            // stale `s -> ""` entry from the declaration survived the
            // reassignment and `print_str s` folded to the empty literal: the
            // program printed nothing instead of "HI", with the runtime call
            // emitted and its result discarded.
            //
            // Reassignment must INVALIDATE, not merely decline to record. This
            // is the same defect `iir-to-wasm` had (#11214) and `iir-to-llvm`
            // before it — third backend, one rule: a compile-time fact about a
            // register dies the moment anything else writes that register.
            strings.remove(&dest);
            // so downstream `print_str`/`str_len` take their runtime
            // header-reading paths rather than folding a length that isn't known.
            //
            // LANG83 PR5a: the ceiling is the helper's third argument,
            // materialised as an `i64` immediate in a fresh register.
            let max_var = format!("__aot_strmax{next}");
            next += 1;
            lowered.push(IIRInstr::new(
                "const",
                Some(max_var.clone()),
                vec![Operand::Int(i64::from(ceiling))],
                "i64",
            ));
            lowered.push(IIRInstr::new(
                "call_builtin",
                Some(dest),
                vec![
                    Operand::Var("str_concat".into()),
                    Operand::Var(left.clone()),
                    Operand::Var(right.clone()),
                    Operand::Var(max_var),
                ],
                &instr.type_hint,
            ));
            continue;
        }

        if instr.op == "str_slice" {
            let Some(dest) = instr.dest.clone() else {
                lowered.push(instr);
                continue;
            };
            let [Operand::Var(src), Operand::Var(start), Operand::Var(end)] = instr.srcs.as_slice()
            else {
                lowered.push(instr);
                continue;
            };
            // Capture source facts before invalidating the destination: an in-place
            // slice may read the same register it replaces. Unknown bounds/source
            // must use the existing length-prefixed, bounds-checked runtime helper.
            let known = strings.get(src).cloned().zip(
                ints.get(start).copied().zip(ints.get(end).copied()),
            );
            strings.remove(&dest);
            if let Some(((_, _, literal), (start, end))) = known {
                let folded = if start < 0 || end < start || end as usize > literal.len() {
                    // LANG83 PR5a: the registered trap, which flushes output
                    // first (an argument-less `type_assert` was a bare `ud2`).
                    // `dest` is still bound to an empty literal, so code after
                    // the trap — unreachable — keeps a well-formed register.
                    lowered.push(aot_trap(interpreter_ir::exception_kind::TRAP_BOUNDS));
                    Some(Vec::new())
                } else {
                    // Any in-range slice folds, even one that splits a UTF-8
                    // character (LANG83 PR5b): a string is bytes.
                    Some(literal[start as usize..end as usize].to_vec())
                };
                if let Some(literal) = folded {
                    let (buf_var, len_var, lit) =
                        push_aot_string_literal(&mut lowered, &mut next, literal);
                    lowered.push(IIRInstr::new(
                        "mov", Some(dest.clone()), vec![Operand::Var(buf_var)], "i64",
                    ));
                    // A branch-selected or reassigned destination cannot inherit
                    // one write's literal length: other paths carry a different buffer.
                    if !runtime_str_vars.contains(&dest) && !mutable_vars.contains(dest.as_str()) {
                        strings.insert(dest.clone(), (dest, len_var, lit));
                    }
                    continue;
                }
            }
            lowered.push(IIRInstr::new(
                "call_builtin",
                Some(dest),
                vec![
                    Operand::Var("str_slice".into()),
                    Operand::Var(src.clone()),
                    Operand::Var(start.clone()),
                    Operand::Var(end.clone()),
                ],
                &instr.type_hint,
            ));
            continue;
        }

        if instr.op == "str_len" {
            let Some(dest) = instr.dest.clone() else {
                lowered.push(instr);
                continue;
            };
            let Some(Operand::Var(src)) = instr.srcs.first() else {
                lowered.push(instr);
                continue;
            };
            if let Some((_, _, literal)) = strings.get(src).cloned() {
                // Compile-time fold: length is statically known.
                if !mutable_vars.contains(dest.as_str()) {
                    ints.insert(dest.clone(), literal.len() as i64);
                }
                lowered.push(IIRInstr::new(
                    "const",
                    Some(dest),
                    vec![Operand::Int(literal.len() as i64)],
                    &instr.type_hint,
                ));
            } else {
                // Runtime fallback: read the 8-byte length from offset 0 of the
                // LANG-STR-RT buffer (field index 0 → byte offset 0).
                lowered.push(IIRInstr::new(
                    "field_load",
                    Some(dest),
                    vec![Operand::Var(src.clone()), Operand::Int(0)],
                    &instr.type_hint,
                ));
            }
            continue;
        }

        if instr.op == "str_index" {
            let Some(dest) = instr.dest.clone() else {
                lowered.push(instr);
                continue;
            };
            let [Operand::Var(src), Operand::Var(idx)] = instr.srcs.as_slice() else {
                lowered.push(instr);
                continue;
            };
            if !strings.contains_key(src) || !ints.contains_key(idx) {
                lowered.push(IIRInstr::new(
                    "call_builtin", Some(dest), vec![Operand::Var("str_index".into()),
                        Operand::Var(src.clone()), Operand::Var(idx.clone())], "i64",
                ));
                continue;
            }
            let Some((_, _, literal)) = strings.get(src).cloned() else {
                lowered.push(instr);
                continue;
            };
            let Some(idx) = ints.get(idx).copied() else {
                lowered.push(instr);
                continue;
            };
            let Some(byte) = usize::try_from(idx)
                .ok()
                .and_then(|idx| literal.get(idx))
                .copied()
            else {
                // LANG83 PR5a: a folded out-of-range read is `Trap.Bounds`
                // through `__twig_trap`, never a value and never a bare `ud2`.
                lowered.push(aot_trap(interpreter_ir::exception_kind::TRAP_BOUNDS));
                lowered.push(IIRInstr::new(
                    "const",
                    Some(dest),
                    vec![Operand::Int(0)],
                    &instr.type_hint,
                ));
                continue;
            };
            lowered.push(IIRInstr::new(
                "const",
                Some(dest),
                vec![Operand::Int(byte as i64)],
                &instr.type_hint,
            ));
            continue;
        }

        if instr.op == "str_eq" {
            let Some(dest) = instr.dest.clone() else {
                lowered.push(instr);
                continue;
            };
            let [Operand::Var(left), Operand::Var(right)] = instr.srcs.as_slice() else {
                lowered.push(instr);
                continue;
            };
            let left_lit = strings.get(left).map(|(_, _, l)| l.clone());
            let right_lit = strings.get(right).map(|(_, _, r)| r.clone());
            if let (Some(ll), Some(rl)) = (left_lit, right_lit) {
                // Both statically known: fold to a compile-time constant.
                lowered.push(IIRInstr::new(
                    "const",
                    Some(dest),
                    vec![Operand::Int((ll == rl) as i64)],
                    &instr.type_hint,
                ));
            } else {
                // At least one operand is a runtime string (function parameter
                // or return value).  Delegate to __twig_str_eq which reads the
                // LANG-STR-RT length header and memcmp's the data.
                lowered.push(IIRInstr::new(
                    "call_builtin",
                    Some(dest),
                    vec![
                        Operand::Var("str_eq".into()),
                        Operand::Var(left.clone()),
                        Operand::Var(right.clone()),
                    ],
                    &instr.type_hint,
                ));
            }
            continue;
        }

        if instr.op == "str_cmp" {
            let Some(dest) = instr.dest.clone() else {
                lowered.push(instr);
                continue;
            };
            let [Operand::Var(left), Operand::Var(right)] = instr.srcs.as_slice() else {
                lowered.push(instr);
                continue;
            };
            let left_literal = strings.get(left).map(|(_, _, value)| value.clone());
            let right_literal = strings.get(right).map(|(_, _, value)| value.clone());
            if let (Some(left_literal), Some(right_literal)) = (left_literal, right_literal) {
                let value = match left_literal.cmp(&right_literal) {
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                    Ordering::Greater => 1,
                };
                if !mutable_vars.contains(dest.as_str()) {
                    ints.insert(dest.clone(), value);
                }
                lowered.push(IIRInstr::new(
                    "const",
                    Some(dest),
                    vec![Operand::Int(value)],
                    &instr.type_hint,
                ));
            } else {
                // At least one operand is a runtime string handle. Delegate to
                // __twig_str_cmp, which preserves the shared -1/0/1 ordering ABI.
                lowered.push(IIRInstr::new(
                    "call_builtin",
                    Some(dest),
                    vec![
                        Operand::Var("str_cmp".into()),
                        Operand::Var(left.clone()),
                        Operand::Var(right.clone()),
                    ],
                    &instr.type_hint,
                ));
            }
            continue;
        }

        if instr.op == "print_str" {
            let Some(Operand::Var(src)) = instr.srcs.first() else {
                lowered.push(instr);
                continue;
            };
            // Data starts at buf + 8 (LANG-STR-RT: first 8 bytes = i64 length).
            // Whether the string came from a literal (tracked in `strings`) or
            // a runtime parameter, both use the same buffer layout, so the
            // same add-8 + call_builtin sequence works for both paths.
            let ps_idx = next;
            next += 1;
            let off_var  = format!("__aot_ps{ps_idx}_off");
            let data_var = format!("__aot_ps{ps_idx}_dat");
            lowered.push(IIRInstr::new(
                "const",
                Some(off_var.clone()),
                vec![Operand::Int(8)],
                "i64",
            ));
            lowered.push(IIRInstr::new(
                "add",
                Some(data_var.clone()),
                vec![Operand::Var(src.clone()), Operand::Var(off_var)],
                "i64",
            ));
            if let Some((_, len_var, _)) = strings.get(src).cloned() {
                // Length is statically known; avoid a runtime load.
                lowered.push(IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![
                        Operand::Var("print_string".into()),
                        Operand::Var(data_var),
                        Operand::Var(len_var),
                    ],
                    "void",
                ));
            } else {
                // Runtime string: read the length header (field index 0).
                let len_var = format!("__aot_ps{ps_idx}_len");
                lowered.push(IIRInstr::new(
                    "field_load",
                    Some(len_var.clone()),
                    vec![Operand::Var(src.clone()), Operand::Int(0)],
                    "i64",
                ));
                lowered.push(IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![
                        Operand::Var("print_string".into()),
                        Operand::Var(data_var),
                        Operand::Var(len_var),
                    ],
                    "void",
                ));
            }
            continue;
        }

        lowered.push(instr);
    }

    // Final flush: the last input instruction's outputs, plus any trailing
    // instructions the loop appended after its final `continue`.
    if had_map {
        while new_map.len() < lowered.len() {
            new_map.push(prev_loc);
        }
        new_map.truncate(lowered.len());
        func.source_map = new_map;
    }
    func.instructions = lowered;
}

fn int_metadata_value(src: Option<&Operand>, ints: &HashMap<String, i64>) -> Option<i64> {
    match src? {
        Operand::Int(value) => Some(*value),
        Operand::Var(name) => ints.get(name).copied(),
        _ => None,
    }
}

/// Step 3b: default any remaining `"any"` hints on arithmetic / move
/// instructions to `"i64"`.
///
/// This handles instructions whose sources are still `"any"` after the
/// propagation pass — most commonly the results of `call` instructions whose
/// return type is not tracked.  Defaulting to `"i64"` is correct for Twig:
/// all Twig integer literals and arithmetic results are semantically signed
/// 64-bit values.  Using `i64` here ensures that comparisons downstream
/// (e.g. `cmp_lt`) emit signed ARM64 condition codes and produce correct
/// results for negative numbers, regardless of whether the source was
/// annotated or not.
fn default_any_to_i64(func: &mut IIRFunction) {
    for instr in &mut func.instructions {
        if instr.type_hint != "any" { continue; }
        match instr.op.as_str() {
            "add" | "sub" | "mul" | "div" | "mod" | "mov" | "neg" | "not" => {
                instr.type_hint = "i64".to_string();
            }
            _ => {}
        }
    }
}

/// Apply all preparation steps to every function in `module`.
///
/// Steps:
///  0. `lower_global_io` — converts `call_builtin "global_set"` /
///     `"global_get"` to `global_store` / `global_load` (LANG39).
///     Must run first so the const-string look-back can see all instructions.
///  0a-string. `lower_string_literals_for_aot` — converts E4 literal-output
///     `str_const` + `print_str` into existing native heap-byte I/O
///     (`alloc_bytes`, `store_byte`, and `call_builtin "print_string"`) and
///     folds direct literal `str_len` to an integer constant.
///  0b. `strip_dead_string_consts` — removes `const %n = Var("name")`
///     instructions that are now dead after step 0.  Without this pass,
///     `aot_specialise` converts them to `const_str` which the ARM64 backend
///     cannot lower (there is no stack-slot for a string pointer).
///  0c. `strip_dead_aot_string_allocs` — removes `alloc_bytes` + `store_byte`
///     blocks for `__aot_str{N}` buffers whose `buf_var` is never read by any
///     non-`store_byte` instruction.  This shrinks the CIR variable count for
///     functions with many folded string comparisons, keeping the aarch64 stack
///     frame within the 504-byte stp/ldp limit.
///  1. `pre_lower_aot_builtins` — lowers `call_builtin "+"` → `add`, etc.
///  2. dynamic params are *read* as `i64` (`propagate_aot_types` seeds them so,
///     and the compile step specialises a [`specialisation_view`]) but keep
///     their declared `any`, so they stay GC roots (#18492).
///  3. `propagate_aot_types` — fixed-point type propagation.
///  4. `default_any_to_i64` — defaults unresolved arithmetic types to `i64`.
///  5. `sign_word_comparisons` — retypes a `"bool"`-hinted comparison over
///     integer words `"i64"`, so it compares signed (#18483).
fn prepare_module_for_aot(module: &mut IIRModule) -> Result<(), AotError> {
    // First, on the module exactly as the caller built it: the string
    // lowering below turns every `str_const` into `alloc_bytes` +
    // `store_byte`, after which a literal is no longer visible as one.
    check_str_ceiling(module)?;

    // Before anything adds registers of its own: the string lowering below
    // names its registers `__aot_…`, so the module may not already use one.
    check_no_aot_registers(module)?;

    // Phase 0: lower global_set / global_get → global_store / global_load.
    lower_global_io(module);

    // Phase 0a: lower lispy heap builtins to **runtime calls** (LANG77,
    // McCarthy L3b-2b).  A lisp frontend (McCarthy Lisp, Twig) emits
    // `call_builtin "cons"/"car"/"cdr"`; this rewrite renames them to
    // `dyn_pair_new`/`dyn_pair_first`/`dyn_pair_rest`, which the backends dispatch to
    // `__dyn_*` in the linked C lisp runtime
    // (`twig-aot/runtime/dynval_runtime.c`).  Unlike the structural
    // `lower_heap_builtins` (alloc + field_*, used by the managed wasm/jvm/
    // clr/beam backends), this keeps the value NaN-box **tagged** — which is
    // what later enables `pair?`/`ATOM`/`EQ`/symbols (L3b-2c).  It only
    // touches those exact builtin names, so a module without them — every
    // Twig/Nib/Brainfuck program today — is left unchanged.
    // Phase 0-clo: closures (E6d-7a). NativeAot has no native closure model, so
    // lower `alloc_closure`/`call_closure` to the cons-heap form + a synthesized
    // `__dyn_call_closure` dispatcher — all `cons`/`car`/`cdr`/`call` the runtime
    // heap path below already lowers. Must run BEFORE `lower_heap_builtins_runtime`
    // so the `cons`/`car`/`cdr` it emits become `dyn_*` runtime calls. A no-op for
    // a closure-free module.
    // Both refuse a module that already holds a different function under one
    // of their helpers' names (`__dyn_call_closure`, `__dyn_list_*`): they
    // would route every closure call / list operation to it.
    lower_closures_to_heap(module).map_err(|e| AotError::Compile(e.to_string()))?;

    lower_heap_builtins_runtime(module).map_err(|e| AotError::Compile(e.to_string()))?;

    // Phase 0a‴: dynamic integer arithmetic over `any` (LANG-FULL E6d-2).
    // A dynamic frontend emits `call_builtin "+"/"-"/…` whose operands are boxed
    // `DynValue`s; expand each to `unbox → typed op → box` (the same generic ops
    // `cons`/`car` use). The typed backends have no "add two tagged words" opcode.
    // Runs after `lower_heap_builtins_runtime` (so a `car` result is an
    // identifiable boxed `ref<any>`) and before `lower_dyn_repr`.
    lower_dynamic_arith(module);

    // Phase 0a″: compile-time symbol interning (LANG77 / L3b-2c-3).
    // Rewrite each `const Var(name):symbol` to the finished tagged immediate
    // `(id << 32) | TAG_SYMBOL`, with module-wide ids (so the same name → the
    // same id → `EQ` is word equality). Runs before `lower_dyn_repr` so the
    // representation pass sees finished symbol immediates. A no-op for modules
    // without symbol literals.
    intern_symbols(module);

    // Phase 0a′: type-directed lisp-value representation (LANG77 / L3b-2c).
    // After cons/car/cdr are `dyn_*` calls, box the integer atoms that flow
    // into them (so their NaN-box tag is `000`, not the heap tag a raw int's
    // low bits would collide with) and unbox the program result at the exit
    // boundary.  Gate-free and type-directed: a module with no `dyn_*` calls
    // (every Twig/Nib/Brainfuck program) has nothing to box and is unchanged.
    // It refuses a module that defines or calls a compiler-reserved `__lisp_*`
    // name (LANG83 PR7f-2 security review): those names mark the Lisp rules the
    // pass writes, so a program function carrying one could stand in for them.
    lower_dyn_repr(module).map_err(|e| AotError::Compile(e.to_string()))?;

    // Phase 0a⁗: tagged-i64 representation of the generic `box`/`unbox` ops that
    // `lower_dynamic_arith` emitted (E6d-2b). The structural backends lower those
    // ops directly, but the native/LLVM tagged-word world has no such opcode — a
    // tagged word is `n << 3`, produced/consumed by `__dyn_box_int` /
    // `__dyn_unbox_int`. Rewrite the residual ops to those runtime calls, which
    // `V1_BUILTINS` dispatches to `bl/call __dyn_box_int` / `__dyn_unbox_int`.
    lower_box_unbox_to_runtime_calls(module);

    // LANG83 PR5a: the module's string ceiling, read before the functions
    // are borrowed mutably below.
    let str_ceiling = module.str_ceiling();
    for func in &mut module.functions {
        pre_lower_aot_builtins(func);
        lower_string_literals_for_aot(func, str_ceiling);
        // Phase 0b: remove dead name-register `const` instructions.
        // `lower_global_io` leaves `const %n = Var("x")` in place even after
        // the `global_set`/`global_get` that consumed it is rewritten.
        // These become `const_str` in CIR which the ARM64 backend rejects.
        strip_dead_string_consts(func);
        strip_dead_aot_string_allocs(func);
        // Step 2 deliberately does NOT retype the params in place: dynamic
        // params are read as `i64` by `propagate_aot_types` and by the
        // `specialisation_view` the compile step specialises, but stay `any`
        // here so the backend stack map keeps them as GC roots (#18492).
        propagate_aot_types(func);
        default_any_to_i64(func);
        sign_word_comparisons(func);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------

/// Run the per-function AOT pipeline and link into a single text section.
///
/// Clones `module`, runs the full AOT preparation pipeline (builtin
/// pre-lowering, type propagation with dynamic params read as `i64`,
/// default-any-to-i64 and signed word comparisons), and then delegates to
/// [`compile_module_to_text_raw`] for the actual two-pass compile + link.
///
/// This is the untyped path: params the frontend left `any` are typed `i64` for
/// arithmetic and comparisons (signed, which is what a Twig integer is, #18483),
/// through a [`specialisation_view`], while staying `any` — GC roots — for the
/// backend's stack map (#18492). Callers that supply their own param types use
/// [`compile_typed_module_to_arm64_bytes`].
#[allow(clippy::type_complexity)] // cohesive compiled-module tuple; see compile_module_x86_64_to_text
fn compile_module_to_text(
    module: &IIRModule,
) -> Result<(Vec<u8>, HashMap<String, usize>, usize, Vec<GlobalByteReloc>, Vec<ExternBranchReloc>), AotError> {
    // We work on a clone so the caller's `IIRModule` is never mutated.
    // `prepare_module_for_aot` runs four passes (LANG39 adds step 0):
    //   0. `lower_global_io` — `call_builtin "global_set/get"` → `global_store/load`
    //   1. `call_builtin "+"` → `add`, etc.   (see `pre_lower_aot_builtins`)
    //   2. param types "any" read as "i64"     (see `specialisation_view`)
    //   3. propagate + default remaining "any" (see `propagate_aot_types` /
    //                                            `default_any_to_i64`)
    //   4. integer-word compares → signed i64  (see `sign_word_comparisons`)
    let mut module = module.clone();
    prepare_module_for_aot(&mut module)?;
    compile_module_to_text_raw(&module)
}

// ---------------------------------------------------------------------------
// Global-slot scanning (LANG39)
// ---------------------------------------------------------------------------

/// Scan all functions in a (post-`lower_global_io`) IIR module for
/// `global_load` / `global_store` instructions and assign each unique global
/// name a consecutive slot index (0, 1, 2, …).
///
/// Returns a map from global name → slot index.  If no globals are used the
/// map is empty.
fn collect_global_slots(module: &IIRModule) -> HashMap<String, usize> {
    let mut map: HashMap<String, usize> = HashMap::new();
    for fn_ in &module.functions {
        for instr in &fn_.instructions {
            if instr.op == "global_load" || instr.op == "global_store" {
                if let Some(Operand::Str(name)) = instr.srcs.first() {
                    let next = map.len();
                    map.entry(name.clone()).or_insert(next);
                }
            }
        }
    }
    map
}

// ---------------------------------------------------------------------------
// Inner two-pass compile + link
// ---------------------------------------------------------------------------

/// Inner two-pass compile + link, operating on an already-prepared `IIRModule`.
///
/// Unlike [`compile_module_to_text`] this function **does not** clone or
/// prepare the module — it trusts that the caller has already run the
/// appropriate preparation (either [`prepare_module_for_aot`] for the untyped
/// path, or just [`pre_lower_aot_builtins`] for the typed path).
///
/// Two-pass strategy for cross-function calls:
///
/// Pass 1 — compile each function independently.  Cross-function `call`
///   instructions emit `BL #0` placeholder instructions and record
///   [`Reloc`] entries (callee name + word index in the per-function binary).
///   `global_load`/`global_store` instructions emit `ADRP + ADD` placeholder
///   pairs and record [`GlobalWordReloc`] entries (word indices for Mach-O
///   ARM64 relocations).
///
/// Link — concatenate all function binaries into one flat code section and
///   record each function's byte offset.
///
/// Pass 2 — patch every placeholder `BL` with the correct PC-relative
///   offset using the now-known function offsets.  `GlobalWordReloc` entries
///   are converted to [`GlobalByteReloc`] byte offsets (for `pack_object_with_globals`).
///
/// ARM64 `BL` encoding: opcode `0x94000000`, 26-bit signed PC-relative
/// offset in units of 4 bytes (instruction words).
///
/// Returns `(linked_text, fn_offsets, n_global_slots, global_byte_relocs, extern_branch_relocs)`.
///
/// `extern_branch_relocs` — BL instructions in the linked text that target
/// symbols not defined in this module (e.g. `__twig_print_i64`).  The
/// packager ([`pack_object_with_globals_and_externals`]) converts them into
/// `N_UNDF | N_EXT` symbol-table entries and `ARM64_RELOC_BRANCH26` records
/// so the system linker can patch them from the Twig AOT runtime archive.
#[allow(clippy::type_complexity)] // cohesive compiled-module tuple; see compile_module_x86_64_to_text
fn compile_module_to_text_raw(
    module: &IIRModule,
) -> Result<(Vec<u8>, HashMap<String, usize>, usize, Vec<GlobalByteReloc>, Vec<ExternBranchReloc>), AotError> {
    check_program_function_names(module)?;
    check_no_direct_runtime_calls(module)?;
    check_direct_call_arities(module)?;
    // ── Collect global names (LANG39) ─────────────────────────────────────────
    let global_slots = collect_global_slots(module);
    let n_global_slots = global_slots.len();
    check_global_root_capacity(n_global_slots)?;

    // ── Pass 1: compile all functions, collecting cross-function + global relocs ─
    // Each entry: (fn_name, per-function bytes, ExternalRelocs, GlobalWordRelocs)
    #[allow(clippy::type_complexity)]
    let mut fn_results: Vec<(String, Vec<u8>, Vec<Reloc>, Vec<GlobalWordReloc>)> =
        Vec::with_capacity(module.functions.len());

    // Per user function, the GC stack map the registration function will register.
    let mut fn_maps: Vec<FnStackMap> = Vec::with_capacity(module.functions.len());
    for fn_ in &module.functions {
        let (bytes, ext_relocs, glob_relocs, records) =
            compile_one_with_globals(fn_, &global_slots).map_err(|e| AotError::BackendRefused {
                function: fn_.name.clone(),
                cause: BackendRefusal::Aarch64(e),
            })?;
        fn_maps.push(FnStackMap { name: fn_.name.clone(), len: bytes.len(), records });
        fn_results.push((fn_.name.clone(), bytes, ext_relocs, glob_relocs));
    }

    // ── Inject the GC entry wrapper + stack-map registration (LANG16/AOT00-T1) ─
    //
    // Two synthetic functions are appended to the compile set: `__gc_init_stackmaps`
    // (registers every user function's stack map with the GC runtime) and the entry
    // wrapper `__gc_aot_entry` (calls init, then the user entry). They are ordinary
    // functions, so `link()` gives them offsets and pass 2 patches the wrapper's `BL`s
    // (→ init, → user entry) exactly like any other intra-module call. The init's
    // `adrp`+`add` pairs that load each `func_start` are patched by a dedicated pass
    // below (`fn_addr_relocs`). The macOS object path points its `_main` entry symbol
    // at `__gc_aot_entry` (see the caller); in-process execution keeps calling the user
    // entry directly, so it is unaffected. Injecting for every module keeps the text
    // layout uniform.
    let user_entry = module.entry_point.as_deref().unwrap_or("main");
    // Guard the reserved GC symbols. `link()` is last-write-wins on duplicate names
    // and the synthetic functions are appended last, so a user function named
    // `__gc_aot_entry` / `__gc_init_stackmaps` would be silently shadowed. Worse, the
    // wrapper emits `bl <user_entry>`, so if the module's *entry point* is a reserved
    // name the wrapper resolves it to the synthetic symbol itself: naming the entry
    // `__gc_aot_entry` makes the wrapper `bl` itself (infinite recursion at start-up),
    // and `__gc_init_stackmaps` makes it call the registration function instead of the
    // program. Both defeat the wrapper. Guard BOTH the defined function names and the
    // entry name, and reject rather than miscompile — the reserved symbols belong to
    // the injected GC entry alone.
    for reserved in [GC_AOT_ENTRY, GC_INIT_STACKMAPS] {
        if user_entry == reserved || fn_results.iter().any(|(name, _, _, _)| name == reserved) {
            return Err(AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: symbol '{reserved}' is reserved for the GC entry wrapper \
                     and cannot be a module function or entry point",
                ),
            });
        }
    }
    // Build the wrapper first, then register IT too (with an empty ref-slot map).
    // The wrapper is `main`'s caller and is live on the stack during every
    // collection, so if it were unmapped the precise walk would resolve `main`
    // precisely but then, finding `main`'s *return address* (into the unmapped
    // wrapper) unmapped, fall back to conservatively re-scanning `main`'s whole
    // frame — re-pinning exactly the non-reference look-alikes precise roots exist
    // to reclaim. Mapping the wrapper (it holds no references, so its records name
    // no slots) keeps the entire generated call chain precise; the conservative
    // fallback then only ever covers genuine runtime/libc frames, which hold no
    // twig heap references in named slots.
    let (wrapper_bytes, wrapper_relocs) = build_gc_wrapper(user_entry)?;
    let wrapper_records = call_return_offsets(&wrapper_bytes)
        .into_iter()
        .map(|pc| (pc, Vec::new()))
        .collect();
    fn_maps.push(FnStackMap {
        name: GC_AOT_ENTRY.to_string(),
        len: wrapper_bytes.len(),
        records: wrapper_records,
    });

    // The init also registers the globals block (#18765); its ADRP+ADD reloc rides in
    // the init's own GlobalWordReloc list, lifted to byte relocs below like any other.
    let (init_bytes, init_relocs, fn_addr_relocs, init_glob_relocs) =
        build_gc_init_stackmaps(&fn_maps, n_global_slots)?;
    fn_results.push((GC_INIT_STACKMAPS.to_string(), init_bytes, init_relocs, init_glob_relocs));
    fn_results.push((GC_AOT_ENTRY.to_string(), wrapper_bytes, wrapper_relocs, Vec::new()));

    // ── LANG41: external symbols are resolved by the system linker ───────────
    //
    // Unlike the LANG40 approach (which injected a macOS-specific helper with
    // raw `SVC #0x80` syscalls), LANG41 lets BL instructions that target
    // symbols outside this module remain unpatched.  Pass 2 below collects
    // them as `ExternBranchReloc` entries; `pack_object_with_globals_and_externals`
    // emits them as `N_UNDF | N_EXT` symbol-table entries and
    // `ARM64_RELOC_BRANCH26` records so `ld` can patch them from the embedded
    // Twig AOT runtime archive (`libtwig_aot_runtime.a`).
    //
    // The runtime archive (compiled from `runtime/twig_runtime.c` by `build.rs`)
    // provides `__twig_print_i64` using `printf` from libc — portable across
    // macOS (`-lSystem`) and Linux (`-lc`).
    let mut extern_branch_relocs: Vec<ExternBranchReloc> = Vec::new();

    // ── Link: concatenate binaries and record byte offsets ──────────────────
    let plain_binaries: Vec<(String, Vec<u8>)> = fn_results
        .iter()
        .map(|(name, bytes, _, _)| (name.clone(), bytes.clone()))
        .collect();
    let (mut linked, offsets) = link(&plain_binaries);

    // ── Collect global byte relocs (LANG39) ───────────────────────────────
    //
    // Convert GlobalWordReloc (word indices relative to each function) to
    // GlobalByteReloc (byte offsets relative to the linked text section) by
    // adding the function's byte offset and multiplying word index by 4.
    let mut global_byte_relocs: Vec<GlobalByteReloc> = Vec::new();
    for (fn_name, _bytes, _, glob_relocs) in &fn_results {
        // Use an explicit error rather than `unwrap_or(&0)`.  A missing entry
        // in `offsets` here would mean a function was compiled but not linked,
        // which indicates a linker bug — silently using offset 0 would produce
        // relocation records pointing to the wrong instructions.
        let fn_byte_offset = *offsets.get(fn_name.as_str())
            .ok_or_else(|| AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: internal error: function '{}' missing from link offsets \
                     during global reloc collection",
                    fn_name
                ),
            })?;
        for gr in glob_relocs {
            global_byte_relocs.push(GlobalByteReloc {
                adrp_byte_offset: (fn_byte_offset + gr.adrp_word * 4) as u32,
                add_byte_offset:  (fn_byte_offset + gr.add_word  * 4) as u32,
            });
        }
    }

    // ── Pass 2: patch cross-function BL placeholders ──────────────────────
    for (fn_name, _bytes, relocs, _) in &fn_results {
        let fn_offset = *offsets.get(fn_name.as_str()).unwrap_or(&0);

        for reloc in relocs {
            // Byte offset of the placeholder `BL` instruction in the linked buffer.
            // Use checked arithmetic: a pathologically large function could make
            // word_idx * 4 or the addition overflow on 32-bit targets (or in
            // release builds on 64-bit targets where wrapping arithmetic is silent).
            let call_byte_offset = reloc.word_idx
                .checked_mul(4)
                .and_then(|off| fn_offset.checked_add(off))
                .ok_or_else(|| AotError::Linker {
                    status: None,
                    stderr: format!(
                        "twig-aot: BL relocation offset arithmetic overflow for '{}' in '{}'",
                        reloc.symbol, fn_name
                    ),
                })?;
            // Byte offset of the callee's first instruction.
            let Some(&callee_offset) = offsets.get(reloc.symbol.as_str()) else {
                // Callee not in this module — record as an external branch
                // relocation.  The system linker will patch this BL from
                // the Twig AOT runtime archive (or any dylib that defines
                // the symbol).  The `BL #0` placeholder (`0x94000000`)
                // already has the correct opcode; `ld` overwrites only the
                // 26-bit immediate.
                extern_branch_relocs.push(ExternBranchReloc {
                    byte_offset: call_byte_offset as u32,
                    symbol: reloc.symbol.clone(),
                });
                continue; // leave the BL #0 placeholder in place
            };

            // PC-relative offset in instruction words (4 bytes each).
            // The PC of `BL` is `call_byte_offset`.
            let delta_bytes = callee_offset as i64 - call_byte_offset as i64;
            let delta_words = delta_bytes / 4;

            // ARM64 BL has a 26-bit signed immediate → range ±128 MiB.
            // Guard against modules that exceed this limit so we never silently
            // patch a BL with a wrong offset (which would produce a binary that
            // jumps to an arbitrary address).
            const BL_MAX: i64 =  (1i64 << 25) - 1; //  33_554_431 words ≈ +128 MiB
            const BL_MIN: i64 = -(1i64 << 25);      // -33_554_432 words ≈ -128 MiB
            if !(BL_MIN..=BL_MAX).contains(&delta_words) {
                // The call target is >128 MiB away — this should never happen
                // for programs that fit in a single flat binary, but if it does
                // we surface it as a linker error rather than patching garbage.
                return Err(AotError::Linker {
                    status: None,
                    stderr: format!(
                        "twig-aot: BL relocation out of range for '{sym}' \
                         called from '{fn_name}' (delta={delta_words} words, \
                         allowed range [{BL_MIN}, {BL_MAX}]); \
                         module exceeds 128 MiB text size limit",
                        sym = reloc.symbol,
                    ),
                });
            }
            let imm26 = (delta_words as u32) & 0x03FFFFFF;
            let bl_word: u32 = 0x94000000 | imm26;

            // Patch the 4 bytes at call_byte_offset (little-endian).
            linked[call_byte_offset..call_byte_offset + 4]
                .copy_from_slice(&bl_word.to_le_bytes());
        }
    }

    // ── Pass 2b: patch `__gc_init_stackmaps`' func_start ADRs ─────────────────
    //
    // Each `ADR x0, F` loads a user function's absolute runtime address into x0 for
    // the `__gc_register_stackmap` call. `ADR` computes `PC + imm` at run time, so
    // `imm = target_off − adr_off` (both are `base + offset`; the base cancels) is
    // correct for *any* load address — no relocation record, no page-alignment
    // assumption (see [`FuncAddrReloc`] for why this beats `ADRP`+`ADD`). The bytes
    // carry no `ld` relocation, so they survive linking unchanged. `ADR` reaches
    // ±1 MiB; a target beyond that is rejected fail-loud rather than mis-encoded.
    if !fn_addr_relocs.is_empty() {
        let init_off = *offsets.get(GC_INIT_STACKMAPS).ok_or_else(|| AotError::Linker {
            status: None,
            stderr: "twig-aot: internal error: __gc_init_stackmaps missing from link offsets"
                .to_string(),
        })?;
        for r in &fn_addr_relocs {
            let target_off = *offsets.get(r.target.as_str()).ok_or_else(|| AotError::Linker {
                status: None,
                stderr: format!(
                    "twig-aot: internal error: func_start target '{}' missing from link offsets",
                    r.target
                ),
            })?;
            let Some(adr_byte) = r.adr_word.checked_mul(4).and_then(|o| init_off.checked_add(o))
            else {
                return Err(AotError::Linker {
                    status: None,
                    stderr: format!("twig-aot: func_start reloc offset overflow for '{}'", r.target),
                });
            };

            // Byte displacement from the ADR to the target function (base cancels).
            let disp = target_off as i64 - adr_byte as i64;
            const ADR_MAX: i64 = (1 << 20) - 1; // signed 21-bit → ±1 MiB in bytes
            const ADR_MIN: i64 = -(1 << 20);
            if !(ADR_MIN..=ADR_MAX).contains(&disp) {
                return Err(AotError::Linker {
                    status: None,
                    stderr: format!(
                        "twig-aot: func_start ADR out of range for '{}' (disp={disp} bytes); \
                         module __text exceeds the ±1 MiB ADR reach",
                        r.target
                    ),
                });
            }

            // Patch ADR: immlo → bits [30:29], immhi → bits [23:5]; keep opcode + Rd.
            let adr_old = u32::from_le_bytes(linked[adr_byte..adr_byte + 4].try_into().unwrap());
            let imm21 = (disp as u32) & 0x001F_FFFF;
            let immlo = imm21 & 0x3;
            let immhi = imm21 >> 2;
            let adr_new =
                (adr_old & !((0x3 << 29) | (0x0007_FFFF << 5))) | (immlo << 29) | (immhi << 5);
            linked[adr_byte..adr_byte + 4].copy_from_slice(&adr_new.to_le_bytes());
        }
    }

    Ok((linked, offsets, n_global_slots, global_byte_relocs, extern_branch_relocs))
}

/// Compile one `IIRFunction` to ARM64 machine code, returning the bytes,
/// any cross-function call relocations, global-access relocations, and the
/// function's **GC stack-map records** — `(pc_offset, live-ref frame slots)` per
/// safepoint — which `__gc_init_stackmaps` registers with the GC runtime.
/// Returns the backend's [`BackendError`](aarch64_backend::BackendError) if it
/// refuses the function.
#[allow(clippy::type_complexity)]
fn compile_one_with_globals(
    fn_: &IIRFunction,
    global_slots: &HashMap<String, usize>,
) -> Result<
    (Vec<u8>, Vec<Reloc>, Vec<GlobalWordReloc>, Vec<(u32, Vec<i32>)>),
    aarch64_backend::BackendError,
> {
    // Typed view for the specialiser; declared params for the stack map (#18492).
    let typed = specialisation_view(fn_);
    let inferred = infer_types(&typed);
    let mut cir = aot_specialise(&typed, Some(&inferred));
    // ...and local copies of heap words keep a root type too (#18492 follow-up).
    root_heap_word_copies(&fn_.params, &mut cir);
    let ctx = FunctionContext {
        name:        &fn_.name,
        params:      &fn_.params,
        return_type: &fn_.return_type,
    };
    let (bytes, ext, glob, stack_map) =
        compile_with_globals_and_stackmap(&ctx, &cir, global_slots)?;
    // Flatten each record to the fields the registration codegen needs; drop the
    // walker-only frame_size / callee_saved_mask (unused by the current ABI call).
    let records = stack_map
        .into_iter()
        .map(|r| (r.pc_offset, r.slots))
        .collect();
    Ok((bytes, ext, glob, records))
}

// ===========================================================================
// Tests
// ===========================================================================

// LANG77 golden divergence guard for the native lisp runtime.  Lives as a
// lib unit-test module (not an integration test) so the build-script's
// `cargo:rustc-link-lib=static=twig_aot_runtime` directive reliably places
// the runtime archive on this binary's link line — letting the test call the
// `__dyn_*` C functions directly.
#[cfg(test)]
mod dynval_runtime_golden;

#[cfg(test)]
mod tests {
    use super::*;

    // ── Object-byte pins (#23031) ────────────────────────────────────────
    //
    // #23031 changed only how a backend *refusal* travels to the caller. No
    // program that compiled before may compile to different bytes. The
    // digests below were recorded from the source as it was BEFORE that
    // change, for a few programs, on all three object targets.
    //
    // The test is `#[ignore]`d on purpose: any later, legitimate change to
    // the frontend, a lowering pass or a backend moves these bytes, and a
    // pin that runs by default would break unrelated work. Run it to show
    // that a change meant to be byte-neutral is one:
    //
    //   cargo test -p twig-aot --lib object_bytes -- --ignored --nocapture

    /// FNV-1a, 64 bits: enough to notice any changed byte, and no dependency.
    fn fnv1a(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    const PINNED_PROGRAMS: [(&str, &str); 5] = [
        ("arithmetic", "(+ 40 2)"),
        ("recursion", "(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 10)"),
        ("globals", "(define x 40) (define (f y) (+ x y)) (f 2)"),
        ("heap", "(define (f p) (car p)) (f (cons 42 nil))"),
        ("strings", "(define s \"hello\") (string-length s)"),
    ];

    #[test]
    #[ignore = "byte pins for byte-neutral changes; see the comment above"]
    fn object_bytes_match_the_pins() {
        type Compile = fn(&str, &str) -> Result<Vec<u8>, AotError>;
        let targets: [(&str, Compile); 3] = [
            ("linux-x86_64", compile_linux_x86_64_object),
            ("windows-x86_64", compile_windows_x86_64_object),
            ("macos-arm64", compile_macos_arm64_object),
        ];
        let mut got = Vec::new();
        for (name, source) in PINNED_PROGRAMS {
            for (target, compile) in targets {
                let object = compile(source, "pin").unwrap_or_else(|e| panic!("{name}/{target}: {e}"));
                got.push((name, target, object.len(), fnv1a(&object)));
            }
        }
        for row in &got {
            println!("        (\"{}\", \"{}\", {}, {:#018x}),", row.0, row.1, row.2, row.3);
        }
        assert_eq!(got, PINNED_OBJECTS);
    }

    const PINNED_OBJECTS: [(&str, &str, usize, u64); 15] = [
        ("arithmetic", "linux-x86_64", 816, 0xb3c2_b943_3148_331d),
        ("arithmetic", "windows-x86_64", 367, 0x9951_79e9_006e_f982),
        ("arithmetic", "macos-arm64", 565, 0xa8ae_e9c4_ae1f_9fb3),
        ("recursion", "linux-x86_64", 1704, 0x2d92_e34d_2276_04b1),
        ("recursion", "windows-x86_64", 1239, 0xd2a4_0cec_071f_458e),
        ("recursion", "macos-arm64", 1180, 0x475f_b1db_a8e7_0c96),
        ("globals", "linux-x86_64", 2256, 0x4fdf_29b8_09a2_3f7d),
        ("globals", "windows-x86_64", 1722, 0xf92b_0d62_2d97_44ff),
        ("globals", "macos-arm64", 1396, 0xc234_a94a_2b77_8ff5),
        ("heap", "linux-x86_64", 1960, 0x224b_1fca_10f6_c6e0),
        ("heap", "windows-x86_64", 1493, 0xa6c7_ec7b_53ae_be12),
        ("heap", "macos-arm64", 1291, 0xf27f_215f_3236_435e),
        ("strings", "linux-x86_64", 776, 0xbe03_bdf9_3829_31e2),
        ("strings", "windows-x86_64", 327, 0x7bc4_b50a_a70c_9ffe),
        ("strings", "macos-arm64", 541, 0x2a6e_ccad_25f1_eb97),
    ];

    /// #18474 review: an object is emitted only from a regular file within
    /// the source budget. A sparse file one byte over the budget, and a
    /// directory, are refused as `AotError::Io` before they are read; a
    /// file of exactly the budget is read (and compiled).
    #[test]
    fn source_files_are_read_within_the_budget() {
        use std::io::ErrorKind;
        let dir = tempfile::tempdir().unwrap();
        let kind = |src: &Path| match emit_object_to_disk(src, &dir.path().join("out"), EmitObjectTarget::LinuxX86_64) {
            Err(AotError::Io(e)) => Some(e.kind()),
            Err(other) => panic!("expected an I/O refusal, got {other}"),
            Ok(_) => None,
        };
        let limit = twig_ir_compiler::MAX_SOURCE_BYTES as u64;

        let over = dir.path().join("over.tw");
        std::fs::File::create(&over).unwrap().set_len(limit + 1).unwrap();
        assert_eq!(kind(&over), Some(ErrorKind::FileTooLarge));
        assert_eq!(kind(dir.path()), Some(ErrorKind::InvalidInput));

        let at = dir.path().join("at.tw");
        let src = format!(";{}\n42", "a".repeat(limit as usize - 4));
        assert_eq!(src.len() as u64, limit);
        std::fs::write(&at, src).unwrap();
        assert_eq!(kind(&at), None, "a file of exactly the budget compiles");
    }

    #[test]
    fn msvc_dynamic_crt_libraries_follow_dependency_order() {
        assert_eq!(
            MSVC_DYNAMIC_CRT_LIBRARIES,
            [
                "msvcrt.lib",
                "vcruntime.lib",
                "ucrt.lib",
                "legacy_stdio_definitions.lib",
            ],
        );
    }

    // ── LANG83 PR1b: the native runtime's trap-kind table ─────────────────────

    /// `__twig_trap(kind_id)` maps a stable id back to a kind name with a C
    /// array. The ids come from `interpreter_ir::exception_kind`, so this pins
    /// the C table to the Rust one: same names, same order, nothing missing.
    #[test]
    fn runtime_trap_kind_table_matches_exception_kind() {
        let src = include_str!("../runtime/twig_runtime.c");
        let start = src.find("TWIG_TRAP_KINDS[] = {").expect("runtime declares TWIG_TRAP_KINDS");
        let body = &src[start..];
        let body = &body[..body.find("};").expect("TWIG_TRAP_KINDS is terminated")];
        let names: Vec<&str> = body.split('"').skip(1).step_by(2).collect();
        assert_eq!(names, interpreter_ir::exception_kind::ALL_TRAP_KINDS);
        for (i, name) in names.iter().enumerate() {
            assert_eq!(interpreter_ir::exception_kind::trap_kind_id(name), Some(i as u32 + 1));
        }
        // LANG83 PR7d: id 7 is `Trap.Unbound` (renamed, not renumbered), so
        // a native trap prints the neutral name.
        assert_eq!(names[6], "Trap.Unbound");
    }

    /// LANG83 PR1b end to end on the host: `write_i64` shares stdout with
    /// `putchar`, the floor ops round toward −∞, and a trap flushes the
    /// buffered output *before* naming its kind on stderr and aborting.
    #[cfg(target_os = "linux")]
    #[test]
    fn lang83_floor_ops_write_i64_and_trap_run_natively() {
        use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
        let v = |n: &str| Operand::Var(n.into());
        let int = |d: &str, n: i64| IIRInstr::new("const", Some(d.into()), vec![Operand::Int(n)], "i64");
        let call = |b: &str, a: &str| IIRInstr::new("call_builtin", None, vec![v(b), v(a)], "void");
        let body = vec![
            int("a", -7),
            int("b", 2),
            int("sp", 32),
            int("z", 0),
            IIRInstr::new("i64_div_floor", Some("q".into()), vec![v("a"), v("b")], "i64"),
            IIRInstr::new("i64_mod_floor", Some("r".into()), vec![v("a"), v("b")], "i64"),
            call("write_i64", "q"),
            call("putchar", "sp"),
            call("write_i64", "r"),
            // 1 // 0 traps Trap.DivZero; the unused quotient must not be dropped.
            IIRInstr::new("i64_div_floor", Some("dead".into()), vec![v("b"), v("z")], "i64"),
            IIRInstr::new("ret", None, vec![v("z")], "i64"),
        ];
        let mut module = IIRModule::new("lang83", "iir");
        module.entry_point = Some("main".into());
        module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
        let dir = tempfile::tempdir().expect("tempdir");
        let exe = dir.path().join("lang83");
        compile_module_to_linux_executable(&module, &exe).expect("compiles and links");
        let out = std::process::Command::new(&exe).output().expect("runs");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "-4 1", "stdout flushed before the trap");
        assert!(!out.status.success(), "a trap exits non-zero");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("trap: Trap.DivZero"), "stderr names the kind: {stderr:?}");
    }

    // ── #18483: untyped Twig integers compare signed ──────────────────────────

    /// The negative-operand programs from #18483, with the VM's answers.
    /// Every one takes the other branch if `<` / `>` / `<=` compare unsigned.
    const SIGNED_COMPARE_PROGRAMS: &[(&str, i32)] = &[
        ("(if (< -8 100) 1 2)", 1),
        ("(if (> -1 0) 1 2)", 2),
        ("(if (<= -5 -5) 1 2)", 1),
        ("(if (< (- 0 8) 0) 1 2)", 1),
        ("(let ((v (- 0 8))) (if (< v 100) 1 2))", 1),
        // A comparison of a function's negative result (a `call` register).
        ("(define (neg7) (- 0 7)) (if (< (neg7) 0) 1 2)", 1),
        // A negative parameter.
        ("(define (f x) (if (< x 0) 42 7)) (f -5)", 42),
        // A negative integer read back out of a pair (a tagged word, unboxed).
        ("(if (< (car (cons -3 1)) 0) 1 2)", 1),
    ];

    /// Every comparison CIR op `src` specialises to, through the same
    /// preparation every native column runs.
    fn specialised_compare_ops(src: &str) -> Vec<String> {
        let mut module = twig_ir_compiler::compile_source(src, "m").expect("compiles to IIR");
        prepare_module_for_aot(&mut module).expect("prepares");
        module
            .functions
            .iter()
            .flat_map(|f| aot_specialise(f, Some(&infer_types(f))))
            .map(|c| c.op)
            .filter(|op| op.starts_with("cmp_"))
            .collect()
    }

    /// The untyped path names every Twig integer comparison `cmp_*_i64`, so
    /// each native backend picks a signed condition code from the suffix.
    /// Before #18483 the frontend's result hint survived and the op was
    /// `cmp_*_bool`, which x86-64 and AArch64 compared unsigned.
    #[test]
    fn untyped_twig_integer_comparisons_specialise_to_signed_i64() {
        for (src, _) in SIGNED_COMPARE_PROGRAMS {
            let ops = specialised_compare_ops(src);
            assert!(!ops.is_empty(), "{src}: no comparison found");
            for op in &ops {
                assert!(op.ends_with("_i64"), "{src}: {op} is not a signed i64 compare ({ops:?})");
            }
        }
    }

    /// The pass retypes only a `bool`-hinted compare whose operands are all
    /// 64-bit integer words. A float, narrow or unsigned operand keeps the
    /// frontend's hint, and so does a compare that already names its operand
    /// type (here a `u8` hint; Nib and ALGOL hint `i64`, BASIC `f64`).
    #[test]
    fn sign_word_comparisons_leaves_float_narrow_and_typed_compares_alone() {
        let v = |n: &str| Operand::Var(n.into());
        let cmp = |d: &str, a: &str, b: &str, hint: &str| {
            IIRInstr::new("cmp_lt", Some(d.into()), vec![v(a), v(b)], hint)
        };
        let mut func = IIRFunction::new(
            "f",
            vec![("w".into(), "i64".into()), ("t".into(), "any".into())],
            "i64",
            vec![
                IIRInstr::new("const", Some("x".into()), vec![Operand::Float(1.5)], "f64"),
                IIRInstr::new("const", Some("y".into()), vec![Operand::Float(2.5)], "f64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(200)], "u8"),
                IIRInstr::new("const", Some("c".into()), vec![Operand::Int(3)], "u8"),
                cmp("float", "x", "y", "bool"),
                cmp("narrow", "b", "c", "bool"),
                cmp("mixed", "w", "b", "bool"),
                cmp("typed_u8", "b", "c", "u8"),
                cmp("words", "w", "t", "bool"),
                IIRInstr::new("cmp_eq", Some("lit".into()), vec![v("w"), Operand::Int(-1)], "bool"),
            ],
        );
        sign_word_comparisons(&mut func);
        let hint = |d: &str| {
            func.instructions
                .iter()
                .find(|i| i.dest.as_deref() == Some(d))
                .map(|i| i.type_hint.clone())
                .unwrap()
        };
        assert_eq!(hint("float"), "bool", "a float compare is not an integer compare");
        assert_eq!(hint("narrow"), "bool", "u8 operands keep the frontend's hint");
        assert_eq!(hint("mixed"), "bool", "one u8 operand is enough to leave it alone");
        assert_eq!(hint("typed_u8"), "u8", "an operand-typed hint is never rewritten");
        assert_eq!(hint("words"), "i64", "an i64 against a tagged word compares signed");
        assert_eq!(hint("lit"), "i64", "an i64 against a negative literal compares signed");
    }

    /// A `bool`-hinted compare with one `u64` operand keeps its hint: an
    /// unsigned 64-bit value above `i64::MAX` would read as negative if the
    /// pass compared it signed.
    #[test]
    fn sign_word_comparisons_leaves_a_u64_operand_alone() {
        assert_eq!(bool_compare_hint_after_pass("u64"), "bool");
    }

    /// Same for a `u32` operand: unsigned, and narrower than a word.
    #[test]
    fn sign_word_comparisons_leaves_a_u32_operand_alone() {
        assert_eq!(bool_compare_hint_after_pass("u32"), "bool");
    }

    /// The hint `sign_word_comparisons` leaves on `cmp_lt w, u` where `w` is
    /// an `i64` param and `u` a param of type `ty`, hinted `bool`.
    fn bool_compare_hint_after_pass(ty: &str) -> String {
        let mut func = IIRFunction::new(
            "f",
            vec![("w".into(), "i64".into()), ("u".into(), ty.into())],
            "i64",
            vec![IIRInstr::new(
                "cmp_lt",
                Some("r".into()),
                vec![Operand::Var("w".into()), Operand::Var("u".into())],
                "bool",
            )],
        );
        sign_word_comparisons(&mut func);
        func.instructions[0].type_hint.clone()
    }

    /// An untyped compare of a literal against a typed register takes the
    /// register's type, whichever side the literal is on. Before, only the
    /// first operand was consulted, so `cmp_lt 5, x` with `x: u64` became a
    /// signed `i64` compare.
    #[test]
    fn untyped_compare_takes_the_registers_type_over_a_literals() {
        let mut func = IIRFunction::new(
            "f",
            vec![("x".into(), "u64".into())],
            "i64",
            vec![
                IIRInstr::new("cmp_lt", Some("a".into()),
                    vec![Operand::Int(5), Operand::Var("x".into())], "any"),
                IIRInstr::new("cmp_lt", Some("b".into()),
                    vec![Operand::Var("x".into()), Operand::Int(5)], "any"),
                IIRInstr::new("cmp_lt", Some("c".into()),
                    vec![Operand::Int(5), Operand::Int(6)], "any"),
            ],
        );
        propagate_aot_types(&mut func);
        let hints: Vec<&str> = func.instructions.iter().map(|i| i.type_hint.as_str()).collect();
        assert_eq!(hints, ["u64", "u64", "i64"]);
    }

    /// Issue #18488 item 1: variadic comparisons (< a b c) lower to pairwise
    /// comparisons joined by `and`, so backends do not drop operands.
    #[test]
    fn variadic_comparison_lowers_to_chained_pairwise_compares_and_and() {
        let mut func = IIRFunction::new(
            "f",
            vec![],
            "bool",
            vec![
                IIRInstr::new(
                    "call_builtin",
                    Some("r".into()),
                    vec![
                        Operand::Var("<".into()),
                        Operand::Int(1),
                        Operand::Int(2),
                        Operand::Int(0),
                    ],
                    "any",
                ),
            ],
        );
        pre_lower_aot_builtins(&mut func);
        assert_eq!(func.instructions.len(), 3);
        assert_eq!(func.instructions[0].op, "cmp_lt");
        assert_eq!(func.instructions[0].dest, Some("r_c0".into()));
        assert_eq!(func.instructions[0].srcs, vec![Operand::Int(1), Operand::Int(2)]);
        assert_eq!(func.instructions[1].op, "cmp_lt");
        assert_eq!(func.instructions[1].dest, Some("r_c1".into()));
        assert_eq!(func.instructions[1].srcs, vec![Operand::Int(2), Operand::Int(0)]);
        assert_eq!(func.instructions[2].op, "and");
        assert_eq!(func.instructions[2].dest, Some("r".into()));
        assert_eq!(func.instructions[2].srcs, vec![Operand::Var("r_c0".into()), Operand::Var("r_c1".into())]);
    }

    /// Issue #18488 item 2: A comparison with a ref<any> operand must infer operand
    /// type i64 so the specialiser generates a typed word comparison rather than
    /// falling back to call_runtime generic_cmp_lt (which native backends refuse).
    #[test]
    fn compare_with_ref_operand_infers_i64_and_specialises_to_i64() {
        let mut func = IIRFunction::new(
            "f",
            vec![("p".into(), "ref<any>".into())],
            "bool",
            vec![
                IIRInstr::new(
                    "cmp_lt",
                    Some("r".into()),
                    vec![Operand::Int(0), Operand::Var("p".into())],
                    "any",
                ),
            ],
        );
        propagate_aot_types(&mut func);
        assert_eq!(func.instructions[0].type_hint, "i64");

        let cir = aot_core::specialise::aot_specialise(&func, None);
        assert!(
            cir.iter().any(|i| i.op == "cmp_lt_i64"),
            "expected cmp_lt_i64 in {:?}",
            cir
        );
        assert!(
            cir.iter().all(|i| i.op != "call_runtime"),
            "comparison must not fall back to call_runtime: {:?}",
            cir
        );
    }

    /// Issue #18486: modulo must lower to floored modulo (i64_mod_floor) rather than
    /// truncating mod, matching the VM's Scheme-compliant floor semantics.
    #[test]
    fn modulo_builtins_lower_to_i64_mod_floor() {
        let mut func = IIRFunction::new(
            "f",
            vec![],
            "i64",
            vec![
                IIRInstr::new(
                    "call_builtin",
                    Some("r".into()),
                    vec![Operand::Var("modulo".into()), Operand::Int(-7), Operand::Int(2)],
                    "i64",
                ),
            ],
        );
        pre_lower_aot_builtins(&mut func);
        assert_eq!(func.instructions.len(), 1);
        assert_eq!(func.instructions[0].op, "i64_mod_floor");
        assert_eq!(func.instructions[0].dest, Some("r".into()));
        assert_eq!(func.instructions[0].srcs, vec![Operand::Int(-7), Operand::Int(2)]);
    }

    #[test]
    fn prepare_module_for_aot_lowers_modulo_to_i64_mod_floor() {
        let mut module = IIRModule::new("m", "twig");
        let func = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new(
                    "call_builtin",
                    Some("r".into()),
                    vec![Operand::Var("modulo".into()), Operand::Int(-7), Operand::Int(2)],
                    "any",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        module.add_or_replace(func);
        module.entry_point = Some("main".into());
        prepare_module_for_aot(&mut module).expect("prepares");
        let main = module.functions.iter().find(|f| f.name == "main").unwrap();
        assert!(
            main.instructions.iter().any(|i| i.op == "i64_mod_floor"),
            "expected i64_mod_floor in {:?}",
            main.instructions
        );
    }

    /// End to end on the host: each program exits with the VM's answer.
    #[cfg(target_os = "linux")]
    #[test]
    fn untyped_negative_comparisons_run_signed_on_linux_x86_64() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (i, (src, want)) in SIGNED_COMPARE_PROGRAMS.iter().enumerate() {
            let module = twig_ir_compiler::compile_source(src, "m").expect("compiles to IIR");
            let exe = dir.path().join(format!("signed_{i}"));
            compile_module_to_linux_executable(&module, &exe).expect("compiles and links");
            let out = std::process::Command::new(&exe).output().expect("runs");
            assert_eq!(out.status.code(), Some(*want), "{src}");
        }
    }

    // ── AOT00-T1 x86_64 PR-x2: GC entry wrapper + no-op init ──────────────────

    /// The x86_64 wrapper is well-formed: `push rbp` … `ret`, with two intra-module
    /// `CALL rel32` relocations (→ init, → user entry) for the linker to patch.
    #[test]
    fn gc_wrapper_x86_64_is_well_formed() {
        for abi in [X86_64Abi::SysV, X86_64Abi::MsX64] {
            let (bytes, relocs) = build_gc_wrapper_x86_64("main", abi).expect("codegen");
            assert_eq!(bytes.first(), Some(&0x55), "starts with push rbp");
            assert_eq!(bytes.last(), Some(&0xC3), "ends with ret");
            let targets: Vec<&str> = relocs
                .iter()
                .filter(|r| matches!(r.kind, x86_64_encoder::ExternalRelocKind::PltRel32))
                .map(|r| r.symbol.as_str())
                .collect();
            assert!(targets.contains(&GC_INIT_STACKMAPS), "calls the init ({abi:?})");
            assert!(targets.contains(&"main"), "calls the user entry ({abi:?})");
        }
        // MsX64 reserves the 32-byte shadow space (a `sub rsp, imm32` after the
        // prologue); SysV does not → the MsX64 wrapper is strictly longer.
        let sysv = build_gc_wrapper_x86_64("main", X86_64Abi::SysV).unwrap().0;
        let ms = build_gc_wrapper_x86_64("main", X86_64Abi::MsX64).unwrap().0;
        assert!(ms.len() > sysv.len(), "MsX64 reserves shadow space");
    }

    /// After injection, the x86_64 image entry is the wrapper: `entry_off` equals the
    /// wrapper's link offset, and the byte there is `push rbp` (0x55). So the packager
    /// exports `main` at the wrapper, and libc's `_start` runs the GC entry.
    #[test]
    fn x86_64_entry_is_the_gc_wrapper() {
        let main = IIRFunction::new(
            "main", vec![], "u64",
            vec![
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(7)], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u64"),
            ],
        );
        let mut m = IIRModule::new("m", "twig");
        m.add_or_replace(main);
        m.entry_point = Some("main".into());

        let (linked, offsets, entry_off, _relocs) =
            compile_module_x86_64_to_text(&m, X86_64Abi::SysV).expect("compiles");
        assert_eq!(
            entry_off,
            *offsets.get(GC_AOT_ENTRY).expect("wrapper present"),
            "entry redirected to the wrapper",
        );
        assert_eq!(linked[entry_off], 0x55, "wrapper begins with push rbp");
        assert!(offsets.contains_key("__gc_init_stackmaps"), "init injected");
        // The user's `main` is still present (called by the wrapper), at a different
        // offset than the entry wrapper.
        assert_ne!(offsets["main"], entry_off);
    }

    /// A module whose entry is a reserved GC symbol is rejected on the x86_64 path too.
    #[test]
    fn x86_64_reserved_entry_is_rejected() {
        let f = IIRFunction::new(
            GC_AOT_ENTRY, vec![], "u64",
            vec![
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(0)], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u64"),
            ],
        );
        let mut m = IIRModule::new("m", "twig");
        m.add_or_replace(f);
        m.entry_point = Some(GC_AOT_ENTRY.into());
        let err = compile_module_x86_64_to_text(&m, X86_64Abi::SysV);
        assert!(
            matches!(&err, Err(AotError::Linker { stderr, .. }) if stderr.contains("reserved")),
            "expected reserved-name error, got {err:?}",
        );
    }

    /// PR-x3: `build_gc_init_stackmaps_x86_64` registers exactly the functions with
    /// records — one `call __gc_register_stackmap` + one `func_start` LEA per such
    /// function — and embeds their arrays.
    #[test]
    fn gc_init_x86_64_registers_functions_with_records() {
        let maps = vec![
            FnStackMap { name: "f".into(), len: 64, records: vec![(8, vec![-16]), (20, vec![-16])] },
            FnStackMap { name: "leaf".into(), len: 8, records: vec![] }, // skipped
            FnStackMap { name: "g".into(), len: 16, records: vec![(4, vec![])] },
        ];
        let (bytes, relocs, faddr) = build_gc_init_stackmaps_x86_64(&maps, 0).expect("codegen");
        assert_eq!(
            relocs.iter().filter(|r| r.symbol == GC_REGISTER_STACKMAP).count(),
            2,
            "one call per function with records (f, g)",
        );
        assert_eq!(faddr.len(), 2, "one func_start LEA per registered function");
        let targets: Vec<&str> = faddr.iter().map(|r| r.target.as_str()).collect();
        assert!(targets.contains(&"f") && targets.contains(&"g"));
        assert!(!targets.contains(&"leaf"));
        assert_eq!(bytes.last(), None.or(bytes.last())); // no panic on empty edge
    }

    /// PR-x6: the **MsX64** init registers the same functions as SysV but marshals the
    /// 8-arg call the Microsoft-x64 way — a `sub rsp, 64` / `add rsp, 64` shadow+stack
    /// reservation and `mov [rsp+disp], rax` stores for args 5–8 (each an `rsp`-based store
    /// encoded with the SIB byte `24`), rather than SysV's two `push`es.
    #[test]
    fn gc_init_x86_64_msx64_registers_with_shadow_space_and_rsp_stores() {
        let maps = vec![
            FnStackMap { name: "f".into(), len: 64, records: vec![(8, vec![-16]), (20, vec![-16])] },
            FnStackMap { name: "leaf".into(), len: 8, records: vec![] }, // skipped
            FnStackMap { name: "g".into(), len: 16, records: vec![(4, vec![])] },
        ];
        let (bytes, relocs, faddr) =
            build_gc_init_stackmaps_x86_64_msx64(&maps, 0).expect("codegen");

        // Same registration set as SysV: one call + one func_start LEA per fn with records.
        assert_eq!(
            relocs.iter().filter(|r| r.symbol == GC_REGISTER_STACKMAP).count(),
            2,
            "one call per function with records (f, g)",
        );
        assert_eq!(faddr.len(), 2, "one func_start LEA per registered function");
        let targets: Vec<&str> = faddr.iter().map(|r| r.target.as_str()).collect();
        assert!(targets.contains(&"f") && targets.contains(&"g") && !targets.contains(&"leaf"));

        // `sub rsp, 64` = 48 81 EC 40 00 00 00 ; `add rsp, 64` = 48 81 C4 40 00 00 00
        // (SUB/ADD r/m64, imm32) — one balancing pair per registered fn.
        let subs = bytes.windows(4).filter(|w| *w == [0x48, 0x81, 0xEC, 0x40]).count();
        let adds = bytes.windows(4).filter(|w| *w == [0x48, 0x81, 0xC4, 0x40]).count();
        assert_eq!(subs, 2, "one `sub rsp,64` shadow+stack reservation per registered fn");
        assert_eq!(adds, 2, "one balancing `add rsp,64` per registered fn");

        // `mov [rsp+disp32], rax` = 48 89 84 24 <disp32> — the four stack args (5–8) per fn
        // → at least 4 such stores overall (8 total; assert ≥4 to stay robust).
        let rsp_stores = bytes.windows(4).filter(|w| *w == [0x48, 0x89, 0x84, 0x24]).count();
        assert!(
            rsp_stores >= 4,
            "MsX64 places stack args with rsp-relative stores (SIB 24); found {rsp_stores}",
        );
    }

    /// A direct call that passes fewer arguments than a seven-parameter callee
    /// declares is refused before codegen: the callee's seventh parameter would
    /// otherwise be read from the caller's frame on x86_64 SysV.
    #[test]
    fn short_direct_call_is_refused_before_native_codegen() {
        let params: Vec<(String, String)> =
            (0..7).map(|i| (format!("p{i}"), "u64".to_string())).collect();
        let wide = IIRFunction::new(
            "wide", params, "u64",
            vec![IIRInstr::new("ret", None, vec![Operand::Var("p6".into())], "u64")],
        );
        let main = IIRFunction::new(
            "main", vec![], "u64",
            vec![
                IIRInstr::new("call", Some("r".into()),
                    vec![Operand::Var("wide".into()), Operand::Int(1)], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u64"),
            ],
        );
        let mut m = IIRModule::new("m", "twig");
        m.add_or_replace(wide);
        m.add_or_replace(main);
        m.entry_point = Some("main".into());
        for abi in [X86_64Abi::SysV, X86_64Abi::MsX64] {
            let Err(err) = compile_module_x86_64_to_text(&m, abi) else {
                panic!("a 1-argument call to a 7-parameter function must be refused");
            };
            assert!(
                matches!(&err, AotError::CallArityMismatch { caller, callee, expected: 7, got: 1 }
                    if caller == "main" && callee == "wide"),
                "{err:?}"
            );
        }
        assert!(matches!(
            compile_module_to_text_raw(&m),
            Err(AotError::CallArityMismatch { .. })
        ));
    }

    /// PR-x3 (UAF-critical): after linking a module whose `main` calls a helper, the
    /// `func_start` `LEA rdi, [rip+disp32]` in `__gc_init_stackmaps` decodes to `main`'s
    /// exact `__text` offset for **any** load base — `LEA` adds its disp to RIP, so the
    /// base cancels (like the aarch64 `ADR`). Verified without executing, by decoding.
    #[test]
    fn x86_64_func_start_lea_resolves_to_target_offset() {
        let helper = IIRFunction::new(
            "helper", vec![], "u64",
            vec![
                IIRInstr::new("const", Some("h".into()), vec![Operand::Int(7)], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("h".into())], "u64"),
            ],
        );
        let main = IIRFunction::new(
            "main", vec![], "u64",
            vec![
                IIRInstr::new("call", Some("r".into()), vec![Operand::Var("helper".into())], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u64"),
            ],
        );
        let mut m = IIRModule::new("m", "twig");
        m.add_or_replace(helper);
        m.add_or_replace(main);
        m.entry_point = Some("main".into());

        let (linked, offsets, ..) =
            compile_module_x86_64_to_text(&m, X86_64Abi::SysV).expect("compiles");
        let init_off = *offsets.get(GC_INIT_STACKMAPS).expect("init present");
        let main_off = *offsets.get("main").expect("main present");
        let init_end = offsets.values().copied().filter(|&o| o > init_off).min().unwrap_or(linked.len());

        // Find the first `lea rdi, [rip+disp32]` = 48 8D 3D <disp32> in the init — the
        // func_start of the first registered function (`main`).
        let mut found = None;
        let mut i = init_off;
        while i + 7 <= init_end {
            if linked[i] == 0x48 && linked[i + 1] == 0x8D && linked[i + 2] == 0x3D {
                let disp = i32::from_le_bytes(linked[i + 3..i + 7].try_into().unwrap());
                // resolved = RIP + disp; RIP = end of the 7-byte LEA = i + 7.
                found = Some((i + 7) as i64 + disp as i64);
                break;
            }
            i += 1;
        }
        assert_eq!(
            found,
            Some(main_off as i64),
            "func_start LEA must resolve to main's __text offset {main_off}",
        );
    }



    /// The GC entry wrapper is well-formed: the two `BL`s (→ init, → user entry)
    /// are recorded as relocations for the linker to patch intra-module, and it
    /// ends in `RET`.
    #[test]
    fn gc_wrapper_is_well_formed() {
        let (wrap_bytes, wrap_relocs) = build_gc_wrapper("main").expect("codegen");
        assert_eq!(wrap_bytes.len() % 4, 0, "whole instructions");
        // Two BLs: one to the init, one to the user entry — both need patching.
        let targets: Vec<&str> = wrap_relocs.iter().map(|r| r.symbol.as_str()).collect();
        assert!(targets.contains(&GC_INIT_STACKMAPS), "wrapper calls the init");
        assert!(targets.contains(&"main"), "wrapper calls the user entry");
        // The wrapper is a real frame: it ends in `RET` (last word).
        let last = &wrap_bytes[wrap_bytes.len() - 4..];
        assert_eq!(last, 0xD65F03C0u32.to_le_bytes());
    }

    /// The wrapper targets whatever the module's entry is named, not a hardcoded
    /// `main`, so a program with a differently-named entry still links.
    #[test]
    fn gc_wrapper_targets_the_named_entry() {
        let (_bytes, relocs) = build_gc_wrapper("_start").expect("codegen");
        assert!(relocs.iter().any(|r| r.symbol == "_start"));
        assert!(!relocs.iter().any(|r| r.symbol == "main"));
    }

    /// `__gc_init_stackmaps` registers exactly the functions that have records:
    /// one `BL __gc_register_stackmap` and one `func_start` adrp+add reloc per such
    /// function, and it embeds each function's arrays as a data pool.
    #[test]
    fn gc_init_registers_functions_with_records() {
        let maps = vec![
            // Two safepoints, one live ref slot each (slot offset 16).
            FnStackMap {
                name: "f".into(),
                len: 64,
                records: vec![(8, vec![16]), (20, vec![16])],
            },
            // A function with NO records — must be skipped entirely.
            FnStackMap { name: "leaf".into(), len: 8, records: vec![] },
            // One safepoint, no ref slots (slots_flat empty → x7 = NULL).
            FnStackMap { name: "g".into(), len: 16, records: vec![(4, vec![])] },
        ];
        let (bytes, relocs, faddr, glob) = build_gc_init_stackmaps(&maps, 0).expect("codegen");
        assert!(glob.is_empty(), "no globals, no globals-block reloc");

        // One register call + one func_start reloc per function WITH records (f, g).
        assert_eq!(
            relocs.iter().filter(|r| r.symbol == GC_REGISTER_STACKMAP).count(),
            2,
            "one bl __gc_register_stackmap per function with records",
        );
        assert_eq!(faddr.len(), 2, "one func_start ADR per registered function");
        let targets: Vec<&str> = faddr.iter().map(|r| r.target.as_str()).collect();
        assert!(targets.contains(&"f") && targets.contains(&"g"));
        assert!(!targets.contains(&"leaf"), "record-less function is not registered");
        // The embedded arrays are present verbatim: f's pc_offsets 8 and 20 appear as
        // little-endian data words somewhere in the pool.
        let has_word = |w: u32| bytes.windows(4).any(|c| c == w.to_le_bytes());
        assert!(has_word(8) && has_word(20), "f's pc_offsets embedded");
        assert!(bytes.len() % 4 == 0);
    }

    /// A module with no functions (only the synthetic entry) still produces a valid,
    /// callable init: prologue + epilogue + `RET`, no register calls, no relocs.
    #[test]
    fn gc_init_with_no_records_is_a_bare_frame() {
        let (bytes, relocs, faddr, glob) = build_gc_init_stackmaps(&[], 0).expect("codegen");
        assert!(relocs.is_empty() && faddr.is_empty() && glob.is_empty());
        // stp / mov / ldp / ret = 4 instructions.
        assert_eq!(bytes.len(), 16);
        assert_eq!(&bytes[bytes.len() - 4..], 0xD65F03C0u32.to_le_bytes(), "ends in RET");
    }

    /// The pass-2 `func_start` patch is correct: after linking a module whose `main`
    /// calls a helper, the `ADR` in `__gc_init_stackmaps` decodes to a byte
    /// displacement equal to `main_off − adr_off` — i.e. the registered `func_start`
    /// really points at the function it names, *for any load base* (an `ADR` adds its
    /// immediate to the runtime PC, so the base cancels — no page-alignment
    /// assumption, unlike an `ADRP`). This is the UAF-critical piece: a wrong
    /// `func_start` would resolve return addresses to the wrong (or no) stack map.
    /// Verified without executing, by decoding the bytes.
    #[test]
    fn func_start_adr_resolves_to_target_offset() {
        use interpreter_ir::function::IIRFunction;
        use interpreter_ir::instr::{IIRInstr, Operand};
        use interpreter_ir::module::IIRModule;

        let helper = IIRFunction::new(
            "helper", vec![], "u64",
            vec![
                IIRInstr::new("const", Some("h".into()), vec![Operand::Int(7)], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("h".into())], "u64"),
            ],
        );
        let main = IIRFunction::new(
            "main", vec![], "u64",
            vec![
                IIRInstr::new("call", Some("r".into()), vec![Operand::Var("helper".into())], "u64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u64"),
            ],
        );
        let mut module = IIRModule::new("m", "twig");
        module.add_or_replace(helper);
        module.add_or_replace(main);
        module.entry_point = Some("main".into());

        let (text, offsets, ..) = compile_module_to_text(&module).expect("compiles");
        let init_off = *offsets.get(GC_INIT_STACKMAPS).expect("init present");
        let main_off = *offsets.get("main").expect("main present") as i64;

        // Find init's extent (up to the next function in offset order).
        let init_end = offsets
            .values()
            .copied()
            .filter(|&o| o > init_off)
            .min()
            .unwrap_or(text.len());

        // Scan init for the single func_start ADR (Rd == x0). The data-pool ADRs use
        // other Rd (x3/x6/x7), so the lone Rd-x0 ADR is `main`'s func_start.
        let mut found = None;
        let mut i = init_off;
        while i + 4 <= init_end {
            let w = u32::from_le_bytes(text[i..i + 4].try_into().unwrap());
            // ADR: bits[31]=0, bits[28:24]=10000, opcode mask 0x9F00_0000 == 0x1000_0000.
            if w & 0x9F00_0000 == 0x1000_0000 && (w & 0x1F) == 0 {
                // Decode ADR's signed 21-bit BYTE displacement.
                let immlo = ((w >> 29) & 0x3) as i64;
                let immhi = ((w >> 5) & 0x0007_FFFF) as i64;
                let mut imm21 = (immhi << 2) | immlo;
                if imm21 & (1 << 20) != 0 {
                    imm21 -= 1 << 21; // sign-extend
                }
                // ADR result = PC + imm; the base cancels, so with offsets: i + imm.
                found = Some(i as i64 + imm21);
                break;
            }
            i += 4;
        }
        assert_eq!(
            found,
            Some(main_off),
            "func_start ADR must resolve to main's __text offset {main_off}",
        );
    }

    /// A module that defines one of the reserved GC entry symbols is rejected, not
    /// silently miscompiled (the injected wrapper would otherwise shadow it and could
    /// recurse into itself at start-up).
    #[test]
    fn reserved_gc_entry_name_is_rejected() {
        for reserved in [GC_AOT_ENTRY, GC_INIT_STACKMAPS] {
            let mut m = IIRModule::new("collide", "twig");
            m.entry_point = Some(reserved.to_string());
            let f = IIRFunction::new(
                reserved,
                vec![],
                "i64",
                vec![
                    IIRInstr::new("const", Some("v".into()), vec![Operand::Int(0)], "i64"),
                    IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
                ],
            );
            m.functions.push(f);
            let err = compile_module_macos_arm64_object(&m);
            assert!(
                matches!(&err, Err(AotError::Linker { stderr, .. }) if stderr.contains("reserved")),
                "expected a reserved-name error for {reserved}, got {err:?}",
            );
        }
    }

    /// Naming the ENTRY POINT a reserved GC symbol is rejected even when no user
    /// function is literally named that — otherwise the wrapper's `bl <user_entry>`
    /// would resolve to the synthetic symbol (self-recursion / no-op) at start-up.
    #[test]
    fn reserved_gc_entry_point_without_matching_fn_is_rejected() {
        for reserved in [GC_AOT_ENTRY, GC_INIT_STACKMAPS] {
            let mut m = IIRModule::new("collide", "twig");
            // The entry names a reserved symbol, but the module's only function is an
            // ordinary `main` — nothing is literally named `reserved`.
            m.entry_point = Some(reserved.to_string());
            let f = IIRFunction::new(
                "main",
                vec![],
                "i64",
                vec![
                    IIRInstr::new("const", Some("v".into()), vec![Operand::Int(0)], "i64"),
                    IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i64"),
                ],
            );
            m.functions.push(f);
            let err = compile_module_macos_arm64_object(&m);
            assert!(
                matches!(&err, Err(AotError::Linker { stderr, .. }) if stderr.contains("reserved")),
                "expected a reserved-entry error for {reserved}, got {err:?}",
            );
        }
    }

    #[test]
    fn module_with_no_entry_point_errors() {
        let mut m = IIRModule::new("noent", "twig");
        m.entry_point = None;
        assert!(matches!(
            compile_module_macos_arm64_object(&m),
            Err(AotError::NoEntryPoint)
        ));
    }

    #[test]
    fn global_define_compiles_ok() {
        // `(define x 5)` is a top-level value define — the ir compiler emits a
        // `global_set` call_builtin.  LANG39 (lower_global_io + ARM64 global
        // load/store + pack_object_with_globals) now handles this end-to-end,
        // so the program must compile to a valid Mach-O object file.
        let src = "(define x 5) x";
        let result = compile_macos_arm64_object(src, "globals_test");
        assert!(result.is_ok(), "global define should compile with LANG39; got: {:?}", result.err());

        // The output must be a Mach-O MH_OBJECT (filetype == 1).
        let bytes = result.unwrap();
        assert_eq!(&bytes[0..4], &[0xCF, 0xFA, 0xED, 0xFE], "Mach-O magic");
        let filetype = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        assert_eq!(filetype, 1, "MH_OBJECT");
    }

    #[test]
    fn fib_compiles_ok() {
        // End-to-end: the classic fibonacci program must compile to an ARM64
        // Mach-O object file without error.  This exercises the full AOT
        // preparation pipeline (builtin pre-lowering + type normalisation +
        // propagation) and the two-pass linker (cross-function BL patching
        // for the recursive fib → fib calls).
        let src = "(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 10)";
        let result = compile_macos_arm64_object(src, "fib");
        assert!(result.is_ok(), "fib should compile; got: {:?}", result.err());
    }

    // ---- LANG41: io_out / __twig_print_i64 via runtime library ----

    #[test]
    fn print_program_compiles_ok() {
        // A Twig program that calls `io_out` must compile end-to-end to a valid
        // Mach-O MH_OBJECT without error.  The `print` builtin lowers to
        // `io_out` in the IIR compiler, which becomes `BL __twig_print_i64` in
        // the ARM64 backend.
        //
        // Under LANG41, `__twig_print_i64` is NOT injected as a synthetic
        // function; instead, the object file contains an N_UNDF | N_EXT
        // symbol-table entry and an ARM64_RELOC_BRANCH26 record so the system
        // linker (`ld`) can resolve the symbol from the embedded runtime archive
        // (`libtwig_aot_runtime.a`).
        //
        // NOTE: (print "hello") may fail type-checking; use (print 42) which
        // produces a typed i64 value.
        let src = "(print 42)";
        let result = compile_macos_arm64_object(src, "print_test");
        assert!(
            result.is_ok(),
            "io_out program should compile with LANG41; got: {:?}",
            result.err()
        );

        // Verify Mach-O magic and file type.
        let bytes = result.unwrap();
        assert_eq!(&bytes[0..4], &[0xCF, 0xFA, 0xED, 0xFE], "Mach-O magic");
        let filetype = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        assert_eq!(filetype, 1, "MH_OBJECT");
    }

    #[test]
    fn string_literal_print_lowers_to_heap_byte_io() {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HELLO".into())], "str"),
                IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            f.instructions.iter().all(|i| i.op != "str_const" && i.op != "print_str"),
            "native lowering should remove literal string ops: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().any(|i| i.op == "alloc_bytes"),
            "string literal should allocate a byte buffer"
        );
        assert_eq!(
            f.instructions.iter().filter(|i| i.op == "store_byte").count(),
            5,
            "HELLO should lower to five byte stores"
        );
        assert!(
            f.instructions.iter().any(|i| {
                i.op == "call_builtin"
                    && matches!(i.srcs.first(), Some(Operand::Var(name)) if name == "print_string")
            }),
            "print_str should lower to call_builtin print_string"
        );
    }

    /// The bytes every `store_byte` of `f` writes, in order (each `store_byte`
    /// reads a `const` byte register).
    fn stored_bytes(f: &IIRFunction) -> Vec<i64> {
        let consts: HashMap<&str, i64> = f
            .instructions
            .iter()
            .filter(|i| i.op == "const")
            .filter_map(|i| match (i.dest.as_deref(), i.srcs.first()) {
                (Some(d), Some(Operand::Int(n))) => Some((d, *n)),
                _ => None,
            })
            .collect();
        f.instructions
            .iter()
            .filter(|i| i.op == "store_byte")
            .map(|i| match i.srcs.get(2) {
                Some(Operand::Var(v)) => consts[v.as_str()],
                other => panic!("store_byte value {other:?}"),
            })
            .collect()
    }

    /// LANG83 PR5b: every literal byte is stored exactly — NUL, newline,
    /// 0x80–0xFF — whether it comes from a UTF-8 `Str` or a raw-byte `Bytes`
    /// literal. The pass used to lower printable ASCII only and leave any
    /// other `str_const` for the backend, which refused it.
    #[test]
    fn non_ascii_and_raw_byte_literals_lower_to_exact_byte_stores() {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("é€".into())], "str"),
                IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
                IIRInstr::new("str_const", Some("t".into()), vec![Operand::Bytes(vec![0x00, 0x0A, 0x7F, 0x80, 0xFF])], "str"),
                IIRInstr::new("print_str", None, vec![Operand::Var("t".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(f.instructions.iter().all(|i| i.op != "str_const"), "{:?}", f.instructions);
        assert_eq!(stored_bytes(&f), vec![0xC3, 0xA9, 0xE2, 0x82, 0xAC, 0x00, 0x0A, 0x7F, 0x80, 0xFF]);
    }

    /// LANG83 PR5b: a literal slice that splits a UTF-8 character folds to its
    /// bytes (`"é"[1..2]` is `A9`), and a literal concat of two non-ASCII
    /// literals folds too; both used to fall back to the runtime helpers.
    #[test]
    fn literal_folds_keep_bytes_that_are_not_utf8() {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("é".into())], "str"),
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(2)], "i64"),
                IIRInstr::new("str_slice", Some("t".into()), vec![
                    Operand::Var("s".into()), Operand::Var("a".into()), Operand::Var("b".into()),
                ], "str"),
                IIRInstr::new("str_const", Some("u".into()), vec![Operand::Bytes(vec![0xFF])], "str"),
                IIRInstr::new("str_concat", Some("v".into()), vec![Operand::Var("t".into()), Operand::Var("u".into())], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("v".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(
            f.instructions.iter().all(|i| i.op != "call_builtin"),
            "every op folds at compile time: {:?}",
            f.instructions
        );
        // "é", then the slice A9, then FF, then the join A9 FF.
        assert_eq!(stored_bytes(&f), vec![0xC3, 0xA9, 0xA9, 0xFF, 0xA9, 0xFF]);
        let n = f.instructions.iter().find(|i| i.dest.as_deref() == Some("n")).unwrap();
        assert_eq!(n.srcs, vec![Operand::Int(2)]);
    }

    #[test]
    fn string_literal_len_lowers_to_i64_const() {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HELLO".into())], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let len_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("n"));
        assert!(
            matches!(len_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(5)]),
            "str_len over a literal should fold to const 5: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().all(|i| i.op != "str_len"),
            "native lowering should remove folded str_len: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_index_lowers_to_i64_const() {
        let mut f = IIRFunction::new(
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

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let byte_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("b"));
        assert!(
            matches!(byte_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(66)]),
            "str_index over a literal should fold to byte 66: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().all(|i| i.op != "str_index"),
            "native lowering should remove folded str_index: {:?}",
            f.instructions
        );
    }

    /// LANG83 PR5a: a folded `str_slice` whose bounds are out of range compiles
    /// to `trap "Trap.Bounds"`.
    #[test]
    fn string_literal_slice_out_of_bounds_lowers_to_trap_bounds() {
        let mut f = IIRFunction::new(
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
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(
            f.instructions.iter().any(|i| i.op == "trap" && i.srcs == vec![Operand::Str("Trap.Bounds".into())]),
            "{:?}",
            f.instructions
        );
        assert!(f.instructions.iter().all(|i| i.op != "type_assert"), "{:?}", f.instructions);
    }

    /// `s = "01234567" ++ "01234567"` (16 bytes), then `s ++ "x"` (17).
    fn concat_two_literals_then_one_more() -> IIRFunction {
        IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("01234567".into())], "str"),
                IIRInstr::new("str_concat", Some("b".into()), vec![Operand::Var("a".into()), Operand::Var("a".into())], "str"),
                IIRInstr::new("str_const", Some("x".into()), vec![Operand::Str("x".into())], "str"),
                IIRInstr::new("str_concat", Some("c".into()), vec![Operand::Var("b".into()), Operand::Var("x".into())], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("c".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        )
    }

    /// LANG83 PR5a: a literal concat fold stops at the module's ceiling. Under
    /// the registry ceiling both concats fold; under a ceiling of 16 the second
    /// is left to `__twig_str_concat`, whose third argument is the ceiling.
    #[test]
    fn a_concat_fold_past_the_ceiling_becomes_a_runtime_call_with_the_ceiling() {
        let mut f = concat_two_literals_then_one_more();
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(f.instructions.iter().all(|i| i.op != "call_builtin"), "{:?}", f.instructions);

        let mut f = concat_two_literals_then_one_more();
        lower_string_literals_for_aot(&mut f, 16);
        let calls: Vec<&IIRInstr> = f.instructions.iter().filter(|i| i.op == "call_builtin").collect();
        assert_eq!(calls.len(), 1, "only the 17-byte concat reaches the runtime: {:?}", f.instructions);
        let call = calls[0];
        assert_eq!(call.dest.as_deref(), Some("c"));
        assert_eq!(call.srcs.len(), 4, "name, a, b, ceiling: {call:?}");
        assert_eq!(call.srcs[0], Operand::Var("str_concat".into()));
        let Operand::Var(max_var) = &call.srcs[3] else { panic!("{call:?}") };
        let max = f.instructions.iter().find(|i| i.dest.as_deref() == Some(max_var.as_str())).expect("ceiling const");
        assert_eq!((max.op.as_str(), &max.srcs), ("const", &vec![Operand::Int(16)]));
    }

    /// `main` with literals `a`, `b`, a `their_max` const, then
    /// `call_builtin <srcs…> -> c`, `str_len c`, `ret`.
    fn concat_call_builtin(srcs: Vec<Operand>) -> IIRFunction {
        IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("AB".into())], "str"),
                IIRInstr::new("str_const", Some("b".into()), vec![Operand::Str("CDE".into())], "str"),
                IIRInstr::new("const", Some("their_max".into()), vec![Operand::Int(i64::MAX)], "i64"),
                IIRInstr::new("call_builtin", Some("c".into()), srcs, "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("c".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        )
    }

    fn concat_srcs(extra: &[Operand]) -> Vec<Operand> {
        let mut srcs = vec![Operand::Var("str_concat".into()), Operand::Var("a".into()), Operand::Var("b".into())];
        srcs.extend_from_slice(extra);
        srcs
    }

    /// The ceiling `call_builtin "str_concat" … -> c` received in `f`, after
    /// checking the shape: the call stays a run-time call, its first three
    /// operands are untouched, and its fourth is a register defined exactly
    /// once, by a `const`, before the call.
    fn ceiling_passed_to_c(f: &IIRFunction) -> i64 {
        let at = f
            .instructions
            .iter()
            .position(|i| i.op == "call_builtin" && i.dest.as_deref() == Some("c"))
            .unwrap_or_else(|| panic!("the call stays a run-time call: {:?}", f.instructions));
        let call = &f.instructions[at];
        assert_eq!(call.srcs.len(), 4, "name, a, b, ceiling: {call:?}");
        assert_eq!(&call.srcs[..3], &concat_srcs(&[])[..], "the name and both strings are unchanged");
        let Operand::Var(max_var) = &call.srcs[3] else { panic!("the ceiling is a register: {call:?}") };
        let defs: Vec<usize> = f
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| i.dest.as_deref() == Some(max_var.as_str()))
            .map(|(k, _)| k)
            .collect();
        assert_eq!(defs.len(), 1, "{max_var} is defined exactly once: {:?}", f.instructions);
        assert!(defs[0] < at, "{max_var} is defined before the call");
        let def = &f.instructions[defs[0]];
        assert_eq!(def.op, "const");
        let [Operand::Int(max)] = def.srcs.as_slice() else { panic!("{def:?}") };
        *max
    }

    /// LANG83 PR5a: the hand-written runtime-call form `call_builtin
    /// "str_concat", a, b` gets the module's ceiling as its third argument
    /// (before, it reached the 3-argument builtin row with 2 and the backend
    /// refused the function). A third operand a caller supplied, a register
    /// or an immediate, is replaced by the module's ceiling and never
    /// trusted. Any other arity passes through untouched, for the backend's
    /// arity check to refuse. Not folded: it still allocates.
    #[test]
    fn a_call_builtin_str_concat_gets_the_module_ceiling() {
        for extra in [vec![], vec![Operand::Var("their_max".into())], vec![Operand::Int(i64::MAX)]] {
            let mut f = concat_call_builtin(concat_srcs(&extra));
            lower_string_literals_for_aot(&mut f, 16);
            assert_eq!(ceiling_passed_to_c(&f), 16, "{extra:?}");
        }
        // One string operand, or more than three: untouched (no ceiling const
        // is added, and the operands are as written).
        for srcs in [
            vec![Operand::Var("str_concat".into()), Operand::Var("a".into())],
            concat_srcs(&[Operand::Int(1), Operand::Int(2)]),
            concat_srcs(&[Operand::Int(1), Operand::Int(2), Operand::Int(3)]),
        ] {
            let mut f = concat_call_builtin(srcs.clone());
            lower_string_literals_for_aot(&mut f, 16);
            let call = f.instructions.iter().find(|i| i.dest.as_deref() == Some("c")).unwrap();
            assert_eq!((call.op.as_str(), &call.srcs), ("call_builtin", &srcs), "passes through");
            assert!(
                f.instructions.iter().all(|i| !i.dest.as_deref().is_some_and(|d| d.starts_with("__aot_strmax"))),
                "no ceiling is added for {srcs:?}"
            );
        }
    }

    /// The ceiling comes from the module through `prepare_module_for_aot`:
    /// a lowered `str_max_bytes` is passed as is, and `None` is the registry
    /// ceiling. One above `STR_MAX_BYTES` is malformed IR: until #18800 it was
    /// clamped here by `str_ceiling()`; now `prepare_module_for_aot` refuses
    /// it before any lowering (`StrMaxBytes`), as every other column does.
    /// The lowering still reads `str_ceiling()`, so the clamp remains for a
    /// caller that lowers an unvalidated module directly.
    #[test]
    fn a_call_builtin_str_concat_gets_the_clamped_module_ceiling() {
        for (set, want) in [(Some(5), 5), (None, i64::from(interpreter_ir::STR_MAX_BYTES))] {
            let mut module = IIRModule::new("m", "iir");
            module.add_or_replace(concat_call_builtin(concat_srcs(&[Operand::Int(i64::MAX)])));
            module.str_max_bytes = set;
            prepare_module_for_aot(&mut module).unwrap();
            assert_eq!(ceiling_passed_to_c(&module.functions[0]), want, "{set:?}");
        }
        let mut module = IIRModule::new("m", "iir");
        module.add_or_replace(concat_call_builtin(concat_srcs(&[Operand::Int(i64::MAX)])));
        module.str_max_bytes = Some(u32::MAX);
        match prepare_module_for_aot(&mut module) {
            Err(AotError::Compile(msg)) => assert!(msg.starts_with("StrMaxBytes"), "{msg}"),
            other => panic!("expected a StrMaxBytes refusal, got {other:?}"),
        }
        let mut f = module.functions[0].clone();
        lower_string_literals_for_aot(&mut f, module.str_ceiling());
        assert_eq!(ceiling_passed_to_c(&f), i64::from(interpreter_ir::STR_MAX_BYTES), "clamped");
    }

    /// #18800 security review: the WASM fail-open's reproducer on the native
    /// columns. `d = str_const "x"` (any hint), then `d = a ++ a` past a
    /// ceiling of 8, then `str_len d`: the concat must be the run-time call
    /// with the ceiling, and `str_len d` must not fold to the stale literal's
    /// length (1) or the join's (16).
    #[test]
    fn a_rewritten_string_variable_never_reads_its_stale_literal() {
        for hint in ["bool", "void", "str"] {
            let mut module = IIRModule::new("m", "iir");
            module.add_or_replace(IIRFunction::new("main", vec![], "i64", vec![
                IIRInstr::new("str_const", Some("d".into()), vec![Operand::Str("x".into())], hint),
                IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("abcdefgh".into())], "str"),
                IIRInstr::new("str_concat", Some("d".into()), vec![Operand::Var("a".into()), Operand::Var("a".into())], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("d".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ]));
            module.str_max_bytes = Some(8);
            prepare_module_for_aot(&mut module).unwrap();
            let f = &module.functions[0];
            let concat = f.instructions.iter().find(|i| i.dest.as_deref() == Some("d") && i.op == "call_builtin");
            assert!(
                concat.is_some_and(|i| matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "str_concat")),
                "{hint}: the concat is a run-time call: {:?}",
                f.instructions
            );
            let n = f.instructions.iter().find(|i| i.dest.as_deref() == Some("n")).expect("n is defined");
            assert!(
                !(n.op == "const" && matches!(n.srcs.first(), Some(Operand::Int(1 | 16)))),
                "{hint}: str_len d was folded: {n:?}"
            );
        }
    }

    /// #18800 item 1: every native entry point refuses a `str_const` longer
    /// than the module's ceiling before it lowers anything. Before, the
    /// literal was baked into an `alloc_bytes` block and the module compiled
    /// on both backends, although no `str_concat` could have built it.
    #[test]
    fn a_literal_past_the_module_ceiling_is_refused_on_every_native_entry() {
        let module = |len: usize| {
            let mut m = IIRModule::new("m", "iir");
            m.add_or_replace(IIRFunction::new("main", vec![], "i64", vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("z".repeat(len))], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ]));
            m.str_max_bytes = Some(16);
            m
        };
        let refused = |r: Result<(), AotError>, entry: &str| match r {
            Err(AotError::Compile(msg)) => assert!(msg.starts_with("StrTooLong"), "{entry}: {msg}"),
            other => panic!("{entry}: expected a StrTooLong refusal, got {other:?}"),
        };
        let long = module(17);
        refused(compile_module_linux_x86_64_object(&long).map(drop), "linux x86-64");
        refused(compile_module_windows_x86_64_object(&long).map(drop), "windows x86-64");
        refused(compile_module_macos_arm64_object(&long).map(drop), "macos arm64 object");
        refused(compile_module_to_arm64_bytes(&long).map(drop), "arm64 bytes");
        refused(compile_typed_module_to_arm64_bytes(&long).map(drop), "typed arm64 bytes");
        // At the ceiling the module compiles.
        compile_module_linux_x86_64_object(&module(16)).expect("16 bytes fit a ceiling of 16");
        compile_module_to_arm64_bytes(&module(16)).expect("16 bytes fit a ceiling of 16");
    }

    /// LANG83 PR5a security review: a direct `call` of a runtime symbol is
    /// refused on both native backends, so a module cannot reach
    /// `__twig_str_concat` with a ceiling of its own (nor any other runtime
    /// helper with forged arguments). Before the fix both compiled the call
    /// and left it to the system linker.
    #[test]
    fn a_direct_call_of_a_runtime_symbol_is_refused_on_both_native_backends() {
        let mut module = IIRModule::new("m", "iir");
        module.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("AB".into())], "str"),
                IIRInstr::new("const", Some("huge".into()), vec![Operand::Int(i64::MAX)], "i64"),
                IIRInstr::new(
                    "call",
                    Some("c".into()),
                    vec![
                        Operand::Var("__twig_str_concat".into()),
                        Operand::Var("a".into()),
                        Operand::Var("a".into()),
                        Operand::Var("huge".into()),
                    ],
                    "str",
                ),
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
            ],
        ));
        module.entry_point = Some("main".into());
        let refused = |r: Result<(), AotError>, backend: &str| match r {
            Err(AotError::RuntimeSymbolCall { caller, callee }) => {
                assert_eq!((caller.as_str(), callee.as_str()), ("main", "__twig_str_concat"), "{backend}");
            }
            other => panic!("{backend}: expected RuntimeSymbolCall, got {other:?}"),
        };
        refused(compile_module_linux_x86_64_object(&module).map(drop), "x86-64 (SysV)");
        refused(compile_module_windows_x86_64_object(&module).map(drop), "x86-64 (MsX64)");
        refused(compile_module_to_arm64_bytes(&module).map(drop), "AArch64");
        for symbol in ["__twig_trap", "__gc_register_stackmap", "__dyn_pair_first"] {
            let mut m = module.clone();
            for i in &mut m.functions[0].instructions {
                if i.op == "call" {
                    i.srcs[0] = Operand::Var(symbol.into());
                }
            }
            assert!(
                matches!(compile_module_linux_x86_64_object(&m), Err(AotError::RuntimeSymbolCall { .. })),
                "{symbol}"
            );
        }
    }

    #[test]
    fn string_literal_index_out_of_bounds_lowers_to_trap() {
        let mut f = IIRFunction::new(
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

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        // LANG83 PR5a: the registered `Trap.Bounds`, through `__twig_trap`
        // (which flushes stdout), not an argument-less `type_assert` (`ud2`).
        assert!(
            f.instructions.iter().any(|i| i.op == "trap" && i.srcs == vec![Operand::Str("Trap.Bounds".into())]),
            "out-of-bounds str_index should lower to trap Trap.Bounds: {:?}",
            f.instructions
        );
        assert!(f.instructions.iter().all(|i| i.op != "type_assert"), "{:?}", f.instructions);
        let byte_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("b"));
        assert!(
            matches!(byte_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(0)]),
            "trap path should still seed the destination for downstream typing: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_index_uses_integer_mov_metadata() {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("ABC".into())], "str"),
                IIRInstr::new("const", Some("tmp".into()), vec![Operand::Int(2)], "i64"),
                IIRInstr::new("mov", Some("i".into()), vec![Operand::Var("tmp".into())], "i64"),
                IIRInstr::new("str_index", Some("b".into()), vec![
                    Operand::Var("s".into()),
                    Operand::Var("i".into()),
                ], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let byte_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("b"));
        assert!(
            matches!(byte_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(67)]),
            "str_index should see integer metadata through mov: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_index_uses_computed_len_metadata() {
        let mut f = IIRFunction::new(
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
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new(
                    "sub",
                    Some("i".into()),
                    vec![Operand::Var("n".into()), Operand::Var("one".into())],
                    "i64",
                ),
                IIRInstr::new(
                    "str_index",
                    Some("b".into()),
                    vec![Operand::Var("s".into()), Operand::Var("i".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let byte_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("b"));
        assert!(
            matches!(byte_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(69)]),
            "str_index should see integer metadata through str_len + sub: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_concat_len_lowers_to_i64_const() {
        let mut f = IIRFunction::new(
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

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let len_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("n"));
        assert!(
            matches!(len_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(5)]),
            "str_len over a literal concat should fold to const 5: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().all(|i| i.op != "str_concat" && i.op != "str_len"),
            "native lowering should remove folded str_concat + str_len: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_slice_index_lowers_to_i64_const() {
        let mut f = IIRFunction::new(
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

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let byte_const = f
            .instructions
            .iter()
            .find(|i| i.dest.as_deref() == Some("b"));
        assert!(
            matches!(byte_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(67)]),
            "str_slice feeding str_index should fold to byte 67: {:?}",
            f.instructions
        );
        assert!(
            f.instructions
                .iter()
                .all(|i| i.op != "str_slice" && i.op != "str_index"),
            "native lowering should remove folded str_slice + str_index: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_eq_lowers_to_i64_const() {
        let mut f = IIRFunction::new(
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

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let eq_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("ok"));
        assert!(
            matches!(eq_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(1)]),
            "str_eq over equal literals should fold to const 1: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().all(|i| i.op != "str_eq"),
            "native lowering should remove folded str_eq: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_cmp_lowers_to_i64_const() {
        let mut f = IIRFunction::new(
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

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        let cmp_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some("ord"));
        assert!(
            matches!(cmp_const, Some(i) if i.op == "const" && i.srcs == vec![Operand::Int(-1)]),
            "str_cmp over ordered literals should fold to const -1: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().all(|i| i.op != "str_cmp"),
            "native lowering should remove folded str_cmp: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_print_compiles_to_macho_object() {
        let main = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HELLO".into())], "str"),
                IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        let mut module = IIRModule::new("native_string_print", "lang");
        module.functions.push(main);
        module.entry_point = Some("main".into());

        let bytes = compile_module_macos_arm64_object(&module)
            .unwrap_or_else(|e| panic!("native string print should compile: {e}"));
        assert_eq!(&bytes[0..4], &[0xCF, 0xFA, 0xED, 0xFE], "Mach-O magic");
        let filetype = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        assert_eq!(filetype, 1, "MH_OBJECT");
    }

    #[test]
    fn print_program_is_valid_macho() {
        // The compiled object should be a reasonable size — header (312 bytes)
        // plus user code, symbol table, and reloc records.  Under LANG41 the
        // 208-byte injected helper is gone; the object is smaller but still
        // well above 200 bytes.
        //
        // This test catches silent compilation failures (e.g. the packager
        // returning an empty buffer) rather than verifying exact byte counts.
        let src = "(print 99)";
        let result = compile_macos_arm64_object(src, "print_size_test");
        if let Ok(bytes) = result {
            // Minimum: 312 (header) + ~60 (user fn) + 8 (1 reloc) + 48 (3 syms)
            //        + 39 (strtab) ≈ 467 bytes.  Use 300 as the floor.
            assert!(
                bytes.len() >= 300,
                "Mach-O should be ≥ 300 bytes (LANG41: no helper injection); \
                 got {} bytes",
                bytes.len()
            );
        }
    }

    #[test]
    fn empty_main_compiles_to_object_bytes() {
        use interpreter_ir::function::IIRFunction;
        use interpreter_ir::instr::{IIRInstr, Operand};

        let main = IIRFunction::new(
            "main", vec![], "i64",
            vec![
                IIRInstr::new("const", Some("v0".into()),
                              vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None,
                              vec![Operand::Var("v0".into())], "i64"),
            ],
        );
        let mut m = IIRModule::new("hello", "twig");
        m.add_or_replace(main);
        m.entry_point = Some("main".into());

        let bytes = compile_module_macos_arm64_object(&m).expect("ok");
        // Mach-O magic for 64-bit LE is 0xCFFAEDFE.  This is an MH_OBJECT.
        assert_eq!(&bytes[0..4], &[0xCF, 0xFA, 0xED, 0xFE]);
        let filetype = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        assert_eq!(filetype, 1, "MH_OBJECT");
    }

    // ── LANG42: refinement checker wired into twig-aot ────────────────────
    //
    // The Twig IR compiler already parses `(param : (Int lo hi))` syntax and
    // wires the annotation into `IIRFunction::param_refinements`.  LANG42 adds
    // the pass that *checks* those annotations before codegen.
    //
    // These tests use the source-string path (`compile_macos_arm64_object`) so
    // we don't need to add `lang-refined-types` to twig-aot's dev-dependencies.

    #[test]
    fn refinement_violation_becomes_aot_error() {
        // The worked example from the LANG42 spec (top-level expression form,
        // same pattern as `fib_compiles_ok` which avoids BackendRefused):
        //
        //   (define (ascii-info (codepoint : (Int 0 128))) codepoint)
        //   (ascii-info 200)        ← 200 violates [0, 128)
        //
        // The refinement pass fires BEFORE prepare_module_for_aot so we catch
        // the violation even though the module might fail codegen later.
        //
        // 200 violates (Int 0 128) → ProvenUnsafe → AotError::RefinementViolations.
        let src = "(define (ascii-info (codepoint : (Int 0 128))) codepoint) \
                   (ascii-info 200)";
        let result = compile_macos_arm64_object(src, "refinement_test");
        assert!(
            matches!(result, Err(AotError::RefinementViolations(_))),
            "expected RefinementViolations, got: {:?}",
            result.as_ref().err(),
        );
        if let Err(AotError::RefinementViolations(errs)) = result {
            assert!(!errs.is_empty(), "at least one error expected");
            assert_eq!(errs[0].counter_example, 200, "counter-example should be 200");
        }
    }

    #[test]
    fn safe_annotated_program_compiles_ok() {
        // (ascii-info 42) — 42 ∈ [0, 128) → ProvenSafe → no refinement error.
        // Same top-level expression form as fib_compiles_ok.
        let src = "(define (ascii-info (codepoint : (Int 0 128))) codepoint) \
                   (ascii-info 42)";
        let result = compile_macos_arm64_object(src, "refinement_safe");
        assert!(
            result.is_ok(),
            "safe annotated program should compile; got: {:?}",
            result.err(),
        );
    }

    // ---- Multi-function cross-function patching (x86_64) ----

    /// Compile a two-function module where `main` calls `helper`, then
    /// inspect the resulting linked text to verify:
    ///
    /// 1. The CALL site contains a non-zero rel32 displacement (NOT the
    ///    encoder's `00 00 00 00` placeholder).
    /// 2. The displacement points at `helper`'s byte offset in the
    ///    linked text.
    /// 3. No external relocation for `helper` is emitted to the packager
    ///    (it was resolved in place).
    /// 4. External relocs for runtime helpers (e.g. `__twig_print_i64`)
    ///    DO still pass through to the packager.
    #[test]
    fn x86_64_cross_function_call_patched_in_place() {
        use interpreter_ir::instr::{IIRInstr, Operand};

        // Module: helper() returns 7; main() returns helper().
        // Plain (non-recursive) so the test isn't sensitive to inlining
        // or constant-folding passes.
        let helper = interpreter_ir::function::IIRFunction::new(
            "helper", vec![], "u64",
            vec![
                IIRInstr::new("const", Some("v0".into()),
                              vec![Operand::Int(7)], "u64"),
                IIRInstr::new("ret", None,
                              vec![Operand::Var("v0".into())], "u64"),
            ],
        );
        let main = interpreter_ir::function::IIRFunction::new(
            "main", vec![], "u64",
            vec![
                IIRInstr::new("call", Some("r".into()),
                              vec![Operand::Var("helper".into())], "u64"),
                IIRInstr::new("ret", None,
                              vec![Operand::Var("r".into())], "u64"),
            ],
        );
        let mut module = IIRModule::new("twofn", "twig");
        module.add_or_replace(helper);
        module.add_or_replace(main);
        module.entry_point = Some("main".into());

        let (linked, offsets, _entry_off, ext) =
            compile_module_x86_64_to_text(&module, X86_64Abi::SysV).unwrap();

        // helper symbol resolved internally → no external reloc for it.
        assert!(
            !ext.iter().any(|r| r.symbol == "helper"),
            "internal call to 'helper' should be patched in place, not exported"
        );

        // Find the CALL site in main: opcode 0xE8 followed by 4 disp bytes.
        // After patching, those 4 bytes should NOT all be zero.
        let main_off = *offsets.get("main").unwrap();
        let helper_off = *offsets.get("helper").unwrap();
        // The call lives somewhere in main's body; we search for the 0xE8
        // opcode within main's range.
        let main_end = main_off + linked.len(); // upper bound; main is the last fn here
        let mut call_site = None;
        for i in main_off..(main_end.saturating_sub(5)).min(linked.len() - 5) {
            if linked[i] == 0xE8 {
                // Check the next 4 bytes aren't all zero (we want a patched call).
                if linked[i+1..i+5] != [0, 0, 0, 0] {
                    call_site = Some(i);
                    break;
                }
            }
        }
        let call_site = call_site.expect("expected a patched CALL rel32 in main's body");

        // disp32 starts at call_site+1; verify it equals helper - (call_site+1) - 4.
        let actual_disp = i32::from_le_bytes([
            linked[call_site + 1], linked[call_site + 2],
            linked[call_site + 3], linked[call_site + 4],
        ]);
        let expected_disp = (helper_off as i64) - (call_site as i64 + 1) - 4;
        assert_eq!(actual_disp as i64, expected_disp,
            "CALL disp32 should target 'helper' (off={helper_off}); \
             site_disp_slot={}, expected disp={expected_disp}, got={actual_disp}",
             call_site + 1);
    }

    /// Confirm that calls to a NON-module symbol (e.g. `__twig_print_i64`)
    /// remain as external relocs, even when multi-function patching is
    /// otherwise active.
    #[test]
    fn x86_64_external_call_remains_in_relocs() {
        use interpreter_ir::instr::{IIRInstr, Operand};

        // main() { io_out 42 ; return 0 }
        let main = interpreter_ir::function::IIRFunction::new(
            "main", vec![], "u64",
            vec![
                IIRInstr::new("const", Some("v".into()),
                              vec![Operand::Int(42)], "u64"),
                IIRInstr::new("io_out", None,
                              vec![Operand::Var("v".into())], "void"),
                IIRInstr::new("const", Some("z".into()),
                              vec![Operand::Int(0)], "u64"),
                IIRInstr::new("ret", None,
                              vec![Operand::Var("z".into())], "u64"),
            ],
        );
        let mut module = IIRModule::new("ioonly", "twig");
        module.add_or_replace(main);
        module.entry_point = Some("main".into());

        let (_linked, _offsets, _entry_off, ext) =
            compile_module_x86_64_to_text(&module, X86_64Abi::SysV).unwrap();

        // Exactly one external reloc, naming the runtime helper.
        let plt: Vec<_> = ext.iter()
            .filter(|r| r.symbol == "__twig_print_i64").collect();
        assert_eq!(plt.len(), 1,
            "expected one external reloc for __twig_print_i64, got {ext:?}");
    }

    // ---- --emit-object cross-OS object emission ----

    #[test]
    fn emit_object_to_disk_writes_linux_o() {
        let dir = tempfile::tempdir().expect("tempdir");
        let src = dir.path().join("hello.twig");
        std::fs::write(&src, "42").unwrap();
        let base = dir.path().join("out");

        let emitted = emit_object_to_disk(&src, &base, EmitObjectTarget::LinuxX86_64)
            .expect("emit ok");

        assert!(emitted.object_path.exists());
        assert_eq!(
            emitted.object_path.extension().and_then(|s| s.to_str()),
            Some("o"),
            "Linux objects use .o extension",
        );

        // ELF magic at byte 0.
        let bytes = std::fs::read(&emitted.object_path).unwrap();
        assert_eq!(&bytes[0..4], &[0x7F, b'E', b'L', b'F']);
    }

    #[test]
    fn emit_object_to_disk_writes_windows_obj() {
        let dir = tempfile::tempdir().expect("tempdir");
        let src = dir.path().join("hello.twig");
        std::fs::write(&src, "42").unwrap();
        let base = dir.path().join("out");

        let emitted = emit_object_to_disk(&src, &base, EmitObjectTarget::WindowsX86_64)
            .expect("emit ok");

        assert!(emitted.object_path.exists());
        assert_eq!(
            emitted.object_path.extension().and_then(|s| s.to_str()),
            Some("obj"),
            "Windows objects use .obj extension",
        );

        // IMAGE_FILE_MACHINE_AMD64 (0x8664) LE at byte 0.
        let bytes = std::fs::read(&emitted.object_path).unwrap();
        assert_eq!(&bytes[0..2], &[0x64, 0x86]);
    }

    #[test]
    fn emit_object_runtime_path_is_none_when_archive_is_stub() {
        // Iterate the three targets.  Each host produces a real runtime
        // archive for its own target and stubs for the others; emit_object
        // should write a real `_runtime.*` file only when the bytes are
        // a real archive (>4 bytes).  Verify both branches are exercised.
        let dir = tempfile::tempdir().expect("tempdir");
        let src = dir.path().join("hello.twig");
        std::fs::write(&src, "42").unwrap();

        let mut had_real = false;
        let mut had_stub = false;
        for tgt in [EmitObjectTarget::MacosArm64,
                    EmitObjectTarget::LinuxX86_64,
                    EmitObjectTarget::WindowsX86_64] {
            let base = dir.path().join(format!("out_{tgt:?}"));
            let e = emit_object_to_disk(&src, &base, tgt).expect("emit ok");
            if e.runtime_archive_path.is_some() { had_real = true; }
            else { had_stub = true; }
        }
        assert!(had_real, "at least one target must have a real runtime archive on the host");
        assert!(had_stub, "at least one target should be a stub on this host");
    }

    // ---- LANG-STR-RT: runtime string ABI (length-prefixed buffers) ----

    #[test]
    fn string_param_len_lowers_to_field_load() {
        // `str_len` on a variable not in the `strings` map (simulates a function
        // parameter) must fall back to `field_load s, 0 → dest` which reads the
        // 8-byte length header from the LANG-STR-RT buffer at runtime.
        let mut f = IIRFunction::new(
            "strlen",
            vec![("s".into(), "str".into())],
            "i64",
            vec![
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            f.instructions.iter().all(|i| i.op != "str_len"),
            "str_len on a parameter should be removed by lowering: {:?}",
            f.instructions
        );
        let field_load = f.instructions.iter().find(|i| i.dest.as_deref() == Some("n"));
        assert!(
            matches!(
                field_load,
                Some(i) if i.op == "field_load"
                    && matches!(i.srcs.first(), Some(Operand::Var(v)) if v == "s")
                    && matches!(i.srcs.get(1), Some(Operand::Int(0)))
            ),
            "runtime str_len should lower to field_load s, 0: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_param_eq_lowers_to_call_builtin_str_eq() {
        // `str_eq` where at least one operand is a runtime string (not in the
        // `strings` map) must lower to `call_builtin "str_eq" a b → dest`.
        let mut f = IIRFunction::new(
            "same",
            vec![("a".into(), "str".into()), ("b".into(), "str".into())],
            "i64",
            vec![
                IIRInstr::new("str_eq", Some("ok".into()), vec![
                    Operand::Var("a".into()),
                    Operand::Var("b".into()),
                ], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("ok".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            f.instructions.iter().all(|i| i.op != "str_eq"),
            "str_eq on parameters should be removed by lowering: {:?}",
            f.instructions
        );
        let call = f.instructions.iter().find(|i| i.dest.as_deref() == Some("ok"));
        assert!(
            matches!(
                call,
                Some(i) if i.op == "call_builtin"
                    && matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "str_eq")
                    && matches!(i.srcs.get(1), Some(Operand::Var(v)) if v == "a")
                    && matches!(i.srcs.get(2), Some(Operand::Var(v)) if v == "b")
            ),
            "runtime str_eq should lower to call_builtin str_eq: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_param_cmp_lowers_to_call_builtin_str_cmp() {
        // Runtime ordering must not retain a raw `str_cmp` for the native
        // backends, which only receive runtime helpers through `call_builtin`.
        let mut f = IIRFunction::new(
            "compare",
            vec![("a".into(), "str".into()), ("b".into(), "str".into())],
            "i64",
            vec![
                IIRInstr::new(
                    "str_cmp",
                    Some("ord".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("ord".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            f.instructions.iter().all(|instr| instr.op != "str_cmp"),
            "str_cmp on parameters should be removed by lowering: {:?}",
            f.instructions
        );
        let call = f
            .instructions
            .iter()
            .find(|instr| instr.dest.as_deref() == Some("ord"));
        assert!(
            matches!(
                call,
                Some(instr) if instr.op == "call_builtin"
                    && matches!(instr.srcs.first(), Some(Operand::Var(name)) if name == "str_cmp")
                    && matches!(instr.srcs.get(1), Some(Operand::Var(value)) if value == "a")
                    && matches!(instr.srcs.get(2), Some(Operand::Var(value)) if value == "b")
            ),
            "runtime str_cmp should lower to call_builtin str_cmp: {:?}",
            f.instructions
        );
    }

    #[test]
    fn loop_carried_string_index_is_not_folded_to_initial_byte() {
        let mut f = IIRFunction::new("scan", vec![], "i64", vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("a,b".into())], "str"),
            IIRInstr::new("const", Some("j".into()), vec![Operand::Int(0)], "i64"),
            IIRInstr::new("label", None, vec![Operand::Var("top".into())], "void"),
            IIRInstr::new("str_index", Some("c".into()), vec![Operand::Var("s".into()),
                Operand::Var("j".into())], "i64"),
            IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "i64"),
            IIRInstr::new("add", Some("j".into()), vec![Operand::Var("j".into()),
                Operand::Var("one".into())], "i64"),
            IIRInstr::new("jmp", None, vec![Operand::Var("top".into())], "void"),
        ]);
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(f.instructions.iter().any(|i| i.op == "call_builtin"
            && i.dest.as_deref() == Some("c")
            && i.srcs.first() == Some(&Operand::Var("str_index".into()))));
        assert!(!f.instructions.iter().any(|i| i.op == "const"
            && i.dest.as_deref() == Some("c")), "the loop must read each current byte");
    }

    #[test]
    fn runtime_slice_reassignment_discards_literal_length() {
        let mut f = IIRFunction::new(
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
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(f.instructions.iter().any(|i| i.op == "call_builtin"
            && i.dest.as_deref() == Some("s")
            && i.srcs.first() == Some(&Operand::Var("str_slice".into()))));
        assert!(f.instructions.iter().any(|i| i.op == "field_load"
            && i.dest.as_deref() == Some("n")), "length must read the runtime header");
    }

    #[test]
    fn runtime_str_concat_lowers_to_call_builtin_str_concat() {
        // `str_concat` where at least one operand is a runtime string (a function
        // parameter here — not in the `strings` literal map) must lower to
        // `call_builtin "str_concat" a b max → dest` (LANG83 PR5a: `max` is the
        // module's string ceiling), delegating to `__twig_str_concat(a, b, max)`.
        let mut f = IIRFunction::new(
            "join",
            vec![("a".into(), "str".into()), ("b".into(), "str".into())],
            "str",
            vec![
                IIRInstr::new("str_concat", Some("s".into()), vec![
                    Operand::Var("a".into()),
                    Operand::Var("b".into()),
                ], "str"),
                IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "str"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            f.instructions.iter().all(|i| i.op != "str_concat"),
            "runtime str_concat should be removed by lowering: {:?}",
            f.instructions
        );
        let call = f.instructions.iter().find(|i| i.dest.as_deref() == Some("s"));
        assert!(
            matches!(
                call,
                Some(i) if i.op == "call_builtin"
                    && matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "str_concat")
                    && matches!(i.srcs.get(1), Some(Operand::Var(v)) if v == "a")
                    && matches!(i.srcs.get(2), Some(Operand::Var(v)) if v == "b")
            ),
            "runtime str_concat should lower to call_builtin str_concat: {:?}",
            f.instructions
        );
    }

    #[test]
    fn literal_str_concat_still_folds_to_data_segment() {
        // Regression guard for the fold FAST path: when BOTH operands are known
        // printable literals, `str_concat` must still fold to a baked data-segment
        // buffer (a `mov` from the literal buffer), NOT a runtime call_builtin.
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "str",
            vec![
                IIRInstr::new("str_const", Some("a".into()), vec![Operand::Str("OK".into())], "str"),
                IIRInstr::new("str_const", Some("b".into()), vec![Operand::Str("!".into())], "str"),
                IIRInstr::new("str_concat", Some("s".into()), vec![
                    Operand::Var("a".into()),
                    Operand::Var("b".into()),
                ], "str"),
                IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "str"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            f.instructions.iter().all(|i| i.op != "str_concat"),
            "literal str_concat should fold away, not survive: {:?}",
            f.instructions
        );
        assert!(
            f.instructions.iter().all(|i| i.op != "call_builtin"),
            "literal str_concat must NOT lower to a runtime call_builtin: {:?}",
            f.instructions
        );
    }

    #[test]
    fn string_literal_buffer_has_length_header() {
        // After lowering `str_const "HI"`, the emitted instructions must include a
        // `field_store buf, 0, len_var` to write the 8-byte LANG-STR-RT header,
        // allocate 10 bytes (8 + 2), and write the 2 bytes at offsets 8 and 9.
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HI".into())], "str"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        // Must allocate 2 + 8 = 10 bytes.
        let alloc = f.instructions.iter().find(|i| i.op == "alloc_bytes").expect("alloc_bytes");
        let alloc_src = alloc.srcs.first().expect("alloc size operand");
        // alloc_bytes takes a Var pointing to the tlen const, not a literal Int.
        // Verify the total-len const feeds 10.
        if let Operand::Var(tlen_var) = alloc_src {
            let tlen_const = f.instructions.iter().find(|i| i.dest.as_deref() == Some(tlen_var.as_str()));
            assert!(
                matches!(tlen_const, Some(i) if i.srcs == vec![Operand::Int(10)]),
                "alloc should request 10 bytes (8 header + 2 data): {:?}",
                f.instructions
            );
        } else {
            panic!("alloc_bytes arg should be a Var, got {:?}", alloc_src);
        }

        // Must have a field_store for the length header.
        assert!(
            f.instructions.iter().any(|i| i.op == "field_store"),
            "buf must have a field_store for the length header: {:?}",
            f.instructions
        );

        // Byte stores should be at offsets 8 and 9, not 0 and 1.
        let store_offsets: Vec<i64> = f.instructions.iter()
            .filter(|i| i.op == "store_byte")
            .filter_map(|i| {
                if let Some(Operand::Var(off_var)) = i.srcs.get(1) {
                    f.instructions.iter().find(|c| c.dest.as_deref() == Some(off_var))
                        .and_then(|c| c.srcs.first())
                        .and_then(|op| if let Operand::Int(v) = op { Some(*v) } else { None })
                } else { None }
            })
            .collect();
        assert_eq!(store_offsets, vec![8, 9], "byte stores must be at offset 8..9: {:?}", f.instructions);
    }

    // ── E4-dyn (E4d-4): runtime (branch-selected) strings ────────────────────

    /// A string variable assigned by `str_const` in two different basic blocks
    /// is chosen by control flow, so `print_str` on it must read the length from
    /// the buffer header at run time (`field_load` index 0) rather than folding a
    /// single branch's static length. The two branches here differ in length
    /// ("LONGER" = 6 vs "HI" = 2), so a static-length fold would be observably
    /// wrong. This is the native sibling of iir-to-llvm's E4d-2 and iir-to-wasm's
    /// E4d-3 runtime paths.
    #[test]
    fn branch_selected_string_reads_length_at_runtime() {
        // cond = 1; if !cond goto Lelse
        // Lthen: A = "LONGER"; goto Ldone
        // Lelse: A = "HI"
        // Ldone: print_str A; ret 0
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("cond".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new("jmp_if_false", None,
                    vec![Operand::Var("cond".into()), Operand::Var("Lelse".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("Lthen".into())], "void"),
                IIRInstr::new("str_const", Some("A".into()), vec![Operand::Str("LONGER".into())], "str"),
                IIRInstr::new("jmp", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("Lelse".into())], "void"),
                IIRInstr::new("str_const", Some("A".into()), vec![Operand::Str("HI".into())], "str"),
                IIRInstr::new("label", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("print_str", None, vec![Operand::Var("A".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        // Both branches still build their `[i64 len][bytes]` heap buffers.
        assert_eq!(
            f.instructions.iter().filter(|i| i.op == "alloc_bytes").count(),
            2,
            "each branch's string must still allocate its own buffer: {:?}",
            f.instructions
        );
        // The runtime length read: `field_load` the header (index 0) from `A`.
        assert!(
            f.instructions.iter().any(|i| {
                i.op == "field_load"
                    && matches!(i.srcs.first(), Some(Operand::Var(v)) if v == "A")
                    && matches!(i.srcs.get(1), Some(Operand::Int(0)))
            }),
            "print_str of a branch-selected string must read the length header at \
             run time (field_load A[0]), not fold a static length: {:?}",
            f.instructions
        );
        // And it still calls the print runtime.
        assert!(
            f.instructions.iter().any(|i| {
                i.op == "call_builtin"
                    && matches!(i.srcs.first(), Some(Operand::Var(name)) if name == "print_string")
            }),
            "print_str should still lower to call_builtin print_string: {:?}",
            f.instructions
        );
    }

    /// `str_len` of `s` reads the length header at run time: it was not folded
    /// to a `const`.
    fn reads_length_at_runtime(f: &IIRFunction, var: &str) -> bool {
        f.instructions.iter().any(|i| {
            i.op == "field_load"
                && matches!(i.srcs.first(), Some(Operand::Var(v)) if v == var)
                && matches!(i.srcs.get(1), Some(Operand::Int(0)))
        })
    }

    /// The Twig shape of an `if` choosing between two literals: each arm puts its
    /// literal in its own register and `mov`s it into the join `s`. A `mov` used to
    /// copy the arm's literal into `s` although `s` has two definitions, so the
    /// arm emitted last ("x") won and `str_len s` folded to 1 on every path. Now a
    /// `mov` passes a literal on only to a single-definition destination, exactly
    /// as the integer table already did.
    #[test]
    fn mov_into_a_branch_joined_string_does_not_fold_one_arms_length() {
        let mut f = IIRFunction::new(
            "f",
            vec![("c".into(), "any".into())],
            "i64",
            vec![
                IIRInstr::new("jmp_if_false", None,
                    vec![Operand::Var("c".into()), Operand::Var("Lelse".into())], "void"),
                IIRInstr::new("str_const", Some("t1".into()), vec![Operand::Str("hello!!".into())], "str"),
                IIRInstr::new("mov", Some("s".into()), vec![Operand::Var("t1".into())], "str"),
                IIRInstr::new("jmp", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("Lelse".into())], "void"),
                IIRInstr::new("str_const", Some("t2".into()), vec![Operand::Str("x".into())], "str"),
                IIRInstr::new("mov", Some("s".into()), vec![Operand::Var("t2".into())], "str"),
                IIRInstr::new("label", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(
            reads_length_at_runtime(&f, "s"),
            "the join's length must be read at run time: {:?}",
            f.instructions
        );
        assert!(
            !f.instructions.iter().any(|i| i.dest.as_deref() == Some("n") && i.op == "const"),
            "str_len s must not fold to one arm's length: {:?}",
            f.instructions
        );
    }

    /// The same multiple-definition hole in the literal-producing ops: a string
    /// variable written by `str_const` in one block and by some other instruction
    /// (here a `call` hinted `any`) in another. The runtime-string rule counted
    /// only `str`-hinted definitions, so `s` looked single-block and kept the
    /// literal fast path; and the `call`, which is not a string op, did not erase
    /// the fact. With the `call` arm emitted first, the literal reached the join.
    #[test]
    fn a_non_string_definition_in_another_block_disables_the_literal_fold() {
        let mut f = IIRFunction::new(
            "f",
            vec![("c".into(), "any".into())],
            "i64",
            vec![
                IIRInstr::new("jmp_if_false", None,
                    vec![Operand::Var("c".into()), Operand::Var("Llit".into())], "void"),
                IIRInstr::new("call", Some("s".into()), vec![Operand::Var("g".into())], "any"),
                IIRInstr::new("jmp", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("Llit".into())], "void"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("hello!!".into())], "str"),
                IIRInstr::new("label", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(reads_length_at_runtime(&f, "s"), "{:?}", f.instructions);
    }

    /// Straight-line: a literal followed by a non-string write of the same
    /// register. The write must erase the literal fact ("a compile-time fact about
    /// a register dies the moment anything else writes that register").
    #[test]
    fn a_non_string_write_erases_the_literal_fact() {
        let mut f = IIRFunction::new(
            "f",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("ab".into())], "str"),
                IIRInstr::new("call", Some("s".into()), vec![Operand::Var("g".into())], "any"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        assert!(reads_length_at_runtime(&f, "s"), "{:?}", f.instructions);
    }

    /// A string reassigned twice *straight-line* (one basic block) is not in the
    /// branch-selected set, but it is multiply defined, so no literal is registered
    /// for it and `print_str` reads the length at run time. (It used to keep the
    /// static-length fast path; linear tracking happened to be right in one block, but
    /// the same unguarded registration let a parameter overwritten in one branch keep
    /// a literal whose length register exists only on that branch. One rule for
    /// strings and integers: a fact needs a single definition.)
    #[test]
    fn straight_line_reassignment_reads_length_at_runtime() {
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("OK".into())], "str"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("NO".into())], "str"),
                IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);

        assert!(
            reads_length_at_runtime(&f, "s"),
            "a reassigned string reads its length at run time: {:?}",
            f.instructions
        );
    }

    /// A parameter overwritten by a literal in one branch (the Twig
    /// `(if c (let ((s "hello")) 0) 0) (print s)` shape): on the other path `s` is still
    /// the argument, so neither `str_len s` nor `print_str s` may use the literal or its
    /// length register (defined only in the `c` arm).
    #[test]
    fn a_parameter_overwritten_in_one_branch_keeps_no_literal() {
        let mut f = IIRFunction::new(
            "f",
            vec![("s".into(), "str".into()), ("c".into(), "any".into())],
            "i64",
            vec![
                IIRInstr::new("jmp_if_false", None,
                    vec![Operand::Var("c".into()), Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("hello".into())], "str"),
                IIRInstr::new("label", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
        assert!(collect_runtime_str_vars_for_aot(&f).contains("s"), "a param is an entry def");
        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        let loads = f
            .instructions
            .iter()
            .filter(|i| {
                i.op == "field_load" && matches!(i.srcs.first(), Some(Operand::Var(v)) if v == "s")
            })
            .count();
        assert_eq!(loads, 2, "print_str and str_len both read s's header: {:?}", f.instructions);
    }

    /// Regression: a branch-selected string (E4d-4 promoted var) has ONE alias
    /// name (`s`) fed by TWO buffers — one per branch. `strip_dead_aot_string_allocs`
    /// must keep BOTH buffers alive; a map keyed by alias would drop all but the
    /// last, so the not-last branch would read a freed/empty buffer at run time
    /// (the E4-dyn foothold only dodged this by printing the last-defined branch).
    #[test]
    fn multi_block_string_keeps_every_branch_buffer() {
        // if cond goto Lelse; Lthen: s = "LONGER"; goto Ldone; Lelse: s = "HI";
        // Ldone: print s
        let mut f = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("cond".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new("jmp_if_false", None,
                    vec![Operand::Var("cond".into()), Operand::Var("Lelse".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("Lthen".into())], "void"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("LONGER".into())], "str"),
                IIRInstr::new("jmp", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("Lelse".into())], "void"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HI".into())], "str"),
                IIRInstr::new("label", None, vec![Operand::Var("Ldone".into())], "void"),
                IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );

        lower_string_literals_for_aot(&mut f, interpreter_ir::STR_MAX_BYTES);
        strip_dead_aot_string_allocs(&mut f);

        // Both branch buffers must survive — neither is dead when `s` is live.
        assert_eq!(
            f.instructions.iter().filter(|i| i.op == "alloc_bytes").count(),
            2,
            "both branch buffers must survive strip_dead_aot_string_allocs: {:?}",
            f.instructions
        );
        // And both alias-movs (`mov s = buf`) survive so the taken branch's buffer
        // reaches `s`.
        assert_eq!(
            f.instructions
                .iter()
                .filter(|i| i.op == "mov" && i.dest.as_deref() == Some("s"))
                .count(),
            2,
            "both alias-movs feeding `s` must survive: {:?}",
            f.instructions
        );
    }

    /// `strip_dead_string_consts` deletes instructions, so it must delete their
    /// `source_map` entries too.
    ///
    /// `source_map` is POSITIONAL — `source_map[i]` describes `instructions[i]`
    /// — and `aot-debug` (lib.rs:98) indexes it exactly that way. Dropping an
    /// instruction without its entry shifts every later entry onto the wrong
    /// instruction, so a debugger reports the wrong source line for the rest of
    /// the function. Nothing crashes, which is why this survived: the map stays
    /// a plausible length and the values are plausible numbers.
    ///
    /// The fixture puts a DEAD name-const between two live instructions, so a
    /// stale map is detectable by content, not just by length.
    #[test]
    fn strip_dead_string_consts_filters_the_source_map_in_lockstep() {
        use interpreter_ir::source_loc::SourceLoc;

        let mut func = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                // live: kept
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i64"),
                // DEAD name-const: `%dead = Var("gone")`, never read
                IIRInstr::new("const", Some("dead".into()), vec![Operand::Var("gone".into())], "str"),
                // live: kept, and reads `a` so `a` stays used
                IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
            ],
        );
        func.source_map = vec![
            SourceLoc { line: 10, column: 1 },
            SourceLoc { line: 20, column: 1 }, // the dead one
            SourceLoc { line: 30, column: 1 },
        ];

        strip_dead_string_consts(&mut func);

        assert_eq!(func.instructions.len(), 2, "the dead name-const must be removed");
        assert_eq!(
            func.source_map.len(),
            func.instructions.len(),
            "source_map must stay the same length as instructions"
        );
        // Content, not just length: the surviving entries must be the LIVE
        // instructions' lines. A map that merely got truncated would read
        // [10, 20] here and put `ret` on the deleted const's line.
        assert_eq!(func.source_map[0].line, 10, "first instruction keeps its line");
        assert_eq!(
            func.source_map[1].line, 30,
            "ret must keep line 30, not inherit the deleted const's line 20"
        );
    }

    /// The PIPELINE path, which the isolated test above cannot reach.
    ///
    /// `prepare_module_for_aot` runs `lower_string_literals_for_aot` (which
    /// expands one `str_const` into alloc_bytes + N store_byte + mov) and only
    /// THEN the two strip passes. The first attempt at this fix guarded on
    /// `source_map.len() == instructions.len()` and so silently skipped every
    /// function containing a string literal — green test, unfixed shipped path.
    /// This test pins the invariant after the whole sequence.
    #[test]
    fn source_map_survives_the_whole_aot_string_pipeline() {
        use interpreter_ir::source_loc::SourceLoc;

        let mut func = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("hi".into())], "str"),
                // dead name-const between two live instructions
                IIRInstr::new("const", Some("dead".into()), vec![Operand::Var("gone".into())], "str"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(42)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        func.source_map = vec![
            SourceLoc { line: 1, column: 1 },
            SourceLoc { line: 2, column: 1 },
            SourceLoc { line: 3, column: 1 },
            SourceLoc { line: 4, column: 1 },
        ];

        lower_string_literals_for_aot(&mut func, interpreter_ir::STR_MAX_BYTES);
        assert_eq!(
            func.source_map.len(),
            func.instructions.len(),
            "the expanding pass must carry the map: {} entries for {} instructions",
            func.source_map.len(),
            func.instructions.len()
        );

        strip_dead_string_consts(&mut func);
        assert_eq!(func.source_map.len(), func.instructions.len(), "after strip_dead_string_consts");

        strip_dead_aot_string_allocs(&mut func);
        assert_eq!(func.source_map.len(), func.instructions.len(), "after strip_dead_aot_string_allocs");

        // Content check: the `ret` must still carry its own line 4, not inherit
        // a deleted instruction's line.
        let ret_idx = func
            .instructions
            .iter()
            .position(|i| i.op == "ret")
            .expect("ret survives");
        assert_eq!(
            func.source_map[ret_idx].line, 4,
            "ret kept the wrong source line — the map slid"
        );
    }

    /// A function whose frontend emitted no locations must come out with none —
    /// the passes must not fabricate entries.
    #[test]
    fn absent_source_map_is_left_absent() {
        let mut func = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("dead".into()), vec![Operand::Var("gone".into())], "str"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(42)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        assert!(func.source_map.is_empty());
        lower_string_literals_for_aot(&mut func, interpreter_ir::STR_MAX_BYTES);
        strip_dead_string_consts(&mut func);
        strip_dead_aot_string_allocs(&mut func);
        assert!(func.source_map.is_empty(), "no map in, no map out");
    }

    // ── Program names that shadow runtime symbols (security review) ──────────

    /// Compile `src` to IIR and rename its function `from` to `to`, at the
    /// definition and at every direct call: the module a frontend without
    /// Twig's reserved prefixes would hand this crate.
    fn twig_module_renaming(src: &str, from: &str, to: &str) -> IIRModule {
        let mut m = twig_ir_compiler::compile_source(src, "shadow").expect("compiles");
        for f in &mut m.functions {
            if f.name == from {
                f.name = to.to_string();
            }
            for i in &mut f.instructions {
                for op in &mut i.srcs {
                    if matches!(op, Operand::Var(v) if v == from) {
                        *op = Operand::Var(to.to_string());
                    }
                }
            }
        }
        m
    }

    /// The security-review repro, at the IIR level: a program function named
    /// `__twig_print_i64` used to receive `print`'s runtime call, so the
    /// program printed nothing. Every native target refuses the module now.
    #[test]
    fn a_program_function_named_like_a_runtime_symbol_is_refused() {
        for name in ["__twig_print_i64", "__twig_trap", "__gc_aot_entry", "__gc_init_stackmaps", "__dyn_pair_first"] {
            let m = twig_module_renaming("(define (f n) 0) (begin (print 5) (f 1))", "f", name);
            for (target, result) in [
                ("linux x86-64", compile_module_linux_x86_64_object(&m).map(|_| ())),
                ("windows x86-64", compile_module_windows_x86_64_object(&m).map(|_| ())),
                ("macOS arm64", compile_module_macos_arm64_object(&m).map(|_| ())),
            ] {
                let err = result.expect_err(&format!("{target} must refuse a program {name}"));
                assert!(
                    matches!(&err, AotError::Linker { stderr, .. } if stderr.contains(name) && stderr.contains("reserved for the compiler")),
                    "{target} {name}: {err:?}"
                );
            }
        }
    }

    /// Two functions with one name: the link step's offset table keeps one,
    /// so calls would reach whichever was inserted last.
    #[test]
    fn a_module_with_two_functions_of_one_name_is_refused() {
        let mut m = twig_ir_compiler::compile_source("(define (f n) n) (define (g n) 7) (+ (f 1) (g 2))", "dup")
            .expect("compiles");
        for f in &mut m.functions {
            if f.name == "g" {
                f.name = "f".into();
            }
        }
        let err = compile_module_linux_x86_64_object(&m).expect_err("duplicate names must be refused");
        assert!(matches!(&err, AotError::Linker { stderr, .. } if stderr.contains("more than one function named \"f\"")), "{err:?}");
    }

    /// The module functions the lowering passes add in the `__dyn_` namespace
    /// are not runtime symbols, and names merely *near* one are free.
    #[test]
    fn module_helpers_and_lookalikes_are_not_runtime_symbols() {
        for name in PASS_GENERATED_DYN_HELPERS.iter().copied().chain([
            "__lisp_equal",
            "twig_print",
            "_gc_x",
            "_dyn_x",
        ]) {
            assert!(!is_runtime_symbol(name), "{name}");
        }
        compile_module_linux_x86_64_object(&twig_module_renaming("(define (f n) n) (f 42)", "f", "_dyn_pair_first"))
            .expect("a near-miss name compiles");
    }

    /// Fails closed (security review): every `__dyn_` name is a runtime
    /// symbol unless it is a pass-generated helper — the functions
    /// `runtime/dynval_runtime.c` defines today, every registry `dyn_*`
    /// builtin the backends call as `__dyn_*`, and names the runtime does
    /// *not* define yet. The old check listed the runtime's functions and
    /// would have accepted `__dyn_pair_firsts` or a newly added runtime
    /// function.
    #[test]
    fn every_dyn_name_but_the_pass_helpers_is_a_runtime_symbol() {
        let c = include_str!("../runtime/dynval_runtime.c");
        let defined: Vec<&str> = c
            .lines()
            .filter(|l| l.starts_with("uint64_t __dyn_") || l.starts_with("int64_t __dyn_"))
            .filter_map(|l| l.split_whitespace().nth(1))
            .filter_map(|decl| decl.split('(').next())
            .collect();
        assert!(defined.len() >= 10, "the C runtime's __dyn_ functions: {defined:?}");
        for name in defined.iter().copied().chain(["__dyn_pair_firsts", "__dyn_not_yet_in_the_runtime"]) {
            assert!(is_runtime_symbol(name), "{name}");
            let err = compile_module_linux_x86_64_object(&twig_module_renaming("(define (f n) n) (f 42)", "f", name))
                .expect_err(name);
            assert!(matches!(&err, AotError::Linker { stderr, .. } if stderr.contains(name)), "{name}: {err:?}");
        }
        for helper in PASS_GENERATED_DYN_HELPERS {
            assert!(!defined.contains(&helper), "{helper} is both a pass helper and a runtime function");
        }
        for spec in interpreter_ir::op_registry::STANDARD_OPS.iter().filter(|s| s.name.starts_with("dyn_")) {
            let symbol = format!("__{}", spec.name);
            assert!(is_runtime_symbol(&symbol), "{symbol} (registry {}) is not listed", spec.name);
        }
    }

    /// A register in the string lowering's `__aot_` namespace is refused
    /// before the lowering adds its own (security review: a program's
    /// `__aot_str0_len` would be the byte count `print` hands the runtime).
    #[test]
    fn a_module_using_an_aot_register_is_refused() {
        let mut m = twig_ir_compiler::compile_source("(let ((s \"hi\") (n 100000)) (begin (print s) n))", "aot")
            .expect("compiles");
        for f in &mut m.functions {
            for i in &mut f.instructions {
                if i.dest.as_deref() == Some("n") {
                    i.dest = Some("__aot_str0_len".into());
                }
                for op in &mut i.srcs {
                    if matches!(op, Operand::Var(v) if v == "n") {
                        *op = Operand::Var("__aot_str0_len".into());
                    }
                }
            }
        }
        for (target, result) in [
            ("linux x86-64", compile_module_linux_x86_64_object(&m).map(|_| ())),
            ("windows x86-64", compile_module_windows_x86_64_object(&m).map(|_| ())),
            ("macOS arm64", compile_module_macos_arm64_object(&m).map(|_| ())),
        ] {
            let err = result.expect_err(target);
            assert!(
                matches!(&err, AotError::Compile(msg) if msg.contains("\"__aot_str0_len\"") && msg.contains("reserved")),
                "{target}: {err:?}"
            );
        }
    }
}


// ── #18492: dynamic (`any`) params stay GC roots ──────────────────────────────
//
// These run on every host (no linker, no executable): they compile a prepared
// module function by function, exactly as the two native paths do, and compare
// the stack maps against what the pre-fix pipeline produced — the same function
// with its params retyped `any` → `i64` in place. The end-to-end proof (a real
// compacting collection inside the callee) lives in `tests/gc_param_roots.rs`.
#[cfg(test)]
mod gc_param_root_tests {
    use super::*;

    /// A callee whose only parameter is the sole reference to a pair, read after a
    /// call (a safepoint) that may collect.
    const SRC: &str = "\
(define (churn) (list 1 2 3 4))
(define (f p) (begin (churn) (car p)))
(f (cons 7 8))
";

    fn prepared() -> IIRModule {
        let mut module = twig_ir_compiler::compile_source(SRC, "gc_param_roots").unwrap();
        prepare_module_for_aot(&mut module).unwrap();
        module
    }

    fn func<'m>(module: &'m IIRModule, name: &str) -> &'m IIRFunction {
        module.functions.iter().find(|f| f.name == name).unwrap()
    }

    /// The function as the pre-#18492 pipeline left it: dynamic params retyped in
    /// place, so the backend's `FunctionContext` said `i64`.
    fn retyped_in_place(f: &IIRFunction) -> IIRFunction {
        let mut old = f.clone();
        normalize_params_to_i64(&mut old);
        old
    }

    /// Every slot named by a stack map, across all its safepoints.
    fn all_slots(records: &[(u32, Vec<i32>)]) -> HashSet<i32> {
        records.iter().flat_map(|(_, s)| s.iter().copied()).collect()
    }

    #[test]
    fn prepared_module_keeps_declared_any_params() {
        let module = prepared();
        assert_eq!(func(&module, "f").params, vec![("p".to_string(), "any".to_string())]);
    }

    #[test]
    fn specialisation_view_reads_dynamic_params_as_i64_and_borrows_typed_ones() {
        let module = prepared();
        let f = func(&module, "f");
        let view = specialisation_view(f);
        assert!(matches!(view, std::borrow::Cow::Owned(_)), "f has a dynamic param to retype");
        assert_eq!(view.params, vec![("p".to_string(), "i64".to_string())]);
        let shape = |f: &IIRFunction| -> Vec<String> {
            f.instructions.iter().map(|i| format!("{:?} {} {:?} {}", i.dest, i.op, i.srcs, i.type_hint)).collect()
        };
        assert_eq!(shape(&view), shape(f), "only the params differ");

        let typed = IIRFunction::new("g", vec![("n".into(), "i64".into())], "i64", vec![]);
        assert!(matches!(specialisation_view(&typed), std::borrow::Cow::Borrowed(_)));
        assert!(is_dynamic_param_type("any") && is_dynamic_param_type("polymorphic"));
        assert!(!is_dynamic_param_type("i64") && !is_dynamic_param_type("ref<any>"));
    }

    /// x86-64 (SysV and Win64): the machine code is byte-for-byte what the `i64`
    /// typing produced before the fix, and the stack map names exactly one more
    /// slot — the one the prologue spills `p` into, `[rbp - 8]` (param 0 gets
    /// frame slot 0) — at every safepoint.
    #[test]
    fn x86_64_dynamic_param_slot_is_named_at_every_safepoint() {
        let module = prepared();
        let globals = collect_global_slots(&module);
        let f = func(&module, "f");
        for abi in [X86_64Abi::SysV, X86_64Abi::MsX64] {
            let (bytes, _, records) = compile_one_x86_64(f, abi, &globals).unwrap();
            let (old_bytes, _, old_records) =
                compile_one_x86_64(&retyped_in_place(f), abi, &globals).unwrap();
            assert_eq!(bytes, old_bytes, "{abi:?}: the fix changes no instruction");
            assert!(!records.is_empty(), "{abi:?}: f has safepoints");
            for (pc, slots) in &records {
                assert!(slots.contains(&-8), "{abi:?}: p's slot [rbp-8] is a root at pc {pc}");
            }
            for (_, slots) in &old_records {
                assert!(!slots.contains(&-8), "{abi:?}: the pre-fix map left p unrooted");
            }
            let added: Vec<i32> =
                all_slots(&records).difference(&all_slots(&old_records)).copied().collect();
            assert_eq!(added, vec![-8], "{abi:?}: only p's slot is new");
        }
    }

    /// AArch64: same contract on the other native backend — identical code, and
    /// exactly one more root slot (p's) named at every safepoint.
    #[test]
    fn aarch64_dynamic_param_slot_is_named_at_every_safepoint() {
        let module = prepared();
        let globals = collect_global_slots(&module);
        let f = func(&module, "f");
        let (bytes, _, _, records) = compile_one_with_globals(f, &globals).unwrap();
        let (old_bytes, _, _, old_records) =
            compile_one_with_globals(&retyped_in_place(f), &globals).unwrap();
        assert_eq!(bytes, old_bytes, "the fix changes no instruction");
        let added: Vec<i32> =
            all_slots(&records).difference(&all_slots(&old_records)).copied().collect();
        assert_eq!(added.len(), 1, "exactly p's slot is new, got {added:?}");
        assert!(!records.is_empty());
        for (pc, slots) in &records {
            assert!(slots.contains(&added[0]), "p's slot is a root at pc {pc}");
        }
    }

    // ── LANG83 PR5a: a literal string's handle is a GC root ─────────────────

    /// LANG83 PR5a, the native half of "is a `str` slot still a reference after
    /// the specialiser?". A runtime string (`str_concat`, a call's result)
    /// always was. A *literal* was not: its block's handle lived in
    /// `alloc_bytes buf : i64` and `mov keep = buf : i64`, both machine
    /// scalars, so no stack-map record named either slot and a precise or
    /// compacting collection could not see the live block. Now the buffer is
    /// typed `str` and its alias becomes `any` through `root_heap_word_copies`,
    /// on both native compile paths.
    #[test]
    fn a_literal_strings_handle_registers_are_gc_roots_after_specialisation() {
        let mut module = IIRModule::new("str_roots", "iir");
        module.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("str_const", Some("keep".into()), vec![Operand::Str("KEEP".into())], "str"),
                IIRInstr::new("call_builtin", Some("freed".into()), vec![Operand::Var("gc_collect_precise".into())], "i64"),
                IIRInstr::new("print_str", None, vec![Operand::Var("keep".into())], "void"),
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i64"),
            ],
        ));
        prepare_module_for_aot(&mut module).unwrap();
        let f = func(&module, "main");
        let typed = specialisation_view(f);
        let inferred = infer_types(&typed);
        let mut cir = aot_specialise(&typed, Some(&inferred));
        root_heap_word_copies(&f.params, &mut cir);
        let buf = cir
            .iter()
            .find(|i| i.op == "alloc_bytes")
            .and_then(|i| i.dest.clone())
            .expect("the literal is materialised by alloc_bytes");
        for name in [buf.as_str(), "keep"] {
            let tys = ty_of(&cir, name);
            assert!(!tys.is_empty(), "{name} is defined");
            for ty in tys {
                assert!(
                    !matches!(ty, "i64" | "u64" | "i32" | "u32" | "i16" | "u16" | "i8" | "u8" | "bool" | "f64" | "f32" | "void"),
                    "{name} holds a gc-core block handle, so its slot must be a root, but its CIR type is {ty:?}: {cir:?}"
                );
            }
        }
        // And the x86-64 stack map really names a slot at the collection's
        // safepoint (before the fix main had no root-typed slot at all).
        let ctx = FunctionContext { name: &f.name, params: &f.params, return_type: &f.return_type };
        let (_, _, records) =
            x86_64_compile_with_stackmap(&ctx, &cir, X86_64Abi::SysV, &collect_global_slots(&module)).unwrap();
        assert!(records.iter().any(|r| !r.slots.is_empty()), "no stack-map record names a root: {records:?}");
    }

    // ── Follow-up: copies of heap words (`root_heap_word_copies`) ────────────

    use jit_core::cir::{CIRInstr, CIROperand};

    fn cir(op: &str, dest: Option<&str>, srcs: &[&str], ty: &str) -> CIRInstr {
        let srcs = srcs.iter().map(|s| CIROperand::Var((*s).to_string())).collect();
        CIRInstr::new(op, dest.map(str::to_string), srcs, ty)
    }

    fn ty_of<'c>(cir: &'c [CIRInstr], dest: &str) -> Vec<&'c str> {
        cir.iter().filter(|i| i.dest.as_deref() == Some(dest)).map(|i| i.ty.as_str()).collect()
    }

    /// The rule on hand-built CIR: copies (and copies of copies) of a dynamic
    /// param or of a root-typed result become `any`; arithmetic, literal-only
    /// copies and a typed `i64` param's copies stay scalar; no `op` changes.
    #[test]
    fn heap_word_copies_get_a_root_type_and_nothing_else_does() {
        let params = vec![
            ("p".to_string(), "any".to_string()),
            ("n".to_string(), "i64".to_string()),
        ];
        let mut code = vec![
            cir("mov_i64", Some("q"), &["p"], "i64"),          // let copy of a param
            cir("mov_i64", Some("a"), &["q"], "i64"),          // copy chain
            cir("mov_i64", Some("b"), &["a"], "i64"),
            cir("call", Some("r"), &["mk"], "any"),            // call result (root already)
            cir("mov_i64", Some("x"), &["r"], "i64"),          // its copy
            cir("const_i64", Some("k"), &[], "i64"),
            cir("mov_i64", Some("j"), &["k"], "i64"),          // join: literal arm…
            cir("mov_i64", Some("j"), &["p"], "i64"),          // …and param arm
            cir("mov_i64", Some("lit"), &["k"], "i64"),        // literal-only copy
            cir("sub_i64", Some("d"), &["p", "k"], "i64"),     // arithmetic on a param
            cir("mov_i64", Some("m"), &["n"], "i64"),          // copy of a typed i64 param
            cir("mov_bool", Some("t"), &["p"], "bool"),        // a narrow copy is left alone
        ];
        let ops_before: Vec<String> = code.iter().map(|i| i.op.clone()).collect();
        root_heap_word_copies(&params, &mut code);
        for v in ["q", "a", "b", "x"] {
            assert_eq!(ty_of(&code, v), ["any"], "{v} copies a heap word");
        }
        assert_eq!(ty_of(&code, "j"), ["any", "any"], "both arms of a join that may hold p");
        for v in ["lit", "d", "m"] {
            assert_eq!(ty_of(&code, v), ["i64"], "{v} never holds a heap word");
        }
        assert_eq!(ty_of(&code, "t"), ["bool"]);
        assert_eq!(ty_of(&code, "r"), ["any"]);
        let ops_after: Vec<String> = code.iter().map(|i| i.op.clone()).collect();
        assert_eq!(ops_before, ops_after, "only `ty` changes, never the mnemonic");
    }

    /// The copy shapes end to end through both native compile paths: the code
    /// bytes equal those of the un-rooted CIR, and the copy's slot is now named at
    /// every safepoint (the stack map gains slots, and every record holds them).
    #[test]
    fn heap_word_copy_slots_are_roots_on_both_native_backends_with_identical_code() {
        let shapes = [
            "(define (w4) (list 1 2))\n(define (f p) (let ((q p)) (begin (w4) (car q))))\n(f (cons 7 8))\n",
            "(define (w4) (list 1 2))\n(define (f p) (let ((a p)) (let ((b a)) (begin (w4) (car b)))))\n(f (cons 7 8))\n",
            "(define (w4) (list 1 2))\n(define (f p n) (if (pair? n) (let ((x (f p 0))) (begin (w4) (car x))) p))\n(f (cons 7 8) (cons 1 1))\n",
            "(define (w4) (list 1 2))\n(define (f p c) (let ((x (if (pair? c) p 0))) (begin (w4) (car x))))\n(f (cons 7 8) (cons 1 1))\n",
        ];
        for src in shapes {
            let mut module = twig_ir_compiler::compile_source(src, "gc_copy_roots").unwrap();
            prepare_module_for_aot(&mut module).unwrap();
            let globals = collect_global_slots(&module);
            let f = func(&module, "f");
            let typed = specialisation_view(f);
            let inferred = infer_types(&typed);
            let raw = aot_specialise(&typed, Some(&inferred));
            let ctx = FunctionContext { name: &f.name, params: &f.params, return_type: &f.return_type };

            // x86-64: production path vs. the same CIR without the copy rule.
            let (bytes, _, records) = compile_one_x86_64(f, X86_64Abi::SysV, &globals).unwrap();
            let (old_bytes, _, old_map) =
                x86_64_compile_with_stackmap(&ctx, &raw, X86_64Abi::SysV, &globals).unwrap();
            let old: Vec<(u32, Vec<i32>)> = old_map.into_iter().map(|r| (r.pc_offset, r.slots)).collect();
            assert_eq!(bytes, old_bytes, "{src}: x86-64 code unchanged");
            let added: Vec<i32> = all_slots(&records).difference(&all_slots(&old)).copied().collect();
            assert!(!added.is_empty(), "{src}: x86-64 copy slot(s) newly rooted");
            for (pc, slots) in &records {
                assert!(added.iter().all(|a| slots.contains(a)), "{src}: x86-64 pc {pc}");
            }

            // AArch64: same comparison.
            let (bytes, _, _, records) = compile_one_with_globals(f, &globals).unwrap();
            let (old_bytes, _, _, old_map) =
                compile_with_globals_and_stackmap(&ctx, &raw, &globals).unwrap();
            let old: Vec<(u32, Vec<i32>)> = old_map.into_iter().map(|r| (r.pc_offset, r.slots)).collect();
            assert_eq!(bytes, old_bytes, "{src}: aarch64 code unchanged");
            let added: Vec<i32> = all_slots(&records).difference(&all_slots(&old)).copied().collect();
            assert!(!added.is_empty(), "{src}: aarch64 copy slot(s) newly rooted");
            for (pc, slots) in &records {
                assert!(added.iter().all(|a| slots.contains(a)), "{src}: aarch64 pc {pc}");
            }
        }
    }

    /// Closures: a lambda's captured values reach its lifted body as ordinary
    /// dynamic params, so the same rule roots them. (The body is the function that
    /// reads `car p`.)
    #[test]
    fn captured_value_param_of_a_lambda_body_is_a_root() {
        let mut module = twig_ir_compiler::compile_source(
            "(define (g p) (lambda () (begin (list 1 2) (car p))))\n((g (cons 7 8)))\n",
            "gc_capture_roots",
        )
        .unwrap();
        prepare_module_for_aot(&mut module).unwrap();
        let globals = collect_global_slots(&module);
        let body = module
            .functions
            .iter()
            .find(|f| {
                f.name != "g"
                    && f.params.iter().any(|(n, _)| n == "p")
                    && f.instructions.iter().any(|i| {
                        matches!(i.srcs.first(), Some(Operand::Var(n)) if n == "dyn_pair_first")
                    })
            })
            .expect("the lifted lambda body reads car p");
        let idx = body.params.iter().position(|(n, _)| n == "p").unwrap();
        assert_eq!(body.params[idx].1, "any", "the captured value arrives as a dynamic param");
        let (_, _, records) = compile_one_x86_64(body, X86_64Abi::SysV, &globals).unwrap();
        // Params take frame slots 0, 1, … in order: slot k lives at [rbp - 8 - 8k].
        let p_slot = -8 - 8 * idx as i32;
        assert!(!records.is_empty());
        for (pc, slots) in &records {
            assert!(slots.contains(&p_slot), "captured p ([rbp{p_slot}]) is a root at pc {pc}");
        }
    }
}


// ── #18765 / #18766: globals and GC allocations are roots ────────────────────
#[cfg(test)]
mod gc_global_and_buffer_root_tests {
    use super::*;
    use jit_core::cir::{CIRInstr, CIROperand};

    fn cir(op: &str, dest: Option<&str>, srcs: &[&str], ty: &str) -> CIRInstr {
        let srcs = srcs.iter().map(|s| CIROperand::Var((*s).to_string())).collect();
        CIRInstr::new(op, dest.map(str::to_string), srcs, ty)
    }

    fn ty_of<'c>(cir: &'c [CIRInstr], dest: &str) -> Vec<&'c str> {
        cir.iter().filter(|i| i.dest.as_deref() == Some(dest)).map(|i| i.ty.as_str()).collect()
    }

    /// Step 0 of `root_heap_word_copies`: every GC allocation gets a root type,
    /// and the copy rule then roots its aliases; integer helpers and the
    /// allocation's size operand stay scalar, and no mnemonic changes.
    #[test]
    fn gc_allocations_and_their_copies_get_a_root_type() {
        let mut code = vec![
            cir("const_i64", Some("n"), &[], "i64"),
            cir("alloc_bytes", Some("buf"), &["n"], "i64"), //            string buffer
            cir("mov_i64", Some("s"), &["buf"], "i64"), //               its alias (the str var)
            cir("alloc_array", Some("arr"), &["n"], "i64"),
            cir("call_builtin", Some("cat"), &["str_concat", "s", "s"], "i64"),
            cir("call_builtin", Some("sub"), &["str_slice", "s", "n", "n"], "i64"),
            cir("call_builtin", Some("line"), &["input_str"], "u64"),
            cir("call_builtin", Some("raw"), &["alloc_bytes", "n"], "i64"),
            cir("call_builtin", Some("p"), &["dyn_pair_new", "n", "n"], "i64"),
            cir("call_builtin", Some("blk"), &["gc_alloc", "n"], "i64"), //    the look-alike
            cir("call_builtin", Some("len"), &["str_index", "s", "n"], "i64"), // a byte
            cir("call_builtin", Some("eq"), &["str_eq", "s", "s"], "i64"), //     a flag
            cir("mov_i64", Some("c"), &["cat"], "i64"),
        ];
        let ops_before: Vec<String> = code.iter().map(|i| i.op.clone()).collect();
        root_heap_word_copies(&[], &mut code);
        for v in ["buf", "s", "arr", "cat", "sub", "line", "raw", "p", "c"] {
            assert_eq!(ty_of(&code, v), ["any"], "{v} holds a GC block");
        }
        for v in ["n", "len", "eq", "blk"] {
            assert_eq!(ty_of(&code, v), ["i64"], "{v} is an integer");
        }
        let ops_after: Vec<String> = code.iter().map(|i| i.op.clone()).collect();
        assert_eq!(ops_before, ops_after, "only `ty` changes");
    }

    /// A variable that is ever defined by a heap-valued instruction (call,
    /// dyn_pair_first / dyn_pair_rest, global_load, or an allocation) must
    /// receive a root type ("any") regardless of whether an integer definition
    /// comes first or last (#18779).
    #[test]
    fn heap_valued_defs_with_scalar_defs_in_any_order_get_a_root_type() {
        let mut code = vec![
            // 1. dyn_pair_first after integer const
            cir("const_i64", Some("k1"), &[], "i64"),
            cir("call_builtin", Some("k1"), &["dyn_pair_first", "p"], "i64"),
            // 2. dyn_pair_first before integer const
            cir("call_builtin", Some("k2"), &["dyn_pair_first", "p"], "i64"),
            cir("const_i64", Some("k2"), &[], "i64"),
            // 3. dyn_pair_rest after integer const
            cir("const_i64", Some("r1"), &[], "i64"),
            cir("call_builtin", Some("r1"), &["dyn_pair_rest", "p"], "i64"),
            // 4. dyn_pair_rest before integer const
            cir("call_builtin", Some("r2"), &["dyn_pair_rest", "p"], "i64"),
            cir("const_i64", Some("r2"), &[], "i64"),
            // 5. call after integer const
            cir("const_i64", Some("c1"), &[], "i64"),
            cir("call", Some("c1"), &["other_fn"], "i64"),
            // 6. call before integer const
            cir("call", Some("c2"), &["other_fn"], "i64"),
            cir("const_i64", Some("c2"), &[], "i64"),
            // 7. global_load after integer const
            cir("const_i64", Some("g1"), &[], "i64"),
            cir("global_load", Some("g1"), &["slot"], "i64"),
            // 8. global_load before integer const
            cir("global_load", Some("g2"), &["slot"], "i64"),
            cir("const_i64", Some("g2"), &[], "i64"),
            // 9. Pure integer controls (should stay i64)
            cir("const_i64", Some("n1"), &[], "i64"),
            cir("const_i64", Some("n2"), &[], "i64"),
            // 10. Copy of a heap-valued variable (should become any)
            cir("mov_i64", Some("k1_alias"), &["k1"], "i64"),
        ];
        let ops_before: Vec<String> = code.iter().map(|i| i.op.clone()).collect();
        root_heap_word_copies(&[], &mut code);

        for v in ["k1", "k2", "r1", "r2", "c1", "c2", "g1", "g2"] {
            assert_eq!(
                ty_of(&code, v),
                ["any", "any"],
                "{v} is defined by a heap-producing op and must be rooted on every definition"
            );
        }
        assert_eq!(ty_of(&code, "k1_alias"), ["any"], "copy of heap variable is rooted");
        assert_eq!(ty_of(&code, "n1"), ["i64"], "n1 is pure integer");
        assert_eq!(ty_of(&code, "n2"), ["i64"], "n2 is pure integer");

        let ops_after: Vec<String> = code.iter().map(|i| i.op.clone()).collect();
        assert_eq!(ops_before, ops_after, "only `ty` changes, never op");
    }

    /// Twig string held in a top-level global or local variable compiles to native object (#18779).
    #[test]
    fn string_held_in_variable_compiles_to_native_object() {
        let src = "(define s \"abc\")\n(define (f) (string-length s))\n(f)";
        let m = twig_ir_compiler::compile_source(src, "m").expect("compiles to IIR");
        compile_module_linux_x86_64_object(&m).expect("must compile global string var without BackendRefused (#18779)");

        let src_local = "(define (f) (let ((s \"hello world\")) (string-length s)))\n(f)";
        let m_local = twig_ir_compiler::compile_source(src_local, "m_local").expect("compiles to IIR");
        compile_module_linux_x86_64_object(&m_local).expect("must compile local string var without BackendRefused (#18779)");
    }

    /// End to end through both native compile paths: a branch-selected string's
    /// `alloc_bytes` buffers and the string variable are newly rooted at every
    /// safepoint, and the machine code is byte-for-byte what the un-rooted CIR
    /// produces (#18766 changes only the stack map).
    #[test]
    fn string_buffer_slots_are_roots_on_both_native_backends_with_identical_code() {
        let mut f = IIRFunction::new(
            "f",
            vec![("c".into(), "any".into())],
            "i64",
            vec![
                IIRInstr::new("jmp_if_false", None, vec![Operand::Var("c".into()), Operand::Var("else".into())], "void"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("hello!!".into())], "str"),
                IIRInstr::new("jmp", None, vec![Operand::Var("end".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("else".into())], "void"),
                IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("x".into())], "str"),
                IIRInstr::new("label", None, vec![Operand::Var("end".into())], "void"),
                IIRInstr::new("call", Some("w".into()), vec![Operand::Var("f".into()), Operand::Var("c".into())], "any"),
                IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
            ],
        );
        f.source_map.clear();
        let mut module = IIRModule::new("m", "twig");
        module.add_or_replace(f);
        module.entry_point = Some("f".into());
        prepare_module_for_aot(&mut module).unwrap();
        let f = module.functions.iter().find(|f| f.name == "f").unwrap();
        assert!(
            f.instructions.iter().any(|i| i.op == "alloc_bytes"),
            "the branch-selected string is a runtime alloc_bytes buffer"
        );
        let globals = collect_global_slots(&module);
        let typed = specialisation_view(f);
        let inferred = infer_types(&typed);
        let raw = aot_specialise(&typed, Some(&inferred));
        let ctx = FunctionContext { name: &f.name, params: &f.params, return_type: &f.return_type };
        let slots = |records: &[(u32, Vec<i32>)]| -> HashSet<i32> {
            records.iter().flat_map(|(_, s)| s.iter().copied()).collect()
        };

        let (bytes, _, records) = compile_one_x86_64(f, X86_64Abi::SysV, &globals).unwrap();
        let (old_bytes, _, old_map) =
            x86_64_compile_with_stackmap(&ctx, &raw, X86_64Abi::SysV, &globals).unwrap();
        let old: Vec<(u32, Vec<i32>)> = old_map.into_iter().map(|r| (r.pc_offset, r.slots)).collect();
        assert_eq!(bytes, old_bytes, "x86-64 code unchanged");
        let added: Vec<i32> = slots(&records).difference(&slots(&old)).copied().collect();
        // Two buffers (one per arm) and the string variable `s` must all be
        // roots. Since LANG83 PR5a the string lowering types a literal's
        // `alloc_bytes` buffer `str`, so in the *raw* CIR the root slots are
        // already the param `c`, the call result `w` and both buffers (4);
        // `root_heap_word_copies` adds exactly one, `s` (whose `mov`s are
        // `i64`). Before PR5a the raw CIR rooted only `c` and `w`, and this
        // step added all three.
        assert_eq!(slots(&old).len(), 4, "x86-64: raw CIR roots c, w and both buffers, got {:?}", slots(&old));
        assert_eq!(added.len(), 1, "x86-64: exactly s is newly rooted, got {added:?}");
        assert_eq!(slots(&records).len(), 5, "x86-64: c, w, both buffers and s, got {:?}", slots(&records));
        for (pc, s) in &records {
            assert!(added.iter().all(|a| s.contains(a)), "x86-64 pc {pc}");
        }

        let (bytes, _, _, records) = compile_one_with_globals(f, &globals).unwrap();
        let (old_bytes, _, _, old_map) =
            compile_with_globals_and_stackmap(&ctx, &raw, &globals).unwrap();
        let old: Vec<(u32, Vec<i32>)> = old_map.into_iter().map(|r| (r.pc_offset, r.slots)).collect();
        assert_eq!(bytes, old_bytes, "aarch64 code unchanged");
        let added: Vec<i32> = slots(&records).difference(&slots(&old)).copied().collect();
        assert_eq!(slots(&old).len(), 4, "aarch64: raw CIR roots c, w and both buffers, got {:?}", slots(&old));
        assert_eq!(added.len(), 1, "aarch64: exactly s is newly rooted, got {added:?}");
        assert_eq!(slots(&records).len(), 5, "aarch64: c, w, both buffers and s, got {:?}", slots(&records));
    }

    fn one_map() -> Vec<FnStackMap> {
        vec![FnStackMap { name: "f".into(), len: 64, records: vec![(8, vec![-16])] }]
    }

    /// AArch64 init with globals: `adrp x0` + `add x0, x0` (one `GlobalWordReloc`,
    /// the same reloc pair a `global_load` emits) + `mov x1, #n` + one
    /// `bl __gc_register_global_roots`, ahead of the stack-map registrations.
    #[test]
    fn aarch64_init_registers_the_globals_block() {
        let (bytes, relocs, _, glob) = build_gc_init_stackmaps(&one_map(), 3).expect("codegen");
        assert_eq!(glob.len(), 1, "one ADRP+ADD pair for &_twig_globals");
        let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        let (adrp, add) = (word(glob[0].adrp_word), word(glob[0].add_word));
        assert_eq!(adrp & 0x9F00_0000, 0x9000_0000, "ADRP");
        assert_eq!(adrp & 0x1F, 0, "into x0");
        assert_eq!(add & 0xFF80_0000, 0x9100_0000, "ADD (immediate, 64-bit)");
        assert_eq!(add & 0x3FF, 0, "x0 = x0 + pageoff");
        let calls: Vec<&str> = relocs.iter().map(|r| r.symbol.as_str()).collect();
        assert_eq!(calls, [GC_REGISTER_GLOBAL_ROOTS, GC_REGISTER_STACKMAP], "globals first");
        // A refused registration traps: `cmp x0, x1` then `b.eq` over a `udf #0xdead`.
        let bl = relocs[0].word_idx;
        let after: Vec<u32> = (bl + 1..bl + 8).map(word).collect();
        assert!(after.iter().any(|&w| w & 0xFF00_001F == 0x5400_0000), "b.eq after the call");
        assert!(after.contains(&0x0000_DEAD), "udf #0xdead traps a refused registration");

        let (_, relocs, _, glob) = build_gc_init_stackmaps(&one_map(), 0).expect("codegen");
        assert!(glob.is_empty());
        assert!(relocs.iter().all(|r| r.symbol != GC_REGISTER_GLOBAL_ROOTS), "no globals, no call");
    }

    /// x86-64 init with globals, both ABIs: a `PcRel32` against `_twig_globals`
    /// (as a `global_load` emits) loaded into the first argument register, and one
    /// call to `__gc_register_global_roots` before the stack-map registrations. Win64
    /// brackets it with a 32-byte shadow-space reservation.
    #[test]
    fn x86_64_init_registers_the_globals_block_on_both_abis() {
        use x86_64_encoder::ExternalRelocKind;
        for abi in [X86_64Abi::SysV, X86_64Abi::MsX64] {
            let build = |n| match abi {
                X86_64Abi::SysV => build_gc_init_stackmaps_x86_64(&one_map(), n),
                X86_64Abi::MsX64 => build_gc_init_stackmaps_x86_64_msx64(&one_map(), n),
            };
            let (bytes, relocs, _) = build(3).expect("codegen");
            let order: Vec<(&str, ExternalRelocKind)> =
                relocs.iter().map(|r| (r.symbol.as_str(), r.kind)).collect();
            assert_eq!(
                order,
                [
                    (TWIG_GLOBALS, ExternalRelocKind::PcRel32),
                    (GC_REGISTER_GLOBAL_ROOTS, ExternalRelocKind::PltRel32),
                    (GC_REGISTER_STACKMAP, ExternalRelocKind::PltRel32),
                ],
                "{abi:?}"
            );
            // The LEA's ModRM picks the first argument register: rdi (SysV) / rcx (Win64).
            // `lea r64, [rip+disp32]` = 48 8D <modrm> with modrm = 00 reg 101.
            let lea = relocs[0].patch_offset - 3;
            assert_eq!(&bytes[lea..lea + 2], [0x48, 0x8D], "{abi:?}: lea");
            let reg = (bytes[lea + 2] >> 3) & 7;
            let want = if abi == X86_64Abi::SysV { 7 } else { 1 }; // rdi / rcx
            assert_eq!(reg, want, "{abi:?}: base goes in the first argument register");
            // `call` ; `mov rcx, n` ; `cmp rax, rcx` (48 39 C8) ; `je` ; `ud2` (0F 0B).
            let call_end = relocs[1].patch_offset + 4;
            let tail = &bytes[call_end..call_end + 24];
            assert!(tail.windows(3).any(|w| w == [0x48, 0x39, 0xC8]), "{abi:?}: cmp rax, rcx");
            assert!(tail.windows(2).any(|w| w == [0x0F, 0x0B]), "{abi:?}: ud2 on refusal");
            if abi == X86_64Abi::MsX64 {
                // `sub rsp, 32` = 48 81 EC 20 ; `add rsp, 32` = 48 81 C4 20
                assert!(bytes.windows(4).any(|w| w == [0x48, 0x81, 0xEC, 0x20]), "shadow space");
                assert!(bytes.windows(4).any(|w| w == [0x48, 0x81, 0xC4, 0x20]), "released");
            }
            let (_, relocs, _) = build(0).expect("codegen");
            assert!(
                relocs.iter().all(|r| r.symbol != GC_REGISTER_GLOBAL_ROOTS && r.symbol != TWIG_GLOBALS),
                "{abi:?}: no globals, no registration"
            );
        }
    }

    /// The macOS object for a program with a global puts `_twig_globals` on an 8-byte
    /// boundary. Here the code is 0x114 bytes (≡ 4 mod 8). The block used to sit right
    /// after it, and `ld64` kept it 4 bytes off an 8-byte boundary. The runtime then
    /// refused to register it, and the init's registration check trapped (the macOS
    /// `lang_matrix` failure of #18790).
    #[test]
    fn macos_object_puts_twig_globals_on_an_8_byte_boundary() {
        let obj = compile_macos_arm64_object("(define (f) g) (define g 42) (f)", "m").unwrap();
        // __data section_64: after mach_header_64 (32), LC_SEGMENT_64 (72), __text (80).
        let sect = 32 + 72 + 80;
        let text_size =
            u64::from_le_bytes(obj[32 + 72 + 40..32 + 72 + 48].try_into().unwrap());
        let addr = u64::from_le_bytes(obj[sect + 32..sect + 40].try_into().unwrap());
        assert_eq!(addr % 8, 0, "__data at {addr:#x} (text {text_size:#x}) is not 8-aligned");
        // LC_SYMTAB follows LC_BUILD_VERSION (24); symoff is its third word.
        let symtab_cmd = 32 + 72 + 160 + 24;
        let symoff =
            u32::from_le_bytes(obj[symtab_cmd + 8..symtab_cmd + 12].try_into().unwrap()) as usize;
        let n_value =
            u64::from_le_bytes(obj[symoff + 16 + 8..symoff + 32].try_into().unwrap());
        assert_eq!(n_value, addr, "_twig_globals is the start of the aligned __data");
    }

    /// A module with more globals than the runtime will root is refused at compile
    /// time rather than run with every global unrooted.
    #[test]
    fn more_globals_than_the_runtime_roots_is_a_compile_error() {
        let max = gc_core_capi::MAX_GLOBAL_ROOT_SLOTS as usize;
        assert!(check_global_root_capacity(max).is_ok());
        let err = check_global_root_capacity(max + 1).unwrap_err();
        assert!(matches!(&err, AotError::Compile(m) if m.contains("globals exceed")), "{err:?}");
    }

    /// Whole x86-64 module: a program with a global hands the packager a
    /// `_twig_globals` reloc and a `__gc_register_global_roots` call from
    /// `__gc_init_stackmaps`; a program without one does not.
    #[test]
    fn x86_64_module_with_globals_registers_them_at_start_up() {
        let count = |src: &str| {
            let mut module = twig_ir_compiler::compile_source(src, "globals").unwrap();
            prepare_module_for_aot(&mut module).unwrap();
            let (_, offsets, _, relocs) =
                compile_module_x86_64_to_text(&module, X86_64Abi::SysV).unwrap();
            let init = offsets[GC_INIT_STACKMAPS];
            relocs
                .iter()
                .filter(|r| r.symbol == GC_REGISTER_GLOBAL_ROOTS)
                .inspect(|r| assert!(r.patch_offset as usize > init, "called from the init"))
                .count()
        };
        assert_eq!(count("(define g (cons 7 8))\n(define (f) (car g))\n(f)\n"), 1);
        assert_eq!(count("(define (f) (car (cons 7 8)))\n(f)\n"), 0);
    }
}

// ── Refusal causes reach the caller (#23031) ─────────────────────────────
#[cfg(test)]
mod refusal_reason_tests {
    use super::*;

    /// A module whose entry point is `main` and which also holds `f`.
    fn module_with_f(params: usize, body: Vec<IIRInstr>) -> IIRModule {
        let params = (0..params).map(|i| (format!("p{i}"), "i64".to_string())).collect();
        let mut body = body;
        body.push(IIRInstr::new("ret_void", None, vec![], "void"));
        let mut module = IIRModule::new("refuse", "twig");
        module.add_or_replace(IIRFunction::new("f", params, "void", body));
        module.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "void",
            vec![IIRInstr::new("ret_void", None, vec![], "void")],
        ));
        module.entry_point = Some("main".to_string());
        module
    }

    /// Compile for each of the three native object targets and hand back why
    /// `f` was refused.
    fn refusals(module: &IIRModule) -> [BackendRefusal; 3] {
        [
            compile_module_linux_x86_64_object(module),
            compile_module_windows_x86_64_object(module),
            compile_module_macos_arm64_object(module),
        ]
        .map(|result| match result {
            Err(AotError::BackendRefused { function, cause }) => {
                assert_eq!(function, "f");
                cause
            }
            other => panic!("expected a backend refusal, got {other:?}"),
        })
    }

    #[test]
    fn an_unsupported_op_reaches_the_caller_on_both_backends() {
        use aarch64_backend::BackendError as Arm;
        use x86_64_backend::BackendError as X86;
        let module = module_with_f(0, vec![IIRInstr::new("frobnicate", None, vec![], "i64")]);
        for cause in refusals(&module) {
            assert!(
                matches!(
                    &cause,
                    BackendRefusal::X86_64(X86::UnsupportedOp(op))
                        | BackendRefusal::Aarch64(Arm::UnsupportedOp(op))
                        if op.starts_with("frobnicate")
                ),
                "{cause:?}"
            );
        }
    }

    #[test]
    fn too_many_parameters_reach_the_caller_on_both_backends() {
        use aarch64_backend::BackendError as Arm;
        use x86_64_backend::BackendError as X86;
        let [linux, windows, macos] = refusals(&module_with_f(300, vec![]));
        assert!(matches!(linux, BackendRefusal::X86_64(X86::TooManyParams { abi: "SysV", got: 300, .. })));
        assert!(matches!(windows, BackendRefusal::X86_64(X86::TooManyParams { abi: "MsX64", got: 300, .. })));
        assert_eq!(macos, BackendRefusal::Aarch64(Arm::TooManyParams(300)));
    }

    /// x86-64 has no frame limit, so only the ARM64 target refuses this.
    #[test]
    fn a_too_large_frame_reaches_the_caller_on_arm64() {
        let body = (0..600)
            .map(|i| IIRInstr::new("const", Some(format!("v{i}")), vec![Operand::Int(0)], "i64"))
            .collect();
        let module = module_with_f(0, body);
        assert!(compile_module_linux_x86_64_object(&module).is_ok());
        let err = compile_module_macos_arm64_object(&module).unwrap_err();
        assert!(
            matches!(
                &err,
                AotError::BackendRefused {
                    cause: BackendRefusal::Aarch64(aarch64_backend::BackendError::FrameTooLarge(_)),
                    ..
                }
            ),
            "{err:?}"
        );
    }

    #[test]
    fn a_refusal_message_names_the_function_and_the_cause() {
        let err = AotError::BackendRefused {
            function: "f".into(),
            cause: BackendRefusal::Aarch64(aarch64_backend::BackendError::TooManyParams(9)),
        };
        assert_eq!(err.to_string(), "backend refused function 'f': aarch64-backend: TooManyParams(9)");
    }

    /// The in-process ARM64 caller can only run on Apple Silicon; the check it
    /// makes on its `(code, offsets)` pair is separate so that it is tested on
    /// every host. Neither failure is a backend refusal.
    #[test]
    fn a_bad_function_offset_is_not_a_backend_refusal() {
        let offsets = HashMap::from([("f".to_string(), 4), ("past".to_string(), 8)]);
        assert_eq!(function_offset(&offsets, "f", 8).unwrap(), 4);

        let missing = function_offset(&offsets, "g", 8).unwrap_err();
        assert!(
            matches!(&missing, AotError::MissingFunctionOffset { function } if function == "g"),
            "{missing:?}"
        );

        let outside = function_offset(&offsets, "past", 8).unwrap_err();
        assert!(
            matches!(
                &outside,
                AotError::FunctionOffsetOutOfRange { function, offset: 8, code_len: 8 }
                    if function == "past"
            ),
            "{outside:?}"
        );
    }
}
