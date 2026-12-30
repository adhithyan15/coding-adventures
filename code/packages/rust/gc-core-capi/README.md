# gc-core-capi

C ABI for [`gc-core`](../gc-core)'s flat-native heap — the garbage collector a
**native-AOT** executable links so its emitted heap ops (`alloc` / `field_load` /
`field_store` / `safepoint`) resolve to a real collector.

This crate compiles to `libgc_core_capi.a` (static) and `libgc_core_capi.dylib/.so`
(dynamic). It is the concrete realisation of LANG16's `gc_runtime_<target>.a`
companion archive, and it **supersedes `twig-aot/runtime/twig_gc.c`**: the same flat
mark-and-sweep model, but one generic Rust collector shared by every native consumer
(native-AOT, LLVM, WASM) instead of a Twig-specific C fork.

See the design in [`AOT00-T1-precise-gc.md`](../../../specs/AOT00-T1-precise-gc.md)
(§3.1 "two heap representations", §11 sequencing) and
[`LANG16-gc-core.md`](../../../specs/LANG16-gc-core.md).

## Where it fits

```
                 vm-core / jit-core ── gc-core (managed-object heap: Box<dyn HeapObject>)
                                         │
IIR alloc/field_*/safepoint ─ native-AOT ┴ gc-core FlatHeap (flat real-memory heap)
                                         │
                                    gc-core-capi  ── libgc_core_capi.a  (this crate)
                                         │
                              linked into the AOT'd native executable
```

The interpreters use `gc-core`'s managed-object collector; native output uses
`gc-core`'s `FlatHeap` through this C ABI. Both run the same algorithm and share
`gc-core`'s `HeapKind` / `RootSet` / `WriteBarrier` / adaptive-policy machinery.

## The ABI (`include/gc_core.h`)

