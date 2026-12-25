//! # `gc-core-capi` — C ABI for `gc-core`'s flat-native heap
//!
//! This crate exposes [`gc_core::FlatHeap`] — the real-memory mark-and-sweep
//! collector — over a stable **C ABI**, compiled to a static archive
//! (`libgc_core_capi.a`).  It is the concrete realisation of LANG16's
//! `gc_runtime_<target>.a` companion: the archive a native-AOT executable links
//! so its emitted `alloc` / `field_*` / `safepoint` ops resolve to a real
//! garbage collector.  See `AOT00-T1-precise-gc.md` (§3.1, §11) and
//! `LANG16-gc-core.md`.
//!
//! It **supersedes `twig-aot/runtime/twig_gc.c`** — the same flat mark-sweep, but
//! one generic Rust collector shared by every native consumer instead of a
//! Twig-specific C fork.  It now covers the whole conservative collector: explicit
//! roots, a raw region ([`__gc_collect_region`]), and the argument-less
//! conservative C-stack scan ([`__gc_collect`], see [`stack_scan`]) — all pure
//! Rust.  (Wiring `twig-aot` to link this archive and retiring `twig_gc.c` is the
//! next PR.)
//!
//! ## The exported ABI
//!
//! | Symbol | Meaning |
//! |---|---|
//! | `__gc_alloc(n)` | allocate `n` zeroed bytes; returns a real pointer (as `int64`), or `0` on failure/`n<=0` |
//! | `__gc_alloc_kind(n, kind)` | as above, tagging the object with a `HeapKind` id (for later precise tracing) |
//! | `__gc_alloc_byte_buffer`, `__gc_load_byte`, `__gc_store_byte` | allocate and access byte buffers with live bounds and kind checks |
//! | `__gc_load_field`, `__gc_store_field` | access a live cell slot with type and bounds checks, including the barrier on a successful store |
//! | `__gc_collect_roots(roots, count)` | mark from `count` root words at `roots`, sweep; returns objects freed |
//! | `__gc_collect_region(base, len)` | mark from every candidate pointer in a raw region, sweep; returns objects freed |
//! | `__gc_collect()` | conservative collect rooted at this thread's live stack + callee-saved registers; returns objects freed |
//! | `__gc_safepoint()` | paced collect — when live bytes reach the adaptive threshold, runs `__gc_collect_minor_precise` (only if `__gc_set_auto_minor(1)` attested barrier coverage), or `__gc_collect_compacting`/`__gc_collect_precise`, per `FlatHeap::should_collect_minor`/`should_compact`; returns objects freed |
//! | `__gc_live_bytes()` | live payload bytes |
//! | `__gc_collection_count()` | collections run so far |
//! | `__gc_reset()` | drop the whole heap (frees everything); mainly for tests / process teardown |
//! | `__gc_collect_precise()` | full collect rooted precisely at this thread's stack — frame-pointer walk (stack-mapped frames precise, rest conservative) |
//! | `__gc_register_stackmap(...)` | register a function's stack maps (code range + per-safepoint records) for precise-root resolution |
//! | `__gc_stackmap_count()` | number of functions registered |
//! | `__gc_stackmap_reset()` | drop all registered stack maps (tests / teardown) |
//! | `__gc_register_global_roots(base, count)` | register `count` word slots at `base` (a program's globals) as precise roots of every collection |
//! | `__gc_global_root_count()` | number of global root slots registered |
//! | `__gc_global_roots_reset()` | drop all registered global roots (tests / teardown) |
//!
//! ## When the collector runs out of memory
//!
//! Every function above that returns "objects freed" instead returns a
//! **negative** number, `-GcError::code()`, if the collector could not get the
//! working memory it needed (`-1` worklist, `-2` remembered set, `-3` root
//! list, `-4` promotion list, `-5` forwarding table, `-6` movable set, `-7`
//! copy arena, `-8` arena list). Nothing was freed or moved, and a later call
//! behaves normally. `__gc_collect_incremental_start` returns `0` or such a
//! code; a failed `__gc_collect_incremental_finish` also abandons the cycle.
//!
//! ## State & threading
//!
//! The collector is a single process-wide instance behind a `Mutex` (the native
//! AOT runtime is single-threaded, matching `twig_gc.c`; the mutex simply makes
//! the `static` sound in Rust's model and costs nothing uncontended).  Pointers
//! returned by `__gc_alloc` stay valid until a `__gc_collect_roots` that does not
//! root them, or `__gc_reset`.

