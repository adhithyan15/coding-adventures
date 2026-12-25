/*
 * gc_core.h — C ABI for gc-core's flat-native heap.
 * =================================================================
 *
 * Declarations for the symbols exported by `libgc_core_capi.a` (the Rust
 * `gc-core-capi` crate). This archive is LANG16's `gc_runtime_<target>.a`:
 * a native-AOT executable links it so its emitted `alloc` / `field_*` /
 * `safepoint` ops resolve to a real garbage collector. It supersedes the
 * Twig-specific `twig_gc.c` — the same flat mark-and-sweep model, but one
 * generic collector (gc-core) shared by every native consumer.
 *
 * See code/specs/AOT00-T1-precise-gc.md and code/specs/LANG16-gc-core.md.
 *
 * Model
 * -----
 *   __gc_alloc(n) returns a REAL pointer (as int64_t) to n zeroed bytes; the
 *   payload is 16-byte aligned. Compiled code reads/writes it directly at byte
 *   offsets. A returned pointer stays valid until a __gc_collect_roots that
 *   does not root it, or __gc_reset.
 *
 *   Tracing is conservative: each root word and each aligned word inside a
 *   reachable object is treated as a candidate pointer (raw and low-3-bit
 *   tag-stripped, for NaN-boxed heap references). False positives retain a dead
 *   object one extra cycle; a live object is never freed.
 *
 *   Single-threaded (matching twig_gc.c). One process-wide heap.
 */
#ifndef GC_CORE_H
#define GC_CORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* WHEN THE COLLECTOR RUNS OUT OF MEMORY
 *
 * Every collecting function that returns "objects freed" returns a NEGATIVE
 * number instead if the collector could not get the working memory it needed:
 *   -1 worklist          -2 remembered set     -3 root list
 *   -4 promotion list    -5 forwarding table   -6 movable set
 *   -7 copy arena        -8 arena list
 * Nothing observable changed, and a later call behaves normally.
 * __gc_collect_incremental_start returns 0 or such a code; a failed
 * __gc_collect_incremental_finish also abandons the cycle. */

/* Allocate n zeroed bytes; returns the payload pointer as int64_t, or 0 on
 * n <= 0, size overflow, or allocator failure. */
int64_t __gc_alloc(int64_t n);

/* As __gc_alloc, tagging the object with a HeapKind id (0 = opaque / trace
 * conservatively; a registered kind id enables precise interior tracing). */
int64_t __gc_alloc_kind(int64_t n, uint16_t kind);

/* Register a reference-field map (the byte offsets of an object layout's ref
 * fields) and return a 1-based kind id to pass to __gc_alloc_kind. Objects of
 * that kind are traced PRECISELY — only the mapped offsets are followed — so a
 * look-alike-pointer integer in a non-reference field cannot pin a phantom
 * child. A null list or count <= 0 registers an opaque (no-ref-field) kind;
 * negative offsets are ignored. This is how a frontend teaches the collector
 * its object layouts (records, tuples, Ruby/Python/JS objects). */
int64_t __gc_register_kind(const int64_t *field_offsets, int64_t count);

/* Register a VARIABLE-LENGTH REFERENCE-ARRAY kind: `fixed_count` fixed ref-field
 * offsets at `fixed` (like __gc_register_kind), followed by a TAIL region — every
 * aligned 8-byte word in [tail_from, size) of an instance is a reference. One kind
 * thus describes arrays of every length (the tail follows the instance's own alloc
 * size), so a JS/Ruby/Python array, a vector, or a hash's backing store is traced —
 * and under the compacting collector RELOCATED — precisely instead of conservatively
 * (a conservative array pins itself and every element it references). Every word in
 * [tail_from, size) MUST hold a reference (base pointer, NaN-box tag ok, or null);
 * tail_from is rounded up to a multiple of 8; a negative tail_from is treated as 0.
 * A null `fixed` or fixed_count <= 0 means "no fixed fields, tail only". */
int64_t __gc_register_ref_array_kind(const int64_t *fixed, int64_t fixed_count,
                                     int64_t tail_from);