| Symbol | Meaning |
|---|---|
| `int64_t __gc_alloc(int64_t n)` | allocate `n` zeroed bytes; returns a real pointer (as `int64`), `0` on failure/`n<=0` |
| `int64_t __gc_alloc_kind(int64_t n, uint16_t kind)` | as above, tagging the object with a registered `kind` id → precise interior tracing (`0` = conservative) |
| `int64_t __gc_register_kind(const int64_t *field_offsets, int64_t count)` | register a ref-field map, returns a 1-based `kind` id for `__gc_alloc_kind` (precise tracing) |
| `int64_t __gc_collect_roots(const int64_t *roots, int64_t count)` | mark from `count` root words, sweep; returns objects freed |
| `int64_t __gc_collect_region(const uint8_t *base, int64_t len)` | mark from every candidate pointer in a raw region, sweep; returns objects freed |
| `int64_t __gc_collect(void)` | conservative collection rooted at this thread's live stack + callee-saved registers (no caller roots); returns objects freed |
| `int64_t __gc_safepoint(void)` | paced collect — once the live set reaches the adaptive threshold, runs `__gc_collect_minor_precise` (only if `__gc_set_auto_minor(1)` attested barrier coverage) or `__gc_collect_compacting`/`__gc_collect_precise`, per `FlatHeap::should_collect_minor`/`should_compact`'s priority order; returns objects freed (0 if throttled) |
| `void __gc_write_barrier(int64_t parent, int64_t child)` | generational write barrier — records an old `parent` so a minor cycle finds its young children (O(1); `child` not dereferenced) |
| `int64_t __gc_collect_minor(void)` | minor (young-only) collection rooted at this thread's stack + registers; reclaims young garbage without scanning the old generation; returns objects freed |
| `int64_t __gc_collect_minor_precise(void)` | minor collection rooted precisely at this thread's stack (AOT00-T8) — the generational analogue of `__gc_collect_precise`; returns objects freed |
| `void __gc_set_max_minor_streak(int64_t cap)` / `int64_t __gc_max_minor_streak(void)` | tune/read the cap on consecutive automatic minor collections before one is forced to be full (default `8`; clamped `1..=UINT32_MAX`) |
| `void __gc_set_auto_minor(int64_t on)` / `int64_t __gc_is_auto_minor(void)` | attest every reference store this embedder emits is `__gc_write_barrier`-covered, enabling `__gc_safepoint`'s automatic minor path — **off by default**; enabling it without real barrier coverage is a use-after-free, not a leak |
| `int64_t __gc_live_bytes(void)` | live payload bytes |
| `int64_t __gc_collection_count(void)` | collections run so far |
| `void __gc_reset(void)` | drop the whole heap; free everything |
| `int64_t __gc_register_stackmap(func_start, func_len, num_records, pc_offsets, frame_sizes, callee_masks, slot_counts, slots_flat)` | register a function's stack maps (code range + per-safepoint live-ref records) for precise-root resolution; returns records stored, `0` if rejected |
| `int64_t __gc_stackmap_count(void)` | number of functions registered |
| `void __gc_stackmap_reset(void)` | drop all registered stack maps (tests / teardown) |
| `int64_t __gc_register_global_roots(int64_t *base, int64_t count)` | register `count` word slots at `base` (a program's globals) as precise roots of every collection — marked, and rewritten by a compaction; returns `count`, `0` if rejected |
| `int64_t __gc_global_root_count(void)` | number of global root slots registered |
| `void __gc_global_roots_reset(void)` | drop all registered global roots (tests / teardown) |
| `int64_t __gc_collect_precise(void)` | full collect rooted precisely at this thread's stack — walks the frame-pointer chain (stack-mapped frames precise, rest conservative); returns objects freed |

`__gc_alloc` returns a **real, 16-byte-aligned pointer** to memory the caller reads
and writes directly. Tracing is conservative (raw + tag-stripped candidate words);
a live object is never freed. The heap is single-threaded (matching `twig_gc.c`), one
process-wide instance.

## Usage (C)

```c
#include "gc_core.h"

int64_t cell = __gc_alloc(16);        /* a cons cell: [car][cdr] */
*(int64_t *)cell = 42;                /* car = 42 */
int64_t roots[1] = { cell };
__gc_collect_roots(roots, 1);         /* cell is rooted → survives */
```

## Status

This is **T1 rung 0** — the linkable flat collector. It now covers the full
conservative collector `twig_gc.c` shipped, in three layers: explicit roots
(`__gc_collect_roots`), a raw memory region (`__gc_collect_region`), and the
argument-less **conservative C-stack scan** (`__gc_collect`) — plus the **paced**
`__gc_safepoint` (collect only past the adaptive threshold) that `__gc_alloc` also
drives under memory pressure. All pure Rust, no C.

`__gc_collect` is the drop-in for `twig_gc.c`'s `__twig_gc_collect`: it spills the
callee-saved registers — both integer and FP/SIMD (`d8`–`d15` on aarch64,
`xmm6`–`xmm15` on Win64), so a NaN-boxed reference held only in an FP register is
never missed — to the stack (an `asm!` block replacing `setjmp`), reads the
stack pointer, finds the thread's stack base via the platform thread API (bare
`extern` bindings — `pthread_get_stackaddr_np` on macOS, `pthread_getattr_np` /
`pthread_attr_getstack` on Linux, `GetCurrentThreadStackLimits` on Windows), and
hands `[sp, base)` to `__gc_collect_region`. Supported targets are exactly the
native-AOT ones: aarch64 (macOS) and x86_64 (Linux, Windows); anything else is a
hard `compile_error!` rather than a silent unsound fallback.

On Linux x86-64, the full `__gc_collect_precise` and
`__twig_gc_collect_precise` entries capture incoming RBX, saved caller RBP, and
R12–R15 in an initialized 48-byte snapshot before entering compiled collector
code. The walker uses the stable entry frame as its lower mutator boundary and
scans the snapshot separately. This excludes collector scratch while preserving
incoming registers, mapped or conservative caller frames, and registered globals.
Invalid entry bounds refuse the cycle. SysV x86-64 has no callee-saved SIMD
registers. Other platforms and collection entry families retain their existing
scan paths; this change does not establish their qualification. See
[LANG46d](../../../specs/LANG46d-linux-entry-register-snapshots.md).
The ordinary full nonmoving branch of both paced safepoint exports also consumes
that snapshot. Pacing and minor/compacting policy selection stay unchanged;
other policies and platforms retain their existing root discovery. See
[LANG46e](../../../specs/LANG46e-linux-full-safepoint-snapshots.md).

Stack-map registration accepts readable byte-packed element arrays, including
inline tables placed directly after emitted instructions. It reads each PC,
frame size, mask, count and reference slot with an unaligned load into owned
records. Null optional arrays and zero/negative slot-count behavior remain the
same; supplied reference slots are preserved.