use gc_core::profile::GcCycleStats;
use gc_core::{FlatHeap, GcError};
use std::sync::Mutex;

/// Conservative C-stack scan — the argument-less `__gc_collect` that roots from
/// this thread's live stack + callee-saved registers (the drop-in for
/// `twig_gc.c`'s `__twig_gc_collect`). See [`stack_scan`].
mod stack_scan;

/// Native ABI selection and register and frame capture.
mod cell_access;
mod native_abi;
mod stack_bounds;

/// `__twig_gc_*` ABI aliases so the AOT-emitted code and `dynval_runtime.c`,
/// which reference the names `twig_gc.c` used, link against this collector.
/// See [`twig_compat`].
mod twig_compat;

/// Code-address → live-reference stack-map registry — the lookup the precise
/// stack walker consults to turn a return address into the [`gc_core::StackMapRecord`]
/// live there. Populated by [`__gc_register_stackmap`]. See [`stackmap_registry`].
mod stackmap_registry;

/// Precise stack walk — turns a live frame-pointer chain into the precise slots +
/// conservative regions that `gc_core::FlatHeap::collect_mixed` consumes. The
/// platform-independent walk logic; the naked frame-building trampolines in
/// [`native_abi`] supply its anchor. See [`precise_walk`].
mod precise_walk;

/// Word slots **outside the stack** — a compiled program's globals — that every
/// collection roots precisely (#18765). Populated by
/// [`__gc_register_global_roots`]. See [`global_roots`].
mod global_roots;

/// The one process-wide heap.  `None` until the first allocation (lazy init);
/// `__gc_reset` puts it back to `None`, running `FlatHeap`'s `Drop` to free
/// every outstanding block.
static HEAP: Mutex<Option<NativeHeap>> = Mutex::new(None);

/// Keep the kind IDs with the heap that assigned them. Resetting the heap
/// drops its IDs so a later allocation cannot inherit an old byte-buffer kind.
struct NativeHeap {
    heap: FlatHeap,
    byte_buffer_kind: u16,
    empty_byte_buffer_kind: u16,
    cell_pair_kind: u16,
}

/// Serialises tests that touch the single process-wide `HEAP`.
///
/// `cargo test` runs unit tests on parallel threads; two tests that each
/// `__gc_reset` and mutate `HEAP` would otherwise interleave nondeterministically.
/// Every `HEAP`-touching test — here and in [`stack_scan`] — takes this lock first,
/// making them mutually exclusive regardless of the runner's thread count. A
/// poisoned lock is recovered (a panicking test must not wedge the rest).
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

/// Run `f` against the (lazily created) global heap.
///
/// A poisoned lock (a prior panic while holding it) is recovered with
/// `into_inner` rather than propagated — a GC must not become unusable because
/// some unrelated code panicked; the heap's own invariants are upheld by its
/// methods, not by panic-freedom of callers.
fn with_heap<R>(f: impl FnOnce(&mut FlatHeap) -> R) -> R {
    with_native_heap(|native| f(&mut native.heap))
}

fn with_native_heap<R>(f: impl FnOnce(&mut NativeHeap) -> R) -> R {
    let mut guard = HEAP.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(|| NativeHeap {
        heap: FlatHeap::new(),
        byte_buffer_kind: 0,
        empty_byte_buffer_kind: 0,
        cell_pair_kind: 0,
    }))
}

/// The C form of a collection's outcome: the number of objects freed (`>= 0`),
/// or the negated [`GcError::code`] if the collector could not get working
/// memory, in which case **nothing was freed or moved** and calling again later
/// is safe.
pub(crate) fn freed_or_error(result: Result<usize, GcError>) -> i64 {
    match result {
        Ok(freed) => freed as i64,
        Err(error) => -error.code(),
    }
}

/// [`freed_or_error`] for the collection entry points that return cycle stats.
pub(crate) fn outcome(result: Result<GcCycleStats, GcError>) -> i64 {
    freed_or_error(result.map(|stats| stats.freed))
}