/* Return the kind id of the live heap object at payload address `ptr`, or 0 if `ptr`
 * is not inside any live GC block (null / non-heap / stale). Lets a frontend tell one
 * object class from another that shares the heap tag — e.g. a closure kind from a cons
 * kind for procedure?/pair? — from a value it has already stripped of its low-bit tag.
 * Read-only; `ptr` is validated before any header read (a bogus value yields 0). */
int64_t __gc_kind_of(int64_t ptr);

/* Mark from `count` root words at `roots`, plus the words in every registered
 * global slot (__gc_register_global_roots), then sweep. Returns objects freed.
 * A null `roots` or count <= 0 means "no roots" besides the globals. */
int64_t __gc_collect_roots(const int64_t *roots, int64_t count);

/* Mark from every candidate pointer in the raw region [base, base+len), then
 * sweep. Returns objects freed. This is the region-scan primitive for rooting
 * from memory the collector must scan itself — a spilled-register block, or the
 * machine call stack between the stack pointer and the thread's stack base. The
 * argument-less native collect/safepoint drop-ins (a follow-up) discover that
 * range and call this. The registered global slots (__gc_register_global_roots)
 * are precise roots too. A null `base` or len <= 0 means "no region": only the
 * globals root anything (none registered → free all). */
int64_t __gc_collect_region(const uint8_t *base, int64_t len);

/* Run a full conservative collection rooted at THIS THREAD'S live C stack and
 * callee-saved registers — no caller-supplied roots. Spills callee-saved
 * registers to the stack, reads the stack pointer, finds the thread's stack
 * base (pthread on macOS/Linux, GetCurrentThreadStackLimits on Windows), and
 * hands [sp, base) to __gc_collect_region. This is the drop-in for the native
 * backend's argument-less collect/safepoint points, where the only roots are
 * whatever the machine is holding. Returns objects freed. Single-threaded. */
int64_t __gc_collect(void);

/* Paced collect: run a collection ONLY if the live set has reached the heap's
 * adaptive threshold; otherwise do nothing. Returns objects freed (0 if no
 * collection ran). Drop-in for twig_gc.c's __twig_gc_safepoint — the native
 * backend calls it at loop back-edges and function entries, and it collects
 * only under memory pressure so a tight allocation loop can't starve the GC.
 * __gc_alloc also runs this same paced collect before allocating.
 *
 * Which collection kind runs is the adaptive policy's call (AOT00-T8): minor
 * (__gc_collect_minor_precise) when __gc_set_auto_minor(1) has attested barrier
 * coverage AND the survival-ratio signal recommends it AND the minor-streak cap
 * hasn't been hit; else compacting (__gc_collect_compacting) when the fragmentation
 * signal recommends it; else a plain precise collect (__gc_collect_precise). Always
 * safe to call regardless of which kind runs — with no attestation (the default),
 * this behaves exactly as it did before AOT00-T8. */
int64_t __gc_safepoint(void);

/* Generational write barrier: call whenever the mutator stores a heap reference
 * `child` into a field of heap object `parent` (both payload addresses). If
 * `parent` is old, it is recorded so a later __gc_collect_minor scans it for the
 * young objects it now references. O(1); `child` is never dereferenced. `parent`
 * must be a live GC-object payload (a `parent < 32` is ignored). */
void __gc_write_barrier(int64_t parent, int64_t child);

/* Minor (young-generation-only) collection rooted at this thread's live stack +
 * callee-saved registers — the generational analogue of __gc_collect. Reclaims
 * only young garbage; old objects are never scanned or freed (old->young pointers
 * are reached through the remembered set __gc_write_barrier populates). Returns
 * objects freed. Requires every old->young store to have called the barrier. */
int64_t __gc_collect_minor(void);

/* Live payload bytes. */
int64_t __gc_live_bytes(void);

/* Collections run since process start (or last __gc_reset). */
int64_t __gc_collection_count(void);

/* Set the generational tenuring age: a young object is promoted to the old
 * generation only after surviving `threshold` collections (default 1 = immediate
 * tenuring). A larger value keeps short-lived objects young longer so a cheap minor
 * GC reclaims them. Clamped to 1..=255 (0/negative -> 1). Safe at any time. */