The archive also exports **twig-compat aliases** — `__twig_gc_alloc` /
`__twig_gc_collect` / `__twig_gc_safepoint` / `__twig_gc_live_bytes` /
`__twig_gc_collection_count` (module `twig_compat`) — thin wrappers over the
`__gc_*` ABI. The AOT code generators and `dynval_runtime.c` reference the names
`twig_gc.c` exported; these aliases let this archive satisfy them so `twig_gc.c`
can be retired without changing the emitters.

**Precise interior tracing** is available: `__gc_register_kind` records an
object layout's ref-field offsets and returns a `kind` id for `__gc_alloc_kind`,
so typed objects are traced exactly (only their ref fields) rather than
conservatively. **Generational** collection is wired through the C ABI too
(`__gc_write_barrier` + `__gc_collect_minor`).

**Precise roots** are now under way. The `gc-core` side — `StackMapRecord` /
`StackMapTable` and `collect_precise` (mark from exactly the slots a stack map
names) — landed in `gc-core` 0.8.0. This crate now adds the code-address half:
`__gc_register_stackmap` registers each compiled function's stack maps into a
sorted, non-overlapping registry, so an internal `resolve(return_address)` can
map any unwound return address to the `StackMapRecord` live there in `O(log n)`.
That is the code-address analogue of `__gc_register_kind` (object-layout map) —
together, the two maps a precise collector needs.