/// Allocate `n` zeroed bytes on the GC heap; returns the payload pointer as an
/// `int64`, or `0` on `n <= 0`, overflow, or allocator failure.
#[no_mangle]
pub extern "C" fn __gc_alloc(n: i64) -> i64 {
    __gc_alloc_kind(n, 0)
}

/// As [`__gc_alloc`], tagging the object with `HeapKind` id `kind` (stored for
/// later precise interior tracing; `0` = opaque/conservative).
#[no_mangle]
pub extern "C" fn __gc_alloc_kind(n: i64, kind: u16) -> i64 {
    if n <= 0 {
        return 0;
    }
    collect_before_allocation();
    with_heap(|h| h.alloc(n as usize, kind) as i64)
}

fn collect_before_allocation() {
    // Paced collection: if the live set has reached the adaptive threshold, run a
    // conservative stack-scan collect BEFORE allocating — exactly where
    // `twig_gc.c`'s `__twig_gc_alloc` collects. Doing it *before* the allocation
    // means the new object does not exist yet, so it cannot be wrongly reclaimed;
    // every root that must survive is the caller's, already live on the stack this
    // scan walks. Below the 1 MiB threshold (host tests, light workloads) this is
    // never taken, so allocation stays a plain bump with no surprise scan.
    if with_heap(|h| h.should_collect()) {
        // SAFETY: `__gc_alloc*` is only ever called by the single-threaded native
        // runtime on a thread that owns its stack — `__gc_collect`'s contract.
        // A collection that cannot get memory leaves the heap as it was, so the
        // allocation below is still the right thing to try.
        let _ = unsafe { stack_scan::__gc_collect() };
    }
}

/// Allocate a zero-initialized byte buffer. A distinct kind represents empty
/// buffers, which need a physical allocation for identity but expose no bytes.
#[no_mangle]
pub extern "C" fn __gc_alloc_byte_buffer(len: i64) -> i64 {
    let Ok(len) = usize::try_from(len) else { return 0 };
    collect_before_allocation();
    with_native_heap(|native| {
        let kind = if len == 0 {
            &mut native.empty_byte_buffer_kind
        } else {
            &mut native.byte_buffer_kind
        };
        if *kind == 0 {
            *kind = native.heap.register_kind(&[]);
        }
        native.heap.alloc(len.max(1), *kind) as i64
    })
}

// Negative results encode the stable LANG83 trap IDs. Successful byte loads
// occupy 0..=255, and a successful store returns zero.
const BYTE_BOUNDS: i64 = -1;
const BYTE_NULL: i64 = -2;
const BYTE_TYPE: i64 = -8;

/// Resolve an address to a live byte of an allocation of the requested kind.
/// The caller keeps the heap locked through the subsequent access.
fn checked_byte(
    heap: &FlatHeap,
    base: i64,
    index: i64,
    kind: u16,
    empty_kind: u16,
) -> Result<*mut u8, i64> {
    if base == 0 {
        return Err(BYTE_NULL);
    }
    let addr = usize::try_from(base as u64).map_err(|_| BYTE_TYPE)?;
    let len = heap.payload_size_at_base(addr).ok_or(BYTE_TYPE)?;
    let actual_kind = heap.kind_of(addr);
    if empty_kind != 0 && actual_kind == empty_kind {
        return Err(BYTE_BOUNDS);
    }
    if kind == 0 || actual_kind != kind {
        return Err(BYTE_TYPE);
    }
    let index = usize::try_from(index).map_err(|_| BYTE_BOUNDS)?;
    if index >= len {
        return Err(BYTE_BOUNDS);
    }
    Ok((addr as *mut u8).wrapping_add(index))
}

impl NativeHeap {
    fn checked_byte(&self, base: i64, index: i64) -> Result<*mut u8, i64> {
        checked_byte(
            &self.heap,
            base,
            index,
            self.byte_buffer_kind,
            self.empty_byte_buffer_kind,
        )
    }
}

/// Read one byte, or return the negative LANG83 trap ID.
#[no_mangle]
pub extern "C" fn __gc_load_byte(base: i64, index: i64) -> i64 {
    with_native_heap(|native| match native.checked_byte(base, index) {
        // SAFETY: checked_byte validated the allocation and the heap is
        // still locked, so collection cannot move or free it.
        Ok(byte) => i64::from(unsafe { byte.read() }),
        Err(trap) => trap,
    })
}