void __gc_set_tenure_age(int64_t threshold);

/* The current generational tenuring age (see __gc_set_tenure_age). */
int64_t __gc_tenure_age(void);

/* Set the cap on consecutive paced minor collections (AOT00-T8) — how many
 * __gc_safepoint calls in a row may run a minor collection before one is forced to
 * be full, bounding how stale old-generation garbage can get under a sustained
 * low-survival-ratio workload. Clamped to 1..=UINT32_MAX (0/negative -> 1). Default
 * 8. Safe at any time. */
void __gc_set_max_minor_streak(int64_t cap);

/* The current minor-streak cap (see __gc_set_max_minor_streak). */
int64_t __gc_max_minor_streak(void);

/* Attest that EVERY reference store this embedder's compiled output performs is
 * covered by __gc_write_barrier, and thereby allow __gc_safepoint to run automatic
 * minor collections. OFF BY DEFAULT. A minor collection's correctness depends
 * entirely on the remembered set being complete: if the code generator does not call
 * __gc_write_barrier on every old->young reference store, calling this with a
 * nonzero `on` lets __gc_safepoint free a still-referenced young object — a real
 * use-after-free, not a leak. Do not call this without verifying that. */
void __gc_set_auto_minor(int64_t on);

/* Whether automatic minor scheduling is attested-safe (see __gc_set_auto_minor).
 * Returns 0/1. */
int64_t __gc_is_auto_minor(void);

/* Drop the whole heap (frees everything) and reset counters. */
void __gc_reset(void);

/* ── Stack-map registry (precise roots) ─────────────────────────────────────
 * Register one compiled function's stack maps so the precise stack walker can
 * turn a return address inside it into the live-reference slots at that PC. Call
 * once per function at image start-up, before any collection.
 *
 * The function occupies the code range [func_start, func_start + func_len). Its
 * num_records safepoint records are passed as PARALLEL FLATTENED arrays, each of
 * length num_records:
 *   pc_offsets[i]   — safepoint offset from func_start (the lookup key)
 *   frame_sizes[i]  — frame size in bytes (walker steps to the caller); may be NULL
 *   callee_masks[i] — bitmask of callee-saved regs holding refs here; may be NULL
 *   slot_counts[i]  — number of reference slots for record i (negative => 0)
 * plus one concatenated slots array read record-by-record through the counts:
 *   slots_flat      — record i owns the next slot_counts[i] entries (FP-relative
 *                     byte offsets, may be negative); may be NULL if all counts 0.
 *
 * Returns the number of records stored (> 0), or 0 if rejected (func_len == 0,
 * func_len > UINT32_MAX (pc_offset is a uint32), num_records <= 0, a required
 * array NULL, the range wraps, or it overlaps an already-registered function).
 * frame_sizes/callee_masks are carried for the walker; resolution uses only
 * pc_offsets + slots. */
int64_t __gc_register_stackmap(uint64_t func_start, uint64_t func_len,
                               int64_t num_records, const uint32_t *pc_offsets,
                               const uint32_t *frame_sizes,
                               const uint16_t *callee_masks,
                               const int32_t *slot_counts,
                               const int32_t *slots_flat);

/* Full collection rooted PRECISELY at this thread's stack. Captures the current
 * frame pointer and unwinds the frame-pointer chain: frames with a registered stack
 * map (see __gc_register_stackmap) contribute exact reference slots, the rest are
 * scanned conservatively — all collected in one cycle. Callee-saved registers are
 * spilled and scanned conservatively too. With no maps registered it degrades to
 * exactly __gc_collect; an unwalkable stack likewise degrades to a conservative
 * scan, never a missed root. Returns objects freed. Same threading contract as
 * __gc_collect. (For precision the image must be built with frame pointers.) */
int64_t __gc_collect_precise(void);