**Global roots** (#18765). A compiled program's globals live in a data section
that no stack map names and no stack scan reaches, so an image registers its
globals block once at start-up with `__gc_register_global_roots(base, count)`
(twig-aot's generated `__gc_init_stackmaps` does). Every collection entry —
conservative, precise, minor, incremental (at `start` and again at `finish`) and
compacting, plus `__gc_collect_roots` / `__gc_collect_region` — appends each
registered slot's address to its precise root slots, so a global's object is
marked and, under compaction, moved with the global rewritten in place. Slots
rather than a conservative region, so global-reachable data stays movable; see
`src/global_roots.rs`.

Incremental start, bounded stepping, and finish now live together in
`src/incremental_scan.rs`. On Linux x86-64, start shades roots built from the
trampoline's pre-prologue register snapshot; finish builds a fresh snapshot and
root set before sweeping. Invalid start roots leave no phase active, while
invalid finish roots abandon the phase without sweeping. Other platforms keep
their existing spill-based fallback.

The precise stack walk is now wired end-to-end: `precise_walk::build_precise_roots`
unwinds the frame-pointer chain into precise slots (`frame_root_slots`) for mapped
frames and conservative `[fp, caller_fp)` regions for unmapped ones, and the
argument-less **`__gc_collect_precise`** captures the running thread's stack pointer
/ base (mirroring `__gc_collect`'s register spill), walks, and collects both in one
`collect_mixed` cycle. With no stack maps registered it degrades to exactly
`__gc_collect`; as frames are mapped they shed floating garbage. An unwalkable stack
degrades to a conservative scan, never a missed root.

The walk's anchor (its first frame record) does not come from the frame-pointer
register. Every precise entry point is a tiny **naked trampoline** that pushes the
record itself and passes its address to the Rust body:

```text
x86-64 SysV:  push rbp; mov rbp, rsp; mov rdi, rbp; call body; pop rbp; ret
x86-64 Win64: push rbp; mov rbp, rsp; sub rsp, 32; mov rcx, rbp; call body; add rsp, 32; pop rbp; ret
AArch64:      stp x29, x30, [sp, #-16]!; mov x29, sp; mov x0, x29; bl body; ldp x29, x30, [sp], #16; ret
```

So the anchor is valid on every ABI whatever the compiler flags (on Win64 LLVM sets
`rbp` with `lea rbp, [rsp+N]`, so reading the register there was wrong). See
`stack_scan.rs` section 2b.

Still to come (own PRs):

- **Backend record emission** — the code generators (aarch64 / x86_64 / LLVM) emit
  `StackMapRecord`s at safepoints and call sites and register them via
  `__gc_register_stackmap`, so `__gc_collect_precise` actually resolves real frames
  in production (until then every frame is unmapped → conservative). Frames between
  the collect call and the mapped code also need frame pointers to be walked
  precisely (`twig-aot` builds this crate with `-Cforce-frame-pointers=yes`).
- **Moving / compacting**, then **incremental** — the rest of the ladder, all as
  `gc-core` algorithms.

## Conservative word boundaries in the precise walk

The walker preserves the eight-byte candidate-word grid relative to the supplied
`sp`, even when that absolute address is unaligned. An initial frame pointer off
that grid falls back to the whole readable span. An off-grid forward link stops
before map resolution and scans the current remainder. Incomplete frame records
also use that fallback: a tail shorter than sixteen bytes can still contain a
complete root word.

[LANG46k](../../../specs/LANG46k-precise-walk-word-boundaries.md) tests all short
tail lengths and absolute SP alignments, plus misaligned starts and forward
links. Local-heap tests pair live-object retention with cold-object reclamation;
valid mapped frames retain their precise slots and unnamed-local reclamation.
These checks assume ABI-valid frame links and maps; they do not authenticate an
aligned fabricated link that resolves to a map.

## Build & test

```
cargo build -p gc-core-capi     # produces libgc_core_capi.a
cargo test  -p gc-core-capi     # host tests exercising the exported ABI
```

## Byte-buffer validation

The collector owns dedicated pointer-free kinds for the native byte access
ABI. It checks the exact base, kind, and index and
performs the access while holding the heap lock.

`cargo test -p gc-core-capi` runs the ABI unit cases, exhaustive small-buffer
cases, and seeded index fuzzing against safe slice indexing. Run
`z3 tests/byte-bounds.smt2` from this package to check the 64-bit address
arithmetic and the simulator's index predicate. The expected result is
`unsat`, meaning that no accepted index wraps or leaves a valid allocation.
The solver assumes the allocation and kind were already validated.

## Linux x86-64 full compacting entry snapshots

On Linux x86-64, the direct full compacting GC and Twig exports and the full
moving safepoint branch consume the six-word integer callee-saved snapshot
captured by their naked trampoline before the compiled Rust collector body
begins. The root set combines precise slots for mapped caller frames,
conservative regions for unmapped caller frames, registered globals, and that
initialized snapshot region. This excludes collector-frame scratch while
preserving incoming live words and the existing moving, pinning, and
pointer-rewrite behavior.

This full-collection change leaves the minor and incremental families separate;
the moving-minor extension is described below. Allocation pacing and non-Linux
entry paths are unchanged. SysV x86-64 has no callee-saved floating-point
registers; this does not make claims about FP registers or other platforms.


## Linux x86-64 moving-minor entry snapshots

The direct GC/Twig minor compacting exports and their moving-minor safepoint
branch also consume the early six-word integer snapshot. They retain the
`auto_minor` barrier-coverage attestation, policy precedence, caller roots and
registered global slots. Snapshot and caller conservative roots are pinned;
precise global slots can move and are rewritten by the existing collector.

LANG46h pairs live R12 membership checks with young-object reclamation through
four native routes under the real minor policy. Separate owned synthetic inputs
check caller/snapshot pinning, precise-global relocation, and cold-word
reclamation; unattested direct entries remain no-ops. Diagnostic addresses are
not registered roots, and the native fixture makes no whole-thread sole-root
claim. Non-moving minor, incremental, non-Linux and FP behavior is outside this
extension. Finite native tests do not establish package coverage or release
qualification.

## Linux x86-64 non-moving minor entry snapshots

The direct GC/Twig minor-precise exports and the plain-minor safepoint branch
consume the same six initialized incoming integer words before a compiled
prologue can hide them. The validated root constructor retains caller frames
and registered globals while excluding collector scratch. Barrier attestation
is checked before stack discovery; the non-moving collector remains unchanged.

LANG46i pairs live R12 membership-before-read with dead-young reclamation on
four native routes. Six real training cycles select minor scope without
compaction: five zero-survival cycles followed by seven survivors out of ten
produce a survival EMA of 0.14 and final object-count fragmentation of 0.3.
Separate owned inputs check snapshot, caller, global and cold-object behavior;
unattested direct entries remain no-ops. Ambient frames may also retain live
handles. Incremental, non-Linux and FP behavior remain outside this extension;
these finite tests do not establish complete coverage or qualification.