/// Write the low byte of `value`, or return the negative LANG83 trap ID.
#[no_mangle]
pub extern "C" fn __gc_store_byte(base: i64, index: i64, value: i64) -> i64 {
    with_native_heap(|native| match native.checked_byte(base, index) {
        Ok(byte) => {
            // SAFETY: checked_byte validated a live pointer-free buffer.
            // The heap lock prevents collection until the write completes.
            unsafe { byte.write(value as u8) };
            0
        }
        Err(trap) => trap,
    })
}

/// Register a **reference-field map** for one class of object and return the
/// `kind` id (≥ 1) to pass to [`__gc_alloc_kind`]. Objects allocated with that id
/// are traced **precisely** — only the `count` byte offsets at `field_offsets`
/// (the object's `ref`-typed fields) are followed during marking, instead of
/// scanning every payload word conservatively.
///
/// This is the C-ABI seam a native runtime / language frontend uses to teach the
/// collector its object layouts (records, tuples, Ruby/Python/JS objects) so a
/// look-alike-pointer integer in a non-reference field can't pin a phantom child.
/// Registering nothing (`field_offsets` null or `count <= 0`) yields a kind whose
/// objects have no ref fields — traced as fully opaque.
///
/// # Safety
///
/// `field_offsets` must point to `count` readable `int64` words (or be null with
/// `count <= 0`). Negative offsets are ignored. Standard C-array contract.
#[no_mangle]
pub unsafe extern "C" fn __gc_register_kind(field_offsets: *const i64, count: i64) -> i64 {
    let offsets: Vec<usize> = if field_offsets.is_null() || count <= 0 {
        Vec::new()
    } else {
        // SAFETY: caller guarantees `field_offsets` covers `count` readable words.
        let slice = std::slice::from_raw_parts(field_offsets, count as usize);
        slice.iter().filter(|&&o| o >= 0).map(|&o| o as usize).collect()
    };
    with_heap(|h| h.register_kind(&offsets) as i64)
}

/// Register a **variable-length reference-array** kind and return the `kind` id (≥ 1) to pass
/// to [`__gc_alloc_kind`]. An object of this kind is traced precisely as `fixed_count` reference
/// fields (byte offsets at `fixed`, exactly like [`__gc_register_kind`]) **followed by a tail
/// region**: every aligned 8-byte word in `[tail_from, size)` of the *instance's* payload is a
/// reference. Because the tail's extent follows the instance's own allocation size, **one kind
/// describes arrays of every length** — the layout a fixed offset list cannot express.
///
/// This is the C-ABI seam a native runtime / language frontend uses to make its arrays, vectors,
/// lists, and hash backing stores — the dominant heap object of a real language — traced (and,
/// under the compacting collector, **relocatable**) precisely rather than conservatively. A
/// conservatively-traced array pins itself and every element it references, so nothing moves; a
/// precise array and its elements are movable. See
/// `code/specs/AOT00-T5-variable-length-ref-arrays.md`.
///
/// **Layout contract:** every word in `[tail_from, size)` must hold a *reference* (a base
/// pointer, low-3 NaN-box tag permitted, or null) — never an inline non-pointer datum. A packed
/// array of unboxed values must box them, pick a `tail_from` that excludes the non-reference
/// region, or use `__gc_register_kind` / kind 0 instead. `tail_from` is rounded up to a multiple
/// of 8 by the core so the tail scan stays aligned; a negative `tail_from` is treated as `0`
/// (the whole payload after the fixed fields is the tail).
///
/// # Safety
///
/// `fixed` must point to `fixed_count` readable `int64` words (or be null with
/// `fixed_count <= 0`). Negative fixed offsets are ignored. Standard C-array contract.
#[no_mangle]
pub unsafe extern "C" fn __gc_register_ref_array_kind(
    fixed: *const i64,
    fixed_count: i64,
    tail_from: i64,
) -> i64 {
    let offsets: Vec<usize> = if fixed.is_null() || fixed_count <= 0 {
        Vec::new()
    } else {
        // SAFETY: caller guarantees `fixed` covers `fixed_count` readable words.
        let slice = std::slice::from_raw_parts(fixed, fixed_count as usize);
        slice.iter().filter(|&&o| o >= 0).map(|&o| o as usize).collect()
    };
    // A negative tail start is nonsensical; treat it as 0 (trace the whole payload tail).
    let tail = if tail_from < 0 { 0usize } else { tail_from as usize };
    with_heap(|h| h.register_ref_array_kind(&offsets, tail) as i64)
}

