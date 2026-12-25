//! # `flat_heap` — the one real collector `gc-core` ships
//!
//! `alloc(n)` returns a **real machine pointer** to `n` contiguous bytes that a
//! consumer reads and writes directly at byte offsets (the IIR `field_load`/
//! `field_store` ops), with no map indirection and no `Box<dyn>`. A McCarthy-Lisp
//! cons cell, a boxed integer, a closure record — all are just `alloc(16)`
//! returning a pointer the caller dereferences directly.
//!
//! This module is that flat representation, a first-class **generic** algorithm
//! (see `AOT00-T1-precise-gc.md` §3.1) shared by every consumer that needs a real
//! collector, native or interpreted alike:
//!
//! - **Native-AOT / LLVM / WASM** link through the C ABI (`gc-core-capi`), where
//!   it supersedes the Twig-specific `twig-aot/runtime/twig_gc.c` — same flat
//!   model (32-byte header, 16-byte-aligned payload, intrusive free list,
//!   mark/sweep), but one generic Rust collector every native consumer shares
//!   rather than a hand-written C fork.
//! - **`vm-core`** (the bytecode interpreter) depends on this crate directly as a
//!   Rust library — no C ABI needed, since it's already Rust — allocating
//!   GC-managed objects through the same `FlatHeap` and rooting them precisely
//!   from its own register/global/local storage (see `vm-core`'s `Value::HeapRef`
//!   and its `safepoint` opcode handler).
//!
//! An earlier, `HashMap<usize, Box<dyn HeapObject>>`-based design (`GcCore` over
//! the standalone `garbage-collector` crate) explored a synthetic-address model
//! aimed at interpreters specifically. It was never wired into any real
//! consumer and has been removed in favor of `vm-core` sharing this collector
//! directly, the same way the native-AOT backends do.
//!
//! ## Memory layout
//!
//! Every allocation is one contiguous block: a fixed **32-byte header**
//! immediately followed by the caller's payload.
//!
//! ```text
//!   block ─┐
//!          ▼
//!   ┌──────────────── 32-byte FlatHeader ───────────────┬─ payload (n bytes) ─┐
//!   │ next(8) │ size(8) │ marked(1) │ kind(2) │ pad(13) │  … caller's bytes …  │
//!   └─────────────────────────────────────────────────┴──────────────────────┘
//!   ^block                                              ^block + 32  (returned)
//! ```
//!
//! The block is allocated 16-byte aligned and the header is exactly 32 bytes, so
//! the **payload is always 16-byte aligned** — its low 4 bits are zero, which the
//! NaN-box tag scheme (low-3-bits tag on dynamic values) requires: a real heap
//! pointer never collides with a tagged immediate.  The caller-visible pointer is
//! `block + 32`; the reverse map is `header = payload - 32`.
//!
//! ## What this PR delivers (T1 rung 0 — the flat core)
//!
//! A precise, *explicit-root* mark-and-sweep:
//! - [`FlatHeap::alloc`] — real-pointer allocation, header + zeroed payload.
//! - [`FlatHeap::collect`] — mark from a caller-supplied root list, then sweep.
//!   Roots and interior fields are traced **conservatively** for now (every
//!   aligned word that looks like an in-heap pointer, raw and tag-stripped, is
//!   followed) — identical semantics to `twig_gc.c` minus the C-stack scan.
//!   Precise roots (stack maps) and precise interior tracing (`HeapKind` field
//!   maps) are the next rungs; the `kind` id is already stored per object so they
//!   slot in without a layout change.
//! - live-byte / collection-count accounting, wired into [`GcProfile`] so this
//!   collector participates in `gc-core`'s adaptive policy like any other.
//!
//! The C ABI and the conservative *C-stack* scan that makes `collect()` safe to
//! call with no explicit roots (the drop-in for `twig_gc.c`'s argument-less
//! `__twig_gc_collect`) live in the `gc-core-capi` crate and a follow-up PR
//! respectively.

// ## Running out of memory during a collection
//
// The collector needs working memory of its own, and every growth of it is
// fallible: it reports a [`GcError`] instead of aborting the process. The rule
// that makes that safe is **reserve first, mutate second**. Each entry point
// asks for the worst case it could need *before* it frees, moves or rewrites
// anything, so there is one failure point per phase and it sits in front of
// all the work:
//
// | structure            | worst case, and why it is enough                      |
// |----------------------|-------------------------------------------------------|
// | mark worklist        | one per live block: the mark bit admits each once     |
// | precise / pin stacks | one per live block: a header bit admits each once     |
// | remembered set       | one per block, only if a young object can survive     |
// | promotion list       | one per young block                                   |
// | forwarding table     | exactly the number of movable objects                 |
// | to-space arena       | exactly the bytes of the movable objects              |
// | arena list           | one                                                   |
//
// Two paths cannot report an error, and neither needs to:
//
// - [`FlatHeap::alloc`] during an incremental mark queues the newborn. It
//   reserves first and fails to null, like any other allocation failure.
// - [`FlatHeap::write_barrier`] records an old object. If the set cannot grow
//   it raises `remembered_overflowed`; from then on a minor cycle treats *every*
//   old object as remembered (a walk of the block list, which needs no memory)
//   until a full collection rebuilds the set. Slower, never wrong.
//
// Every push therefore goes into space that already exists; `push_reserved`
// checks that in debug builds, so the whole test suite verifies the bounds.

use crate::error::{GcError, GcPhase};
use crate::policy::{AdaptivePolicy, GcAlgorithm};
use crate::profile::{GcCycleStats, GcProfile};
use std::alloc::{alloc, alloc_zeroed, dealloc, Layout};
use std::collections::{HashMap, HashSet};
use std::ptr;

/// Bytes of header prepended to every payload.  Chosen as 32 (not the natural
/// ~24 the fields need) so that a 16-byte-aligned block yields a 16-byte-aligned
/// payload — see the module-level layout note.
const HEADER_SIZE: usize = 32;

/// Allocation alignment.  16 bytes guarantees the low 4 payload-address bits are
/// zero (the NaN-box tag invariant).
const ALIGN: usize = 16;

/// Per-object header, placed immediately before the payload.
///
/// `#[repr(C)]` + explicit padding pins `size_of::<FlatHeader>() == 32` on every
/// target (asserted below), so `payload = (header as *mut FlatHeader).add(1)` and
/// `header = (payload as *mut FlatHeader).sub(1)` are exact inverses.
#[repr(C)]
struct FlatHeader {
    /// Intrusive singly-linked list threading **every** live block; the sweep
    /// walks it.  Head is [`FlatHeap::all`].
    next: *mut FlatHeader,
    /// Payload size in bytes (excludes the header).  Drives the conservative
    /// interior scan and reconstructs the `Layout` for `dealloc`.
    size: usize,
    /// Mark bit: set during mark, cleared by sweep on survivors.
    marked: bool,
    /// `HeapKind` id for *precise* interior tracing (a later rung).  `0` means
    /// "opaque / trace conservatively"; unused by this PR beyond being carried.
    kind: u16,
    /// Which generation the object lives in: [`GEN_YOUNG`] (freshly allocated) or
    /// [`GEN_OLD`] (survived enough collections to be tenured — see [`Self::age`]).
    /// A generational *minor* GC scans only the young generation plus old→young
    /// pointers.
    generation: u8,
    /// **Tenuring age**: how many collections this object has *survived while
    /// young*. Incremented on each survival (in [`FlatHeap::sweep`]); when it
    /// reaches the heap's [`FlatHeap::tenure_age`] threshold the object is promoted
    /// to [`GEN_OLD`]. Born `0` (via `alloc_zeroed`), so with the default threshold
    /// of `1` an object tenures on its first survival — exactly the immediate
    /// tenuring the generational rung shipped with. A larger threshold keeps
    /// short-lived-but-not-instantly-dead objects in the young generation longer,
    /// reducing *premature* tenuring (objects that die in their 2nd/3rd cycle would
    /// otherwise pollute the old generation and be reclaimed only by a full GC).
    /// Saturates rather than wrapping. Old objects never age further.
    age: u8,
    /// **Pin bit** for the moving/compacting collector (AOT00-T3). Set during a
    /// mobility classification when the object is reachable through a *conservative*
    /// root or edge (a `collect_region` span, or any `kind == 0` object whose maybe-
    /// pointer words can't be safely rewritten). A pinned object must NOT be
    /// relocated — a stale conservative pointer to its old address would dangle. It
    /// is a per-classification transient (born `0` via `alloc_zeroed`, recomputed
    /// each pass). This PR only *computes* it (the movable/pinned predicate); the
    /// forwarding word + actual relocation are a later rung (which reuses `next` as
    /// the forwarding slot during stop-the-world, per spec §3.1, so no further
    /// header growth). Kept 1 byte so the header stays exactly 32 bytes.
    pinned: bool,
    /// **Provenance** flag for the moving/compacting collector (AOT00-T3 PR-3c). `false`
    /// (the `alloc_zeroed` default) for a normal per-object [`alloc`](FlatHeap::alloc)'d
    /// block; `true` for a block that lives inside an [`Arena`] (a moved object's copy).
    /// It is **load-bearing for safety**: an arena-backed block is a *slice* of one big
    /// arena allocation, so it must NEVER be handed to `dealloc` individually — the whole
    /// arena is freed together (on heap drop, or when a future compaction re-moves its
    /// live objects). Every `dealloc` site (`sweep`, `Drop`) skips arena-backed blocks.
    arena_backed: bool,
    /// Opaque allocation class supplied by the embedding runtime.
    class: u8,
    /// Set while a mobility classification has reached this block by **precise**
    /// edges. A per-classification transient, like [`Self::pinned`]. Keeping the
    /// "already queued" answer in the header is what bounds the classifier's
    /// worklist at one entry per block, so it can be reserved in advance.
    precise: bool,
    /// Explicit tail padding to reach exactly 32 bytes.
    _pad: [u8; 6],
}

/// Metadata for a live, exact-base allocation lookup.
///
/// The payload pointer can be invalidated by collection or heap destruction.
pub struct FlatAllocation {
    pub payload: *mut u8,
    pub size: usize,
    pub class: u8,
}

/// Generation tag for a freshly-allocated object: the **young** generation, where
/// most objects die (the generational hypothesis). New allocations start here.
pub const GEN_YOUNG: u8 = 0;

/// Generation tag for an object that has **survived** a collection and been
/// promoted (tenured) to the **old** generation. A minor GC skips old objects
/// except where an old→young pointer (recorded by a write barrier) demands it.
pub const GEN_OLD: u8 = 1;

// Compile-time proof that the header is exactly 32 bytes — if a field ever
// changes size this fails to build rather than silently misaligning payloads.
const _: () = assert!(std::mem::size_of::<FlatHeader>() == HEADER_SIZE);

/// The **reference layout** of one registered kind — where an object of that kind holds
/// its garbage-collected references, so the collector can trace it *precisely* (follow only
/// the reference words) instead of *conservatively* (treat every payload word as a
/// maybe-pointer).
///
/// A layout has two parts, visited in order by [`FlatHeap::for_each_ref_slot`]:
///
/// - **`fixed`** — reference fields at statically-known byte offsets, shared by every
///   instance of the kind. This is the **record** case (a cons cell `{car, cdr}`, a
///   `Point{x, y}`, a closure header): the reference offsets don't depend on the instance.
/// - **`tail_from`** — if `Some(start)`, every aligned 8-byte word in `[start, size)` of the
///   instance's payload is a reference. This is the **variable-length array** case (a JS
///   `Array`, a Ruby `Array`, a Python `list`, a vector, a hash's backing store), where the
///   number of reference slots is a property of the *instance* (its `size`), not the kind, so
///   a fixed offset list cannot describe it. `None` ⇒ a pure record (the pre-T5 behaviour).
///
/// `fixed` before `tail_from` composes: a boxed array object can carry a reference header
/// field *and* a variable reference tail. A pure record is `tail_from == None`, which
/// reproduces the original fixed-offset tracer byte-for-byte — so this type is a **strict
/// generalization** of the old `Box<[usize]>` field map. See
/// `code/specs/AOT00-T5-variable-length-ref-arrays.md`.
struct KindLayout {
    /// Reference fields at statically-known offsets (the record case). As registered.
    fixed: Box<[usize]>,
    /// If `Some(start)`, every aligned 8-byte word in `[start, size)` is a reference (the
    /// variable-length array tail). `None` ⇒ pure record. Populated by a later rung
    /// (`register_ref_array_kind`); today every registration sets `None`.
    tail_from: Option<usize>,
    /// **(AOT00-T10)** Field-encoding mode for `fixed`/`tail_from`. `false` (the original,
    /// default mode — every existing registration via [`FlatHeap::register_kind`]/
    /// [`FlatHeap::register_ref_array_kind`]) means **boxed**: a slot is *always* a
    /// reference-candidate word, raw or NaN-box-tagged with an arbitrary tag (both forms
    /// tried — see [`FlatHeap::mark_word`]/[`FlatHeap::classify_precise_word`]/
    /// [`FlatHeap::forwarded`]). `true` (only via [`FlatHeap::register_tagged_kind`]) means
    /// **tagged**: a slot is a reference *iff* its low [`NAN_BOX_TAG_BITS`] bits exactly
    /// equal [`NAN_BOX_REF_TAG`] — anything else is *provably* not a reference, not merely
    /// probably. This distinction only matters at [`FlatHeap::for_each_ref_slot`], which is
    /// the single choke point every consumer (mark, `classify_mobility`, compaction fixup)
    /// goes through to enumerate a kind's ref slots — see that method's own doc for why nothing
    /// downstream needs its own tagged/boxed branch. See `AOT00-T10-tagged-field-kinds.md` for
    /// the full motivation: a boxed-mode registration is unsound for an object whose fields can
    /// legitimately hold either a reference or a non-reference scalar in the *same* slot (e.g.
    /// `vm-core`'s dynamically-typed cons-cell car/cdr) — compaction's fixup would rewrite a
    /// non-reference field's bits whenever they coincidentally match a moved object's old
    /// address, a real (if low-probability) correctness bug boxed mode has no way to rule out.
    tagged: bool,
}

/// **(AOT00-T10)** Bit width of the NaN-box tag every [`KindLayout::tagged`] field uses.
/// Matches [`FlatHeap::alloc`]'s 16-byte payload alignment guarantee — a real (untagged)
/// heap address's low 3 bits are always clear, so a 3-bit tag never collides with a genuine
/// address's own bits.
pub const NAN_BOX_TAG_BITS: u32 = 3;
/// **(AOT00-T10)** Mask selecting the low [`NAN_BOX_TAG_BITS`] bits of a tagged-mode word.
pub const NAN_BOX_TAG_MASK: usize = 0x7;
/// **(AOT00-T10)** The exact tag value that means "this tagged-mode word is a reference".
/// Any other value in the low [`NAN_BOX_TAG_BITS`] bits is *provably* not a reference under
/// the tagged convention — the caller-side invariant [`FlatHeap::register_tagged_kind`]'s own
/// Safety section requires every write to a registered offset to uphold. This is the same
/// constant `vm-core`'s own field-store tag scheme (`FIELD_TAG_HEAP_REF`, AOT00-T1v §2.4)
/// already uses; `gc-core` is the canonical definition — one tag convention, not two.
pub const NAN_BOX_REF_TAG: usize = 0x7;

/// A flat, real-memory mark-and-sweep heap.
///
/// Owns every block it hands out and frees them on `collect` (unreachable ones)
/// or on `Drop` (all remaining).  Single-threaded by design — the native AOT
/// runtime is single-threaded (matching `twig_gc.c`), so no locking lives here;
/// the C ABI layer serialises access.
pub struct FlatHeap {
    /// Head of the all-blocks list.
    all: *mut FlatHeader,
    /// Sum of live payload bytes (updated on alloc and after each sweep).
    live_bytes: usize,
    /// Total collections run since creation.
    collection_count: u64,
    /// Soft ceiling on `live_bytes` that triggers a collection. Consulted by
    /// [`Self::should_collect`]; re-tuned by [`Self::adapt_threshold`] after each
    /// cycle. See [`INITIAL_THRESHOLD`] / [`MAX_THRESHOLD`].
    collect_threshold: usize,
    /// Adaptive-policy profile shared with the rest of `gc-core`.
    profile: GcProfile,
    /// **Remembered set** for generational collection: payload addresses of
    /// **old** objects that may hold a pointer into the **young** generation.
    /// Populated by [`Self::write_barrier`] on every old-object store; a
    /// [`Self::collect_minor`] scans exactly these old parents (plus the roots)
    /// so it can reclaim young garbage without scanning the whole old generation.
    /// Cleared by every **full** [`Self::collect`] (which may free old objects,
    /// invalidating entries) and rebuilt lazily by the barrier afterwards.
    remembered: HashSet<usize>,
    /// Per-kind **reference layouts** for *precise* interior tracing, indexed by
    /// `kind_id - 1` (see [`Self::register_kind`]). Entry *k* is the [`KindLayout`] of
    /// kind `k + 1`. When an object carries a registered kind, [`Self::scan_payload`]
    /// follows *only* that layout's reference words instead of scanning every payload
    /// word conservatively — so a look-alike-pointer integer sitting in a non-reference
    /// field no longer pins a phantom child. Kind id `0` is reserved for "opaque / trace
    /// conservatively" and never appears here.
    field_maps: Vec<KindLayout>,
    /// **Tenuring threshold**: a young object is promoted to [`GEN_OLD`] once its
    /// [`FlatHeader::age`] (collections survived) reaches this value. Default
    /// [`DEFAULT_TENURE_AGE`] = `1` reproduces immediate tenuring (survive one
    /// collection → old); a larger value (via [`Self::set_tenure_age`]) keeps
    /// objects young longer to reduce premature tenuring. Never `0` (clamped by the
    /// setter) so an object always tenures after a bounded number of survivals.
    tenure_age: u8,
    /// **To-space arenas** retained by the heap (AOT00-T3 PR-3c). A compacting
    /// collection evacuates movable survivors into a fresh [`Arena`] and moves it here;
    /// the arena's objects are [`FlatHeader::arena_backed`] and live until the whole
    /// arena is dropped (on heap teardown, or — a future optimisation — when a later
    /// compaction re-moves its survivors). Dropped *after* the malloc'd all-list is
    /// freed in [`Drop`], so an arena-backed block is never individually deallocated.
    // Populated + consulted by `collect_compacting` (PR-3c-2); its Drop-time ownership is
    // the safety contract that lets the all-list skip arena-backed blocks.
    #[allow(dead_code)]
    arenas: Vec<Arena>,
    /// **Incremental-mark grey set** (AOT00-T4): objects marked but not yet scanned,
    /// carried *between* [`Self::incremental_step`] slices. In the tri-colour model
    /// white = `!marked`, black = `marked` and off this list, **grey = `marked` and on
    /// this list**. A stop-the-world collector keeps its mark worklist as a function-local
    /// `Vec` (drained before returning); an interruptible collector must persist it here so
    /// a slice can stop mid-drain and the next slice resume. Empty ⇔ no unscanned greys.
    mark_worklist: Vec<*mut FlatHeader>,
    /// True from [`Self::incremental_start`] until [`Self::incremental_finish`] — i.e. while
    /// an incremental mark phase is live. Gates alloc-black (`alloc` sets `marked` to this),
    /// the (future) incremental write barrier's shading, and a debug guard against starting a
    /// second incremental cycle or a full `collect*` mid-phase.
    mark_in_progress: bool,
    /// Number of blocks the current incremental cycle has to account for: the
    /// live blocks when it started plus everything born since. The worklist's
    /// capacity is kept at least this large, so neither a marking step nor the
    /// write barrier can ever need to grow it.
    cycle_blocks: usize,
    /// True once an object was born while a stepped sweep was running. Such an
    /// object stays young whatever the tenuring age, so the finishing step must
    /// leave room in the remembered set for pointers to it.
    born_during_sweep: bool,
    /// True when [`Self::remembered`] is **not** a complete list of old→young
    /// edges (it could not grow, or an abandoned sweep left it unusable). While
    /// set, a minor cycle treats every old block as remembered. Cleared by the
    /// next successful rebuild (any full collection).
    remembered_overflowed: bool,
    /// Fault-injection seam: how many more collector reservations may succeed.
    /// `None`, the default, never refuses. See [`Self::set_reservation_budget`].
    reservation_budget: Option<usize>,
    /// Persistent state of an **in-progress incremental sweep** (AOT00-T4 §4): the sweep
    /// cursor + running tallies, carried across [`Self::incremental_sweep_step`] calls so the
    /// sweep pause is bounded exactly like the mark. `None` unless a stepped sweep is under
    /// way. [`Self::incremental_finish`] drains any remainder and consumes it.
    sweep_state: Option<SweepState>,
    /// Consecutive **minor** collections run since the last full collection (AOT00-T8).
    /// Incremented by [`Self::minor_finish`]; reset to `0` by every full-collect entry
    /// (`collect_region`/`collect_precise`/`collect_mixed`/`collect_compacting`). Consulted by
    /// [`Self::should_collect_minor`] to bound how long old-generation garbage can go
    /// unreclaimed: a minor collection never scans or frees the old generation, so if the
    /// adaptive policy's survival-ratio signal stayed low forever, always honoring it would
    /// starve the old generation of collection entirely.
    minor_streak: u32,
    /// Cap on [`Self::minor_streak`] before [`Self::should_collect_minor`] forces a full
    /// collection regardless of the policy signal. Default [`DEFAULT_MAX_MINOR_STREAK`];
    /// tunable via [`Self::set_max_minor_streak`], mirroring [`Self::set_tenure_age`].
    max_minor_streak: u32,
    /// **Barrier-coverage attestation** (AOT00-T8): whether [`Self::should_collect_minor`]
    /// is allowed to recommend a minor collection at all. Default **`false`**.
    ///
    /// A minor collection's soundness rests entirely on the remembered set being
    /// *complete* — every old→young reference store must have gone through
    /// [`Self::write_barrier`], or a minor cycle can free a young object that is only
    /// reachable through an unrecorded old→young edge (a real use-after-free, not a
    /// leak). `gc-core` cannot verify that a given embedder's compiled field-store
    /// lowering actually calls the barrier — the two are enforced in entirely separate
    /// crates (a code generator vs. this one). Defaulting to `false` means
    /// `should_collect_minor` never fires, and every existing automatic collection site
    /// (`gc-core-capi`'s `__gc_safepoint`) keeps its exact pre-AOT00-T8 behavior, until
    /// the embedder calls [`Self::set_auto_minor`] to attest that every reference store
    /// its compiled output performs is barrier-covered. `vm-core`'s interpreter loop is
    /// barrier-covered (see `handle_gc_field_store`, which calls the barrier on every
    /// genuine `Value::HeapRef` store — vm-core has no equivalent `array_set` on this
    /// heap, so `field_store` is its only mutation site needing coverage) and attests
    /// at `VMCore::new()`.
    ///
    /// **Native-AOT/LLVM status, as of AOT00-T8's `field_store`/`array_set` write-barrier
    /// emission PRs:** all three native backends (`aarch64-backend`, `x86_64-backend`,
    /// `iir-to-llvm`) now emit the barrier unconditionally on both `field_store` and
    /// `array_set`. **This is necessary but has not been shown sufficient** — no exhaustive
    /// audit of every GC-tracked mutation site across those backends (e.g. any future op
    /// that writes a heap reference outside these two) has confirmed *no* site silently
    /// bypasses the barrier, and this doc has been wrong about backend coverage before (an
    /// earlier revision claimed native-AOT/LLVM emitted no barrier at all, before those PRs
    /// landed) — so treat this paragraph as a snapshot, not a standing guarantee, and
    /// re-verify against the current source (grep each backend's op-lowering table for
    /// every heap-reference-producing store) before attesting for a native-AOT/LLVM
    /// embedder rather than trusting this comment.
    ///
    /// **Strengthened obligation once a *moving* minor cycle is reachable (AOT00-T9 §5,
    /// PR-5 — [`Self::should_compact_minor`] / [`Self::collect_minor_compacting`]):** a
    /// non-moving minor cycle tolerates an occasional missed barrier as long as the child
    /// it would have recorded is independently reachable (it is simply marked and kept
    /// live, unmoved); a *moving* minor cycle does not have that slack — see
    /// `collect_minor_compacting`'s own Safety doc and `AOT00-T9-moving-minor-collector.md`
    /// §7's residual-dependency note for the exact gap (a barrier-missed parent reachable
    /// *only* through the very store that should have been barriered goes stale the moment
    /// its child relocates). `should_compact_minor`/`collect_minor_compacting` share this
    /// *same* `auto_minor` flag — there is no separate, stronger attestation gate for the
    /// moving path — so an embedder attesting here is attesting to the moving cycle's
    /// stricter bar too, not just the non-moving one's, from the moment it opts in.
    auto_minor: bool,
}