/* Minor (young-generation-only) collection rooted PRECISELY at this thread's stack
 * (AOT00-T8) — the generational analogue of __gc_collect_precise, using the SAME
 * frame-pointer walk (precise slots for stack-mapped frames, conservative regions for
 * the rest). Reclaims only young garbage; old objects are never scanned or freed (see
 * __gc_collect_minor). With no maps registered it degrades to exactly
 * __gc_collect_minor. Returns objects freed. Same threading contract as
 * __gc_collect_precise.
 *
 * REQUIRES __gc_set_auto_minor(1) attestation, same as __gc_safepoint's AUTOMATIC
 * minor path — this direct entry is gated identically (security-review hardening:
 * an earlier version let a direct caller bypass the attestation gate entirely).
 * Unattested, this is a safe no-op: collects nothing and returns 0. Calling this
 * after attesting still requires every old->young reference store to have gone
 * through __gc_write_barrier; the caller (not gc-core) is responsible for that. */
int64_t __gc_collect_minor_precise(void);

/* Full **moving/compacting** collection rooted PRECISELY at this thread's stack — the
 * relocating analogue of __gc_collect_precise (spec AOT00-T3-moving-collector.md §5). The
 * SAME frame-pointer walk yields precise reference slots (for stack-mapped frames) and
 * conservative regions (unmapped frames + spilled callee-saved registers); those roots then
 * drive a compacting cycle that EVACUATES the movable survivors into a fresh arena and
 * rewrites every pointer that named them — including writing each forwarded address back
 * into its precise root slot, so the mutator's stack points at the relocated objects when
 * this returns. Only objects reachable purely precisely (named by a stack map, no
 * conservative in-edge) move; anything a conservative region can reach is pinned and stays
 * put. With no stack maps registered nothing is movable and this degrades to exactly
 * __gc_collect_precise, so it is always safe to call. Returns objects reclaimed (genuinely
 * dead only — a relocated object is a survivor, not a free). For precision + safety the image
 * must be built with frame pointers. Same threading contract as __gc_collect_precise. */
int64_t __gc_collect_compacting(void);

/* Minor (young-generation-only) collection rooted PRECISELY at this thread's stack
 * that also COMPACTS — evacuates its young survivors into a compact arena instead of
 * sweeping them in place (AOT00-T9 §5, PR-5). The moving-minor cell in the same
 * moving x generational-scope 2x2 the three collectors above fill the other three
 * cells of; shares __gc_collect_minor_precise's identical frame-pointer walk.
 *
 * REQUIRES __gc_set_auto_minor(1) attestation, same as __gc_collect_minor_precise —
 * and for a STRICTLY STRONGER reason: a non-moving minor cycle tolerates an
 * occasional missed __gc_write_barrier call as long as the child it would have
 * recorded is independently reachable; a moving minor cycle does not have that
 * slack (see gc_core::FlatHeap::collect_minor_compacting's own Safety doc). Gating
 * on the same auto_minor flag does not by itself prove an attesting embedder's
 * coverage meets this stronger bar -- that responsibility still rests with whoever
 * calls __gc_set_auto_minor. Unattested, this is a safe no-op: collects nothing and
 * returns 0.
 *
 * With no stack maps registered nothing is precisely reachable and therefore
 * nothing is movable, so this degrades to exactly __gc_collect_minor_precise.
 * Returns objects reclaimed (genuinely dead only; a relocated survivor is not a
 * free). Same threading contract as __gc_collect_minor_precise. */
int64_t __gc_collect_minor_compacting(void);

/* ── Incremental (bounded-pause) collection ─────────────────────────────────
 * A three-call cooperative cycle (spec AOT00-T4-incremental-collector.md §6) that
 * decomposes a full mark into bounded slices so the mutator sees short pauses instead of one
 * long one. Drive it as:
 *
 *     __gc_collect_incremental_start();
 *     while (!__gc_collect_incremental_step(BUDGET)) { ... mutator runs a slice ... }
 *     freed = __gc_collect_incremental_finish();
 *
 * `start` captures the precise roots ONCE (the same frame-pointer walk as
 * __gc_collect_precise) and shades them grey. Reference stores the mutator makes BETWEEN steps
 * must go through __gc_write_barrier, whose incremental half shades the stored child grey
 * (the Dijkstra insertion barrier) so a live object is never stranded. `step` advances marking
 * by up to `budget` objects and returns 1 when marking is complete, 0 otherwise (a negative
 * budget is treated as 0). `finish` RE-SCANS the current roots (stack, spilled registers and
 * registered globals: stores into roots have no barrier, so an object moved out of the heap
 * into a root during the phase is found here), then sweeps the unreachable objects and returns
 * the count reclaimed; like `start` it walks the caller's stack. If `start` could not trust the
 * stack it enters no phase: `step` then returns 1 immediately and `finish` returns 0, so
 * nothing is freed (bias-to-leak, as __gc_collect_precise). If `finish` cannot trust the
 * stack, it abandons the cycle without freeing anything.
 * Single-threaded; no other collection may run between start and finish. */