/// Return the **kind id** of the live heap object at payload address `ptr`, or `0` if `ptr` is
/// not inside any live GC block (null, a non-heap value, or a stale/foreign pointer). A frontend
/// uses this to discriminate object *classes* that share the heap tag — e.g. telling a closure
/// kind from a cons kind for `procedure?` / `pair?` — from a value it has already stripped of its
/// low-bit tag. Read-only; performs no allocation or collection.
///
/// # Safety
///
/// `ptr` is validated against the live-block list before any header read, so a bogus or foreign
/// value yields `0` rather than an out-of-bounds read. Standard C-ABI integer argument.
#[no_mangle]
pub unsafe extern "C" fn __gc_kind_of(ptr: i64) -> i64 {
    if ptr <= 0 {
        return 0;
    }
    with_heap(|h| h.kind_of(ptr as usize) as i64)
}

/// **Generational write barrier.** The native runtime calls this whenever it
/// stores a heap reference `child` into a field of heap object `parent` (both
/// payload addresses). If `parent` is **old**, it is recorded so a later
/// [`__gc_collect_minor`] scans it for the young objects it now references. O(1)
/// (see [`gc_core::FlatHeap::write_barrier`]); `child` is never dereferenced.
///
/// # Safety
///
/// `parent` must be a live GC-object payload on this heap (the store target
/// always is). A `parent < 32` (null / tiny) is ignored.
#[no_mangle]
pub unsafe extern "C" fn __gc_write_barrier(parent: i64, child: i64) {
    // SAFETY: `parent`/`child` are non-negative payload addresses per the contract.
    with_heap(|h| unsafe { h.write_barrier(parent as usize, child as usize) });
}

/// Mark from the `count` root words at `roots`, then sweep.  Returns the number
/// of objects reclaimed.  A null `roots` or `count <= 0` means "no roots" — a
/// full collection that frees everything not otherwise reachable (here, since
/// tracing starts only from `roots`, that is the whole heap).
///
/// # Safety
///
/// `roots` must point to `count` readable `int64` words (or be null with
/// `count <= 0`).  This is the standard C-array contract; the generated caller
/// (or a test) upholds it.
///
/// The registered **global** slots ([`__gc_register_global_roots`]) are roots too, as for
/// every collection: their current words are added to `roots` (this collection does not
/// move anything, so reading the words is enough).
#[no_mangle]
pub unsafe extern "C" fn __gc_collect_roots(roots: *const i64, count: i64) -> i64 {
    let words: &[i64] = if roots.is_null() || count <= 0 {
        &[]
    } else {
        // SAFETY: caller guarantees `roots` covers `count` readable i64 words.
        std::slice::from_raw_parts(roots, count as usize)
    };
    with_heap(|h| {
        let collected = global_roots::slots(h).and_then(|globals| {
            let mut root_words: Vec<usize> = Vec::new();
            h.reserve_roots(&mut root_words, words.len() + globals.len())?;
            root_words.extend(words.iter().map(|&w| w as usize));
            for slot in globals {
                // SAFETY: a registered global slot stays readable while registered
                // (the `__gc_register_global_roots` contract).
                root_words.push(unsafe { std::ptr::read_unaligned(slot as *const usize) });
            }
            h.collect(&root_words)
        });
        outcome(collected)
    })
}