/// The resumable state of an incremental sweep — the sweep-phase analogue of the mark's
/// [`FlatHeap::mark_worklist`] (AOT00-T4 §4). The monolithic [`FlatHeap::sweep`] keeps this on
/// its stack; a *stepped* sweep hoists it here so one slice can stop mid-list and the next
/// resume from the same link.
struct SweepState {
    /// The last **kept** block — the resume point. The next slice recomputes its live cursor
    /// as `&mut (*resume_after).next` (or `&mut self.all` when null, i.e. nothing kept yet).
    ///
    /// Crucially this is a pointer *into a malloc'd block* (or null), **not** a `&mut self.all`
    /// re-derived pointer: persisting the latter across slices is Undefined Behaviour, because
    /// each `&mut self` at the next `incremental_sweep_step`/`incremental_finish` call performs a
    /// function-entry retag that invalidates any tag previously derived from `self` (caught by
    /// Miri's Stacked Borrows). A block pointer survives those retags, so each slice re-derives
    /// the `&mut self.all`/`&mut (*resume_after).next` cursor *freshly* under its own `&mut self`.
    resume_after: *mut FlatHeader,
    /// Objects freed / survived / live-payload-bytes accumulated so far this sweep.
    freed: usize,
    survived: usize,
    live: usize,
    /// Payload bytes of the blocks freed so far, so that an abandoned sweep can
    /// still leave `live_bytes` right.
    freed_bytes: usize,
    /// Heap object count / live bytes captured at sweep start, for the cycle's `GcCycleStats`.
    before: usize,
    prev_live: usize,
}

/// The outcome of visiting one block in a full sweep (see [`FlatHeap::sweep_free_or_keep`]):
/// a live block is **kept** (carrying its live payload bytes, and whether this sweep tenured
/// it) or a dead block is **freed** (carrying the payload bytes it held).
enum SweepVisit {
    Kept { size: usize, promoted: bool },
    Freed { size: usize },
}

/// A reference edge found while classifying mobility (see
/// [`FlatHeap::classify_precise_word`]).
#[derive(Clone, Copy)]
enum Edge {
    /// A real (base or tagged-base) pointer held in a precise slot: the target
    /// may move, because the slot can be rewritten.
    Precise(*mut FlatHeader),
    /// An interior pointer: it cannot be rewritten, so the target must stay.
    Pin(*mut FlatHeader),
}

/// Push into space that was reserved earlier. The debug assertion is the check
/// that the reservation bounds in this file's header are really bounds.
fn push_reserved<T>(list: &mut Vec<T>, item: T) {
    debug_assert!(list.len() < list.capacity(), "collector push without a prior reservation");
    list.push(item);
}

/// Queue `h` for the precise wave unless it is already in it.
///
/// # Safety
/// `h` is a live block.
unsafe fn follow_precise(h: *mut FlatHeader, work: &mut Vec<*mut FlatHeader>) {
    if !(*h).precise {
        (*h).precise = true;
        push_reserved(work, h);
    }
}

/// Pin `h` and queue it for the pinning wave unless it is already pinned.
///
/// # Safety
/// `h` is a live block.
unsafe fn follow_pin(h: *mut FlatHeader, stack: &mut Vec<*mut FlatHeader>) {
    if !(*h).pinned {
        (*h).pinned = true;
        push_reserved(stack, h);
    }
}

/// Default [`FlatHeap::tenure_age`]: **1** — a survivor tenures on its first
/// surviving collection, i.e. the immediate-tenuring behaviour the generational
/// collector shipped with. Chosen as the default so this rung is purely additive
/// (existing consumers and tests are unchanged); aging is opt-in via
/// [`FlatHeap::set_tenure_age`] and can become the default in a later tuning pass.
pub const DEFAULT_TENURE_AGE: u8 = 1;

/// Default [`FlatHeap::max_minor_streak`] (AOT00-T8): how many consecutive paced minor
/// collections `should_collect_minor` allows before forcing a full collect. `8` is a
/// starting heuristic (analogous to [`INITIAL_THRESHOLD`]'s doubling/halving constant) —
/// generous enough that a genuinely young-heavy workload gets real minor-GC throughput,
/// small enough that old-generation garbage is never more than 8 paced cycles stale.
pub const DEFAULT_MAX_MINOR_STREAK: u32 = 8;

/// Assert message for the stop-the-world `collect*` entries (and the internal helpers
/// they share): none may run *between* an [`FlatHeap::incremental_start`] and its
/// [`FlatHeap::incremental_finish`]. A full/minor collect mid-incremental-cycle would
/// `sweep` blocks still referenced by the persistent [`FlatHeap::mark_worklist`],
/// leaving dangling worklist pointers a later [`FlatHeap::incremental_step`] would pop
/// (a use-after-free). One incremental cycle must run to `finish` before any other
/// collector — a caller-contract invariant, fenced here as a **hard `assert!`, checked
/// in every build profile including release** (AOT00-T4 §1 scope guard).
///
/// **Security-review finding, hardened here:** this was a `debug_assert!` — compiled
/// out entirely under `--release`. Two already-shipped, un-gated features make the
/// invariant live, reachable purely through normal, sanctioned use, no caller bug or
/// attacker input required: `gc_collect_incremental_start/step/finish` (the incremental
/// GC builtins) and `__gc_safepoint` (which fires automatically at every compiled
/// loop-back-edge and, before this fix, called the stop-the-world collectors with no
/// `mark_in_progress` check of its own — see [`FlatHeap::should_collect`]/
/// `__gc_safepoint`'s own doc for the companion fix that makes a safepoint firing
/// mid-cycle a safe no-op instead of ever reaching this assert). A release binary that
/// starts an incremental cycle and then hits a safepoint before calling `finish` — the
/// intended bounded-pause usage pattern — could previously corrupt the heap silently
/// instead of failing loudly.
const INCREMENTAL_MIXING_MSG: &str =
    "stop-the-world collect during an incremental mark phase — drive incremental_step/finish \
     to completion before calling collect*";

/// Initial collection threshold, and the floor `adapt_threshold` never drops
/// below: **1 MiB**. Small enough that a real workload collects promptly, large
/// enough that a burst of tiny allocations does not thrash the collector. Matches
/// `twig_gc.c`'s `GC_INITIAL_THRESHOLD`.
pub const INITIAL_THRESHOLD: usize = 1024 * 1024;

/// Ceiling `adapt_threshold` never grows past: **256 MiB**. Bounds the worst-case
/// live-set overshoot between collections and stops a live-heavy program from
/// doubling the threshold up to `usize::MAX` (which would disable the GC and let
/// an untrusted program exhaust memory). Matches `twig_gc.c`'s `GC_MAX_THRESHOLD`.
pub const MAX_THRESHOLD: usize = 256 * 1024 * 1024;

/// A contiguous, 16-byte-aligned **bump arena** — the *to-space* a compacting
/// collection evacuates movable survivors into (AOT00-T3 PR-3). One `alloc`'d block
/// with a monotonically-advancing cursor; every [`Arena::bump`] rounds up to the
/// object alignment, so a copied [`FlatHeader`] (and its payload at `header + 32`)
/// lands 16-aligned exactly as [`FlatHeap::alloc`] guarantees. Owns its block and
/// frees it on drop.
// Consumed by `collect_compacting` in the next rung (PR-3b); exercised by tests now.
#[allow(dead_code)]
struct Arena {
    /// Base of the owned allocation (16-aligned), or null for a zero-capacity arena.
    base: *mut u8,
    /// Bytes handed out so far (always a multiple of [`ALIGN`]).
    top: usize,
    /// Total capacity in bytes.
    cap: usize,
}

#[allow(dead_code)] // methods land ahead of their `collect_compacting` consumer (PR-3b)
impl Arena {
    /// Allocate an arena of exactly `cap` bytes (rounded to a multiple of [`ALIGN`]).
    /// A `cap` of `0` yields an empty arena that owns nothing (a collection with no
    /// movable survivors). Returns `None` only on allocator failure or a `Layout`
    /// error (a `cap` so large it can't be aligned).
    fn with_capacity(cap: usize) -> Option<Arena> {
        if cap == 0 {
            return Some(Arena { base: ptr::null_mut(), top: 0, cap: 0 });
        }
        let layout = Layout::from_size_align(cap, ALIGN).ok()?;
        // SAFETY: `layout` has non-zero size and a valid power-of-two alignment.
        let base = unsafe { alloc(layout) };
        if base.is_null() {
            return None;
        }
        Some(Arena { base, top: 0, cap })
    }

    /// Reserve `n` bytes at the current 16-aligned cursor and return a pointer to
    /// them, advancing the cursor by `align_up(n, ALIGN)`. Returns `None` if the
    /// reservation would overrun the capacity (which never happens when the arena
    /// was sized to the exact evacuation total). The returned pointer is 16-aligned.
    fn bump(&mut self, n: usize) -> Option<*mut u8> {
        // Round the request up to the object alignment so the *next* object also
        // starts 16-aligned (the base and `top` are always 16-multiples).
        let n16 = n.checked_add(ALIGN - 1)? & !(ALIGN - 1);
        if self.top.checked_add(n16)? > self.cap {
            return None;
        }
        // SAFETY: `top + n16 <= cap`, so `base + top` is within the allocation.
        let p = unsafe { self.base.add(self.top) };
        self.top += n16;
        Some(p)
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        if !self.base.is_null() {
            // SAFETY: `base` came from `alloc` with this exact size + alignment.
            let layout = Layout::from_size_align(self.cap, ALIGN).expect("arena layout");
            unsafe { dealloc(self.base, layout) };
        }
    }
}

// SAFETY: `FlatHeap` holds raw pointers (`*mut FlatHeader`), which make it
// `!Send` by default.  The native AOT runtime is single-threaded and the C ABI
// wrapper (`gc-core-capi`) owns the single instance behind a mutex, so the heap
// is never touched from two threads at once.  Marking it `Send` lets that
// wrapper store it in a `static`.
unsafe impl Send for FlatHeap {}

impl Default for FlatHeap {
    fn default() -> Self {
        Self::new()
    }
}

impl FlatHeap {
    /// An empty heap.
    pub fn new() -> Self {
        FlatHeap {
            all: ptr::null_mut(),
            live_bytes: 0,
            collection_count: 0,
            collect_threshold: INITIAL_THRESHOLD,
            profile: GcProfile::default(),
            remembered: HashSet::new(),
            field_maps: Vec::new(),
            tenure_age: DEFAULT_TENURE_AGE,
            arenas: Vec::new(),
            mark_worklist: Vec::new(),
            mark_in_progress: false,
            cycle_blocks: 0,
            born_during_sweep: false,
            remembered_overflowed: false,
            reservation_budget: None,
            sweep_state: None,
            minor_streak: 0,
            max_minor_streak: DEFAULT_MAX_MINOR_STREAK,
            auto_minor: false,
        }
    }

    /// Set the **tenuring threshold** — how many collections a young object must
    /// survive before it is promoted to the old generation. `1` (the default) is
    /// immediate tenuring; a larger value keeps objects young longer, so ones that
    /// die in their 2nd/3rd cycle are reclaimed by a cheap *minor* GC instead of
    /// polluting the old generation until a full GC. Clamped to a minimum of `1`
    /// (a `0` threshold is meaningless — an object would tenure before surviving
    /// anything) so tenuring always terminates.
    pub fn set_tenure_age(&mut self, threshold: u8) {
        self.tenure_age = threshold.max(1);
    }

    /// The current tenuring threshold (see [`Self::set_tenure_age`]).
    pub fn tenure_age(&self) -> u8 {
        self.tenure_age
    }

    /// Set the cap on consecutive paced minor collections (AOT00-T8; see
    /// [`Self::should_collect_minor`]). Clamped to a minimum of `1` — `0` would make
    /// `should_collect_minor` never fire, silently disabling automatic generational
    /// scheduling rather than just tuning it.
    pub fn set_max_minor_streak(&mut self, cap: u32) {
        self.max_minor_streak = cap.max(1);
    }

    /// The current minor-streak cap (see [`Self::set_max_minor_streak`]).
    pub fn max_minor_streak(&self) -> u32 {
        self.max_minor_streak
    }

    /// **Attest that every reference store this embedder's compiled output performs is
    /// covered by [`Self::write_barrier`]**, and thereby allow [`Self::should_collect_minor`]
    /// to recommend automatic minor collections — **and, since AOT00-T9 PR-5,
    /// [`Self::should_compact_minor`] to recommend a *moving* minor collection too, which
    /// carries a strictly stronger version of the same obligation** (see the field's own
    /// doc comment for the full soundness argument, including that stronger bar). Off by
    /// default. Call this only after confirming your code generator's field-store lowering
    /// calls the barrier on every old→young store — getting this wrong is a real
    /// use-after-free, not a leak or a perf regression — and, once your embedder's
    /// collection sites can reach the moving path, that the barrier's coverage is complete
    /// enough to meet that stronger bar too, not merely "good enough" for the non-moving
    /// case.
    pub fn set_auto_minor(&mut self, on: bool) {
        self.auto_minor = on;
    }

    /// Whether automatic minor scheduling is attested-safe (see [`Self::set_auto_minor`]).
    pub fn auto_minor(&self) -> bool {
        self.auto_minor
    }

    /// **Fault-injection seam.** Let the next `budget` collector reservations
    /// succeed and refuse every one after that, as an exhausted allocator would;
    /// `None` (the default) removes the limit.
    ///
    /// This is a value on one heap, not a global and not an environment
    /// variable, so a test can fail exactly the Nth growth of its own heap:
    /// `Some(0)` fails the first, `Some(1)` the second, and so on. It covers the
    /// collector's working memory only, never object allocation.
    pub fn set_reservation_budget(&mut self, budget: Option<usize>) {
        self.reservation_budget = budget;
    }

    /// Whether the remembered set is currently incomplete, so that minor cycles
    /// are scanning every old object (introspection; see the module notes on
    /// running out of memory).
    pub fn remembered_overflowed(&self) -> bool {
        self.remembered_overflowed
    }

    /// Spend one unit of the reservation budget. `false` means "refuse".
    fn admit_reservation(&mut self) -> bool {
        match self.reservation_budget.as_mut() {
            None => true,
            Some(0) => false,
            Some(left) => {
                *left -= 1;
                true
            }
        }
    }

    /// Make room for `additional` more items in `list`, or report which
    /// reservation failed. Asking for nothing always succeeds.
    fn reserve_in<T>(
        &mut self,
        list: &mut Vec<T>,
        additional: usize,
        error: GcError,
    ) -> Result<(), GcError> {
        if additional == 0 {
            return Ok(());
        }
        if !self.admit_reservation() || list.try_reserve(additional).is_err() {
            return Err(error);
        }
        Ok(())
    }

    /// A fresh list with room for `capacity` block pointers.
    fn block_list(
        &mut self,
        capacity: usize,
        error: GcError,
    ) -> Result<Vec<*mut FlatHeader>, GcError> {
        let mut list = Vec::new();
        self.reserve_in(&mut list, capacity, error)?;
        Ok(list)
    }

    /// Room in the remembered set for `total` entries altogether.
    fn reserve_remembered(&mut self, total: usize, phase: GcPhase) -> Result<(), GcError> {
        let additional = total.saturating_sub(self.remembered.len());
        if additional == 0 {
            return Ok(());
        }
        if !self.admit_reservation() || self.remembered.try_reserve(additional).is_err() {
            return Err(GcError::RememberedSet { phase, entries: additional });
        }
        Ok(())
    }

    /// Make room for `additional` roots in a caller's list, through the same
    /// seam as the collector's own reservations.
    ///
    /// Root gathering happens outside the heap (an interpreter's registers, a
    /// native stack walk), but it is part of every collection, so it has to fail
    /// the same way.
    pub fn reserve_roots<T>(&mut self, list: &mut Vec<T>, additional: usize) -> Result<(), GcError> {
        let error = GcError::Roots { phase: GcPhase::RootGathering, entries: additional };
        self.reserve_in(list, additional, error)
    }

    /// How many remembered entries a sweep that starts now could create. With
    /// immediate tenuring every survivor of a stop-the-world sweep is old, so no
    /// old→young edge can exist afterwards and nothing needs reserving.
    fn remembered_bound(&self, blocks: usize) -> usize {
        if self.tenure_age <= 1 {
            0
        } else {
            blocks
        }
    }

    /// Call `f` with the header of every old block a minor cycle must treat as a
    /// source of old→young edges: the remembered set, or, when that set is
    /// incomplete, every old block. Needs no memory either way.
    fn for_each_remembered(&self, mut f: impl FnMut(*mut FlatHeader)) {
        if self.remembered_overflowed {
            let mut h = self.all;
            // SAFETY: list walk over blocks we own / null terminator.
            unsafe {
                while !h.is_null() {
                    if (*h).generation == GEN_OLD {
                        f(h);
                    }
                    h = (*h).next;
                }
            }
        } else {
            // Each entry is a live old object, so its header is just before it.
            for &parent in &self.remembered {
                f((parent - HEADER_SIZE) as *mut FlatHeader);
            }
        }
    }

    /// Allocate `n` zeroed bytes and return a **real pointer** to the payload.
    ///
    /// `kind` is the object's [`crate::kind::HeapKind`] id (`0` = opaque); it is
    /// stored for later precise tracing and otherwise inert here.  Returns a null
    /// pointer if `n == 0`, on `header + n` overflow, or on allocator failure —
    /// the same fail-to-null contract the C ABI expects. During an incremental
    /// mark that includes failing to make room to queue the newborn.
    ///
    /// The returned pointer is 16-byte aligned (payload alignment invariant).
    pub fn alloc(&mut self, n: usize, kind: u16) -> *mut u8 {
        self.alloc_with_class(n, kind, 0)
    }

    /// Allocate with an opaque class that follows the object through compaction.
    /// The class is independent of the tracing layout identified by `kind`.
    pub fn alloc_with_class(&mut self, n: usize, kind: u16, class: u8) -> *mut u8 {
        if n == 0 {
            return ptr::null_mut();
        }
        // Overflow guard: a caller-controlled `n` near usize::MAX must not wrap
        // `HEADER_SIZE + n` to a small value (which would under-allocate while
        // `size` still records the huge value → out-of-bounds interior scan).
        let total = match HEADER_SIZE.checked_add(n) {
            Some(t) => t,
            None => return ptr::null_mut(),
        };
        let layout = match Layout::from_size_align(total, ALIGN) {
            Ok(l) => l,
            Err(_) => return ptr::null_mut(),
        };
        // Reserve the newborn's grey-queue slot *before* it exists, so a refusal
        // leaves no trace (see the module notes).
        if self.mark_in_progress && self.sweep_state.is_none() {
            let additional = (self.cycle_blocks + 1).saturating_sub(self.mark_worklist.len());
            let mut work = std::mem::take(&mut self.mark_worklist);
            let room = if work.capacity() - work.len() >= additional {
                Ok(())
            } else {
                let error = GcError::Worklist { phase: GcPhase::IncrementalStart, entries: additional };
                self.reserve_in(&mut work, additional, error)
            };
            self.mark_worklist = work;
            if room.is_err() {
                return ptr::null_mut();
            }
        }
        // SAFETY: `layout` has non-zero size (total >= HEADER_SIZE > 0) and a
        // valid power-of-two alignment.  `alloc_zeroed` zero-initialises the
        // whole block, so the payload starts as all-zero (matching `calloc`).
        let block = unsafe { alloc_zeroed(layout) } as *mut FlatHeader;
        if block.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: `block` points to `total >= 32` freshly-allocated bytes, so the
        // header fields are in bounds; the list-prepend keeps the invariant that
        // every handed-out block is reachable from `self.all`.
        unsafe {
            (*block).next = self.all;
            (*block).size = n;
            // **Alloc-grey during an incremental mark** (AOT00-T4 §5): an object born
            // *while* a mark is in progress is marked, so the running cycle never sweeps
            // it (it is reclaimed next cycle if it dies). Outside a mark this is `false`.
            (*block).marked = self.mark_in_progress;
            (*block).kind = kind;
            (*block).class = class;
            (*block).generation = GEN_YOUNG; // new objects are born young
        }
        self.all = block;
        // ...and, while marking (not yet sweeping), it is also queued for scanning:
        // born GREY, not black. A constructor writes its initial fields straight into
        // the fresh block with no write barrier (`__dyn_pair_new`'s car/cdr, a record
        // or closure cell built in C), and a black object is never scanned again. So a
        // field could hide a white object from the mark:
        //
        //   W reachable only via R.f ; N = pair_new(W, nil)  (born black, W not shaded)
        //   R.f = other              ; the barrier shades `other`, not W
        //   N published to a root    ; the finish re-scan stops at the black N
        //   → W swept while N.car still names it
        //
        // Queuing every newborn covers every constructor at once, whatever runtime it
        // lives in: its fields are traced when the worklist reaches it, i.e. after the
        // constructor has written them (steps and the re-scan run between mutator
        // slices, never inside an allocation). The cost is one scan per object born
        // mid-mark. During a stepped sweep the mark is over and the newborn stays black
        // (it is threaded ahead of the sweep cursor, so the sweep never visits it).
        if self.mark_in_progress {
            if self.sweep_state.is_none() {
                self.cycle_blocks += 1;
                push_reserved(&mut self.mark_worklist, block);
            } else {
                self.born_during_sweep = true;
            }
        }
        self.live_bytes += n;
        self.profile.record_allocation(n);
        // Payload is the byte just past the 32-byte header.
        // SAFETY: `size_of::<FlatHeader>() == 32`, so `.add(1)` lands exactly on
        // the payload within the same allocation.
        unsafe { block.add(1) as *mut u8 }
    }

    /// Current live payload bytes (post-last-sweep for reclaimed blocks, plus any
    /// allocated since).
    pub fn live_bytes(&self) -> usize {
        self.live_bytes
    }

    /// Total collections run.
    pub fn collection_count(&self) -> u64 {
        self.collection_count
    }

    /// Read-only view of the adaptive profile.
    pub fn profile(&self) -> &GcProfile {
        &self.profile
    }

    /// The current collection threshold in bytes (see [`INITIAL_THRESHOLD`]).
    pub fn collect_threshold(&self) -> usize {
        self.collect_threshold
    }

    /// Register a **reference-field map** for one class of object and return the
    /// `kind` id to allocate it with. Objects allocated with that id are traced
    /// **precisely**: [`Self::scan_payload`] follows only the byte offsets in
    /// `field_offsets` (the object's `ref`-typed fields) instead of scanning every
    /// payload word conservatively.
    ///
    /// This is what makes the flat collector serve **typed-object languages**
    /// (Ruby/Python/JS objects, records, tuples): a frontend registers each
    /// object layout's ref-field offsets once at startup, then a look-alike
    /// pointer sitting in an integer field can no longer keep a dead object alive.
    ///
    /// Ids are assigned from **1**; id `0` stays reserved for "opaque / trace
    /// conservatively", so `alloc(n, 0)` (the default) keeps the exact conservative
    /// behaviour. Offsets are taken as-is; an offset whose 8-byte word would run
    /// past an object's payload is skipped at trace time (a malformed map can never
    /// cause an out-of-bounds read).
    ///
    /// # Panics
    ///
    /// Panics only if more than `u16::MAX - 1` kinds are registered — far beyond
    /// any real program.
    pub fn register_kind(&mut self, field_offsets: &[usize]) -> u16 {
        let id = self.field_maps.len() + 1;
        assert!(
            id <= u16::MAX as usize,
            "flat-heap kind registry overflow: more than 65534 kinds registered"
        );
        // A pure record: fixed reference offsets, no variable-length tail. The tail case
        // (`tail_from == Some`) is `register_ref_array_kind`; a `None` tail keeps the tracer
        // behaviour byte-for-byte identical to the pre-`KindLayout` field map.
        self.field_maps.push(KindLayout { fixed: field_offsets.into(), tail_from: None, tagged: false });
        id as u16
    }