int64_t __gc_collect_incremental_start(void);
int64_t __gc_collect_incremental_step(int64_t budget);
int64_t __gc_collect_incremental_finish(void);

/* One compiled function's stack-map descriptor in a module table (see
 * __gc_register_stackmap_module). Mirrors the __gc_register_stackmap arguments;
 * frame_sizes / callee_masks may be NULL. Emitted into the image's read-only data,
 * one per function, pointing at the per-function pc/count/slot arrays. */
typedef struct {
    uint64_t        func_start;
    uint64_t        func_len;
    int64_t         num_records;
    const uint32_t *pc_offsets;
    const uint32_t *frame_sizes;   /* nullable */
    const uint16_t *callee_masks;  /* nullable */
    const int32_t  *slot_counts;
    const int32_t  *slots_flat;
} GcStackmapModuleEntry;

/* Register every function of a compiled module in one call — the entry an
 * AOT image's start-up path invokes (a thin loop over __gc_register_stackmap).
 * `entries` points to `n` descriptors; a NULL/`n<=0` call is a no-op. Returns the
 * total records registered. This is what lets __gc_collect_precise resolve real
 * frames instead of falling back to a conservative scan. */
int64_t __gc_register_stackmap_module(const GcStackmapModuleEntry *entries, int64_t n);

/* Number of functions currently registered via __gc_register_stackmap. */
int64_t __gc_stackmap_count(void);

/* Drop all registered stack maps. Code maps normally live for the whole process,
 * so this is NOT run by __gc_reset; it is for test isolation / teardown. */
void __gc_stackmap_reset(void);

/* ── Global roots (#18765) ──────────────────────────────────────────────────
 * Register `count` 8-byte slots starting at `base` -- a program's globals, which
 * live in a data section that no stack map names and no stack scan reaches -- as
 * PRECISE roots of every collection (conservative, precise, compacting, minor,
 * incremental). Each slot is treated like a stack-map slot: its word is marked,
 * and a compacting collection writes a moved object's new address back into it.
 * Call once at image start-up (twig-aot's __gc_init_stackmaps does, passing
 * &_twig_globals and the global count). Returns `count` on success (registering
 * the same block again is a no-op that also returns `count`), or 0 if rejected:
 * NULL base, count <= 0 or > 2^24, base not 8-byte aligned, a wrapping range, or
 * one overlapping a different registered block. The range must stay readable AND
 * writable while registered. */
int64_t __gc_register_global_roots(int64_t *base, int64_t count);

/* Number of global root slots registered. */
int64_t __gc_global_root_count(void);

/* Drop all registered global roots. Like the stack maps, NOT run by __gc_reset;
 * for test isolation / teardown. */
void __gc_global_roots_reset(void);

/* ── twig-compat aliases ────────────────────────────────────────────────────
 * The native-AOT code generators and dynval_runtime.c reference the symbol
 * names the retired twig_gc.c exported. These forward to the __gc_* ABI above
 * (prototypes match twig_gc.c exactly, including the void-returning collect /
 * safepoint). Deletable once the emitters emit the __gc_* names directly. */
int64_t __twig_gc_alloc(int64_t n);
void    __twig_gc_collect(void);
void    __twig_gc_safepoint(void);
int64_t __twig_gc_live_bytes(void);
int64_t __twig_gc_collection_count(void);

#ifdef __cplusplus
}
#endif

#endif /* GC_CORE_H */