/// Mark from every candidate pointer in the memory region `[base, base + len)`,
/// then sweep. Returns the number of objects reclaimed.
///
/// This is the region-scan primitive a native runtime uses to root from memory the
/// collector must scan itself — a block of spilled callee-saved registers, or the
/// machine call stack from the current stack pointer to the thread's stack base.
/// The argument-less native collect/safepoint entry points (a follow-up) discover
/// that stack range and hand it here.
///
/// # Safety
///
/// `base` must point to `len` readable bytes (or be null with `len == 0`). The
/// generated caller (or a test) upholds this.
///
/// The registered **global** slots ([`__gc_register_global_roots`]) are precise roots of
/// this collection too, as of every other.
#[no_mangle]
pub unsafe extern "C" fn __gc_collect_region(base: *const u8, len: i64) -> i64 {
    let region = [(base, len.max(0) as usize)];
    // No region → only the global roots (with none registered, this frees
    // everything, matching `collect(&[])`).
    let regions: &[(*const u8, usize)] = if base.is_null() || len <= 0 { &[] } else { &region };
    with_heap(|h| {
        let collected = global_roots::slots(h).and_then(|globals| {
            // SAFETY: caller guarantees `[base, base+len)` is readable for `len`
            // bytes; registered global slots are readable while registered.
            unsafe { h.collect_mixed(&globals, regions) }
        });
        outcome(collected)
    })
}

/// Current live payload bytes.
#[no_mangle]
pub extern "C" fn __gc_live_bytes() -> i64 {
    with_heap(|h| h.live_bytes() as i64)
}

/// Total collections run since process start (or last `__gc_reset`).
#[no_mangle]
pub extern "C" fn __gc_collection_count() -> i64 {
    with_heap(|h| h.collection_count() as i64)
}

/// Set the **generational tenuring age**: a young object is promoted to the old
/// generation only after surviving `threshold` collections (default `1` =
/// immediate tenuring). A larger value keeps short-lived-but-not-instantly-dead
/// objects in the young generation longer so a cheap minor GC reclaims them.
/// `threshold` is clamped to `1..=255` (`0` and negatives → `1`; the u8 field caps
/// at `255`), so tenuring always terminates. Idempotent; safe at any time.
#[no_mangle]
pub extern "C" fn __gc_set_tenure_age(threshold: i64) {
    let t = threshold.clamp(1, u8::MAX as i64) as u8;
    with_heap(|h| h.set_tenure_age(t));
}

/// The current generational tenuring age (see [`__gc_set_tenure_age`]).
#[no_mangle]
pub extern "C" fn __gc_tenure_age() -> i64 {
    with_heap(|h| h.tenure_age() as i64)
}

/// Set the cap on **consecutive paced minor collections** (AOT00-T8; see
/// [`gc_core::FlatHeap::should_collect_minor`]) — how many `__gc_safepoint` calls in a
/// row may run a minor collection before one is forced to be full, bounding how stale
/// old-generation garbage can get under a sustained low-survival-ratio workload.
/// `cap` is clamped to `1..=u32::MAX` (`0` and negatives → `1`; a `0` cap would silently
/// disable automatic minor scheduling rather than just tune it). Idempotent; safe at
/// any time.
#[no_mangle]
pub extern "C" fn __gc_set_max_minor_streak(cap: i64) {
    let c = cap.clamp(1, u32::MAX as i64) as u32;
    with_heap(|h| h.set_max_minor_streak(c));
}

/// The current minor-streak cap (see [`__gc_set_max_minor_streak`]).
#[no_mangle]
pub extern "C" fn __gc_max_minor_streak() -> i64 {
    with_heap(|h| h.max_minor_streak() as i64)
}

/// **Attest that every reference store this embedder's compiled output performs is
/// covered by [`__gc_write_barrier`]**, and thereby allow `__gc_safepoint` to run
/// automatic minor collections (see [`gc_core::FlatHeap::auto_minor`]'s doc comment for
/// the full soundness argument this attests to).
///
/// **Off by default.** A minor collection's correctness depends entirely on the
/// remembered set being complete; if this embedder's compiled field-store lowering does
/// not call `__gc_write_barrier` on every old→young reference store, calling this with
/// a nonzero `on` makes `__gc_safepoint` capable of freeing a still-referenced young
/// object — a real use-after-free, not a leak or an imprecision. Do not call this unless
/// you have verified every heap-reference store your compiler emits is barrier-covered.
#[no_mangle]
pub extern "C" fn __gc_set_auto_minor(on: i64) {
    with_heap(|h| h.set_auto_minor(on != 0));
}