    /// Register a **tagged-field** reference map (AOT00-T10) — the NaN-boxed-word
    /// analogue of [`Self::register_kind`]. Objects of this kind are traced precisely
    /// exactly as `register_kind`'s own objects are, with one difference: a slot at one
    /// of `field_offsets` is a reference *iff* its low [`NAN_BOX_TAG_BITS`] bits equal
    /// [`NAN_BOX_REF_TAG`] — anything else (e.g. a shifted integer whose low bits are
    /// always clear) is *provably* not a reference and is never traced, never marked,
    /// and never considered by compaction's fixup. See
    /// `code/specs/AOT00-T10-tagged-field-kinds.md` for the full motivation: this mode
    /// exists because `register_kind`'s "always a reference-candidate word" contract
    /// (boxed mode) is unsound for an object whose fields can legitimately hold either a
    /// reference or a non-reference scalar in the *same* dynamically-typed slot —
    /// compaction would otherwise risk rewriting a non-reference field's bits whenever
    /// they coincidentally match a moved object's old address.
    ///
    /// Ids share the same `1..` namespace as `register_kind`/`register_ref_array_kind`
    /// (one registry, `kind == 0` still opaque/conservative). No variable-length tail
    /// variant exists yet — every tagged-kind field is a fixed offset today; add one
    /// analogous to `register_ref_array_kind` if a tagged-mode array need arises.
    ///
    /// # Safety
    ///
    /// Every write to a registered offset, for the lifetime of every object of this
    /// kind, must uphold the tag convention this mode trusts: [`NAN_BOX_REF_TAG`] for a
    /// genuine reference, any other value in the low [`NAN_BOX_TAG_BITS`] bits for
    /// anything else. `gc-core` cannot verify this — it is enforced entirely by the
    /// caller's own field-store path (e.g. `vm-core`'s `handle_gc_field_store`, whose
    /// tag scheme this mode was designed to trust exactly). A caller whose field-store
    /// path ever writes an untagged raw pointer, or a non-reference value whose tag
    /// coincidentally equals `NAN_BOX_REF_TAG`, into a tagged-mode slot breaks the
    /// soundness argument this entire mode rests on — a real use-after-free (a live
    /// reference silently excluded from tracing) or data corruption (a non-reference
    /// value coincidentally traced/relocated), not a leak.
    ///
    /// # Panics
    ///
    /// Panics only if more than `u16::MAX - 1` kinds are registered — far beyond any
    /// real program.
    pub unsafe fn register_tagged_kind(&mut self, field_offsets: &[usize]) -> u16 {
        let id = self.field_maps.len() + 1;
        assert!(
            id <= u16::MAX as usize,
            "flat-heap kind registry overflow: more than 65534 kinds registered"
        );
        self.field_maps.push(KindLayout { fixed: field_offsets.into(), tail_from: None, tagged: true });
        id as u16
    }

    /// Register a **variable-length reference-array** kind and return the `kind` id to allocate
    /// it with. An object of this kind is traced precisely as `fixed` reference fields (at
    /// statically-known offsets, exactly like [`Self::register_kind`]) **followed by a tail
    /// region**: every aligned 8-byte word in `[tail_from, size)` of the *instance's* payload is
    /// a reference. Because the tail's extent follows the instance's own `size`, one kind
    /// describes arrays of *every* length — the thing a fixed offset list cannot express.
    ///
    /// This is what makes the flat collector trace (and, crucially, **relocate**) the dominant
    /// heap object of a real language runtime — a JS `Array`, a Ruby `Array`, a Python `list`, a
    /// Scheme vector, a hash's backing store — *precisely* instead of conservatively. A
    /// conservatively-traced array pins itself and every element it references, so under the
    /// compacting collector nothing moves; a precise array and its elements are movable. See
    /// `code/specs/AOT00-T5-variable-length-ref-arrays.md`.
    ///
    /// **Layout contract (the frontend's responsibility).** Every word in `[tail_from, size)`
    /// must hold a *reference* — a base pointer (payload start, low-3 NaN-box tag permitted) or
    /// null — never an inline non-pointer datum. A packed array of unboxed values must either box
    /// them, choose a `tail_from` that excludes the non-reference region, or stay `kind 0`
    /// (conservative), which is always safe. This mirrors the record-field contract of
    /// [`Self::register_kind`]; a violation is caught in debug builds by the interior-pointer
    /// assertion in the compaction fixup.
    ///
    /// `tail_from` is **rounded up to a multiple of 8** so the tail scan stays 8-aligned (an
    /// element straddling the boundary would otherwise be split). A `tail_from >= size` yields an
    /// empty tail — a well-formed "no elements yet" array — and is safe. `fixed` offsets should
    /// lie before `tail_from`; they are traced regardless (each under the same bounds guard).
    ///
    /// # Panics
    ///
    /// Panics only if more than `u16::MAX - 1` kinds are registered — far beyond any real
    /// program.
    pub fn register_ref_array_kind(&mut self, fixed: &[usize], tail_from: usize) -> u16 {
        let id = self.field_maps.len() + 1;
        assert!(
            id <= u16::MAX as usize,
            "flat-heap kind registry overflow: more than 65534 kinds registered"
        );
        // Round the tail start up to the next 8-byte boundary so every tail word is aligned.
        // `checked_add` guards the (absurd) near-`usize::MAX` argument: on overflow the tail is
        // unreachable anyway (`>= size` for any real object), so an empty `Some(usize::MAX)` (via
        // saturation) is the safe, still-precise choice — never a wrapped small offset that would
        // trace non-reference words.
        let tail = tail_from.checked_add(7).map_or(usize::MAX, |n| n & !7usize);
        self.field_maps.push(KindLayout { fixed: fixed.into(), tail_from: Some(tail), tagged: false });
        id as u16
    }

    /// Number of registered precise kinds (0 = none; ids run 1..=len).
    pub fn registered_kinds(&self) -> usize {
        self.field_maps.len()
    }

    /// The **kind id** of the live heap object containing payload address `addr`, or `0` if
    /// `addr` is not inside any live block this heap owns (including `0`/null and any non-heap
    /// value). A frontend uses this to discriminate object *classes* that share the heap tag —
    /// e.g. telling a closure kind from a cons kind for `procedure?` / `pair?` — from a value it
    /// has already stripped of its tag.
    ///
    /// Safe: the address is *validated* against the live-block list ([`Self::find_header`])
    /// before any header read, so a bogus or foreign pointer yields `0` rather than reading
    /// out of bounds. O(n) in the live-object count (the block-list walk); intended for cold
    /// type predicates, not per-element hot loops.
    pub fn kind_of(&self, addr: usize) -> u16 {
        let h = self.find_header(addr);
        if h.is_null() {
            0
        } else {
            // SAFETY: `find_header` returned a live block we own; its header is valid.
            unsafe { (*h).kind }
        }
    }

    /// Payload size in bytes of the live heap object at `addr`, or `0` if `addr`
    /// is not inside any live block (null, non-heap, or a stale/freed pointer).
    ///
    /// Lets a consumer bounds-check a raw field access (`addr + offset`)
    /// against the object's *actual* allocated size without tracking it in a
    /// side table of its own — which would go stale across a compacting
    /// collection unless painstakingly kept in sync. This never goes stale:
    /// it is always resolved fresh from the header at `addr`, and `addr`
    /// itself is only ever trustworthy in the caller's hands because it was
    /// either just returned by [`Self::alloc`] or is a root slot the
    /// collector kept up to date (see [`crate::HeapRef::as_mut_ptr`]).
    /// Same O(n) cost and safety argument as [`Self::kind_of`].
    ///
    /// **Not a bound for an arbitrary address.** Like every lookup that bottoms
    /// out in [`Self::find_header`], an address *inside* a block — or exactly one
    /// past its end — resolves to that whole block, so this returns the block's
    /// *full* size, not the bytes remaining from `addr` to the end. A caller that
    /// computes `addr + offset` and checks `offset < payload_size(addr)` is only
    /// safe if it already knows `addr` is the block's base. A caller that cannot
    /// prove that (anything handed an address from outside) must use
    /// [`Self::payload_size_at_base`], which refuses a non-base address outright.
    pub fn payload_size(&self, addr: usize) -> usize {
        let h = self.find_header(addr);
        if h.is_null() {
            0
        } else {
            // SAFETY: `find_header` returned a live block we own; its header is valid.
            unsafe { (*h).size }
        }
    }

    /// Payload size in bytes of the live heap object whose payload **starts
    /// exactly at** `addr`, or `None` if `addr` is anything else.
    ///
    /// This is the lookup a field accessor needs. Picture a 16-byte object `P`:
    ///
    /// ```text
    ///   header (32 B)        payload (16 B)
    ///   ┌──────────────────┬────────┬────────┐
    ///   │ size=16, kind, … │ word 0 │ word 1 │
    ///   └──────────────────┴────────┴────────┘
    ///                      ^        ^        ^
    ///                      P        P+8      P+16 (one past the end)
    /// ```
    ///
    /// | `addr`        | [`Self::payload_size`] | `payload_size_at_base` |
    /// |---------------|------------------------|------------------------|
    /// | `P`           | `16`                   | `Some(16)`             |
    /// | `P + 8`       | `16` (whole block!)    | `None`                 |
    /// | `P + 16`      | `16` (whole block!)    | `None`                 |
    /// | `0` / garbage | `0`                    | `None`                 |
    ///
    /// A bounds check of the form "word `i` is in range iff `i*8 + 8 <= size`"
    /// reads the bytes `addr + i*8 .. addr + i*8 + 8`. With `addr = P + 8` and
    /// `size = 16` it would accept `i = 1` and read `P+16 .. P+24` — eight bytes
    /// past the end of `P`. [`Self::find_header`] matches interior and
    /// one-past-the-end addresses on purpose (a conservative collector must keep
    /// an object alive through *any* pointer into it), so the base check has to
    /// live here, in the one lookup whose answer is used as a bound.
    ///
    /// `None` collapses "not a heap address at all" and "inside a heap object but
    /// not at its start" into one answer, because a caller can do nothing safe
    /// with either. Blocks never share a base: each payload is preceded by its own
    /// `HEADER_SIZE`-byte header, so one block's base can never also be another's
    /// one-past-the-end (see [`Self::find_header`]'s doc), and an exact match here
    /// is unambiguous.
    ///
    /// Same O(n) cost and safety argument as [`Self::kind_of`]: `addr` is
    /// validated against the live-block list before any header is read, so a
    /// bogus address yields `None` and never a read.
    pub fn payload_size_at_base(&self, addr: usize) -> Option<usize> {
        self.allocation_at_base(addr).map(|allocation| allocation.size)
    }

    /// Resolve an exact payload address to its live allocation and class.
    pub fn allocation_at_base(&self, addr: usize) -> Option<FlatAllocation> {
        let h = self.find_header(addr);
        // The exact-base test is the same one `classify_precise_word` uses to
        // tell a genuine reference from an interior one: the payload begins
        // `HEADER_SIZE` bytes after the header `find_header` resolved to.
        if h.is_null() || h as usize + HEADER_SIZE != addr {
            return None;
        }
        // SAFETY: `find_header` returned a live block we own. Its header and the
        // payload immediately after it belong to the same allocation.
        Some(unsafe {
            FlatAllocation {
                payload: h.cast::<u8>().add(HEADER_SIZE),
                size: (*h).size,
                class: (*h).class,
            }
        })
    }

    /// Whether the live set has reached the threshold — i.e. a collection is due.
    ///
    /// This is the *policy* half of paced collection: it answers "should I collect
    /// now?" from live-byte accounting alone, with no knowledge of *where* the
    /// roots are. The *mechanism* half — actually finding the roots and running a
    /// cycle — lives with the caller (for native AOT, `gc-core-capi`'s stack scan),
    /// because only the caller knows how to enumerate its roots. A safepoint or an
    /// allocation consults this and, when true, drives a collect.
    ///
    /// **Security-review finding, fixed here:** answers `false` whenever an incremental
    /// mark phase is in progress ([`Self::incremental_in_progress`]), regardless of live
    /// bytes. Every stop-the-world `collect*` entry hard-`assert!`s this same invariant
    /// (see [`INCREMENTAL_MIXING_MSG`]) because running one mid-cycle would sweep blocks
    /// the persistent mark worklist still references — a use-after-free. Before this fix,
    /// that assert was the *only* guard: every automatic call site (`__gc_safepoint`,
    /// `vm-core`'s `safepoint` opcode, `__gc_collect`) gates its stop-the-world call
    /// behind `should_collect()` alone, with no `mark_in_progress` check of its own — so
    /// a release binary driving a legitimate, already-shipped bounded-pause incremental
    /// cycle (`incremental_start` → repeated `incremental_step` at safepoints → `finish`)
    /// could hit a safepoint mid-cycle and crash on the assert, purely through normal,
    /// sanctioned use of two already-shipped features. Deferring here — the one place
    /// this policy decision lives, per this method's own doc — means a safepoint firing
    /// mid-cycle is simply a safe no-op instead: the incremental cycle keeps making
    /// progress via its own `incremental_step` calls, and paced collection resumes
    /// automatically once `incremental_finish` clears the flag.
    pub fn should_collect(&self) -> bool {
        !self.mark_in_progress && self.live_bytes >= self.collect_threshold
    }

    /// Whether the *next* collection should also relocate objects
    /// (compact), per [`AdaptivePolicy`]'s fragmentation signal against this
    /// heap's own [`GcProfile`] — the **one** place this decision lives, so
    /// every automatic-collection call site (`gc-core-capi`'s
    /// `__gc_safepoint` and `vm-core`'s `safepoint` opcode) shares it
    /// identically and can't drift apart. Like [`Self::should_collect`],
    /// this is pure policy: it names no roots and runs no collection itself.
    ///
    /// Defers to `AdaptivePolicy`'s own priority order (pause time →
    /// survival ratio → fragmentation, see `policy.rs`) — a cycle with both
    /// high fragmentation *and* an unacceptable pause time recommends fixing
    /// the pause first, and `should_compact` answers `false` here, same as
    /// if fragmentation were low. This matches a production collector's own
    /// trade-off: a moving collection has its own pause cost, so recovering
    /// space is not owed priority over a more urgent latency signal.
    pub fn should_compact(&self) -> bool {
        AdaptivePolicy::default().recommended_algorithm(&self.profile)
            == Some(GcAlgorithm::Compacting)
    }

    /// Whether the *next* paced collection should be a **minor** (young-generation-only)
    /// collection instead of a full one, per [`AdaptivePolicy`]'s survival-ratio signal —
    /// the generational analogue of [`Self::should_compact`], and the other half of the
    /// same "one place this decision lives" contract (AOT00-T8).
    ///
    /// Three conditions must all hold:
    /// 0. [`Self::auto_minor`] is `true` — the embedder has attested every reference store
    ///    its compiled output performs is barrier-covered (see that field's doc comment
    ///    for why this gate exists: an unattested caller enabling minor collections here
    ///    would be a real use-after-free, not just an imprecision). **Off by default**, so
    ///    this method — and therefore every automatic collection site that consults it —
    ///    is a no-op until an embedder opts in.
    /// 1. `AdaptivePolicy` recommends [`GcAlgorithm::Generational`] as its single top-priority
    ///    decision (so, like `should_compact`, this correctly answers `false` when a
    ///    higher-priority Incremental signal fired instead — the same deferral, one rung up).
    /// 2. [`Self::minor_streak`] hasn't reached [`Self::max_minor_streak`]. A minor collection
    ///    never scans or frees the old generation (see [`Self::collect_minor`]), and the EMA
    ///    survival ratio driving condition 1 can stay low indefinitely — so without this cap,
    ///    sustained low survival would recommend `Generational` forever and a caller that
    ///    always honored it would never run a full collection again, leaking the old
    ///    generation without bound. The cap forces a full collect at least every
    ///    `max_minor_streak` paced cycles, exactly bounding how stale old-generation garbage
    ///    can get. Pure policy, like its sibling: names no roots, runs no collection.
    pub fn should_collect_minor(&self) -> bool {
        // An incomplete remembered set makes a minor cycle scan the whole old
        // generation, so prefer the full collection that rebuilds it.
        if !self.auto_minor
            || self.remembered_overflowed
            || self.minor_streak >= self.max_minor_streak
        {
            return false;
        }
        AdaptivePolicy::default().recommended_algorithm(&self.profile)
            == Some(GcAlgorithm::Generational)
    }

    /// Whether a paced **minor** collection that's already been decided (i.e. a caller has
    /// already checked [`Self::should_collect_minor`]) should also **compact** — evacuate its
    /// young survivors into a compact arena via [`Self::collect_minor_compacting`], instead of
    /// sweeping them in place — the moving-minor analogue of [`Self::should_compact`] (AOT00-T9
    /// §5, PR-5).
    ///
    /// **Deliberately does *not* reuse [`AdaptivePolicy::evaluate`]** the way `should_compact`
    /// and `should_collect_minor` themselves do. `evaluate` returns a single, mutually-exclusive
    /// top-priority recommendation (Incremental, then Generational, then Compacting — see that
    /// method's own doc) — so on any cycle where `should_collect_minor` has already observed
    /// `evaluate` recommend `Generational`, that same `evaluate` call can *never* also recommend
    /// `Compacting`; asking it again here would be structurally unable to answer "yes" and this
    /// method would be dead code. What this asks instead is the narrower, independent question
    /// "is fragmentation *alone* over `AdaptivePolicy`'s threshold" — reusing that policy's own
    /// configured `compacting_fragmentation_threshold`/`min_cycles_before_advice` fields (so a
    /// tuned policy still governs both signals identically — the "one place this decision lives"
    /// contract `should_compact`'s own doc describes, just evaluated as two independent
    /// sub-questions instead of one priority pick, because both a low survival ratio *and* high
    /// fragmentation can legitimately hold at once — that combination is exactly what this method
    /// exists to detect, not a conflict to arbitrate away).
    ///
    /// Pure policy, like its siblings: names no roots, runs no collection, and does not itself
    /// check `auto_minor` — the caller is expected to have already gone through
    /// `should_collect_minor`'s gate (or an equivalent one) before ever consulting this.
    pub fn should_compact_minor(&self) -> bool {
        let policy = AdaptivePolicy::default();
        self.profile.total_collections >= policy.min_cycles_before_advice
            && self.profile.last_fragmentation > policy.compacting_fragmentation_threshold
    }

    /// Re-tune the threshold after a cycle, given the live bytes *before* it.
    ///
    /// The heuristic (ported verbatim from `twig_gc.c`): if **more than half** the
    /// pre-cycle live set survived, the program is holding a large working set —
    /// **double** the threshold (capped at [`MAX_THRESHOLD`]) so we collect less
    /// often and waste less time on low-yield sweeps. Otherwise most of the heap
    /// was garbage — **halve** it (floored at [`INITIAL_THRESHOLD`]) so we collect
    /// sooner and keep the footprint tight.
    ///
    /// ```text
    ///   survived > prev/2  →  threshold = min(threshold*2, MAX)   (grow: retain-heavy)
    ///   survived ≤ prev/2  →  threshold = max(threshold/2, INITIAL) (shrink: garbage-heavy)
    /// ```
    ///
    /// The cap is load-bearing for safety, not just tuning: without it a live-heavy
    /// program could double the threshold toward `usize::MAX`, making
    /// `should_collect` never fire — the GC effectively off, an unbounded
    /// memory-exhaustion vector for untrusted input.
    fn adapt_threshold(&mut self, prev_live: usize) {
        if self.live_bytes > prev_live / 2 {
            self.collect_threshold = (self.collect_threshold * 2).min(MAX_THRESHOLD);
        } else {
            self.collect_threshold = (self.collect_threshold / 2).max(INITIAL_THRESHOLD);
        }
    }

    /// Number of live blocks (walks the list — O(n); for tests/introspection).
    pub fn object_count(&self) -> usize {
        let mut n = 0;
        let mut h = self.all;
        // SAFETY: `all` and every `next` either point at a live block we own or
        // are null (list terminator).
        loop {
            if h.is_null() {
                break;
            }
            n += 1;
            h = unsafe { (*h).next };
        }
        n
    }

    /// Live object counts split by generation, as `(young, old)`. Walks the
    /// all-blocks list — O(n), for tests and profiling. A healthy generational
    /// workload keeps `young` churning while `old` stays comparatively stable.
    pub fn object_count_by_generation(&self) -> (usize, usize) {
        let mut young = 0usize;
        let mut old = 0usize;
        let mut h = self.all;
        // SAFETY: list walk over blocks we own / null terminator.
        loop {
            if h.is_null() {
                break;
            }
            unsafe {
                if (*h).generation == GEN_OLD {
                    old += 1;
                } else {
                    young += 1;
                }
                h = (*h).next;
            }
        }
        (young, old)
    }

    /// Run one mark-and-sweep cycle rooted at `roots` (payload addresses as
    /// `usize`).  Returns the cycle's [`GcCycleStats`] (also folded into the
    /// profile).  Any block not reachable from `roots` is freed.
    ///
    /// Tracing is **conservative**: each root word, and each aligned word inside a
    /// marked object's payload, is treated as a *candidate* pointer — both the raw
    /// value and the value with its low 3 tag bits cleared are looked up against
    /// the live set (so both a raw `alloc` pointer and a NaN-box-tagged heap
    /// reference are followed).  A false positive retains a dead object for one
    /// extra cycle; it never frees a live one.
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub fn collect(&mut self, roots: &[usize]) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        // ── Reserve ───────────────────────────────────────────────────────────
        let mut work = self.reserve_full(before)?;
        self.minor_streak = 0; // full collect: bound on consecutive minors is satisfied (AOT00-T8)