/// Whether automatic minor scheduling is attested-safe (see [`__gc_set_auto_minor`]).
/// Returns `0`/`1`.
#[no_mangle]
pub extern "C" fn __gc_is_auto_minor() -> i64 {
    with_heap(|h| h.auto_minor() as i64)
}

/// Drop the entire heap, freeing every outstanding block, and reset counters.
/// Primarily for tests and deterministic process teardown.
#[no_mangle]
pub extern "C" fn __gc_reset() {
    let mut guard = HEAP.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None; // FlatHeap::drop frees all blocks
}

/// Register one compiled function's **stack maps** so the precise stack walker can
/// turn a return address inside it into the live-reference slots at that PC.
/// Returns the number of records stored (`> 0`), or `0` if rejected (see
/// [`stackmap_registry::register`] for the rejection rules).
///
/// A code generator calls this once per function at image start-up — before any
/// collection — passing the function's code range (`func_start`, `func_len`) and
/// its `num_records` safepoint records as **parallel flattened arrays**:
/// `pc_offsets[i]`, `frame_sizes[i]`, `callee_masks[i]`, `slot_counts[i]`, and one
/// concatenated `slots_flat` read record-by-record through the counts.
/// `frame_sizes` and `callee_masks` may be null (read as zero) for a first-cut
/// backend that spills every live reference to the stack.
///
/// This is the code-address analogue of [`__gc_register_kind`] (which registers an
/// object *layout*); together they are the two maps a precise collector needs — one
/// for stack roots, one for heap-object interiors.
///
/// # Safety
///
/// `pc_offsets` and `slot_counts` must each point to `num_records` readable words;
/// `frame_sizes` / `callee_masks` likewise or null; `slots_flat` must cover the sum
/// of the non-negative `slot_counts` (or be null if that sum is `0`). Standard
/// C-array contract, upheld by the generated caller.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn __gc_register_stackmap(
    func_start: u64,
    func_len: u64,
    num_records: i64,
    pc_offsets: *const u32,
    frame_sizes: *const u32,
    callee_masks: *const u16,
    slot_counts: *const i32,
    slots_flat: *const i32,
) -> i64 {
    // SAFETY: the array contract is forwarded verbatim to `register`.
    stackmap_registry::register(
        func_start,
        func_len,
        num_records,
        pc_offsets,
        frame_sizes,
        callee_masks,
        slot_counts,
        slots_flat,
    )
}

/// One compiled function's stack-map descriptor in a **module table** — the flat,
/// pointer-based layout a native-AOT image emits into its read-only data and hands
/// to [`__gc_register_stackmap_module`] at start-up.
///
/// Each field mirrors a [`__gc_register_stackmap`] argument, so a module is just an
/// array of these: the image lays down the per-function `pc_offsets` / `slot_counts`
/// / `slots_flat` arrays in `.rodata`, then one `GcStackmapModuleEntry` per function
/// pointing at them. `#[repr(C)]` fixes the layout so the code generator and the
/// runtime agree byte-for-byte. `frame_sizes` / `callee_masks` may be null (read as
/// zero) for the first-cut backend that spills every reference to the stack.
#[repr(C)]
pub struct GcStackmapModuleEntry {
    /// Runtime start address of the function (a relocated code pointer).
    pub func_start: u64,
    /// Byte length of the function's machine code.
    pub func_len: u64,
    /// Number of safepoint records for this function.
    pub num_records: i64,
    /// `num_records` PC offsets (bytes from `func_start`).
    pub pc_offsets: *const u32,
    /// `num_records` frame sizes, or null.
    pub frame_sizes: *const u32,
    /// `num_records` callee-saved masks, or null.
    pub callee_masks: *const u16,
    /// `num_records` slot counts.
    pub slot_counts: *const i32,
    /// The concatenated slot arrays, read record-by-record through `slot_counts`.
    pub slots_flat: *const i32,
}

/// Register **every** function in a compiled module in one call — the entry a
/// native-AOT image's start-up path invokes so `__gc_collect_precise` can resolve
/// real frames (`AOT00-T1-stackmap-emission.md`).
///
/// It is a thin, allocation-free loop over [`__gc_register_stackmap`], one call per
/// [`GcStackmapModuleEntry`]. An image emits its whole stack-map table as a `.rodata`
/// array of entries plus a single start-up call to this — far cheaper to generate
/// (one relocation-filled table + one `bl`) than an unrolled `__gc_register_stackmap`
/// call sequence per function. Returns the total number of records registered across
/// all entries (the sum of each entry's accepted-record count; an entry rejected by
/// `register` contributes 0, exactly as calling `__gc_register_stackmap` directly
/// would).
///
/// # Safety
///
/// `entries` must point to `n` readable [`GcStackmapModuleEntry`] values, and every
/// pointer inside each entry must satisfy the [`__gc_register_stackmap`] array
/// contract for that entry's `num_records`. A null `entries` with `n == 0` is a
/// no-op. The image's `.rodata` upholds all of this by construction.
#[no_mangle]
pub unsafe extern "C" fn __gc_register_stackmap_module(
    entries: *const GcStackmapModuleEntry,
    n: i64,
) -> i64 {
    if entries.is_null() || n <= 0 {
        return 0;
    }
    let mut total = 0i64;
    for i in 0..n {
        // SAFETY: caller guarantees `entries[0..n]` are readable.
        let e = &*entries.add(i as usize);
        // SAFETY: each entry's inner pointers uphold the `register` contract.
        total += stackmap_registry::register(
            e.func_start,
            e.func_len,
            e.num_records,
            e.pc_offsets,
            e.frame_sizes,
            e.callee_masks,
            e.slot_counts,
            e.slots_flat,
        );
    }
    total
}

/// Register `count` 8-byte **global slots** starting at `base` as precise roots of
/// every collection — conservative, precise, compacting, minor and incremental
/// alike (#18765). Returns `count` on success (re-registering the same block is a
/// no-op that also returns `count`), or `0` if rejected: null `base`, `count <= 0`
/// or absurdly large, `base` not 8-byte aligned, a range that wraps, or one that
/// overlaps a different registered block.
///
/// A native image calls this once at start-up for its globals block, next to its
/// [`__gc_register_stackmap`] calls: a global lives in a data section, which no
/// stack map names and no stack scan reaches, so without it an object only a
/// global refers to is freed by a precise collection and left behind (the global
/// still naming the freed from-space copy) by a compacting one. Each slot is
/// treated exactly like a stack-map slot: its word is marked, and a compacting
/// collection writes a moved object's new address back into it. See
/// `global_roots.rs` for why slots and not a conservative region.
///
/// # Safety
///
/// `[base, base + 8·count)` must remain readable **and writable** for as long as
/// it is registered (until [`__gc_global_roots_reset`] or process exit): every
/// collection reads each slot and a compacting one may overwrite it.
#[no_mangle]
pub unsafe extern "C" fn __gc_register_global_roots(base: *mut i64, count: i64) -> i64 {
    // SAFETY: the caller's range contract is forwarded verbatim.
    global_roots::register(base, count)
}

/// The most slots one [`__gc_register_global_roots`] call accepts (2²⁴ words): a larger
/// `count` is rejected (the call returns `0`). Public so a code generator can refuse,
/// at compile time, a module with more globals than the runtime would root.
pub const MAX_GLOBAL_ROOT_SLOTS: i64 = global_roots::MAX_GLOBAL_ROOT_SLOTS;

/// Number of global root slots currently registered via
/// [`__gc_register_global_roots`]. Introspection for diagnostics and tests.
#[no_mangle]
pub extern "C" fn __gc_global_root_count() -> i64 {
    global_roots::count()
}

/// Forget every registered global root block. Like the stack maps, globals live
/// for the whole process, so [`__gc_reset`] does **not** run this; it exists for
/// test isolation and teardown.
#[no_mangle]
pub extern "C" fn __gc_global_roots_reset() {
    global_roots::reset()
}

/// Number of functions currently registered via [`__gc_register_stackmap`].
/// Introspection for diagnostics and tests.
#[no_mangle]
pub extern "C" fn __gc_stackmap_count() -> i64 {
    stackmap_registry::count()
}

/// Drop every registered function's stack maps. Code maps normally live for the
/// whole process, so this is **not** run by [`__gc_reset`]; it exists for
/// deterministic test isolation and process teardown.
#[no_mangle]
pub extern "C" fn __gc_stackmap_reset() {
    stackmap_registry::reset()
}

#[cfg(test)]
mod tests;