        // ── Mark ──────────────────────────────────────────────────────────────
        // Iterative worklist (no recursion → no stack blow-up on deep lists).
        for &r in roots {
            self.mark_word(r, &mut work, false);
        }
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, false);
        }

        // ── Sweep ─────────────────────────────────────────────────────────────
        let (freed, survived, live) = self.sweep(false, None);
        self.live_bytes = live;
        self.adapt_threshold(prev_live);
        // A full collect may have freed old objects, so a remembered-set entry
        // could now dangle. Under aging, young objects can also *survive* a full
        // collect (they are not all tenured), so real old→young edges may still
        // exist — clearing outright would drop them and a later minor GC would
        // free a live young child (UAF). Instead **prune** only the dead entries;
        // surviving old sources (barrier-recorded and promotion-recorded) are kept.
        self.rebuild_remembered();

        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        Ok(stats)
    }

    /// The reservation step every full stop-the-world collection starts with:
    /// room in the worklist for each of the `blocks` live blocks, and in the
    /// remembered set for whatever the rebuild at the end could insert.
    fn reserve_full(&mut self, blocks: usize) -> Result<Vec<*mut FlatHeader>, GcError> {
        let phase = GcPhase::FullCollection;
        let work = self.block_list(blocks, GcError::Worklist { phase, entries: blocks })?;
        self.reserve_remembered(self.remembered_bound(blocks), phase)?;
        Ok(work)
    }

    /// Collect using a **raw memory region** as the conservative root set.
    ///
    /// Every aligned word in `[base, base + len)` is treated as a *candidate* root
    /// (raw and low-3-bit-tag-stripped, exactly like [`Self::collect`]'s explicit
    /// roots); every object reachable from one survives, the rest are freed.
    ///
    /// This is the primitive a **native runtime** needs. Where [`Self::collect`]
    /// takes a tidy slice of `usize` roots the caller already gathered, real
    /// compiled code keeps its live references in *memory the collector must scan
    /// itself*: a block of spilled callee-saved registers, or the machine call
    /// stack from the current stack pointer up to the thread's stack base. Point
    /// this method at that memory and it roots from it. The argument-less
    /// `__twig_gc_collect` / `__twig_gc_safepoint` the native backend emits are
    /// built on exactly this — they discover `(base, len)` for the live stack (a
    /// platform-specific register-spill + stack-base step) and hand it here. This
    /// method is that platform-independent, unit-testable core; the stack-range
    /// discovery is layered on top separately.
    ///
    /// A false positive (a plain integer in the region whose bit pattern lands in a
    /// live block) retains a dead object for one cycle — never frees a live one.
    /// That imprecision is the defining, intended property of a conservative scan.
    ///
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    /// # Safety
    ///
    /// `[base, base + len)` must be readable for the duration of the call (`base`
    /// may be null iff `len == 0`). No alignment of `base`/`len` is required —
    /// scanning starts at `base` and a sub-8-byte tail is ignored.
    pub unsafe fn collect_region(
        &mut self,
        base: *const u8,
        len: usize,
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        let mut work = self.reserve_full(before)?;
        self.minor_streak = 0; // full collect: bound on consecutive minors is satisfied (AOT00-T8)

        // SAFETY: caller guarantees `[base, base+len)` is readable.
        self.mark_region(base, len, &mut work, false);
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, false);
        }

        let (freed, survived, live) = self.sweep(false, None);
        self.live_bytes = live;
        self.adapt_threshold(prev_live);
        // Full collect: prune only the dead entries from the remembered set (see
        // [`Self::collect`]); aging lets young objects survive, so surviving
        // old→young edges must be kept, not cleared.
        self.rebuild_remembered();

        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        Ok(stats)
    }

    /// **Generational write barrier.** Call this whenever the mutator stores a
    /// heap reference `child` into a field of heap object `parent` (both given as
    /// payload addresses). If `parent` is **old**, it is recorded in the
    /// remembered set so a later [`Self::collect_minor`] scans it for the young
    /// objects it may now reference — the pointers a young-only cycle would
    /// otherwise never see.
    ///
    /// It is **O(1)**: the object's header is always exactly [`HEADER_SIZE`] bytes
    /// before its payload, so the generation is read directly at
    /// `parent - HEADER_SIZE` with no heap search. Only `parent`'s generation is
    /// inspected — `child` is never dereferenced (it may legitimately be null or a
    /// tagged non-pointer immediate). Recording an old parent that did not
    /// actually store a young child is a harmless over-approximation: the minor
    /// scan simply finds no young child there.
    ///
    /// # Safety
    ///
    /// `parent` must be the payload address of a **live GC object** on this heap
    /// (the store target always is). The barrier reads one byte at
    /// `parent - HEADER_SIZE`; a non-heap `parent` would read foreign memory. A
    /// `parent < HEADER_SIZE` (null / tiny) is ignored.
    pub unsafe fn write_barrier(&mut self, parent: usize, child: usize) {
        // (a) Generational remembered-set barrier (unchanged): record an old parent so a
        //     later minor GC scans it for the young objects it may now reference.
        if parent >= HEADER_SIZE {
            // SAFETY: caller guarantees `parent` is a live GC payload, so its header is the
            // 32 bytes immediately before it (the flat-heap layout invariant).
            let header = (parent - HEADER_SIZE) as *const FlatHeader;
            if !header.is_null() {
                let parent_gen = unsafe { (*header).generation };
                if parent_gen == GEN_OLD && !self.remembered.contains(&parent) {
                    // The store has already happened, so there is nothing to
                    // refuse: if the set cannot grow, mark it incomplete.
                    if self.admit_reservation() && self.remembered.try_reserve(1).is_ok() {
                        self.remembered.insert(parent);
                    } else {
                        self.remembered_overflowed = true;
                    }
                }
            }
        }

        // (b) Incremental **Dijkstra insertion barrier** (AOT00-T4 §5): while an incremental
        //     mark is in progress, shade the stored `child` GREY. This preserves the strong
        //     tri-colour invariant "no black → white": without it, storing a white child into
        //     an already-scanned (black) parent and dropping the child's other in-edge would
        //     strand the child white, and the sweep would free it while it is still live (a
        //     use-after-free). Shading the child (marking + enqueuing) guarantees it is
        //     rescanned, hence retained. `child` may be a raw or NaN-box-tagged heap pointer
        //     (low 3 bits), so both the raw and tag-stripped forms are shaded — the same
        //     candidate discipline as `mark_word`/`push_candidates`. Outside a mark this whole
        //     block is a single predictable-branch no-op (generational path unchanged).
        //     Once a stepped sweep has begun the mark is over: everything the
        //     mutator can name is already black, and re-marking a swept survivor
        //     would leave a stale mark bit for the next cycle to misread.
        if self.mark_in_progress && self.sweep_state.is_none() {
            // Compute the header pointers first (a `Copy` `*mut`), *then* shade — so the
            // `&self` `find_header` borrow ends before the `&mut self` `shade_grey`.
            let h0 = self.find_header(child);
            self.shade_grey(h0);
            let stripped = child & !0x7usize;
            if stripped != child && stripped != 0 {
                let h1 = self.find_header(stripped);
                self.shade_grey(h1);
            }
        }
    }

    /// Shade a candidate block **grey** for the incremental mark: if `h` is a non-null,
    /// still-**white** (`!marked`) block, mark it and push it onto the grey worklist so a
    /// later [`Self::incremental_step`] scans it. A null `h`, or an already-marked
    /// (grey/black) block, is a no-op — shading is idempotent. Erring toward grey (shading a
    /// child that later proves dead) only retains it one extra cycle (floating garbage), never
    /// a use-after-free.
    ///
    /// # Safety
    /// `h` is null or a live block owned by this heap (as returned by [`Self::find_header`]).
    unsafe fn shade_grey(&mut self, h: *mut FlatHeader) {
        if !h.is_null() && !(*h).marked {
            (*h).marked = true;
            push_reserved(&mut self.mark_worklist, h);
        }
    }

    /// Run a **minor** (young-generation-only) collection rooted at `roots`.
    ///
    /// The payoff of the generational split: instead of scanning the whole heap,
    /// a minor cycle traces only (a) the roots and (b) the **remembered set** —
    /// the old objects a [`Self::write_barrier`] flagged as holding old→young
    /// pointers — and reclaims only **young** garbage. Old objects are never
    /// scanned or freed. Young survivors are tenured to old. This is what makes
    /// GC cost track the churny young generation, not the whole live set — the
    /// win for high-allocation-rate languages.
    ///
    /// Correctness rests on the barrier contract: *every* old→young store must
    /// have called [`Self::write_barrier`]. A missed old→young pointer whose only
    /// path to a young object is through that old parent would let the young
    /// object be wrongly freed. The GC upholds its half; the mutator/codegen must
    /// uphold the barrier.
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub fn collect_minor(&mut self, roots: &[usize]) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        let (mut work, promoted) = self.reserve_minor(before)?;
        // Roots — mark only the young objects they reach (old are live).
        for &r in roots {
            self.mark_word(r, &mut work, true);
        }
        Ok(self.minor_finish(before, prev_live, work, promoted))
    }

    /// The reservation step of a non-moving minor cycle: the worklist, the list
    /// of objects this cycle tenures, and room to remember them.
    #[allow(clippy::type_complexity)]
    fn reserve_minor(
        &mut self,
        blocks: usize,
    ) -> Result<(Vec<*mut FlatHeader>, Vec<*mut FlatHeader>), GcError> {
        let phase = GcPhase::MinorCollection;
        let young = self.object_count_by_generation().0;
        let work = self.block_list(blocks, GcError::Worklist { phase, entries: blocks })?;
        let promoted = self.block_list(young, GcError::PromotionList { phase, entries: young })?;
        let extra = self.remembered_bound(young);
        self.reserve_remembered(self.remembered.len() + extra, phase)?;
        Ok((work, promoted))
    }

    /// A **minor** collection rooted at a **raw memory region** — the stack-scan
    /// analogue of [`Self::collect_minor`], mirroring [`Self::collect_region`].
    /// `gc-core-capi`'s argument-less `__gc_collect_minor` discovers the live
    /// stack `(base, len)` and hands it here.
    ///
    /// # Safety
    ///
    /// `[base, base + len)` must be readable (or `base` null with `len == 0`),
    /// exactly as for [`Self::collect_region`].
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn collect_minor_region(
        &mut self,
        base: *const u8,
        len: usize,
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        let (mut work, promoted) = self.reserve_minor(before)?;
        // SAFETY: caller guarantees `[base, base+len)` is readable.
        self.mark_region(base, len, &mut work, true);
        Ok(self.minor_finish(before, prev_live, work, promoted))
    }

    /// A **minor** collection rooted from **both** exact root slots *and* raw
    /// conservative regions in one cycle (AOT00-T8) — the young-generation analogue of
    /// [`Self::collect_mixed`], for exactly the same reason `collect_mixed` exists
    /// alongside `collect_precise`/`collect_region`: a real precise stack walk
    /// (`crate::frame_root_slots` via `gc-core-capi`'s `build_precise_roots`) produces a
    /// *mix* of exact slots (stack-mapped frames) and whole conservative spans (unmapped
    /// frames), and both must be marked in the same pass and reclaimed by the same sweep.
    /// Neither existing minor entry matches that shape: [`Self::collect_minor`] takes
    /// root *values* (a plain slice a caller like `vm-core` already assembled, not
    /// addresses to dereference), and [`Self::collect_minor_region`] takes one raw span
    /// only. This is the strict generalisation of both, exactly as `collect_mixed` is of
    /// `collect_precise`/`collect_region`: `collect_minor_mixed(slots, &[])` traces the
    /// same set as looping `mark_word` over `slots` values would if they were pre-read,
    /// and `collect_minor_mixed(&[], &[(base, len)])` is `collect_minor_region(base, len)`.
    ///
    /// # Safety
    /// Every address in `root_slots` must be readable (each names a live stack /
    /// register-spill slot; read `unaligned`), and every `(base, len)` region must be
    /// readable — the same contract as [`Self::collect_mixed`].
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn collect_minor_mixed(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        let (mut work, promoted) = self.reserve_minor(before)?;
        // Exact slots first (precise frames): read the one word at each address.
        for &slot in root_slots {
            // SAFETY: caller guarantees each `slot` address is readable; the word
            // there is a candidate root. `read_unaligned` tolerates sub-alignment.
            let word = unsafe { ptr::read_unaligned(slot as *const usize) };
            self.mark_word(word, &mut work, true);
        }
        // Then whole regions (unmapped frames): every aligned word is a candidate.
        for &(base, len) in regions {
            // SAFETY: caller guarantees `[base, base+len)` is readable.
            self.mark_region(base, len, &mut work, true);
        }
        Ok(self.minor_finish(before, prev_live, work, promoted))
    }

    /// Shared tail of a minor cycle: scan the remembered old→young parents, drain
    /// the young worklist, sweep the young generation, re-tune the pacing threshold, and
    /// build the stats. [`Self::collect_minor`], [`Self::collect_minor_region`], and
    /// [`Self::collect_minor_mixed`] all call this after their (value-, region-, or
    /// mixed-sourced) root mark. `prev_live` is `self.live_bytes` as it stood *before* the
    /// mark (captured by the caller, mirroring every full-collect entry) — needed by
    /// [`Self::adapt_threshold`] so a minor cycle re-tunes pacing exactly like a full one
    /// does, instead of leaving `should_collect` pinned true (and re-walking the stack on
    /// every subsequent safepoint) until a full collect finally happens to run.
    fn minor_finish(
        &mut self,
        before: usize,
        prev_live: usize,
        mut work: Vec<*mut FlatHeader>,
        mut promoted: Vec<*mut FlatHeader>,
    ) -> GcCycleStats {
        // Remembered old parents — scan each for the young children it holds.
        self.for_each_remembered(|h| self.scan_payload(h, &mut work, true));
        // Drain: `work` holds only young objects; scan them for more young refs.
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, true);
        }

        // Sweep the young generation only; age/promote survivors.
        let (freed, survived, live) = self.sweep(true, Some(&mut promoted));
        self.live_bytes = live;
        // Re-tune pacing exactly as a full collect does (AOT00-T8): without this, a
        // heap sitting over threshold after a minor cycle would stay `should_collect()
        // == true`, re-walking the stack at every subsequent safepoint until a full
        // collect eventually runs and adapts it — this keeps that in step.
        self.adapt_threshold(prev_live);
        // The remembered set is intentionally *kept*: a minor cycle frees no old
        // object, so no entry dangles. Entries whose young child was promoted are
        // now old→old — stale but harmless (the next minor scan finds no young
        // child) and cleared by the next full collect.
        // Promotion barrier: a young object aged to tenure this minor may now hold
        // an old→young pointer (its child stayed young). Record such promotions so
        // the *next* minor GC visits them — else it would free the live young child.
        self.record_promoted_old_to_young(&promoted);

        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        // A minor cycle never scans/frees the old generation — see should_collect_minor's
        // doc for why this is bounded, not left to grow unchecked (AOT00-T8).
        self.minor_streak = self.minor_streak.saturating_add(1);
        stats
    }

    /// Number of old objects currently in the remembered set (test/introspection).
    pub fn remembered_len(&self) -> usize {
        self.remembered.len()
    }

    /// Collect **precisely** from an enumerated set of exact root-slot addresses.
    ///
    /// This is the payoff of the stack-map rung (precision ladder rung "roots";
    /// see `AOT00-T1-precise-gc.md` §4 and §6.1). Where [`Self::collect_region`]
    /// scans an entire span of stack memory *conservatively* — treating **every**
    /// aligned word as a candidate pointer, so a plain integer whose bit pattern
    /// happens to land inside a live block pins that block for a cycle —
    /// `collect_precise` is told *exactly which slots hold references*. Each
    /// `usize` in `root_slots` is the **address of a slot** (a stack location or a
    /// register-spill cell) that a stack map named as live at the current
    /// safepoint. The collector reads the one word at each address and roots from
    /// it; nothing else in the frame is looked at.
    ///
    /// The result: **no false roots**. An integer sitting one slot over from a
    /// real reference — the classic source of "floating garbage" in a
    /// conservative collector — is never even read, so the object it look-alikes
    /// can be reclaimed. Root-scan cost also drops from O(stack depth) to
    /// O(live roots).
    ///
    /// Interior tracing of the objects thus rooted is unchanged: a registered
    /// `kind` is followed precisely through its ref-field offsets, an unregistered
    /// object conservatively (see [`Self::scan_payload`]). Sweep is in place — no
    /// relocation — so this rung is strictly *additive* precision over
    /// [`Self::collect`] and cannot regress liveness.
    ///
    /// The stack walk that *produces* `root_slots` — unwinding the frame-pointer
    /// chain, matching each frame's return address to its [`StackMapTable`] record
    /// (§4.2), and computing `frame_base + slot_offset` for every named slot (see
    /// [`frame_root_slots`]) — is the platform-specific half, layered on top in
    /// `gc-core-capi` exactly as the conservative C-stack scan layers on
    /// [`Self::collect_region`]. This method is the platform-independent,
    /// unit-testable precise-mark core.
    ///
    /// A frame the walker could **not** map (a C runtime frame, or an
    /// un-migrated backend) is handled by the caller falling back to
    /// [`Self::collect_region`] over that frame's span — precision is lost only
    /// there, never correctness.
    ///
    /// # Safety
    ///
    /// Every address in `root_slots` must be readable for the duration of the
    /// call (each names a live stack/register-spill slot). The 8-byte read at each
    /// is `read_unaligned`, so no alignment is required. Passing an address that
    /// is not a valid, readable slot is undefined behaviour — the same contract
    /// [`Self::collect_region`] places on its `[base, base + len)` span.
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn collect_precise(
        &mut self,
        root_slots: &[usize],
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        let mut work = self.reserve_full(before)?;
        self.minor_streak = 0; // full collect: bound on consecutive minors is satisfied (AOT00-T8)

        // ── Mark ──────────────────────────────────────────────────────────────
        // Read exactly the named slots — no whole-region scan. Each slot's word is
        // a candidate root, run through the same raw-plus-tag-stripped lookup as
        // every other root so NaN-boxed references resolve identically.
        for &slot in root_slots {
            // SAFETY: caller guarantees each `slot` address is readable; the word
            // there is a candidate root. `read_unaligned` tolerates sub-alignment.
            let word = unsafe { ptr::read_unaligned(slot as *const usize) };
            self.mark_word(word, &mut work, false);
        }
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, false);
        }

        // ── Sweep ─────────────────────────────────────────────────────────────
        let (freed, survived, live) = self.sweep(false, None);
        self.live_bytes = live;
        self.adapt_threshold(prev_live);
        // Full collect: prune only the dead entries from the remembered set (see
        // [`Self::collect`]); aging lets young objects survive, so surviving
        // old→young edges must be kept, not cleared.
        self.rebuild_remembered();

        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        Ok(stats)
    }

    /// Collect from **both** exact root slots *and* raw conservative regions in a
    /// single cycle — the primitive a precise **stack walk** needs when only some
    /// frames are stack-mapped.
    ///
    /// [`Self::collect_precise`] roots from named slots only; [`Self::collect_region`]
    /// roots from one raw span only. But a real native stack walk sees a *mix*: the
    /// frames a migrated backend emitted stack maps for contribute exact
    /// `root_slots` (via [`frame_root_slots`]), while the frames it could **not**
    /// map — a C-runtime frame, the collector's own frames, a not-yet-migrated
    /// backend — must be scanned **conservatively**, each contributing its whole
    /// span as one `(base, len)` region. Those two roots must be marked in the *same*
    /// mark phase and reclaimed by the *same* sweep, because the heap has one live
    /// set; you cannot precise-collect then region-collect (the first sweep would
    /// free everything the second's roots keep). This method is that single cycle:
    /// mark every `root_slots` word (exactly as `collect_precise`) **and** every
    /// candidate word in every region (exactly as `collect_region`), then sweep once.
    ///
    /// It is the strict generalisation of both siblings — `collect_precise(slots)`
    /// is `collect_mixed(slots, &[])`, and `collect_region(base, len)` is
    /// `collect_mixed(&[], &[(base, len)])`. Precision is per-frame: a mapped frame
    /// pins only its real references, an unmapped frame conservatively pins whatever
    /// its span look-alikes — so adding precise coverage to more backends strictly
    /// reduces floating garbage, and a frame with no map is never *less* safe than
    /// today's fully-conservative scan. Interior tracing, in-place sweep, remembered-
    /// set clearing and threshold adaptation are all identical to the two siblings.
    ///
    /// # Safety
    ///
    /// Every address in `root_slots` must be readable for the call (each names a
    /// live stack / register-spill slot; the word is read `unaligned`). Every
    /// `(base, len)` region must be readable for the call (`base` may be null iff
    /// `len == 0`; no alignment required). This is exactly the union of the
    /// [`Self::collect_precise`] and [`Self::collect_region`] contracts — the walker
    /// derived both from real frames it unwound.
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn collect_mixed(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;
        let mut work = self.reserve_full(before)?;
        self.minor_streak = 0; // full collect: bound on consecutive minors is satisfied (AOT00-T8)

        // ── Mark ──────────────────────────────────────────────────────────────
        // Exact slots first (precise frames): read the one word at each address.
        for &slot in root_slots {
            // SAFETY: caller guarantees each `slot` address is readable; the word
            // there is a candidate root. `read_unaligned` tolerates sub-alignment.
            let word = unsafe { ptr::read_unaligned(slot as *const usize) };
            self.mark_word(word, &mut work, false);
        }
        // Then whole regions (unmapped frames): every aligned word is a candidate.
        for &(base, len) in regions {
            // SAFETY: caller guarantees `[base, base+len)` is readable.
            self.mark_region(base, len, &mut work, false);
        }
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, false);
        }

        // ── Sweep ─────────────────────────────────────────────────────────────
        let (freed, survived, live) = self.sweep(false, None);
        self.live_bytes = live;
        self.adapt_threshold(prev_live);
        // Full collect: prune only the dead entries from the remembered set (see
        // [`Self::collect`]); aging lets young objects survive, so surviving
        // old→young edges must be kept, not cleared.
        self.rebuild_remembered();

        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        Ok(stats)
    }

    // ── Incremental (bounded-pause) collector — tri-colour marking (AOT00-T4) ──
    //
    // The stop-the-world `collect_mixed` above marks the *entire* live set then sweeps in one
    // indivisible call. The three methods below decompose the **mark** into bounded slices so
    // the mutator sees short pauses instead of one long one, while a persistent grey worklist
    // ([`FlatHeap::mark_worklist`]) holds the tri-colour invariant across the gaps. This is
    // PR-1: the interruptible mark itself, driven by a cooperative single-shot driver that
    // does not mutate the heap *during* a mark (so no write barrier is needed yet — that is
    // PR-2). Colours: white = `!marked`, grey = `marked` ∧ on the worklist, black = `marked`
    // ∧ off the worklist. Invariant to preserve at `finish`: every reachable object is black,
    // so every white object is unreachable and safe to sweep.

    /// **Begin** an incremental collection (AOT00-T4 §4): colour every object white, snapshot
    /// the roots for the whole phase, and shade the root-reachable objects grey.
    ///
    /// Rooting **once**, here, is the soundness pivot: later [`Self::incremental_step`] slices
    /// never re-read a possibly-mutated stack. (Anything the mutator makes reachable *after*
    /// this point is the write barrier's job — PR-2; a PR-1 driver simply does not mutate the
    /// heap mid-mark.) After this call the worklist holds the grey frontier (the roots).
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same contract as
    /// [`Self::collect_mixed`]). Must not be called while a mark is already in progress.
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn incremental_start(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<(), GcError> {
        assert!(!self.mark_in_progress, "incremental cycle already in progress");
        // Reserve the worklist for the whole cycle before colouring anything.
        let blocks = self.object_count();
        let phase = GcPhase::IncrementalStart;
        let mut work = std::mem::take(&mut self.mark_worklist);
        work.clear();
        let room = self.reserve_in(&mut work, blocks, GcError::Worklist { phase, entries: blocks });
        if let Err(error) = room {
            self.mark_worklist = work;
            return Err(error);
        }
        // Everything white: clear the mark bit on every live block.
        // SAFETY: list walk over blocks we own / null terminator.
        let mut h = self.all;
        loop {
            if h.is_null() {
                break;
            }
            (*h).marked = false;
            h = (*h).next;
        }
        // The roots are marked from once, here; entering the phase makes `alloc` born-grey.
        self.mark_in_progress = true;
        self.cycle_blocks = blocks;
        self.born_during_sweep = false;

        // Grey the roots: mark each root-reachable block and push it onto the worklist
        // (`mark_word`/`mark_region` set `marked` and enqueue only previously-white blocks).
        for &slot in root_slots {
            let word = ptr::read_unaligned(slot as *const usize);
            self.mark_word(word, &mut work, false);
        }
        for &(base, len) in regions {
            self.mark_region(base, len, &mut work, false);
        }
        self.mark_worklist = work;
        Ok(())
    }

    /// **Advance** marking by up to `budget` objects (AOT00-T4 §4) — the sole bounded-pause
    /// primitive. Pops grey objects, scans each (greying its still-white children), turning it
    /// black. Returns `true` once the worklist empties (marking complete → call
    /// [`Self::incremental_finish`]), `false` if more work remains. `budget` bounds the work
    /// per slice: at most `budget` objects are scanned, so the pause scales with `budget`.
    ///
    /// # Safety
    /// Must be called only between [`Self::incremental_start`] and
    /// [`Self::incremental_finish`]. Every worklist pointer is a live block owned by this heap
    /// (nothing frees a block mid-cycle in PR-1's non-mutating driver).
    pub unsafe fn incremental_step(&mut self, budget: usize) -> bool {
        debug_assert!(self.mark_in_progress, "incremental_step outside a mark phase");
        // Take the worklist out so `scan_payload(&self, …)` can borrow `self` immutably while
        // we push newly-greyed children into the (now local) list.
        //
        // SOUND ONLY UNDER THE SINGLE-THREADED, NON-REENTRANT DRIVER: while the list is taken
        // out, `self.mark_worklist` is empty, and the reassignment below overwrites it. A
        // `write_barrier` shade (PR-2) that pushed to `self.mark_worklist` *during* this window
        // would be clobbered — the child lost, then swept (a UAF). That never happens because
        // the mutator (hence the barrier) runs strictly *between* steps, never inside one:
        // gc-core is single-threaded and `incremental_step` calls nothing that re-enters the
        // mutator. This `take`/reassign is the one construct that would have to change first if
        // this collector ever went reentrant or multi-threaded.
        let mut work = core::mem::take(&mut self.mark_worklist);
        let mut scanned = 0usize;
        while scanned < budget {
            let h = match work.pop() {
                Some(h) => h, // grey → (scan) → black
                None => break,
            };
            // Grey every still-white child: `scan_payload` follows the object's ref fields
            // (precise for a registered kind, conservative otherwise) via `mark_word`, which
            // marks + enqueues only white targets — exactly the tri-colour shade step.
            self.scan_payload(h, &mut work, false);
            scanned += 1;
        }
        let done = work.is_empty();
        self.mark_worklist = work;
        done
    }

    /// **Re-mark from the current roots** before the sweep — the root half of a Dijkstra
    /// (incremental-update) collector.
    ///
    /// [`Self::incremental_start`] snapshots the roots once, and the insertion barrier
    /// ([`Self::write_barrier`]) shades only what the mutator stores into a **heap** object.
    /// Stores into **roots** — a stack slot, a register, a program global — have no barrier.
    /// So a white object the mutator moves out of the heap and into a root during the phase
    /// (load it from a field, overwrite the field, keep it only in a local or a global) is
    /// reachable but never shaded, and the sweep would free it:
    ///
    /// ```text
    ///   start:   root → P (grey) → C (white)
    ///   mutator: g = P.f ; P.f = 0          ; C now reachable only from the global g
    ///   step:    P scanned (black), P.f is 0 ; C stays white
    ///   finish:  C swept while g still names it   ← use-after-free
    /// ```
    ///
    /// The standard fix for an insertion barrier is to re-scan the roots when marking is
    /// otherwise done. Call this with the roots **as they are now** (`root_slots` / `regions`,
    /// same meaning as for [`Self::incremental_start`]); it greys every white object they
    /// reach and drains the worklist completely (this is the one unbounded step of the cycle,
    /// proportional to what the mutator moved into roots, not to the heap). Objects allocated
    /// during the phase are already black. It cannot run out of memory: the worklist
    /// was sized for every block when the cycle started and grew with each birth.
    ///
    /// Must run **before any sweeping**: a stepped sweep that has started may already have
    /// freed a block the rescan would reach. Panics if one has.
    ///
    /// # Safety
    /// Same contract as [`Self::incremental_start`]: every `root_slots` address and every
    /// `regions` span must be readable.
    pub unsafe fn incremental_rescan_roots(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) {
        assert!(self.mark_in_progress, "incremental_rescan_roots outside a mark phase");
        assert!(
            self.sweep_state.is_none(),
            "incremental_rescan_roots after the sweep started: a swept block cannot be re-marked"
        );
        let mut work = core::mem::take(&mut self.mark_worklist);
        for &slot in root_slots {
            let word = ptr::read_unaligned(slot as *const usize);
            self.mark_word(word, &mut work, false);
        }
        for &(base, len) in regions {
            self.mark_region(base, len, &mut work, false);
        }
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, false);
        }
        self.mark_worklist = work;
    }

    /// **Abandon** an in-progress incremental cycle without freeing anything: end the phase,
    /// leave every block in place, and clear the marks. For a driver that reaches `finish`
    /// but cannot enumerate the current roots (an untrustworthy stack): sweeping on the stale
    /// start-of-cycle snapshot alone could free an object the mutator moved into a root, so
    /// bias to leaking this cycle instead. Counts no collection. A no-op outside a phase.
    pub fn incremental_abandon(&mut self) {
        if !self.mark_in_progress {
            return;
        }
        // A started stepped sweep has already freed only white (unreachable-at-the-time)
        // blocks and re-threaded the list; the remaining blocks are simply kept. It
        // may have freed old blocks the remembered set still names, and rebuilding
        // the set needs memory we may not have, so drop it and mark it incomplete.
        if let Some(st) = self.sweep_state.take() {
            self.remembered.clear();
            self.remembered_overflowed = true;
            self.live_bytes = self.live_bytes.saturating_sub(st.freed_bytes);
        }
        let mut h = self.all;
        loop {
            if h.is_null() {
                break;
            }
            // SAFETY: walking blocks this heap owns, ending at the null terminator.
            unsafe {
                (*h).marked = false;
                h = (*h).next;
            }
        }
        self.mark_in_progress = false;
        self.mark_worklist.clear();
    }

    /// Scan the grey worklist to empty: every grey object (a step's leftovers, or an object
    /// born grey since the last step) is scanned, greying its white children, until none
    /// remain. The unbounded tail of a mark, run where the mark must end before a sweep:
    /// the first [`Self::incremental_sweep_step`] and [`Self::incremental_finish`].
    ///
    /// # Safety
    /// Every worklist entry is a live block owned by this heap (only `alloc`, the barrier and
    /// the mark push to it, and nothing frees a block before the sweep).
    unsafe fn drain_grey_worklist(&mut self) {
        let mut work = core::mem::take(&mut self.mark_worklist);
        while let Some(h) = work.pop() {
            self.scan_payload(h, &mut work, false);
        }
        self.mark_worklist = work;
    }

    /// **Advance the sweep** by up to `budget` blocks (AOT00-T4 §4) — the sweep-phase analogue
    /// of [`Self::incremental_step`], so the *sweep* pause is bounded just like the mark. Frees
    /// each unreachable (white) block and ages each survivor, resuming from a persistent cursor
    /// ([`FlatHeap::sweep_state`]); returns `true` once the whole all-list has been swept.
    ///
    /// Optional: a caller that wants a fully bounded cycle drives
    /// `start → step* → sweep_step* → finish`; a caller happy with a monolithic sweep just
    /// calls `finish` directly (which sweeps whatever the stepped sweep left, including all of
    /// it). Marking must be complete before the first sweep step.
    ///
    /// # Budget & mutation. `budget` bounds *blocks visited* (freed or kept) per call, so the
    /// pause scales with `budget`. Objects allocated between sweep steps are born **black**
    /// (`mark_in_progress` is still set) and are prepended ahead of the cursor, so the running
    /// sweep never visits or frees them — they simply survive to the next cycle.
    ///
    /// # Safety
    /// Called only after [`Self::incremental_start`] with marking complete; single mutator; no
    /// other collection runs mid-cycle.
    pub unsafe fn incremental_sweep_step(&mut self, budget: usize) -> bool {
        debug_assert!(self.mark_in_progress, "incremental_sweep_step outside a mark phase");
        // Lazily begin the sweep on the first call: resume at the list head, tallies zeroed.
        if self.sweep_state.is_none() {
            // Marking ends here, not at the last `step`: objects allocated since then were
            // born grey and still sit on the worklist with fields never scanned
            // (`start → step* (done) → alloc N, N.car = W → sweep_step*`). Sweeping without
            // scanning them would free `W` under the live `N`, and once a stepped sweep has
            // begun `incremental_finish` drains nothing. So drain here first, as `finish`
            // does. (This used to be only a `debug_assert!`, so a release build swept on.)
            self.drain_grey_worklist();
            debug_assert!(self.mark_worklist.is_empty(), "sweep before marking is complete");
            let before = self.object_count();
            let prev_live = self.live_bytes;
            self.sweep_state = Some(SweepState {
                resume_after: ptr::null_mut(),
                freed: 0,
                survived: 0,
                live: 0,
                freed_bytes: 0,
                before,
                prev_live,
            });
        }
        // Operate on the state out-of-band so `sweep_free_or_keep` (which borrows nothing of
        // `self`) and the raw-pointer cursor writes don't collide with the field borrow.
        let mut st = self.sweep_state.take().expect("just initialised");
        let tenure = self.tenure_age;
        // Re-derive the live cursor *freshly* under this call's `&mut self` from the persisted
        // resume block — never carry a `self`-derived pointer across the call boundary.
        let resume_after = st.resume_after;
        let mut cursor: *mut *mut FlatHeader = if resume_after.is_null() {
            &mut self.all
        } else {
            &mut (*resume_after).next
        };
        let mut visited = 0usize;
        while visited < budget {
            let h = *cursor;
            if h.is_null() {
                break;
            }
            // Read the successor *before* `sweep_free_or_keep`, whose `Freed` arm deallocates
            // `h` — touching `(*h).next` afterward would be a use-after-free.
            let next = (*h).next;
            // Promotions are recomputed by the finish-time `rebuild_remembered`.
            match Self::sweep_free_or_keep(h, tenure) {
                SweepVisit::Kept { size, .. } => {
                    st.survived += 1;
                    st.live += size;
                    st.resume_after = h;
                    cursor = &mut (*h).next;
                }
                SweepVisit::Freed { size } => {
                    *cursor = next;
                    st.freed += 1;
                    st.freed_bytes += size;
                }
            }
            visited += 1;
        }
        let done = if cursor.is_null() { true } else { (*cursor).is_null() };
        self.sweep_state = Some(st);
        done
    }

    /// Whether an incremental **sweep** is currently in progress (test/introspection).
    pub fn incremental_sweeping(&self) -> bool {
        self.sweep_state.is_some()
    }

    /// **Finish** the incremental cycle (AOT00-T4 §4): ensure the sweep is complete (draining
    /// any remainder — or doing the whole sweep monolithically if the caller never stepped it),
    /// rebuild the remembered set, adapt the threshold, and end the phase. Marking must already
    /// be complete (the worklist empty). Returns the cycle's [`GcCycleStats`].
    ///
    /// This is robust to either drive style: `start → step* → finish` (finish sweeps
    /// monolithically) **or** `start → step* → sweep_step* → finish` (finish just consumes the
    /// stepped tallies, draining any blocks a short final `sweep_step` left).
    ///
    /// # Safety
    /// Called only after [`Self::incremental_start`] with marking complete.
    ///
    /// # Errors
    ///
    /// [`GcError`] if there is no room for the remembered set. Nothing has been
    /// swept and the cycle is still in progress: call again, or
    /// [`Self::incremental_abandon`] it.
    pub unsafe fn incremental_finish(&mut self) -> Result<GcCycleStats, GcError> {
        debug_assert!(self.mark_in_progress, "incremental_finish outside a mark phase");
        // The one allocation a finish needs, made before it sweeps anything. On
        // failure the cycle is still in progress: finish again, or abandon it.
        let blocks = self.object_count();
        let bound = if self.born_during_sweep { blocks } else { self.remembered_bound(blocks) };
        self.reserve_remembered(bound, GcPhase::IncrementalFinish)?;
        // Objects born since the last step are grey (queued by `alloc`): drain them, and
        // anything they reach, before sweeping. Once a stepped sweep has started nothing
        // is queued, so the worklist is already empty there.
        if self.sweep_state.is_none() {
            self.drain_grey_worklist();
        }
        debug_assert!(self.mark_worklist.is_empty(), "marking not complete — step to done first");
        self.minor_streak = 0; // full collect: bound on consecutive minors is satisfied (AOT00-T8)

        let (freed, survived, before, prev_live) = if let Some(mut st) = self.sweep_state.take() {
            // A stepped sweep is under way. Drain any remaining blocks monolithically so finish
            // always leaves the all-list fully swept, whatever the caller's last `sweep_step`
            // budget was (or if they never reached the end).
            let tenure = self.tenure_age;
            // Re-derive the cursor freshly under this `&mut self` from the persisted resume block.
            let resume_after = st.resume_after;
            let mut cursor: *mut *mut FlatHeader = if resume_after.is_null() {
                &mut self.all
            } else {
                &mut (*resume_after).next
            };
            loop {
                let h = *cursor;
                if h.is_null() {
                    break;
                }
                // As in `incremental_sweep_step`: capture the successor before the helper's
                // `Freed` arm frees `h`.
                let next = (*h).next;
                match Self::sweep_free_or_keep(h, tenure) {
                    SweepVisit::Kept { size, .. } => {
                        st.survived += 1;
                        st.live += size;
                        st.resume_after = h;
                        cursor = &mut (*h).next;
                    }
                    SweepVisit::Freed { .. } => {
                        *cursor = next;
                        st.freed += 1;
                    }
                }
            }
            self.live_bytes = st.live;
            (st.freed, st.survived, st.before, st.prev_live)
        } else {
            // No stepped sweep — do the whole sweep now (identical to a full `collect_mixed`).
            let before = self.object_count();
            let prev_live = self.live_bytes;
            let (freed, survived, live) = self.sweep(false, None);
            self.live_bytes = live;
            (freed, survived, before, prev_live)
        };

        self.adapt_threshold(prev_live);
        self.rebuild_remembered();

        // Objects born during a stepped sweep are ahead of its cursor and still carry
        // their birth mark. Clear every mark so no later cycle mistakes one for
        // "already traced" and skips its children.
        let mut h = self.all;
        while !h.is_null() {
            (*h).marked = false;
            h = (*h).next;
        }

        // End the phase; drop the (already-empty) worklist and sweep state.
        self.mark_in_progress = false;
        self.born_during_sweep = false;
        self.mark_worklist.clear();
        self.sweep_state = None;

        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        Ok(stats)
    }

    /// Whether an incremental mark phase is currently in progress (test/introspection).
    pub fn incremental_in_progress(&self) -> bool {
        self.mark_in_progress
    }

    /// Size of the grey frontier — objects marked but not yet scanned (test/introspection).
    /// `0` while no mark is in progress or once marking is complete.
    pub fn incremental_grey_count(&self) -> usize {
        self.mark_worklist.len()
    }

    /// Scan `[base, base + len)` as an array of aligned candidate root words,
    /// enqueuing every live block a word points into. The region-oriented sibling
    /// of [`Self::scan_payload`] (which scans one object's payload); both defer to
    /// [`Self::mark_word`] for the raw-plus-tag-stripped lookup.
    ///
    /// # Safety
    ///
    /// `[base, base + len)` must be readable.
    unsafe fn mark_region(
        &self,
        base: *const u8,
        len: usize,
        work: &mut Vec<*mut FlatHeader>,
        young_only: bool,
    ) {
        let mut off = 0usize;
        while off + 8 <= len {
            // SAFETY: `off + 8 <= len`, so the 8-byte read stays inside the region;
            // `read_unaligned` tolerates any sub-alignment of `base`.
            let word = ptr::read_unaligned(base.add(off) as *const usize);
            self.mark_word(word, work, young_only);
            off += 8;
        }
    }

    /// Mark the block a candidate `word` points into, if any, and enqueue it.
    /// Checks both the raw word and the tag-stripped word (NaN-box compat).
    fn mark_word(&self, word: usize, work: &mut Vec<*mut FlatHeader>, young_only: bool) {
        // Raw candidate.
        self.mark_candidate(self.find_header(word), work, young_only);
        // Tag-stripped candidate (low 3 bits are a NaN-box tag on dyn values).
        let stripped = word & !0x7usize;
        if stripped != word && stripped != 0 {
            self.mark_candidate(self.find_header(stripped), work, young_only);
        }
    }

    /// Mark the candidate block `h` (if non-null) and enqueue it for scanning.
    ///
    /// In a **minor** cycle (`young_only`), old objects are never marked or
    /// traversed: they are assumed live (a minor GC does not sweep them) and any
    /// old→young pointers they hold are reached instead through the remembered
    /// set. Skipping them here also avoids leaving a stale mark bit on an old
    /// object that a later full collect would misread as reachable.
    fn mark_candidate(
        &self,
        h: *mut FlatHeader,
        work: &mut Vec<*mut FlatHeader>,
        young_only: bool,
    ) {
        if h.is_null() {
            return;
        }
        // SAFETY: `find_header` only returns headers of live blocks we own.
        unsafe {
            if young_only && (*h).generation != GEN_YOUNG {
                return;
            }
            if !(*h).marked {
                (*h).marked = true;
                push_reserved(work, h);
            }
        }
    }

    /// Scan `h`'s payload for further candidate pointers.
    ///
    /// If the object carries a **registered kind** (`kind != 0` with a field map
    /// from [`Self::register_kind`]), only that kind's `ref`-field offsets are
    /// followed — **precise** interior tracing, so a look-alike-pointer integer in
    /// a non-reference field pins nothing. Otherwise the whole payload is scanned
    /// **conservatively** (kind `0`, or a kind id with no map — a safe fallback
    /// that never under-traces).
    ///
    /// `young_only` is threaded to [`Self::mark_candidate`]: in a minor cycle,
    /// children that resolve to old objects are ignored (they are live and not
    /// swept), so only young children are followed.
    /// Invoke `f(slot)` for each **precise reference slot** of a *registered-kind* object `h` —
    /// first its [`KindLayout::fixed`] offsets (the record case), then, if the kind has a tail
    /// region, every aligned 8-byte word in `[tail_from, size)` (the variable-length array
    /// case). Returns `true` iff `h` had a registered kind (so precise tracing applied);
    /// returns `false` for `kind == 0` / an unregistered id, leaving the caller to trace
    /// **conservatively** if it needs to. The mark and remembered-set sites (`scan_payload`)
    /// already do; the compaction sites must gate on [`Self::is_precisely_traced`] — the
    /// exact complement of this return value — not on a bare `kind == 0` test, which
    /// mis-treats an unregistered nonzero kind as "holds no precise reference" while actually
    /// never routing its children to the conservative wave either (a real use-after-free once
    /// relocated — see `is_precisely_traced`'s own doc for the full history).
    ///
    /// This is the single place the [`KindLayout`] is walked, so the four consumers
    /// ([`Self::scan_payload`], [`Self::precise_children`], [`Self::fixup_ref_fields`],
    /// [`Self::points_to_live_young`]) cannot disagree about *which words are references* — the
    /// co-totality that keeps mark, relocate, and remembered-set in lockstep. Each `slot` is a
    /// `*mut usize` inside `h`'s payload whose 8-byte access is in bounds; the callback reads
    /// (and, for fixup, writes) the word.
    ///
    /// **(AOT00-T10)** For a [`KindLayout::tagged`] kind, a candidate slot is skipped entirely
    /// — `f` is never called for it — unless its *current* word's low [`NAN_BOX_TAG_BITS`] bits
    /// equal [`NAN_BOX_REF_TAG`]. This is why none of the four consumers need their own
    /// tagged/boxed branch: a non-reference tagged word (e.g. a shifted integer) is simply never
    /// yielded, so mark never has a chance to (harmlessly) over-mark it, and — the actual bug
    /// this exists to close — compaction's fixup never has a chance to (unsoundly) rewrite it.
    /// The check reads the word itself (not just the offset), so it is necessarily re-evaluated
    /// on every call — correct, since the word can change between collections (a field is
    /// reassigned between one collect and the next) but never *during* one (single-threaded,
    /// no concurrent mutation while a collection runs).
    ///
    /// # Safety
    /// `h` is a live block owned by this heap. The wrap-safe bound `off <= size - 8` (never
    /// `off + 8 <= size`, which could overflow for a near-`usize::MAX` offset from a bad map)
    /// keeps every produced `slot` inside the payload.
    unsafe fn for_each_ref_slot(&self, h: *mut FlatHeader, mut f: impl FnMut(*mut usize)) -> bool {
        let kind = (*h).kind;
        if kind == 0 {
            return false;
        }
        let layout = match self.field_maps.get((kind - 1) as usize) {
            Some(l) => l,
            None => return false,
        };
        let base = h.add(1) as *mut u8;
        let size = (*h).size;
        let maybe_yield = |off: usize, f: &mut dyn FnMut(*mut usize)| {
            let slot = base.add(off) as *mut usize;
            if layout.tagged {
                let word = ptr::read_unaligned(slot as *const usize);
                if word & NAN_BOX_TAG_MASK != NAN_BOX_REF_TAG {
                    return; // provably not a reference under the tagged convention — skip
                }
            }
            f(slot);
        };
        // Fixed reference fields (the record case).
        for &off in layout.fixed.iter() {
            if size >= 8 && off <= size - 8 {
                maybe_yield(off, &mut f);
            }
        }
        // Variable-length reference tail (the array case): every aligned word in
        // `[tail_from, size)`. Empty when `tail_from` is past `size - 8`. `None` today.
        if let Some(start) = layout.tail_from {
            let mut off = start;
            while size >= 8 && off <= size - 8 {
                maybe_yield(off, &mut f);
                off += 8;
            }
        }
        true
    }

    fn scan_payload(&self, h: *mut FlatHeader, work: &mut Vec<*mut FlatHeader>, young_only: bool) {
        // Precise path: an object of a registered kind is traced through exactly its
        // reference slots (fixed offsets + any tail region). `kind` ids are 1-based
        // (`0` = conservative). `for_each_ref_slot` returns `true` when it handled `h`.
        // SAFETY: `h` is a live block we own; `for_each_ref_slot` bounds every slot access.
        let precise = unsafe {
            self.for_each_ref_slot(h, |slot| {
                // SAFETY: `slot` is an in-bounds 8-byte reference word; `read_unaligned`
                // tolerates sub-alignment.
                let word = ptr::read_unaligned(slot);
                self.mark_word(word, work, young_only);
            })
        };
        if precise {
            return;
        }

        // Conservative fallback (kind 0 / unregistered): scan every aligned word.
        // SAFETY: `h` is a live block; its payload is `size` bytes at `h + 32`.
        let (base, size) = unsafe { ((h.add(1)) as *const u8, (*h).size) };
        let mut off = 0usize;
        while off + 8 <= size {
            // SAFETY: `off + 8 <= size`, so the 8-byte read stays inside the
            // payload.  `read_unaligned` tolerates any payload sub-alignment.
            let word = unsafe { ptr::read_unaligned(base.add(off) as *const usize) };
            self.mark_word(word, work, young_only);
            off += 8;
        }
    }

    // ── Moving/compacting collector — mobility classification (AOT00-T3 PR-2) ──
    //
    // No relocation yet: these compute *which* objects a future copying collector
    // may relocate and which must stay put. Getting the pin/move decision right is
    // the use-after-free surface, so it is landed and tested on its own first.

    /// Call `f` with the live block(s) the candidate `word` points into (raw **and**
    /// its low-3-tag-stripped form, matching [`Self::mark_word`]).
    fn push_candidates(&self, word: usize, f: &mut impl FnMut(*mut FlatHeader)) {
        let h = self.find_header(word);
        if !h.is_null() {
            f(h);
        }
        let stripped = word & !0x7usize;
        if stripped != word && stripped != 0 {
            let h2 = self.find_header(stripped);
            if !h2.is_null() {
                f(h2);
            }
        }
    }

    /// Classify a single word from a **precise** source (a `root_slots` entry, or a
    /// declared reference field via [`Self::precise_children`]) — push the block it
    /// names into `out` if `word` is a genuine **base** (or tagged-base) pointer, or
    /// into `pin_out` instead if `word` resolves to a live block only via an
    /// **interior** address.
    ///
    /// **Security-review finding, fixed here:** [`Self::find_header`] matches any
    /// address inside `[payload, payload+size)`, so it accepts interior pointers —
    /// [`Self::push_candidates`] (used for conservative/pinning-wave sources, where
    /// this is correct: anything a conservative scan finds gets pinned regardless)
    /// shares that permissiveness. But a *precise* source is supposed to hold an
    /// actual reference, and [`Self::forwarded`]'s fixup only ever rewrites
    /// **base**-or-tagged-base keys in the forwarding map — it has no way to find or
    /// rewrite an interior pointer. Before this fix, an interior pointer at a
    /// `root_slots` entry or a declared ref field silently reached its target via
    /// `push_candidates`'s permissive match, making that target eligible for
    /// `movable` — and if it relocated, the interior pointer naming it was **never
    /// rewritten**, a real dangling read once the from-space original was freed
    /// (confirmed live against already-shipped `collect_compacting` in a
    /// security-review round on an unrelated PR). Routing an interior hit to
    /// `pin_out` instead makes it join the pinning wave, exactly like an edge from a
    /// non-precisely-traced object — never movable, so `forwarded()`'s inability to
    /// rewrite it is never exercised. A word that resolves to nothing (a non-pointer
    /// look-alike) is ignored, matching `push_candidates`'s existing behavior for
    /// that case.
    fn classify_precise_word(&self, word: usize, sink: &mut impl FnMut(Edge)) {
        if word == 0 {
            return;
        }
        // Try both candidate readings for an EXACT base match first — untagged raw
        // word, then tag-stripped — before concluding either is merely interior.
        // Checking base-ness per-candidate independently (as an earlier version of
        // this function did) is wrong: a genuinely tagged base pointer numerically
        // lands inside its own object's payload range when read raw (untagged), so
        // `find_header(word)` matches it via interior-inclusion before the
        // tag-stripped check ever runs — misclassifying a valid tagged reference as
        // interior-and-must-pin. Both forms must be tried for an exact match before
        // either is treated as interior.
        let tag = word & 0x7;
        let stripped = word & !0x7usize;

        let h_raw = self.find_header(word);
        if !h_raw.is_null() && h_raw as usize + HEADER_SIZE == word {
            sink(Edge::Precise(h_raw));
            return;
        }

        let h_tagged = if tag != 0 { self.find_header(stripped) } else { ptr::null_mut() };
        if !h_tagged.is_null() && h_tagged as usize + HEADER_SIZE == stripped {
            sink(Edge::Precise(h_tagged));
            return;
        }

        // Neither the raw word nor its tag-stripped form is a genuine base pointer.
        // Anything either still resolved to (via interior overlap) must be pinned.
        if !h_raw.is_null() {
            sink(Edge::Pin(h_raw));
        }
        if !h_tagged.is_null() {
            sink(Edge::Pin(h_tagged));
        }
    }

    /// Whether `h` is actually traced through [`Self::for_each_ref_slot`]'s precise
    /// path — the **exact** condition under which [`Self::scan_payload`] (liveness)
    /// takes the field-map branch instead of its conservative fallback.
    ///
    /// **Not** the same as `h.kind != 0`. `for_each_ref_slot` returns `false` — meaning
    /// "trace conservatively instead" — for two distinct reasons: `kind == 0`
    /// (deliberately opaque), *or* `kind != 0` but with no `field_maps` entry (an
    /// **unregistered** kind id — reachable in practice: `FlatHeap::alloc`/`alloc_kind`
    /// and the C ABI `__gc_alloc_kind` accept an arbitrary `u16` with no validation
    /// against the registry). A caller that tests only `kind == 0` to decide "is this
    /// object's tracing conservative" mis-classifies the second case as precise —
    /// [`Self::precise_children`] correctly contributes nothing for it (mirroring
    /// `for_each_ref_slot`'s `false`), but nothing then routes its children to the
    /// pinning wave either, so a reachable child ends up in **neither** `precise` nor
    /// pinned: invisible to a compacting sweep that trusts the invariant "reachable ⟺
    /// pinned ∨ movable" — a real use-after-free once relocated. Every mobility-wave
    /// call site must gate on **this** predicate, not on `kind` directly.
    ///
    /// # Safety
    /// `h` is a live block owned by this heap.
    unsafe fn is_precisely_traced(&self, h: *mut FlatHeader) -> bool {
        if h.is_null() {
            return false;
        }
        let kind = (*h).kind;
        kind != 0 && self.field_maps.get((kind - 1) as usize).is_some()
    }

    /// Report `h`'s **precise** children — the blocks its *registered-kind reference
    /// fields* point at — to `sink` as [`Edge::Precise`], or as [`Edge::Pin`] for a child
    /// reached only through a declared ref field holding an **interior** pointer (see
    /// [`Self::classify_precise_word`], which this delegates to for the base/interior
    /// split — that predicate, not `push_candidates`'s permissive match, is what a
    /// precise source must use). An object [`Self::is_precisely_traced`] finds `false`
    /// contributes **nothing** to either: its out-edges are conservative and must be
    /// handled by the pinning wave (via [`Self::is_precisely_traced`] at the call
    /// site, not a bare `kind == 0` test — see that method's doc for why).
    ///
    /// # Safety
    /// `h` is a live block owned by this heap.
    unsafe fn precise_children(&self, h: *mut FlatHeader, sink: &mut impl FnMut(Edge)) {
        // A `kind == 0` / unregistered object contributes no *precise* children (its out-edges
        // are conservative and handled by the pinning wave), so ignore the returned flag.
        self.for_each_ref_slot(h, |slot| {
            let word = ptr::read_unaligned(slot);
            self.classify_precise_word(word, sink);
        });
    }

    /// Report every block any aligned word of `h`'s payload points at — the
    /// **conservative** children (every word is a maybe-pointer).
    ///
    /// # Safety
    /// `h` is a live block owned by this heap.
    unsafe fn conservative_children(
        &self,
        h: *mut FlatHeader,
        f: &mut impl FnMut(*mut FlatHeader),
    ) {
        let base = h.add(1) as *const u8;
        let size = (*h).size;
        let mut off = 0usize;
        while off + 8 <= size {
            let word = ptr::read_unaligned(base.add(off) as *const usize);
            self.push_candidates(word, f);
            off += 8;
        }
    }

    /// Classify every live object as **movable** or **pinned** for the moving
    /// collector (AOT00-T3 PR-2) — *without relocating anything*. Returns the set of
    /// movable objects' **payload addresses**.
    ///
    /// An object is **movable** iff it is
    /// - **precise-reachable**: reached from `root_slots` (the exact slot addresses a
    ///   precise stack map names, as [`Self::collect_mixed`]) following **only**
    ///   registered-kind reference edges — so every object on the path is one whose
    ///   pointers can be rewritten; **and**
    /// - **not pinned**: no `regions` (conservative) root reaches it, and it is not a
    ///   child of any object [`Self::is_precisely_traced`] finds `false` for — a
    ///   maybe-pointer to it could not be safely rewritten if it moved; **and**
    /// - **actually precisely traced** ([`Self::is_precisely_traced`] — a registered
    ///   kind *with a field-map entry*, not merely `kind != 0`): so its *own* pointers
    ///   can be updated after it moves.
    ///
    /// Everything else is **pinned** (its header [`FlatHeader::pinned`] bit is set).
    /// This is the simple, always-sound model (spec §2): *any* conservative in-edge
    /// pins — when unsure, pin. Erring toward pinning is safe; a pinned object
    /// mis-classified as movable would be a use-after-free once relocation lands
    /// (a stale conservative pointer to its old address), so the predicate is a
    /// deliberate over-approximation of "cannot move".
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same
    /// contract as [`Self::collect_mixed`]).
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn classify_mobility(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<HashSet<usize>, GcError> {
        let phase = GcPhase::MobilityClassification;
        let (mut work, mut pins) = self.reserve_waves(phase)?;
        self.classify_waves(root_slots, regions, false, &mut work, &mut pins);
        self.movable_set(false, phase)
    }

    /// The two worklists a classification needs, each with room for every block.
    #[allow(clippy::type_complexity)]
    fn reserve_waves(
        &mut self,
        phase: GcPhase,
    ) -> Result<(Vec<*mut FlatHeader>, Vec<*mut FlatHeader>), GcError> {
        let blocks = self.object_count();
        let error = GcError::Worklist { phase, entries: blocks };
        Ok((self.block_list(blocks, error)?, self.block_list(blocks, error)?))
    }

    /// Run the precise wave, then the pinning wave, leaving the answer in each
    /// header's `precise` and `pinned` bits. Cannot fail: `work` and `pins` were
    /// reserved for every block and each block enters each at most once.
    ///
    /// `minor` adds the remembered-set seeds (see [`Self::classify_mobility_minor`]).
    ///
    /// # Safety
    /// Same contract as [`Self::classify_mobility`].
    unsafe fn classify_waves(
        &self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
        minor: bool,
        work: &mut Vec<*mut FlatHeader>,
        pins: &mut Vec<*mut FlatHeader>,
    ) {
        // Both bits are per-classification transients: clear them first.
        let mut h = self.all;
        while !h.is_null() {
            (*h).pinned = false;
            (*h).precise = false;
            h = (*h).next;
        }

        // ── Precise wave seeds ───────────────────────────────────────────────────
        // A `root_slots` entry OR a declared ref field that turns out to hold an
        // INTERIOR pointer (see `classify_precise_word`'s doc — a security-review
        // finding) is pinned there and then rather than wrongly joining the precise
        // wave.
        for &slot in root_slots {
            let word = ptr::read_unaligned(slot as *const usize);
            self.classify_precise_word(word, &mut |edge| match edge {
                Edge::Precise(c) => follow_precise(c, work),
                Edge::Pin(c) => follow_pin(c, pins),
            });
        }

        // ── Pinning wave seeds: every conservative-region candidate ──────────────
        for &(base, len) in regions {
            let mut off = 0usize;
            while off + 8 <= len {
                let word = ptr::read_unaligned(base.add(off) as *const usize);
                self.push_candidates(word, &mut |c| follow_pin(c, pins));
                off += 8;
            }
        }

        // AOT00-T9 §3: remembered-parent seeding, split by parent kind exactly as
        // `Self::scan_payload` splits for liveness marking (`minor_finish`'s own
        // remembered-parent loop calls `scan_payload`, which does this same dispatch
        // internally; here the two branches are pulled apart because each must feed a
        // *different* wave).
        if minor {
            self.for_each_remembered(|parent| {
                if self.is_precisely_traced(parent) {
                    self.precise_children(parent, &mut |edge| match edge {
                        Edge::Precise(c) => follow_precise(c, work),
                        Edge::Pin(c) => follow_pin(c, pins),
                    });
                } else {
                    self.conservative_children(parent, &mut |c| follow_pin(c, pins));
                }
            });
        }

        // ── Precise wave: drain ──────────────────────────────────────────────────
        // Follow ONLY registered-kind reference edges. A kind==0 object reached is
        // precise-reachable, but its (conservative) out-edges are left for the
        // pinning wave: **not actually precisely traced** (`!is_precisely_traced`
        // — kind==0, or an unregistered kind id; see that method's doc for why this
        // must not be a bare `kind == 0` test) makes it, and its children, unmovable.
        while let Some(h) = work.pop() {
            if !self.is_precisely_traced(h) {
                follow_pin(h, pins);
            }
            self.precise_children(h, &mut |edge| match edge {
                Edge::Precise(c) => follow_precise(c, work),
                Edge::Pin(c) => follow_pin(c, pins),
            });
        }

        // ── Pinning wave: drain ──────────────────────────────────────────────────
        // Trace conservatively — every reached object is pinned, and every
        // candidate it holds pins its target.
        //
        // Security-review finding (fixed here): `conservative_children` only visits
        // **8-aligned** words, but `for_each_ref_slot`'s declared ref fields (what
        // `precise_children`/the precise wave follow) are read with `read_unaligned`
        // at whatever offset the kind's `KindLayout` names — sub-8-aligned is
        // explicitly tolerated there. So a *pinned* object with a misaligned declared
        // ref field pointing at a registered-kind child would, without this union,
        // leave that child reachable only via the precise wave — unpinned, and thus
        // wrongly `movable` — even though its (pinned, unrelocatable) parent's field
        // can never be found-and-rewritten. Unioning `precise_children` into every
        // pinning-wave step makes the pinning wave dominate every edge
        // `for_each_ref_slot` can ever produce, aligned or not — a provable no-op for
        // every kind whose declared offsets are already 8-aligned (the only kind of
        // layout any in-tree registrant produces today), since `precise_children`'s
        // slots are then already a subset of what `conservative_children` visits.
        while let Some(h) = pins.pop() {
            self.conservative_children(h, &mut |c| follow_pin(c, pins));
            // The base/interior split doesn't matter here — `h` is already pinned,
            // so every child it names must be pinned too.
            self.precise_children(h, &mut |edge| match edge {
                Edge::Precise(c) | Edge::Pin(c) => follow_pin(c, pins),
            });
        }
    }

    /// Whether the classification just run says `h` may move.
    ///
    /// # Safety
    /// `h` is a live block and [`Self::classify_waves`] has just run.
    unsafe fn is_movable(&self, h: *mut FlatHeader, young_only: bool) -> bool {
        (*h).precise
            && !(*h).pinned
            && self.is_precisely_traced(h)
            && (!young_only || (*h).generation == GEN_YOUNG)
    }

    /// Count the movable blocks and the arena bytes they need.
    ///
    /// Saturating throughout (every summand fits — each object already occupies live
    /// memory — but saturating makes the no-wrap invariant explicit and fails safe: a
    /// saturated total just makes the arena reservation fail).
    ///
    /// # Safety
    /// [`Self::classify_waves`] has just run.
    unsafe fn measure_movable(&self, young_only: bool) -> (usize, usize) {
        let (mut count, mut bytes) = (0usize, 0usize);
        let mut h = self.all;
        while !h.is_null() {
            if self.is_movable(h, young_only) {
                let obj = HEADER_SIZE.saturating_add((*h).size);
                count += 1;
                bytes = bytes.saturating_add(obj.saturating_add(ALIGN - 1) & !(ALIGN - 1));
            }
            h = (*h).next;
        }
        (count, bytes)
    }

    /// The movable objects' payload addresses, as the public classifiers return them.
    ///
    /// # Safety
    /// [`Self::classify_waves`] has just run.
    unsafe fn movable_set(
        &mut self,
        young_only: bool,
        phase: GcPhase,
    ) -> Result<HashSet<usize>, GcError> {
        let (count, _) = self.measure_movable(young_only);
        let mut movable: HashSet<usize> = HashSet::new();
        if count > 0 && (!self.admit_reservation() || movable.try_reserve(count).is_err()) {
            return Err(GcError::MovableSet { phase, entries: count });
        }
        let mut h = self.all;
        while !h.is_null() {
            if self.is_movable(h, young_only) {
                movable.insert(h as usize + HEADER_SIZE); // payload address
            }
            h = (*h).next;
        }
        Ok(movable)
    }

    /// **AOT00-T9 PR-2** — the young-generation-scoped mobility classification a moving
    /// *minor* collector needs. Dry-run only: like [`Self::classify_mobility`] itself
    /// (the full moving collector's own PR-2), this computes *which* young objects a
    /// future minor-compacting cycle may relocate, without relocating anything —
    /// evacuation/fixup logic consumes it in a later PR (AOT00-T9-moving-minor-collector.md
    /// §5, PR-3/PR-4).
    ///
    /// [`Self::classify_mobility`] cannot be reused unmodified for a minor cycle: its
    /// soundness proof ("reachable ⟺ pinned ∨ movable") only holds for the seed set it
    /// was built for (`root_slots` ∪ `regions`). A minor cycle's *liveness* mark
    /// ([`Self::collect_minor`] / [`Self::minor_finish`]) additionally reaches survivors
    /// through the **remembered set** — old objects [`Self::write_barrier`] recorded as
    /// possibly holding an old→young pointer. Naively classifying with only the plain
    /// `root_slots`/`regions` seed would leave a young object reachable *only* through a
    /// remembered old parent absent from **both** the `precise` and pinning sets — not
    /// safely pinned, just invisible — which would break the invariant a moving minor
    /// sweep must rely on to decide what to free (a real use-after-free, not a missed
    /// optimization). See `AOT00-T9-moving-minor-collector.md` §2–§3 for the full
    /// derivation and proof sketch; this function is that fix.
    ///
    /// **Extra seeding**, added to both waves before either drains (mirroring
    /// `minor_finish`'s own remembered-parent scan, split across the two waves the same
    /// way [`Self::scan_payload`] already splits per-object): for each remembered
    /// parent —
    /// - **[`Self::is_precisely_traced`]**: its [`Self::precise_children`] feed the
    ///   **precise** wave, exactly as a normal precise-wave-discovered precisely-traced
    ///   object's own children do. A young child reached only this way is
    ///   precise-reachable and a movability *candidate* (still subject to the ordinary
    ///   "not pinned from any other angle" test below).
    /// - **not precisely traced** (opaque, or a nonzero kind id never passed to
    ///   `register_kind` — see [`Self::is_precisely_traced`]'s doc for why `kind != 0`
    ///   alone is not sufficient): its [`Self::conservative_children`] feed the
    ///   **pinning** wave directly. Relocating a child reachable only through such a
    ///   parent's raw word would leave that word stale and unrewritable (fixup only
    ///   ever touches *precise* reference slots) — a real use-after-free, so such a
    ///   child must pin.
    ///
    /// Both waves gate on [`Self::is_precisely_traced`] throughout — never a bare
    /// `kind` test — and the pinning wave's drain unions [`Self::precise_children`]
    /// alongside [`Self::conservative_children`] at every step, mirroring the same two
    /// fixes [`Self::classify_mobility`] needed after its own security review (see that
    /// function's doc and the gc-core CHANGELOG's 0.29.0 entry): an object with a
    /// nonzero-but-unregistered kind id must still route into the pinning wave (not be
    /// left invisible to both sets), and a *pinned* parent's misaligned declared ref
    /// field — sub-8-aligned, so `conservative_children`'s aligned-only scan would miss
    /// it — must still dominate the pinning wave via `precise_children`.
    ///
    /// **Extra filter**: the final `movable` set gains one conjunct beyond
    /// `classify_mobility`'s own `precise ∧ ¬pinned ∧ is_precisely_traced`:
    /// **`generation == GEN_YOUNG`**. An old object can legitimately appear in
    /// `precise` (a root may point at it directly, and tracing through it can be
    /// necessary to reach its own young children) — that's required for correctness,
    /// but it must never itself be classified movable by a *minor*-scoped pass: nothing
    /// rewrites other old objects' pointers to it during a minor cycle, so relocating it
    /// here would orphan them. This conjunct only *narrows* an already-sound `movable`
    /// set; it can never make an unsound object movable.
    ///
    /// **Load-bearing caveat for future consumers (PR-3/PR-4), found by security review:**
    /// unlike [`Self::classify_mobility`], whose contract is the clean "reachable ⟺
    /// pinned ∨ movable" over *every* live object, the `GEN_YOUNG` conjunct here means
    /// `pinned ∨ movable` is a complete partition of **young objects only** — a
    /// precise-reachable, precisely-traced, unpinned **old** object is neither pinned
    /// nor in `movable`. A consumer that mirrors `collect_compacting`'s
    /// `marked = pinned` idiom over *every* live block (not just young ones) before
    /// sweeping will (a) misclassify that old object as garbage if it sweeps
    /// unconditionally, and (b) leave a stale `pinned`-derived mark bit on every *other*
    /// old object the pinning wave touched, which a later full collect could misread as
    /// reachable (the exact hazard [`Self::mark_candidate`]'s own doc already warns
    /// about for a different code path). A future evacuate/sweep built on this
    /// classification MUST restrict itself to `generation == GEN_YOUNG` blocks only —
    /// both when deciding what counts as unreachable and when writing `marked`.
    ///
    /// A second load-bearing caveat: because a remembered **old** parent can hold a
    /// precise ref slot pointing at a young object this function marks movable,
    /// [`Self::evacuate_and_fixup`]'s existing premise — that only *moved* objects'
    /// own (copied) fields can name a moved object, so only root slots and copies need
    /// rewriting — does not hold here. A future evacuation pass built on this
    /// classification must additionally walk every remembered parent's precise ref
    /// slots and fix up any that now name a relocated young object.
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same
    /// contract as [`Self::classify_mobility`]/[`Self::collect_mixed`]). Must not be
    /// called while an incremental mark is in progress (`mark_in_progress`) — the
    /// remembered set can name objects an in-progress incremental sweep has already
    /// freed; reading their header through this function would be a use-after-free.
    #[allow(dead_code)]
    pub(crate) unsafe fn classify_mobility_minor(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<HashSet<usize>, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let phase = GcPhase::MobilityClassification;
        let (mut work, mut pins) = self.reserve_waves(phase)?;
        self.classify_waves(root_slots, regions, true, &mut work, &mut pins);
        self.movable_set(true, phase)
    }

    /// **PR-3a scaffold** for the compacting collector: classify mobility, then copy every
    /// MOVABLE object (header + payload) verbatim into a fresh to-space [`Arena`], returning
    /// the arena and a **forwarding map** from each moved object's *old* payload address to
    /// its *new* payload address in the arena.
    ///
    /// This is steps 1–2 of the moving cycle (spec §4) — the mark and the copy — and nothing
    /// else. It does **not** fix up any pointer and does **not** free anything: the from-space
    /// originals are untouched and the arena copies still hold stale (old-address) pointers.
    /// It exists so the arena / copy / forwarding-map mechanics land and are reviewed in
    /// isolation, before the pointer fixup (PR-3b) and from-space reclamation (PR-3c) wire it
    /// into a live collection. Pinned objects are never copied. Because the arena is returned
    /// (and normally dropped by the caller), this leaves the heap unchanged — an observable
    /// dry run.
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same contract as
    /// [`Self::collect_mixed`]).
    // The full `collect_compacting` (fixup + reclaim) consumes this in PR-3b/c.
    #[allow(dead_code)]
    unsafe fn plan_compaction(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<(Arena, HashMap<usize, usize>), GcError> {
        self.plan(root_slots, regions, false)
    }

    /// Classify, **reserve everything the rest of the moving cycle needs**, then copy.
    ///
    /// This is the single failure point of a compacting collection: the classifier's
    /// worklists, the forwarding table, the arena, the heap's arena list and the
    /// remembered set are all secured here, before one pointer is rewritten. The
    /// classification only writes its own transient header bits, so returning an
    /// error from anywhere in here leaves the heap observably untouched.
    ///
    /// `minor` restricts movement to the young generation.
    ///
    /// # Safety
    /// Same contract as [`Self::plan_compaction`].
    unsafe fn plan(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
        minor: bool,
    ) -> Result<(Arena, HashMap<usize, usize>), GcError> {
        let phase = if minor { GcPhase::MinorCompaction } else { GcPhase::Compaction };
        let (mut work, mut pins) = self.reserve_waves(phase)?;
        self.classify_waves(root_slots, regions, minor, &mut work, &mut pins);

        let (count, bytes) = self.measure_movable(minor);
        let mut forward: HashMap<usize, usize> = HashMap::new();
        if count > 0 && (!self.admit_reservation() || forward.try_reserve(count).is_err()) {
            return Err(GcError::ForwardingTable { phase, entries: count });
        }
        if count > 0 {
            let mut arenas = std::mem::take(&mut self.arenas);
            let room =
                self.reserve_in(&mut arenas, 1, GcError::ArenaList { phase, entries: 1 });
            self.arenas = arenas;
            room?;
        }
        if minor {
            let young = self.object_count_by_generation().0;
            let extra = self.remembered_bound(young);
            self.reserve_remembered(self.remembered.len() + extra, phase)?;
        } else {
            let blocks = self.object_count();
            self.reserve_remembered(self.remembered_bound(blocks), phase)?;
        }
        let error = GcError::Arena { phase, bytes };
        if bytes > 0 && !self.admit_reservation() {
            return Err(error);
        }
        let mut arena = Arena::with_capacity(bytes).ok_or(error)?;

        let mut h = self.all;
        while !h.is_null() {
            if self.is_movable(h, minor) {
                let obj = HEADER_SIZE + (*h).size;
                let dst = arena.bump(obj).expect("arena sized to the evacuation total");
                // Copy header + payload verbatim. Source (a malloc'd from-space block)
                // and destination (the fresh arena) never overlap.
                ptr::copy_nonoverlapping(h as *const u8, dst, obj);
                // The copy lives in the arena — mark its provenance so no `dealloc`
                // site ever frees it individually (its storage belongs to the arena).
                (*(dst as *mut FlatHeader)).arena_backed = true;
                forward.insert(h as usize + HEADER_SIZE, dst as usize + HEADER_SIZE);
            }
            h = (*h).next;
        }
        Ok((arena, forward))
    }

    /// If `word` is a pointer at a **moved** object's *base* (old payload address) —
    /// either raw, or carrying a low-3 NaN-box tag — return the forwarded pointer (new
    /// base, tag reattached); otherwise `None`.
    ///
    /// Only **base** pointers are handled, deliberately: a moved object is referenced
    /// *only* by base pointers. Precise reference fields hold base pointers, and any
    /// object reachable *conservatively* (a `regions` root, or a pinned object) had
    /// **both** its conservative words *and* its declared ref fields (aligned or not —
    /// `classify_mobility`'s pinning wave unions `conservative_children` with
    /// `precise_children` for exactly this reason) scanned during classification,
    /// which **pins** its targets — so a moved object has no interior-pointer and no
    /// conservative in-edge, from either scan. An interior or integer look-alike
    /// therefore never legitimately names a moved object, and is never rewritten
    /// (avoiding corrupting a non-pointer word).
    fn forwarded(&self, word: usize, forward: &HashMap<usize, usize>) -> Option<usize> {
        if let Some(&nw) = forward.get(&word) {
            return Some(nw); // untagged base pointer
        }
        let tag = word & 0x7;
        if tag != 0 {
            let base = word & !0x7usize;
            if let Some(&nw) = forward.get(&base) {
                return Some(nw | tag); // tagged base pointer — reattach the tag
            }
        }
        None
    }

    /// Rewrite `h`'s **registered-kind reference fields** that point at a moved object
    /// to the forwarded (new) address. `h` must be a registered kind (`kind != 0`) with
    /// a field map — the only objects that hold pointers to moved objects are the moved
    /// objects themselves (their arena copies), and those are registered kinds. Words
    /// that don't name a moved object are left untouched; tag bits are preserved by
    /// [`Self::forwarded`].
    ///
    /// # Safety
    /// `h` is a live block owned by this heap (or its arena copy).
    unsafe fn fixup_ref_fields(&self, h: *mut FlatHeader, forward: &HashMap<usize, usize>) {
        // An object `Self::is_precisely_traced` finds false for — kind == 0, OR a kind != 0
        // with no field-map entry (an unregistered id; see that method's doc) — provably holds
        // no pointer to a moved object: `classify_mobility`'s pinning wave seeds on
        // `!is_precisely_traced`, not on `kind == 0` alone, so its targets were pinned
        // regardless of which of the two reasons applies. `for_each_ref_slot` visits nothing
        // for such an object either way — exactly the old early-return. Rewrite each *precise*
        // reference word (fixed field or array-tail element) that names a moved object.
        self.for_each_ref_slot(h, |slot| {
            let w = ptr::read_unaligned(slot);
            // Security-review correction: a *precise* reference word holding a genuine
            // **interior** pointer (not a base/tagged-base one) is no longer treated as
            // a frontend contract violation — `classify_precise_word` routes such an
            // edge's target into the pinning wave instead of the precise wave (see its
            // doc), so that target is GUARANTEED never movable, never a `forward` key.
            // `forwarded()` correctly leaves the interior word untouched either way
            // (it only ever rewrites base keys), which is exactly right for a pinned
            // target — nothing needs rewriting since nothing moved. This assert now
            // checks that guarantee itself, not "is this an interior pointer" (a
            // legitimate pattern this session's own security review found silently
            // mishandled, not forbidden — see `classify_precise_word`'s doc for the
            // full history): if an interior pointer's resolved object is EVER also a
            // `forward` key, the classification fix has a bug and this is a real
            // use-after-free, not routine data. Compiled out of release builds;
            // exercised under tests + Miri. `find_header` is a live read (from-space is
            // still intact during fixup, before any sweep).
            #[cfg(debug_assertions)]
            {
                let cand = w & !0x7usize;
                let bh = self.find_header(cand);
                if !bh.is_null() {
                    let base = bh as usize + HEADER_SIZE;
                    if base != cand {
                        debug_assert!(
                            !forward.contains_key(&base),
                            "interior pointer (0x{cand:x}) in a precise ref slot names a \
                             MOVED object (0x{base:x}) — classify_precise_word's \
                             interior-pointer-must-pin guarantee was violated",
                        );
                    }
                }
            }
            if let Some(nw) = self.forwarded(w, forward) {
                ptr::write_unaligned(slot, nw);
            }
        });
    }

    /// **AOT00-T3 PR-3b — evacuate + pointer fixup (the moving cycle's steps 1–3).**
    /// Marks/classifies, copies every movable object into a fresh to-space [`Arena`]
    /// (via [`Self::plan_compaction`]), then rewrites every pointer that named a moved
    /// object to its new arena address:
    /// - **roots** — each precise `root_slot` whose word names a moved object is updated
    ///   in place (tag preserved);
    /// - **interior** — each moved object's *arena copy* has its registered-kind
    ///   reference fields rewritten (pinned and `kind == 0` objects provably hold no
    ///   pointer to a moved object — see [`Self::forwarded`] — so they are skipped).
    ///
    /// Returns `(arena, forward)`. **The caller MUST keep the arena alive for as long as
    /// any rewritten pointer is dereferenced** — the moved objects now live *in the
    /// arena*, and the from-space originals are intentionally left untouched (not freed)
    /// and orphaned. Reclaiming the from-space blocks and re-threading the heap's
    /// all-list over the arena (so the heap itself uses the compacted copies) is the
    /// integration step PR-3c; this PR lands and reviews the fixup math in isolation. The
    /// remembered set is likewise left pointing at the still-valid from-space addresses;
    /// remapping it belongs with the reclamation step.
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same contract
    /// as [`Self::collect_mixed`]).
    unsafe fn evacuate_and_fixup(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<(Arena, HashMap<usize, usize>), GcError> {
        let (arena, forward) = self.plan_compaction(root_slots, regions)?;

        // (a) Roots: write the forwarded address back into each precise slot.
        for &slot in root_slots {
            let w = ptr::read_unaligned(slot as *const usize);
            if let Some(nw) = self.forwarded(w, &forward) {
                ptr::write_unaligned(slot as *mut usize, nw);
            }
        }

        // (b) Interior: fix up each MOVED object's arena copy. (Only moved objects hold
        //     pointers to moved objects; pinned / kind==0 objects were conservatively
        //     scanned in classification, which pinned their targets.)
        for &new_payload in forward.values() {
            self.fixup_ref_fields((new_payload - HEADER_SIZE) as *mut FlatHeader, &forward);
        }

        Ok((arena, forward))
    }

    /// **AOT00-T9 PR-3 — young-scoped [`Self::evacuate_and_fixup`].** Evacuates and fixes
    /// up pointers for a minor-scoped relocation, via [`Self::plan_compaction_minor`].
    /// Reclamation and remembered-set/generation bookkeeping is PR-4's
    /// [`Self::collect_minor_compacting`]'s job, not this function's — this function
    /// only performs steps 1–3 of that cycle (classify, evacuate, fix up).
    /// **Unlike [`Self::evacuate_and_fixup`], this is *not* heap-neutral if the caller
    /// drops the returned arena instead of integrating it** (a security-review
    /// observation from this function's original PR-3): step (c) below writes into live
    /// heap objects *outside* the arena (`precise`/`self.remembered` members that still
    /// live in `self.all`, not arena copies), rewriting their fields to name the
    /// arena's new addresses. [`Self::collect_minor_compacting`] is this function's one
    /// in-tree caller, and it always integrates the returned arena (keeps it alive,
    /// threads its copies into `self.all`) rather than dropping it — any other caller
    /// must do the same, unlike [`Self::evacuate_and_fixup`]'s own callers, which may
    /// safely drop its arena.
    ///
    /// Fixes up, in order:
    /// - **(a) roots** — identical to [`Self::evacuate_and_fixup`];
    /// - **(b) moved objects' own arena copies** — identical to
    ///   [`Self::evacuate_and_fixup`];
    /// - **(c) every other member of `precise`, UNION every member of `self.remembered`
    ///   — NEW, and load-bearing. Neither population subsumes the other; both are
    ///   required.**
    ///
    /// **Why (c) is a genuine addition, not a restatement of (a)/(b):** spec §4 step 3
    /// describes this evacuate step as reusing "the existing arena-copy + pointer-fixup
    /// logic... no change to the copy/fixup mechanics themselves, only which set drives
    /// them" — but that claim does not hold once the classified `movable` set can
    /// contain a young object reached *only* through a precise-reachable, **unpinned**,
    /// but old — hence excluded from `movable` purely by the `generation == GEN_YOUNG`
    /// conjunct — parent. `classify_mobility`'s full-scope invariant ("every in-edge to
    /// a movable object comes from a root or another movable object") holds because the
    /// pinning wave transitively force-pins a pinned object's own precise children — so
    /// a *pinned* parent can never point at a movable child. But
    /// `classify_mobility_minor`'s generation filter creates a parent that is
    /// structurally identical to "movable" in every way (precise-reachable,
    /// precisely-traced, **unpinned**) except its generation — its children were never
    /// force-pinned, since it was never pushed into the pinning wave.
    ///
    /// **Why (c) needs BOTH populations (a security-review finding on this PR's own
    /// first draft, which walked `self.remembered` alone, then a second review finding
    /// on the fix for *that*, which walked `precise` alone):**
    /// - A directly-rooted old parent (root names it, no barriered store ever recorded
    ///   it) is in `precise` but is **not** in `self.remembered` — walking only the
    ///   remembered set misses it (the shape
    ///   `evacuate_and_fixup_minor_rewrites_a_directly_rooted_old_parents_field_with_no_remembered_entry`
    ///   tests, mirroring `classify_mobility_minor_traverses_through_a_directly_rooted_old_parent_to_reach_young_child`'s
    ///   classify-level case).
    /// - A remembered parent reached by **no** root or region at all (its only role in
    ///   this classification is as a remembered-set *seed* — `classify_mobility_minor_sets`
    ///   consults such a parent's fields to seed the wave with its children, but never
    ///   independently discovers the *parent itself* as a reachable node, so it is
    ///   never inserted into `precise`) is **not** in `precise` — walking only `precise`
    ///   misses it (the shape
    ///   `evacuate_and_fixup_minor_rewrites_a_remembered_parents_field_to_the_moved_childs_new_address`
    ///   tests; an earlier revision of this function that walked `precise` alone failed
    ///   this exact test).
    ///
    /// Running (c) on a *pinned* member of `precise` is a proven no-op, not merely an
    /// unnecessary one: a pinned object's precise children were already force-pinned
    /// transitively, so it can hold no edge to a `movable` object either. Iterating both
    /// populations where they overlap is harmless: `fixup_ref_fields` is idempotent per
    /// header. `fixup_ref_fields` is also safe to call on every member of either
    /// population unconditionally (not just precisely-traced ones): for a member
    /// [`Self::is_precisely_traced`] finds `false` for, `for_each_ref_slot` — the single
    /// source of truth every consumer of it shares — contributes nothing, so the call is
    /// a proven no-op for exactly the members that must not be treated as holding a
    /// rewritable reference.
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same contract
    /// as [`Self::classify_mobility_minor`]/[`Self::collect_mixed`]). Must not be called
    /// while an incremental mark is in progress — step (c) writes through every
    /// `self.remembered` entry, which can name an already-freed block mid-sweep (see
    /// [`Self::classify_mobility_minor_sets`]'s own `mark_in_progress` guard, which this
    /// function's first call — [`Self::plan_compaction_minor`] — already enforces before
    /// any of (a)/(b)/(c) run; restated here since this function, not just the
    /// classifier it calls, is the one that dereferences the remembered set to *write*).
    unsafe fn evacuate_and_fixup_minor(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<(Arena, HashMap<usize, usize>), GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let (arena, forward) = self.plan(root_slots, regions, true)?;

        // (a) Roots: write the forwarded address back into each precise slot.
        for &slot in root_slots {
            let w = ptr::read_unaligned(slot as *const usize);
            if let Some(nw) = self.forwarded(w, &forward) {
                ptr::write_unaligned(slot as *mut usize, nw);
            }
        }

        // (b) Interior: fix up each MOVED object's arena copy.
        for &new_payload in forward.values() {
            self.fixup_ref_fields((new_payload - HEADER_SIZE) as *mut FlatHeader, &forward);
        }

        // (c) Every other precise-reachable object, UNION the remembered set: fix up
        // precise ref fields that name a moved young child. Both populations are
        // needed and neither subsumes the other:
        // - `precise` catches a directly-rooted (or transitively precise-reached) old
        //   parent that classify_mobility_minor_sets's own traversal discovered as a
        //   NODE — but a remembered parent used ONLY as a seed (its children were
        //   pushed into the wave via the remembered-parent loop, but the parent itself
        //   was never independently reached by a root/region/precise-chain) is never
        //   inserted into `precise` by that traversal — it's consulted, not discovered.
        // - `self.remembered` catches exactly that seed-only case, but misses a
        //   directly-rooted old parent that was never a barriered store's target (see
        //   the function doc's directly-rooted-parent finding).
        // Iterating both is safe even where they overlap: `fixup_ref_fields` is
        // idempotent per header (a second pass rewrites an already-forwarded field to
        // the same target).
        let mut h = self.all;
        while !h.is_null() {
            // Skip moved originals: their arena copies were fixed up in (b).
            if (*h).precise && !forward.contains_key(&(h as usize + HEADER_SIZE)) {
                self.fixup_ref_fields(h, &forward);
            }
            h = (*h).next;
        }
        // No `forward.contains_key` skip needed here (unlike the `precise` loop above):
        // every `self.remembered` entry is old (`write_barrier`, `rebuild_remembered`,
        // and `record_promoted_old_to_young` all enforce `remembered ⊆ GEN_OLD`), and
        // every `forward` key is young (`classify_mobility_minor_sets`'s own
        // `generation == GEN_YOUNG` filter), so the two sets are always disjoint by
        // construction — a remembered parent is never itself a moved object.
        self.for_each_remembered(|h| self.fixup_ref_fields(h, &forward));

        Ok((arena, forward))
    }

    /// **AOT00-T3 PR-3c-2 — the full moving cycle (`collect_compacting`).** Runs one
    /// complete relocating collection: classify + evacuate + fix up (steps 1–3, via
    /// [`Self::evacuate_and_fixup`]), then **reclaim** from-space and **integrate** the
    /// to-space arena into the heap (step 4). After it returns the heap is self-consistent
    /// and owns everything: the moved objects live in an arena on `self.arenas`, the
    /// pinned survivors stay in place on `self.all`, and the from-space originals and all
    /// unreachable objects are freed. This is the shipping entry the compacting collector
    /// exposes; the C ABI (spec §5) wraps it in a later rung.
    ///
    /// # Step 4 in detail — the UAF surface, and why each step is safe
    ///
    /// After [`Self::evacuate_and_fixup`], the crucial invariant established by
    /// [`Self::classify_mobility`] is:
    ///
    /// > **A reachable object survives *in place* iff its [`FlatHeader::pinned`] bit is
    /// > set; every reachable-but-not-moved object is pinned.**
    ///
    /// Proof: a reachable object is either (a) reached conservatively (a `regions` root, or
    /// through an object [`Self::is_precisely_traced`] finds `false` for — kind `0` or an
    /// unregistered kind id) — the pinning wave sets its pin bit; or (b) reached only
    /// precisely. A precise object `is_precisely_traced` finds `false` for is *seeded* into
    /// the pinning wave (its conservative out-edges make it unmovable) → pinned. A precise,
    /// precisely-traced object is pinned iff a conservative edge also reached it; if not, it
    /// is exactly a **movable** object and was moved. So `reachable ∧ ¬moved ≡ pinned`, and
    /// `movable ⇒ ¬pinned`.
    ///
    /// Therefore the pin bit is a ready-made *keep-in-place* predicate:
    /// 1. **Mark survivors-in-place**: set `marked = pinned` on every from-space block.
    ///    Unpinned = (unreachable) ∪ (moved originals, since `movable ⇒ ¬pinned`).
    /// 2. **Sweep** (`sweep(false)`) frees every unmarked (unpinned) block — reclaiming the
    ///    dead *and* the now-orphaned from-space originals of moved objects (their bytes
    ///    live in the arena; every pointer that named them was rewritten in step 3, so no
    ///    live reference dangles) — and keeps + ages the pinned survivors, re-threading
    ///    `self.all` over just them. From-space originals are malloc'd (`arena_backed ==
    ///    false`), so `sweep` frees them normally; no arena slice is touched here.
    /// 3. **Integrate the arena**: the moved objects' arena copies are not yet on any list
    ///    (their `next` fields are stale bytes from the `copy_nonoverlapping`). Re-thread
    ///    them into one fresh chain and prepend it to `self.all`, and age/tenure each just
    ///    as `sweep` ages an in-place survivor (so a moved young object still progresses
    ///    toward tenuring instead of being immortally young). Then hand the arena to
    ///    `self.arenas` so its storage outlives the collection — and is freed exactly once,
    ///    when the arena drops, never by an individual `dealloc` (its blocks are
    ///    [`FlatHeader::arena_backed`]).
    /// 4. **Rebuild the remembered set** over the *post-integration* `self.all`: this both
    ///    remaps any moved old→young parent to its new address and re-derives every
    ///    old→young edge (the promotion barrier), exactly as a full [`Self::collect_mixed`]
    ///    does — a moved parent is found at its new arena address, its rewritten ref fields
    ///    resolve to the survivors' current addresses.
    ///
    /// With **no movable survivors** (`forward` empty) this degenerates to marking the
    /// pinned/reachable set and sweeping — i.e. exactly [`Self::collect_mixed`], the
    /// spec's "strict generalization" (§4). (Because a *pinned* `kind != 0` object is
    /// scanned conservatively during classification, the kept set can be a conservative
    /// superset of `collect_mixed`'s — never smaller: a live object is never freed.)
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same contract as
    /// [`Self::collect_mixed`]).
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn collect_compacting(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;

        // Steps 1–3: classify, evacuate movable survivors into a fresh arena, and rewrite
        // every pointer that named a moved object (roots + moved copies' ref fields).
        let (arena, forward) = self.evacuate_and_fixup(root_slots, regions)?;
        self.minor_streak = 0; // full collect: bound on consecutive minors is satisfied (AOT00-T8)

        // The moved objects' total live bytes, read from their new headers before the
        // sweep so the from-space walk below is undisturbed.
        let moved = forward.len();
        let mut moved_bytes = 0usize;
        for &new_payload in forward.values() {
            moved_bytes += (*((new_payload - HEADER_SIZE) as *mut FlatHeader)).size;
        }

        // Step 4.1: mark survivors-in-place. `pinned` is the keep predicate (see doc);
        // unpinned blocks — the unreachable *and* the moved-from-space originals — will be
        // freed by the sweep.
        {
            let mut h = self.all;
            loop {
                if h.is_null() {
                    break;
                }
                (*h).marked = (*h).pinned;
                h = (*h).next;
            }
        }

        // Step 4.2: sweep from-space. Frees unpinned blocks (dead + moved originals), keeps
        // and ages the pinned survivors, re-threads `self.all` over them, clears marks.
        let (swept, survived_in_place, live_in_place) = self.sweep(false, None);
        // A moved object's from-space original is swept too, but it did not *die* — its
        // contents live on in the arena. Report only the genuinely-dead (unreachable) count,
        // so `freed + survived == before` holds exactly as for a non-moving collect. Every
        // moved object contributes exactly one swept original, so this subtraction is exact.
        let freed = swept.saturating_sub(moved);

        // Step 4.3: integrate the arena copies. Re-thread them (their `next` bytes are
        // stale) into one chain, age/tenure each like an in-place survivor, and prepend to
        // the (pinned-survivor) all-list.
        for &new_payload in forward.values() {
            let nh = (new_payload - HEADER_SIZE) as *mut FlatHeader;
            if (*nh).generation == GEN_YOUNG {
                (*nh).age = (*nh).age.saturating_add(1);
                if (*nh).age >= self.tenure_age {
                    (*nh).generation = GEN_OLD;
                }
            }
            (*nh).marked = false; // a fresh survivor carries no mark into the next cycle
            (*nh).next = self.all;
            self.all = nh;
        }

        // Retain the arena so the moved objects' storage outlives the collection. Freed
        // exactly once, when the arena drops (its blocks are `arena_backed`, so `sweep` /
        // `Drop` never `dealloc` them individually).
        // (Room for it was reserved by `plan`; with nothing moved the arena is empty.)
        if arena.cap > 0 {
            push_reserved(&mut self.arenas, arena);
        }

        self.live_bytes = live_in_place + moved_bytes;
        self.adapt_threshold(prev_live);
        // Rebuild over the integrated all-list: remaps moved old→young parents to their new
        // addresses and re-derives the promotion barrier, as a full collect does.
        self.rebuild_remembered();

        let survived = survived_in_place + moved;
        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        Ok(stats)
    }

    /// **AOT00-T9 PR-4 — the full moving *minor* cycle.** Young-scoped sibling of
    /// [`Self::collect_compacting`]: classify + evacuate + fix up young survivors (via
    /// [`Self::evacuate_and_fixup_minor`]), then **reclaim** young from-space and
    /// **integrate** the arena — the last piece of the moving-minor-collector staged
    /// plan (`AOT00-T9-moving-minor-collector.md` §4/§5). After it returns, the heap is
    /// self-consistent: moved young survivors live in an arena on `self.arenas`,
    /// pinned young survivors stay in place (aged, possibly tenured), every **old**
    /// object is completely untouched (never scanned, never freed, never moved — a
    /// minor cycle's defining property), and the remembered set is kept (never cleared)
    /// with every entry's *field* already correct (see below).
    ///
    /// **Design correction versus the spec's original step 1/step 2 split (found while
    /// implementing this PR, not yet reviewed independently — flagged for this PR's own
    /// security review):** the spec describes "Mark: liveness-mark exactly as
    /// `collect_minor_mixed` does" as a step **separate** from "Classify: run
    /// `classify_mobility_minor`" — implying two independent traversals over the heap.
    /// This implementation runs only **one**: [`Self::evacuate_and_fixup_minor`]'s own
    /// internal `classify_mobility_minor_sets` call already computes, via the identical
    /// mechanics `AOT00-T9-moving-minor-collector.md` §3 proves compute the same closure
    /// `collect_minor_mixed`'s own mark would, a `pinned` bit on every object it
    /// traverses — precisely mirroring how [`Self::collect_compacting`] itself needs no
    /// separate liveness pass, reusing [`Self::classify_mobility`]'s own `pinned` bits as
    /// its step-4.1 keep-in-place predicate (see that function's doc, points 1–2). This
    /// implementation does the same, restricted to the young generation: step 4.1 below
    /// sets `marked = pinned` only for `generation == GEN_YOUNG` blocks, leaving every
    /// old object's mark bit untouched (irrelevant regardless, since
    /// [`Self::sweep`]`(true)` never reads it). A young object surviving *in place*
    /// (`pinned == true`, so `marked == true`) and a young object that *moved*
    /// (`pinned == false`, so `marked == false`, exactly like a moved full-scope
    /// survivor) both come out of this single traversal correctly classified for the
    /// sweep below — no second pass needed to determine reachability.
    ///
    /// 1. **Evacuate**: [`Self::evacuate_and_fixup_minor`] classifies (setting `pinned`
    ///    on every block its traversal reaches), copies every young `movable` object
    ///    into a fresh arena, and rewrites every pointer that named a moved object —
    ///    roots, moved objects' own copies, **and** every other precise-reachable-or-
    ///    remembered object's field (its step (c), the PR-3 correction) — so by the time
    ///    this function's own step 4 runs, **no live pointer anywhere still names a
    ///    from-space address that is about to move**.
    /// 2. **Mark young survivors-in-place**: `marked = pinned`, restricted to
    ///    `generation == GEN_YOUNG` (see the design-correction note above).
    /// 3. **Sweep young-only** (`sweep(true)`): frees unmarked young blocks (the
    ///    genuinely dead **and** the now-orphaned from-space originals of moved young
    ///    objects — every live reference to a moved original was already rewritten in
    ///    step 1, so nothing dangles), keeps + ages pinned young survivors, re-threads
    ///    `self.all` over (young survivors ∪ every untouched old object — `sweep(true)`
    ///    already skips old blocks entirely, exactly as [`Self::collect_minor_mixed`]'s
    ///    own sweep does). `freed` is reported net of the moved-original count, matching
    ///    [`Self::collect_compacting`]'s own `freed = swept - moved.len()` convention.
    /// 4. **Integrate the arena**: re-thread the moved copies into one chain, age/tenure
    ///    each (a moved young survivor still progresses toward tenuring, exactly like
    ///    an in-place minor survivor), prepend to `self.all`, retain the arena on
    ///    `self.arenas`. **One addition versus [`Self::collect_compacting`]'s own step
    ///    4.3, found by security review**: a *moved* survivor that tenures here is
    ///    also pushed onto the promotion-barrier list, alongside `sweep`'s own
    ///    in-place-tenured survivors. `collect_compacting` doesn't need this — its
    ///    unconditional `rebuild_remembered()` re-derives every old→young edge
    ///    regardless of *which* tenuring site created it — but this function
    ///    deliberately skips that (point 5, next), so a moved-and-tenured survivor
    ///    omitted from the promotion list would create a genuinely new old→young edge
    ///    (the just-tenured arena copy, now old, still pointing at its own young
    ///    children) with no remembered-set entry recording it: a live use-after-free
    ///    the next minor cycle that doesn't independently re-reach those children.
    ///    Confirmed empirically via a 3-cycle reproducer (`tenure_age ≥ 2`, so a
    ///    parent can tenure a cycle after moving while its child stays young) — the
    ///    child was silently swept while a live old object still named it.
    /// 5. **Remembered set**: kept, never cleared or rebuilt (a minor cycle frees no old
    ///    object, so no entry can dangle — same as [`Self::collect_minor_mixed`]).
    ///    Unlike [`Self::collect_compacting`]'s full-scope `rebuild_remembered`, no
    ///    remapping pass is needed here either: every remembered parent's *field* was
    ///    already corrected by [`Self::evacuate_and_fixup_minor`]'s step (c) **before**
    ///    this function's sweep/integrate ran, and the remembered *set* itself holds
    ///    only parent addresses — always old, never moved — so no entry is ever stale
    ///    (an *omitted* entry, point 4's finding, is a different failure mode than a
    ///    *stale* one — this point's "no entry is ever stale" claim still holds; it
    ///    was point 4's completeness that needed the fix).
    ///    [`Self::record_promoted_old_to_young`] runs on **every** survivor tenured
    ///    this cycle — in place (via `sweep`'s own `promoted` list) or moved (via the
    ///    step-4 addition above) — after arena integration, so it can resolve a moved
    ///    child through `find_header` at its new address.
    ///
    /// # Safety
    /// Each `root_slots` address and each `regions` span must be readable (same contract
    /// as [`Self::classify_mobility_minor`]/[`Self::collect_mixed`]). **Round-2
    /// security-review addition**: every old→young reference store must have called
    /// [`Self::write_barrier`] — a strictly stronger obligation than
    /// [`Self::collect_minor`]/[`Self::collect_minor_region`]/
    /// [`Self::collect_minor_mixed`] place on their callers (spec §7). A **non-moving**
    /// minor cycle tolerates a missed barrier as long as the child is independently
    /// reachable (it is simply marked and kept live, in place, unmoved); a **moving**
    /// minor does not have that slack — a barrier-missed parent that is not itself
    /// independently reachable via `root_slots`/`regions`/a precise chain is invisible
    /// to both the `precise` and `self.remembered` populations
    /// [`Self::evacuate_and_fixup_minor`]'s fixup walks (see its own doc and
    /// `classify_mobility_minor_sets`'s residual-dependency note), so its field goes
    /// stale — dangling, once a later cycle frees the object it named — the moment that
    /// child relocates. Before wiring this behind automatic triggering (this spec's own
    /// optional follow-up PR-5), revisit the `AOT00-T8` `auto_minor` attestation gate's
    /// guidance against this strengthened requirement.
    ///
    /// # Errors
    ///
    /// [`GcError`] if the collector could not get its working memory. Nothing
    /// has been freed or changed, and collecting again later is safe.
    pub unsafe fn collect_minor_compacting(
        &mut self,
        root_slots: &[usize],
        regions: &[(*const u8, usize)],
    ) -> Result<GcCycleStats, GcError> {
        assert!(!self.mark_in_progress, "{}", INCREMENTAL_MIXING_MSG);
        let before = self.object_count();
        let prev_live = self.live_bytes;

        // Steps 1–3 (spec §4, point 3): classify (setting `pinned` — see this
        // function's doc for why that also serves as the liveness signal below),
        // evacuate movable young survivors into a fresh arena, and rewrite every
        // pointer that named a moved object.
        // The promotion list is reserved first, ahead of anything that rewrites.
        let young = self.object_count_by_generation().0;
        let error = GcError::PromotionList { phase: GcPhase::MinorCompaction, entries: young };
        let mut promoted = self.block_list(young, error)?;
        let (arena, forward) = self.evacuate_and_fixup_minor(root_slots, regions)?;

        // The moved young objects' total live bytes, read before the sweep so the
        // from-space walk below is undisturbed.
        let moved = forward.len();
        let mut moved_bytes = 0usize;
        for &new_payload in forward.values() {
            moved_bytes += (*((new_payload - HEADER_SIZE) as *mut FlatHeader)).size;
        }

        // Step 4.1: mark YOUNG survivors-in-place. `pinned` (set by
        // evacuate_and_fixup_minor's own classification pass) is the keep-in-place
        // predicate for young objects, exactly as `collect_compacting`'s own step 4.1
        // — restricted here to `generation == GEN_YOUNG`; old objects' mark bits are
        // left untouched (irrelevant, since `sweep(true)` never reads them).
        {
            let mut h = self.all;
            loop {
                if h.is_null() {
                    break;
                }
                if (*h).generation == GEN_YOUNG {
                    (*h).marked = (*h).pinned;
                }
                h = (*h).next;
            }
        }

        // Step 4.2: sweep the young generation only. Frees unmarked young blocks (dead
        // + moved originals), keeps + ages pinned young survivors, re-threads
        // `self.all` over them (old objects untouched throughout), clears young marks.
        let (swept, survived_in_place, live_in_place) = self.sweep(true, Some(&mut promoted));
        // A moved object's from-space original is swept too, but it did not *die* —
        // its contents live on in the arena. Report only the genuinely-dead
        // (unreachable) count, matching `collect_compacting`'s own convention.
        let freed = swept.saturating_sub(moved);

        // Step 4.3: integrate the arena copies — mirrors `collect_compacting`'s own
        // step 4.3, with one addition `collect_compacting` doesn't need: a MOVED
        // survivor that tenures here must also feed the promotion barrier below.
        // `collect_compacting` gets this for free from its own unconditional
        // `rebuild_remembered()` (which re-derives every old→young edge over the
        // whole integrated all-list); this function deliberately skips that (point 5
        // of its doc) and relies entirely on `promoted` instead, so a moved-and-
        // tenured survivor that ISN'T added to `promoted` would create a genuinely
        // new old→young edge (the just-tenured arena copy, now old, still pointing at
        // its own young children) with NO remembered-set entry recording it — a real
        // use-after-free the next time a minor cycle runs and doesn't reach those
        // children through any other path (security-review finding, empirically
        // confirmed via a 3-cycle reproducer with `tenure_age >= 2`: without this,
        // the tenured arena copy's still-young child is silently swept out from under
        // a live reference).
        for &new_payload in forward.values() {
            let nh = (new_payload - HEADER_SIZE) as *mut FlatHeader;
            if (*nh).generation == GEN_YOUNG {
                (*nh).age = (*nh).age.saturating_add(1);
                if (*nh).age >= self.tenure_age {
                    (*nh).generation = GEN_OLD;
                    push_reserved(&mut promoted, nh);
                }
            }
            (*nh).marked = false; // a fresh survivor carries no mark into the next cycle
            (*nh).next = self.all;
            self.all = nh;
        }

        // Retain the arena so the moved objects' storage outlives the collection --
        // unless nothing moved this cycle, in which case `arena.cap == 0` and it owns
        // no allocation at all (round-2 security-review addition: this collector's
        // whole purpose is to run far more often than `collect_compacting`, so
        // unconditionally growing `self.arenas` by one empty entry per cycle — the
        // common case for an all-pinned or nothing-movable minor cycle — is worth
        // skipping now, cheaply, ahead of the real per-cycle arena reclamation work
        // this still needs before auto-triggering, tracked separately).
        if arena.cap > 0 {
            push_reserved(&mut self.arenas, arena);
        }

        self.live_bytes = live_in_place + moved_bytes;
        self.adapt_threshold(prev_live);

        // The remembered set is intentionally *kept*, unlike `collect_compacting`'s
        // full-scope `rebuild_remembered` — see this function's doc, point 5: every
        // remembered parent's field was already corrected by
        // `evacuate_and_fixup_minor`'s step (c), and the set itself holds only old
        // (never-moved) parent addresses, so no entry is ever stale here.
        self.record_promoted_old_to_young(&promoted);

        let survived = survived_in_place + moved;
        let stats = GcCycleStats {
            freed,
            survived,
            pause_ns: 0,
            heap_size_before: before,
            heap_size_after: survived,
        };
        self.profile.record_cycle(&stats);
        self.collection_count += 1;
        // A minor cycle never scans/frees the old generation — see
        // `should_collect_minor`'s doc for why this is bounded (AOT00-T8).
        self.minor_streak = self.minor_streak.saturating_add(1);
        Ok(stats)
    }

    /// Return the header of the live block whose payload contains `addr`, or null.
    /// Linear scan of the all-blocks list (matching `twig_gc.c`'s V1; a sorted
    /// interval index is a later optimisation).
    ///
    /// **Security-review finding, fixed here:** the upper bound is **inclusive**
    /// (`addr <= end`, not `addr < end`) so a legitimate one-past-the-end pointer —
    /// `payload + size`, the value a Rust slice's `.as_ptr_range().end` or a C-style
    /// `arr + len` loop sentinel actually holds, never a pointer that is itself
    /// dereferenced — still resolves to the object it bounds. Before this fix such a
    /// pointer was invisible to every classification path that bottoms out here
    /// (`mark_word`, `push_candidates`, `classify_precise_word`, and therefore every
    /// `collect_*` variant), so an object reachable *only* via a one-past-the-end
    /// pointer could be freed (conservative paths) or relocated without its sole
    /// reference being rewritten (precise paths via `classify_precise_word`, which
    /// routes any non-exact-base hit — including this one — to `pin_out`) while
    /// still live, a use-after-free. This is a safe widening, not a new ambiguity:
    /// every block is preceded by its own `HEADER_SIZE`-byte header, so block `B`'s
    /// `payload` start is always `>= HEADER_SIZE` past block `A`'s `payload + size`
    /// end — `A`'s inclusive upper bound can never collide with `B`'s inclusive
    /// lower bound.
    fn find_header(&self, addr: usize) -> *mut FlatHeader {
        if addr == 0 {
            return ptr::null_mut();
        }
        let mut h = self.all;
        // SAFETY: list walk over blocks we own / null.
        unsafe {
            loop {
                if h.is_null() {
                    break;
                }
                let payload = h.add(1) as usize;
                let end = payload + (*h).size;
                if addr >= payload && addr <= end {
                    return h;
                }
                h = (*h).next;
            }
        }
        ptr::null_mut()
    }

    /// Free unmarked blocks and age/tenure survivors; returns
    /// `(freed, survived, live_bytes)`. If `promoted` is given, the headers of
    /// objects tenured to [`GEN_OLD`] *this* sweep are appended to it (for the caller
    /// to check for old→young pointers and add to the remembered set — the promotion
    /// barrier); it must already have room for every young block.
    ///
    /// When `young_only` (a **minor** cycle), **old** objects are left entirely
    /// alone — never freed, mark bit untouched — because a minor GC does not scan
    /// or reclaim the old generation; only **young** blocks are freed (if
    /// unmarked) or aged (if marked). A full cycle (`!young_only`) considers every
    /// block. A young survivor's age is bumped and it is tenured once it reaches
    /// [`Self::tenure_age`].
    fn sweep(
        &mut self,
        young_only: bool,
        mut promoted: Option<&mut Vec<*mut FlatHeader>>,
    ) -> (usize, usize, usize) {
        let mut freed = 0usize;
        let mut survived = 0usize;
        let mut live = 0usize;
        // `cursor` points at the link that currently references the block under
        // inspection (`&mut self.all` first, then `&mut (*prev).next`), so we can
        // unlink in place without a previous-node special case.
        let mut cursor: *mut *mut FlatHeader = &mut self.all;
        // SAFETY: every dereferenced pointer is a live block we own; `dealloc`
        // uses the exact `Layout` `alloc_zeroed` was given (same size + align).
        unsafe {
            loop {
                let h = *cursor;
                if h.is_null() {
                    break;
                }
                // Minor cycle: an old object is untouched — still live, mark bit
                // (which a minor cycle never sets) left as-is. Advance past it.
                if young_only && (*h).generation == GEN_OLD {
                    survived += 1;
                    live += (*h).size;
                    cursor = &mut (*h).next;
                    continue;
                }
                // Capture the successor *before* `sweep_free_or_keep`, whose `Freed` arm
                // deallocates `h` — reading `(*h).next` after that is a use-after-free.
                let next = (*h).next;
                match Self::sweep_free_or_keep(h, self.tenure_age) {
                    SweepVisit::Kept { size, promoted: tenured } => {
                        survived += 1;
                        live += size;
                        if let (true, Some(list)) = (tenured, promoted.as_deref_mut()) {
                            push_reserved(list, h);
                        }
                        cursor = &mut (*h).next;
                    }
                    SweepVisit::Freed { .. } => {
                        // Unlink the dead block; the successor moves under the same cursor.
                        *cursor = next;
                        freed += 1;
                    }
                }
            }
        }
        (freed, survived, live)
    }

    /// Decide the fate of one block during a **full** sweep and enact it: a **marked** (live)
    /// block has its mark cleared, is aged, and tenured to [`GEN_OLD`] once its
    /// [`FlatHeader::age`] reaches [`Self::tenure_age`] (reporting that, for the
    /// promotion barrier); an **unmarked** (dead) block is **freed** here — unless it is
    /// [`FlatHeader::arena_backed`] (a slice of an arena, freed en masse when the arena drops,
    /// never individually — that would be UB). Returns [`SweepVisit::Kept`] (with the live
    /// payload bytes) or [`SweepVisit::Freed`]; the caller advances/unlinks the cursor. Shared
    /// verbatim by the monolithic [`Self::sweep`] and the stepped
    /// [`Self::incremental_sweep_step`] so their free/age logic can never drift apart.
    ///
    /// # Safety
    /// `h` is a live block owned by this heap; on `Freed` it is deallocated, so the caller must
    /// not touch `h` afterward (it reads `(*h).next` *before* calling to relink).
    unsafe fn sweep_free_or_keep(h: *mut FlatHeader, tenure_age: u8) -> SweepVisit {
        if (*h).marked {
            (*h).marked = false;
            let mut promoted = false;
            // Tenure the survivor, but only once it has *aged* enough. A young object that
            // lives through a collection has its `age` bumped (saturating); when `age` reaches
            // `tenure_age` it is promoted to the old generation so a future minor GC can skip
            // it. With the default threshold of 1 this is immediate tenuring (age 0 → 1 ≥ 1).
            // Already-old objects never age. Keeping soon-to-die objects young a little longer
            // means a cheap minor GC reclaims them instead of a full GC.
            if (*h).generation == GEN_YOUNG {
                (*h).age = (*h).age.saturating_add(1);
                if (*h).age >= tenure_age {
                    (*h).generation = GEN_OLD;
                    // Report newly-promoted objects so the caller can add any that hold an
                    // old→young pointer to the remembered set (the promotion barrier). A store
                    // made into this object *while it was young* fired no write barrier, so
                    // under aging that edge would otherwise be invisible to the next minor GC.
                    promoted = true;
                }
            }
            SweepVisit::Kept { size: (*h).size, promoted }
        } else {
            let size = (*h).size;
            // Provenance: an **arena-backed** block is a slice of a big arena allocation — it
            // must NOT be `dealloc`'d individually (UB); its storage is reclaimed when the
            // whole arena drops. Only a normal per-object `alloc`'d block is freed here.
            if !(*h).arena_backed {
                let layout = Layout::from_size_align_unchecked(HEADER_SIZE + (*h).size, ALIGN);
                dealloc(h as *mut u8, layout);
            }
            SweepVisit::Freed { size }
        }
    }

    /// Return `true` iff the object `h` holds a pointer to a live **young** block —
    /// i.e. it is an old→young source the remembered set must record. Traces `h`'s
    /// payload with the *same* discipline the collector's mark uses (a registered
    /// [`FlatHeader::kind`]'s reference-field offsets precisely; otherwise every
    /// aligned word conservatively; both the raw word and its low-3-tag-stripped
    /// form), so an edge is recorded exactly when a minor GC's scan would follow it.
    ///
    /// # Safety
    /// `h` must be a live block owned by this heap.
    unsafe fn points_to_live_young(&self, h: *mut FlatHeader) -> bool {
        let has_young = |word: usize| -> bool {
            for cand in [word, word & !0b111usize] {
                let child = self.find_header(cand);
                if !child.is_null() && (*child).generation == GEN_YOUNG {
                    return true;
                }
            }
            false
        };
        // Precise path: check each reference slot (fixed field or array-tail element). The
        // closure keeps scanning after a hit (the remembered-set rebuild is cold), which is
        // result-identical to the old early `return true`.
        let mut found = false;
        let precise = self.for_each_ref_slot(h, |slot| {
            if !found && has_young(ptr::read_unaligned(slot)) {
                found = true;
            }
        });
        if precise {
            return found;
        }
        // Conservative fallback (kind 0 / unregistered): scan every aligned word.
        let base = h.add(1) as *const u8;
        let size = (*h).size;
        let mut off = 0usize;
        while size >= 8 && off <= size - 8 {
            let w = ptr::read_unaligned(base.add(off) as *const usize);
            if has_young(w) {
                return true;
            }
            off += 8;
        }
        false
    }

    /// **Rebuild** the remembered set after a *full* collect: it must list exactly
    /// the surviving **old** objects that point into the **young** generation. A
    /// full collect can free old objects (dangling entries) and — under aging —
    /// leave young objects alive (real old→young edges), so neither the pre-collect
    /// entries nor a blanket clear is correct. Recompute from scratch by scanning
    /// the (small, post-sweep) live set. When nothing young survives (e.g. the
    /// default immediate-tenuring threshold), this yields the empty set, exactly as
    /// the previous `clear()` did.
    fn rebuild_remembered(&mut self) {
        self.remembered.clear();
        let mut h = self.all;
        // SAFETY: list walk over live blocks we own; `points_to_live_young` only
        // reads payloads of live blocks.
        unsafe {
            loop {
                if h.is_null() {
                    break;
                }
                if (*h).generation == GEN_OLD && self.points_to_live_young(h) {
                    self.insert_reserved(h);
                }
                h = (*h).next;
            }
        }
        // Every old→young edge has just been rederived from the heap itself.
        self.remembered_overflowed = false;
    }

    /// Insert into room reserved earlier in this collection (see the module notes).
    fn insert_reserved(&mut self, h: *mut FlatHeader) {
        debug_assert!(
            self.remembered.len() < self.remembered.capacity(),
            "remembered-set insert without a prior reservation"
        );
        self.remembered.insert(h as usize + HEADER_SIZE);
    }

    /// The **promotion barrier** for a *minor* collect: after a minor sweep, add any
    /// just-`promoted` object that now points into the young generation to the
    /// remembered set. A minor keeps the existing remembered entries (it never frees
    /// old objects, so they cannot dangle); this covers the new old→young edges that
    /// aging creates when a parent tenures a cycle before its still-young child.
    fn record_promoted_old_to_young(&mut self, promoted: &[*mut FlatHeader]) {
        // SAFETY: every `h` is either a `sweep` survivor (an in-place tenured object)
        // or an arena copy `collect_minor_compacting`'s own step 4.3 tenured after
        // already threading it onto `self.all` — both producers hand off only live
        // pointers, and this runs after every tenuring site for the cycle, so each
        // object's `generation` is final.
        unsafe {
            for &h in promoted {
                if self.points_to_live_young(h) {
                    self.insert_reserved(h);
                }
            }
        }
    }
}

impl Drop for FlatHeap {
    /// Free every block still on the list — no leak when the heap itself is
    /// dropped (e.g. a test's `FlatHeap` going out of scope). **Arena-backed** blocks
    /// are skipped here: they are slices of the arenas in `self.arenas`, which are freed
    /// as those `Arena`s drop *after* this `Drop::drop` returns (Rust drops the fields
    /// after the explicit impl). So each block's storage is released exactly once — a
    /// malloc'd block here, an arena block via its `Arena`.
    fn drop(&mut self) {
        let mut h = self.all;
        // SAFETY: list walk freeing malloc'd blocks we own with their exact layouts;
        // arena-backed blocks are not `dealloc`'d (their arena frees them).
        unsafe {
            while !h.is_null() {
                let next = (*h).next;
                if !(*h).arena_backed {
                    let layout = Layout::from_size_align_unchecked(HEADER_SIZE + (*h).size, ALIGN);
                    dealloc(h as *mut u8, layout);
                }
                h = next;
            }
        }
        self.all = ptr::null_mut();
        // `self.arenas` drops next (after this method), freeing the arena-backed blocks.
    }
}

// ─── Stack maps: the format + lookup half of precise roots ──────────────────────
//
// A stack map answers one question (AOT00-T1-precise-gc.md §4): *at this program
// counter, where are the live references?* The compiler backend emits one
// [`StackMapRecord`] per safepoint (every `safepoint` op and, crucially, every
// call site — a callee may allocate and thus collect, so the caller's live refs
// must be described there). At collection time the native stack walker
// (`gc-core-capi`) matches the current return address to a record, computes the
// exact slot addresses with [`frame_root_slots`], and hands them to
// [`FlatHeap::collect_precise`].
//
// This is the platform-independent *data structure + lookup*; the walk that reads
// a live machine stack is the platform-specific half in `gc-core-capi`, kept out
// of here for the same reason the C-stack scan is (it needs `asm!` + the frame
// layout), so this half stays pure and unit-testable.

/// One safepoint's live-reference description (AOT00-T1-precise-gc.md §4.1).
///
/// Records are keyed within a function by `pc_offset` (the return-address /
/// safepoint offset from the function's start) so the walker can binary-search by
/// return address. The reference locations are `slots` — **byte offsets from the
/// frame pointer** — plus `callee_saved_mask`, a bitmask of callee-saved registers
/// that hold references at this PC (spilled and scanned by the walker). `frame_size`
/// lets the walker step to the caller's frame.
///
/// `frame_size` and `callee_saved_mask` are consumed by the stack *walker*
/// (`gc-core-capi`, a later PR) — the frame-stepping and register-spill halves;
/// [`frame_root_slots`] and [`FlatHeap::collect_precise`] here use only `slots`.
/// They are carried now because they are part of the record the backends emit and
/// the walker reads, so the format is fixed once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StackMapRecord {
    /// Offset of this safepoint / return address from the function's first byte.
    pub pc_offset: u32,
    /// Frame size in bytes — how far up to the caller's frame (walker use).
    pub frame_size: u32,
    /// Live reference slots at this PC, as **byte offsets from the frame pointer**
    /// (may be negative for slots below FP).
    pub slots: Vec<i32>,
    /// Bitmask of callee-saved registers holding references here (walker use).
    pub callee_saved_mask: u16,
}

impl StackMapRecord {
    /// A record naming `slots` (FP-relative byte offsets) at `pc_offset`, with no
    /// callee-saved reference registers and an unspecified frame size. The common
    /// shape a first-cut backend emits (all live refs spilled to the stack frame).
    pub fn new(pc_offset: u32, slots: Vec<i32>) -> Self {
        Self {
            pc_offset,
            frame_size: 0,
            slots,
            callee_saved_mask: 0,
        }
    }
}

/// A function's stack maps: its per-safepoint [`StackMapRecord`]s, sorted by
/// `pc_offset` so a return address resolves in O(log n) (§4.2).
///
/// The backend builds one table per compiled function; the walker looks up the
/// record for the current PC by binary search. Construction sorts, so records may
/// be supplied in any order.
#[derive(Debug, Clone, Default)]
pub struct StackMapTable {
    records: Vec<StackMapRecord>,
}

impl StackMapTable {
    /// Build a table from `records`, sorting them by `pc_offset` so [`lookup`] can
    /// binary-search. Any input order is accepted.
    ///
    /// Each `pc_offset` should be **unique** within a function — a backend emits at
    /// most one record per safepoint / return address. Duplicate `pc_offset`s are
    /// not rejected (this is trusted compiler output, like a `kind` field map), but
    /// [`lookup`] would then return an arbitrary one of the collisions; keep them
    /// distinct.
    ///
    /// [`lookup`]: Self::lookup
    pub fn from_records(mut records: Vec<StackMapRecord>) -> Self {
        records.sort_by_key(|r| r.pc_offset);
        Self { records }
    }

    /// The record whose `pc_offset` **exactly** equals `pc_offset`, or `None`.
    ///
    /// A backend emits a record at precisely each safepoint / call-return address,
    /// and the walker looks up the exact return address it unwound, so the match is
    /// exact — not a range/`<=` search. A PC with no record is an unmapped frame:
    /// the caller falls back to a conservative scan of that frame (§4.2), so a miss
    /// is safe, never a crash.
    pub fn lookup(&self, pc_offset: u32) -> Option<&StackMapRecord> {
        self.records
            .binary_search_by_key(&pc_offset, |r| r.pc_offset)
            .ok()
            .map(|i| &self.records[i])
    }

    /// Number of safepoint records in this table.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether this table has no records.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The records, in `pc_offset` order (for inspection / re-emission).
    pub fn records(&self) -> &[StackMapRecord] {
        &self.records
    }
}

/// Turn a walked frame into the exact root-slot addresses its stack map names,
/// appending them to `out` for [`FlatHeap::collect_precise`].
///
/// `frame_base` is the frame pointer of a live frame the walker has unwound to;
/// `rec` is the [`StackMapRecord`] matched to that frame's return address. Each
/// named slot's address is `frame_base + slot_offset` (the offset is signed:
/// negative slots live below FP). This is the pure arithmetic bridge between the
/// stack-map format and the precise-mark core — the walker calls it per mapped
/// frame, accumulating one flat list of addresses, then makes a single
/// `collect_precise` call.
///
/// It computes addresses only; it does **not** dereference them. Whether a given
/// `frame_base + offset` is actually readable is the walker's responsibility (it
/// derived `frame_base` from a real frame), enforced at the `collect_precise`
/// safety boundary.
pub fn frame_root_slots(
    frame_base: usize,
    rec: &StackMapRecord,
    out: &mut Vec<usize>,
) -> Result<(), GcError> {
    let entries = rec.slots.len();
    out.try_reserve(entries)
        .map_err(|_| GcError::Roots { phase: GcPhase::RootGathering, entries })?;
    for &off in &rec.slots {
        // Signed-offset add via wrapping in the isize domain: a slot below FP has a
        // negative offset. Matches how a walker computes `[fp + off]`.
        let addr = (frame_base as isize).wrapping_add(off as isize) as usize;
        out.push(addr);
    }
    Ok(())
}

#[cfg(test)]
#[path = "flat_heap_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "flat_heap_oom_tests.rs"]
mod oom_tests;
