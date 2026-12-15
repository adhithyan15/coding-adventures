use super::*;
use crate::{__gc_alloc, __gc_collection_count, __gc_live_bytes, __gc_reset};
use gc_core::FlatHeap;

/// End-to-end: an object whose pointer is held in a **live stack local**
/// survives an argument-less `__gc_collect` (the stack scan finds it), while
/// an object with no live reference is reclaimed.
///
/// `#[inline(never)]` on the helper guarantees `kept` really is a distinct
/// stack slot in a frame above `__gc_collect`, not something the optimiser
/// folded away.
#[test]
fn stack_scan_keeps_live_local_frees_dead() {
    // Serialise against every other HEAP-touching test (see crate::TEST_LOCK),
    // then reset so this case is order-independent within the binary.
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_stack_scan_case();
    __gc_reset();
}

/// `__gc_safepoint` is **throttled**: below the collection threshold it does
/// nothing; at/over the threshold it runs a stack-scan collect and re-tunes.
/// Also exercises `__gc_alloc`'s auto-collect under the same threshold.
#[test]
fn safepoint_throttles_then_collects_at_threshold() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_safepoint_case();
    __gc_reset();
}

#[inline(never)]
fn run_safepoint_case() {
    use gc_core::flat_heap::INITIAL_THRESHOLD;

    // Under the threshold (a single tiny object): the safepoint is a no-op.
    let small = __gc_alloc(16);
    assert!(small != 0);
    assert_eq!(unsafe { __gc_safepoint() }, 0, "no collect below threshold");
    assert_eq!(__gc_collection_count(), 0, "throttled: no cycle ran");
    core::hint::black_box(small);

    // Push the live set to the 1 MiB threshold with one big block, held live on
    // the stack. Now the safepoint is due and must collect.
    let big = __gc_alloc(INITIAL_THRESHOLD as i64);
    assert!(big != 0);
    assert!(__gc_live_bytes() as usize >= INITIAL_THRESHOLD);
    unsafe { *(big as *mut i64) = 0xB16 };

    let _ = unsafe { __gc_safepoint() }; // over threshold → collects
    assert_eq!(__gc_collection_count(), 1, "safepoint collected at threshold");
    // `big` is stack-rooted, so it survives the conservative scan.
    assert_eq!(unsafe { *(big as *const i64) }, 0xB16, "live big block survives");
    core::hint::black_box(big);
}

/// A large batch of unreferenced objects, deliberately never bound to any
/// *lasting* Rust variable, so no single one's address survives as a local
/// across the collect call. Trying to check one **specific** dead object's fate
/// via `__gc_kind_of` after collection is a genuine Catch-22 for a
/// conservative-stack-scan entry point: keeping that address alive as a Rust
/// local long enough to read it back *after* the collect call is exactly what
/// a conservative scan correctly treats as a root, so "prove object X
/// specifically was reclaimed" is unverifiable by definition here — not a test
/// bug, an inherent property of what conservative scanning promises (retain
/// when unsure, never silently drop a possible root).
///
/// A **batch**, instead of one tracked object, sidesteps this: an unoptimized
/// debug build's stray stack/register garbage can only accidentally retain a
/// small, *bounded* number of stale addresses (this file's own `spill_and_sp`
/// bounds a maximal register spill at `SPILL_SLOTS` = 18 words), so among
/// `DEAD_BATCH` independent, never-named allocations, the overwhelming
/// majority are certain to have no stale reference anywhere on the stack —
/// converting a coin-flip `freed >= 1` into a deterministic, generous
/// `freed >= DEAD_BATCH - STRAY_TOLERANCE`.
const DEAD_BATCH: i64 = 64;
const STRAY_TOLERANCE: i64 = 8;

#[inline(never)]
fn run_stack_scan_case() {
    // A live pointer on the stack: `kept` holds a real heap address.
    let kept = __gc_alloc(16);
    assert!(kept != 0);
    for _ in 0..DEAD_BATCH {
        let d = __gc_alloc(16);
        assert!(d != 0);
    }
    assert_eq!(__gc_live_bytes(), 16 + DEAD_BATCH * 16);

    // Write through `kept` so the compiler cannot discard the local.
    unsafe { *(kept as *mut i64) = 0x5eed };

    let freed = unsafe { __gc_collect() };

    assert!(
        freed >= DEAD_BATCH - STRAY_TOLERANCE,
        "most of the {DEAD_BATCH} unreferenced objects must be reclaimed \
         (freed = {freed}); see this file's DEAD_BATCH doc for why a batch, \
         not a single tracked object, makes this deterministic"
    );
    assert_eq!(
        unsafe { *(kept as *const i64) },
        0x5eed,
        "the stack-rooted object must survive and keep its value"
    );
    assert!(
        __gc_live_bytes() >= 16,
        "the live object's bytes remain accounted"
    );
    assert_eq!(__gc_collection_count(), 1);

    core::hint::black_box(kept);
}

/// End-to-end smoke test for the argument-less `__gc_collect_precise`: an object
/// held in a live stack local survives, a dead one is reclaimed, and the whole
/// asm-capture → frame-pointer-walk → `collect_mixed` path runs without crashing.
///
/// With no stack maps registered, every frame resolves conservatively, so this
/// exercises the same safety guarantee as `__gc_collect` (the live local, sitting
/// in a walked/tiled frame, is never dropped) while driving the precise plumbing.
#[test]
fn precise_collect_keeps_live_local_frees_dead() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_precise_collect_case();
    __gc_reset();
}

#[inline(never)]
fn run_precise_collect_case() {
    // See the `DEAD_BATCH` doc above `run_stack_scan_case` for why a batch of
    // never-named allocations, not a single tracked "dead" object, is what
    // makes this deterministic.
    let kept = __gc_alloc(16);
    assert!(kept != 0);
    for _ in 0..DEAD_BATCH {
        let d = __gc_alloc(16);
        assert!(d != 0);
    }
    assert_eq!(__gc_live_bytes(), 16 + DEAD_BATCH * 16);
    unsafe { *(kept as *mut i64) = 0x9a11 };

    let freed = unsafe { __gc_collect_precise() };

    assert!(
        freed >= DEAD_BATCH - STRAY_TOLERANCE,
        "most of the {DEAD_BATCH} unreferenced objects must be reclaimed (freed = {freed})"
    );
    assert_eq!(
        unsafe { *(kept as *const i64) },
        0x9a11,
        "the stack-rooted object must survive the precise collect"
    );
    assert!(__gc_live_bytes() >= 16);
    assert_eq!(__gc_collection_count(), 1);
    core::hint::black_box(kept);
}

/// End-to-end smoke test for the argument-less **moving** entry
/// `__gc_collect_compacting`: the same asm-capture → frame-pointer-walk path, now
/// driving `collect_compacting`. With no stack maps registered every frame is
/// conservative, so nothing is movable and this degrades to exactly
/// `__gc_collect_precise` — the live stack local (conservatively pinned) survives with
/// its value intact, and the dead object is reclaimed. Proves the C-ABI moving path runs
/// on a real thread stack without crashing and never corrupts a live object.
#[test]
fn compacting_collect_keeps_live_local_frees_dead() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_compacting_collect_case();
    __gc_reset();
}

#[inline(never)]
fn run_compacting_collect_case() {
    // See the `DEAD_BATCH` doc above `run_stack_scan_case` for why a batch of
    // never-named allocations, not a single tracked "dead" object, is what
    // makes this deterministic.
    let kept = __gc_alloc(16);
    assert!(kept != 0);
    for _ in 0..DEAD_BATCH {
        let d = __gc_alloc(16);
        assert!(d != 0);
    }
    assert_eq!(__gc_live_bytes(), 16 + DEAD_BATCH * 16);
    unsafe { *(kept as *mut i64) = 0x5eed };

    let freed = unsafe { __gc_collect_compacting() };

    assert!(
        freed >= DEAD_BATCH - STRAY_TOLERANCE,
        "most of the {DEAD_BATCH} unreferenced objects must be reclaimed (freed = {freed})"
    );
    assert_eq!(
        unsafe { *(kept as *const i64) },
        0x5eed,
        "the conservatively-pinned live local survives the compacting collect intact"
    );
    assert!(__gc_live_bytes() >= 16);
    assert_eq!(__gc_collection_count(), 1);
    core::hint::black_box(kept);
}

/// End-to-end smoke test for the argument-less **minor** entry
/// `__gc_collect_minor_precise` (AOT00-T8): the same asm-capture → frame-pointer-walk
/// path, now driving `collect_minor_mixed`. A stack-rooted young local survives — and,
/// the property that actually distinguishes this from `__gc_collect_precise`, a
/// genuinely unreachable **old**-generation object survives too, because a minor
/// cycle never scans or frees the old generation.
///
/// This deliberately does **not** assert on the *count* of young objects freed: a raw
/// conservative stack scan can retain an extra object if a stray, stale stack word
/// happens to look like its address (the same caveat `run_stack_scan_case` documents),
/// and that noise is orthogonal to what this test is proving. `__gc_kind_of` gives an
/// exact, non-conservative answer for the one property that matters here — the old
/// object's survival is unconditional (never touched, stray garbage or not), not a
/// "happened to be found live" — so it is safe to assert on exactly.
#[test]
fn minor_precise_collect_keeps_live_local_and_retains_old() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_minor_precise_collect_case();
    __gc_reset();
}

#[inline(never)]
fn run_minor_precise_collect_case() {
    // A kind with no ref fields, registered only so `__gc_kind_of` can distinguish
    // "still a live block" (returns the kind id) from "reclaimed" (returns 0) — a
    // kind-0 object is ambiguous between the two (opaque/unregistered is also `0`).
    let probe_kind = unsafe { crate::__gc_register_kind(core::ptr::null(), 0) } as u16;

    // Tenure an object to the old generation, then orphan it: no root keeps it
    // alive from here on, so only a cycle that skips the old generation entirely
    // (a minor cycle) can leave it standing.
    let old = crate::__gc_alloc_kind(16, probe_kind);
    assert!(old != 0);
    let _ = unsafe { __gc_collect() }; // stack-rooted at this call -> tenured
    assert_eq!(__gc_collection_count(), 1);

    let kept = __gc_alloc(16); // young, rooted through the collect below
    assert!(kept != 0);
    unsafe { *(kept as *mut i64) = 0x0ff1ce };

    // Security-review finding (this call is now gated on auto_minor -- see
    // __gc_collect_minor_precise's own doc): attest, since this test's synthetic
    // stack scan is the barrier-correctness verification in this case.
    crate::__gc_set_auto_minor(1);
    let _freed = unsafe { __gc_collect_minor_precise() };

    assert_eq!(
        unsafe { *(kept as *const i64) },
        0x0ff1ce,
        "the stack-rooted young object survives the minor collect"
    );
    assert_eq!(
        unsafe { crate::__gc_kind_of(old) },
        probe_kind as i64,
        "the unrooted OLD object survives — a minor cycle never scans/frees the old generation"
    );
    assert_eq!(__gc_collection_count(), 2, "minor collections count too");
    core::hint::black_box(kept);
}

/// `__gc_collect_minor_compacting` without `__gc_set_auto_minor` attestation is a
/// safe no-op — mirrors the exact property `__gc_collect_minor_precise` itself
/// enforces (security-review hardening). Collects nothing (freed == 0) and does
/// not bump the collection count, regardless of how much garbage is present.
#[test]
fn minor_compacting_collect_is_a_noop_without_attestation() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    assert!(!with_heap(|h| h.auto_minor()), "unattested by default after reset");
    let garbage = __gc_alloc(16);
    assert!(garbage != 0);
    let freed = unsafe { __gc_collect_minor_compacting() };
    assert_eq!(freed, 0, "unattested: no collection runs at all");
    assert_eq!(__gc_collection_count(), 0, "unattested: collection count untouched");
    __gc_reset();
}

/// End-to-end smoke test for the argument-less **moving-minor** entry
/// `__gc_collect_minor_compacting` (AOT00-T9 §5, PR-5): the same asm-capture →
/// frame-pointer-walk path `__gc_collect_minor_precise` uses, now driving
/// `collect_minor_compacting`. Mirrors `minor_precise_collect_keeps_live_local_
/// and_retains_old`'s exact shape — same two properties matter here: a
/// stack-rooted young local survives (its VALUE intact, whether or not it
/// physically relocated — this test doesn't assert on the address, only the
/// contents, since with no stack maps registered nothing is precisely reachable
/// and this degrades to exactly `__gc_collect_minor_precise`, matching that
/// function's own doc), and a genuinely unreachable OLD-generation object
/// survives too, because a minor cycle — moving or not — never scans or frees
/// the old generation.
#[test]
fn minor_compacting_collect_keeps_live_local_and_retains_old() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_minor_compacting_collect_case();
    __gc_reset();
}

#[inline(never)]
fn run_minor_compacting_collect_case() {
    // Same probe-kind trick as run_minor_precise_collect_case's own doc explains.
    let probe_kind = unsafe { crate::__gc_register_kind(core::ptr::null(), 0) } as u16;

    // Tenure an object to the old generation, then orphan it.
    let old = crate::__gc_alloc_kind(16, probe_kind);
    assert!(old != 0);
    let _ = unsafe { __gc_collect() }; // stack-rooted at this call -> tenured
    assert_eq!(__gc_collection_count(), 1);

    let kept = __gc_alloc(16); // young, rooted through the collect below
    assert!(kept != 0);
    unsafe { *(kept as *mut i64) = 0x0ff1ce };

    crate::__gc_set_auto_minor(1);
    let _freed = unsafe { __gc_collect_minor_compacting() };

    assert_eq!(
        unsafe { *(kept as *const i64) },
        0x0ff1ce,
        "the stack-rooted young object's contents survive the moving-minor collect \
         (with no stack maps registered nothing is movable, so it stays in place, but \
         this asserts on the value, not the address, so it holds either way)"
    );
    assert_eq!(
        unsafe { crate::__gc_kind_of(old) },
        probe_kind as i64,
        "the unrooted OLD object survives — a minor cycle, moving or not, never \
         scans/frees the old generation"
    );
    assert_eq!(__gc_collection_count(), 2, "minor-compacting collections count too");
    core::hint::black_box(kept);
}

/// End-to-end smoke test for the **incremental** C-ABI cycle
/// `__gc_collect_incremental_{start,step,finish}`: an object held in a live stack local
/// survives the interruptible collection; a dead one is reclaimed. Drives the real
/// three-call protocol (start → step-to-done → finish) on this thread's stack, with a
/// deliberately small budget so the mark takes several steps. With no stack maps
/// registered every frame is conservative, so the live local is pinned (kept) and the
/// unreferenced object is swept — exactly matching a stop-the-world collect, just in
/// bounded slices.
#[test]
fn incremental_collect_keeps_live_local_frees_dead() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_incremental_collect_case();
    __gc_reset();
}

#[inline(never)]
fn run_incremental_collect_case() {
    // See the `DEAD_BATCH` doc above `run_stack_scan_case` for why a batch of
    // never-named allocations, not a single tracked "dead" object, is what
    // makes this deterministic.
    let kept = __gc_alloc(16);
    assert!(kept != 0);
    for _ in 0..DEAD_BATCH {
        let d = __gc_alloc(16);
        assert!(d != 0);
    }
    assert_eq!(__gc_live_bytes(), 16 + DEAD_BATCH * 16);
    unsafe { *(kept as *mut i64) = 0x1ce5 };

    // start → step (budget 1, so several slices) to done → finish.
    unsafe { __gc_collect_incremental_start() };
    let mut steps = 0;
    while unsafe { __gc_collect_incremental_step(1) } == 0 {
        steps += 1;
        assert!(steps < 100_000, "incremental mark must converge");
    }
    let freed = unsafe { __gc_collect_incremental_finish() };

    assert!(
        freed >= DEAD_BATCH - STRAY_TOLERANCE,
        "most of the {DEAD_BATCH} unreferenced objects must be reclaimed (freed = {freed})"
    );
    assert_eq!(
        unsafe { *(kept as *const i64) },
        0x1ce5,
        "the conservatively-pinned live local survives the incremental collect intact"
    );
    assert!(__gc_live_bytes() >= 16);
    assert_eq!(__gc_collection_count(), 1);
    core::hint::black_box(kept);
}

/// **Security-review finding, regression:** `__gc_safepoint` firing mid-incremental-
/// cycle — the intended bounded-pause usage pattern (`start` → repeated `step` at
/// safepoints → `finish`) can trigger this through entirely normal, sanctioned use
/// — must be a safe no-op, not a panic (or, before `should_collect` gained its own
/// `mark_in_progress` check, silent release-mode heap corruption via the
/// stop-the-world collectors' `debug_assert!`-only guard). Live bytes are pushed
/// over the paced-collection threshold *before* starting the incremental cycle, so
/// the live-byte half of `should_collect` alone would say yes — proving the defer
/// is really `mark_in_progress`-driven, not incidental.
#[test]
fn safepoint_is_a_no_op_during_an_incremental_cycle() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    run_safepoint_during_incremental_case();
    __gc_reset();
}

#[inline(never)]
fn run_safepoint_during_incremental_case() {
    use gc_core::flat_heap::INITIAL_THRESHOLD;

    let big = __gc_alloc(INITIAL_THRESHOLD as i64);
    assert!(big != 0);
    unsafe { *(big as *mut i64) = 0xFEED };
    assert!(__gc_live_bytes() as usize >= INITIAL_THRESHOLD);

    unsafe { __gc_collect_incremental_start() };

    // A safepoint firing mid-cycle must be a safe no-op: no panic, no collection.
    assert_eq!(unsafe { __gc_safepoint() }, 0, "safepoint must defer during an incremental mark");
    assert_eq!(__gc_collection_count(), 0, "no stop-the-world cycle ran mid-incremental-mark");
    assert_eq!(
        unsafe { *(big as *const i64) },
        0xFEED,
        "the object survives untouched -- no sweep happened"
    );

    // Drive the cycle to completion normally -- the deferred safepoint didn't
    // disturb it -- then confirm paced collection isn't permanently disabled.
    let mut steps = 0;
    while unsafe { __gc_collect_incremental_step(1) } == 0 {
        steps += 1;
        assert!(steps < 100_000, "incremental mark must converge");
    }
    let _ = unsafe { __gc_collect_incremental_finish() };
    assert_eq!(__gc_collection_count(), 1, "the incremental cycle itself completed and counted");

    let _ = unsafe { __gc_safepoint() }; // must not panic now that the flag is clear
    assert_eq!(
        unsafe { *(big as *const i64) },
        0xFEED,
        "the object -- still stack-rooted -- survives whether or not this safepoint collected again"
    );
    core::hint::black_box(big);
}

/// The incremental C-ABI protocol is safe even if no phase is in progress: `step` reports
/// "done" and `finish` reclaims nothing (the no-op cycle an untrustworthy-stack `start`
/// produces). Nothing is swept, so no live object could be lost.
#[test]
fn incremental_step_finish_are_safe_with_no_phase() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    let kept = __gc_alloc(16);
    assert!(kept != 0);
    // No `start` was called → no phase in progress.
    assert_eq!(unsafe { __gc_collect_incremental_step(64) }, 1, "no phase ⇒ done");
    assert_eq!(unsafe { __gc_collect_incremental_finish() }, 0, "no phase ⇒ nothing freed");
    assert!(__gc_live_bytes() >= 16, "the object was NOT swept without a real cycle");
    core::hint::black_box(kept);
    __gc_reset();
}

/// `spill_and_sp` returns a plausible stack pointer (non-zero, and below the
/// detected stack base on these down-growing targets) and does not crash.
#[test]
fn spill_and_sp_reports_a_sane_stack_pointer() {
    let mut buf = [0usize; SPILL_SLOTS];
    let sp = unsafe { spill_and_sp(buf.as_mut_ptr()) };
    assert!(sp != 0);
    let base = unsafe { stack_base() };
    if base != 0 {
        assert!(sp < base, "stack grows down: sp {sp:#x} < base {base:#x}");
        assert!(base - sp < MAX_STACK_SCAN, "current frame is near the base");
    }
    core::hint::black_box(&buf);
}

// ── Global roots (#18765) ─────────────────────────────────────────────────

/// Number of objects each global-root case parks in its global block.
const GLOBAL_BATCH: usize = 64;

/// Allocate [`GLOBAL_BATCH`] movable 16-byte objects whose **only** lasting
/// reference is a slot of `globals` (a block outside the stack, like a data
/// section). Each object's first word is its marker `i + 1`. Returns the
/// original addresses in a Rust-heap `Vec`, which no collection scans, so the
/// record itself roots nothing. `#[inline(never)]` keeps the loop's locals in a
/// frame that is gone by the time the caller collects.
#[inline(never)]
fn park_in_globals(globals: &mut [i64], kind: u16) -> Vec<i64> {
    let mut originals = Vec::with_capacity(globals.len());
    for (i, slot) in globals.iter_mut().enumerate() {
        let p = crate::__gc_alloc_kind(16, kind);
        assert!(p != 0);
        unsafe { *(p as *mut i64) = i as i64 + 1 };
        *slot = p;
        originals.push(p);
    }
    originals
}

/// A kind with no reference fields: precisely traced, so movable.
fn movable_leaf_kind() -> u16 {
    unsafe { crate::__gc_register_kind(core::ptr::null(), 0) as u16 }
}

/// **#18765.** A word slot registered with `__gc_register_global_roots` is a root
/// of every collector — and a *precise* one: a compacting collection moves the
/// objects it names and writes their new addresses back into the global block.
///
/// As in `run_stack_scan_case`, a batch makes this deterministic against stray
/// stack words (which can pin, or keep alive, a bounded handful of objects):
///
/// | collector                | registered                         | not registered (control)        |
/// |--------------------------|------------------------------------|---------------------------------|
/// | `__gc_collect` (conservative) | every object kept, marker intact | most freed                      |
/// | `__gc_collect_precise`   | every object kept, marker intact   | most freed                      |
/// | `__gc_collect_compacting`| every object kept; most **moved**, the global rewritten | — |
#[test]
fn registered_global_slots_are_roots_of_every_collector() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    type Collect = unsafe extern "C" fn() -> i64;
    let collectors: [(&str, Collect); 2] =
        [("conservative", __gc_collect), ("precise", __gc_collect_precise)];
    for (name, collect) in collectors {
        // Control: the same objects with no registration are garbage.
        __gc_reset();
        crate::global_roots::reset();
        let kind = movable_leaf_kind();
        let mut globals = vec![0i64; GLOBAL_BATCH];
        park_in_globals(&mut globals, kind);
        let freed = unsafe { collect() };
        assert!(
            freed >= (GLOBAL_BATCH - STRAY_TOLERANCE as usize) as i64,
            "{name}: unregistered, the parked objects are garbage (freed = {freed})"
        );

        // Registered: every one survives with its marker.
        __gc_reset();
        let kind = movable_leaf_kind();
        let mut globals = vec![0i64; GLOBAL_BATCH];
        let _reset = crate::global_roots::ResetOnDrop; // after `globals`: drops first
        let n = GLOBAL_BATCH as i64;
        assert_eq!(unsafe { crate::__gc_register_global_roots(globals.as_mut_ptr(), n) }, n);
        assert_eq!(crate::__gc_global_root_count(), n);
        park_in_globals(&mut globals, kind);
        // Exact signals only: a freed block's payload bytes are often left intact,
        // so reading the marker alone would not prove survival. `freed` counts the
        // parked objects reclaimed (they are the whole heap), and `__gc_kind_of`
        // looks each address up in the heap's own block table.
        let freed = unsafe { collect() };
        assert_eq!(freed, 0, "{name}: a registered global keeps its object alive");
        for (i, &p) in globals.iter().enumerate() {
            assert_eq!(unsafe { crate::__gc_kind_of(p) }, kind as i64, "{name}: global {i}");
            assert_eq!(unsafe { *(p as *const i64) }, i as i64 + 1, "{name}: global {i}");
        }
        crate::__gc_global_roots_reset();
    }

    // Compacting: survivors move and the global block is rewritten in place.
    __gc_reset();
    let kind = movable_leaf_kind();
    let mut globals = vec![0i64; GLOBAL_BATCH];
    let _reset = crate::global_roots::ResetOnDrop;
    let n = GLOBAL_BATCH as i64;
    assert_eq!(unsafe { crate::__gc_register_global_roots(globals.as_mut_ptr(), n) }, n);
    let originals = park_in_globals(&mut globals, kind);
    assert_eq!(unsafe { __gc_collect_compacting() }, 0, "compacting: nothing parked is freed");
    let mut moved = 0usize;
    for (i, &p) in globals.iter().enumerate() {
        assert_eq!(unsafe { crate::__gc_kind_of(p) }, kind as i64, "compacting: global {i}");
        assert_eq!(unsafe { *(p as *const i64) }, i as i64 + 1, "compacting: global {i}");
        if p != originals[i] {
            moved += 1;
        }
    }
    assert!(
        moved >= GLOBAL_BATCH - STRAY_TOLERANCE as usize,
        "a global slot is a precise root, so its object moves and the slot is \
         rewritten (moved {moved} of {GLOBAL_BATCH})"
    );
    crate::__gc_global_roots_reset();
    __gc_reset();
}

/// The two root-taking public entries root the registered globals too (as
/// `gc_core.h` says every collection does): with a block registered, objects parked
/// only there survive `__gc_collect_roots` (no roots passed) and `__gc_collect_region`
/// (a null region); with the block unregistered, the same calls free them.
#[test]
fn collect_roots_and_collect_region_root_the_globals() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    type Collect = fn() -> i64;
    let entries: [(&str, Collect); 2] = [
        ("collect_roots", || unsafe { crate::__gc_collect_roots(core::ptr::null(), 0) }),
        ("collect_region", || unsafe { crate::__gc_collect_region(core::ptr::null(), 0) }),
    ];
    for (name, collect) in entries {
        for registered in [false, true] {
            __gc_reset();
            let kind = movable_leaf_kind();
            let mut globals = vec![0i64; GLOBAL_BATCH];
            let _reset = crate::global_roots::ResetOnDrop;
            if registered {
                let n = GLOBAL_BATCH as i64;
                let got = unsafe { crate::__gc_register_global_roots(globals.as_mut_ptr(), n) };
                assert_eq!(got, n);
            }
            park_in_globals(&mut globals, kind);
            // No stack scan here at all: nothing but the globals can root the batch.
            let freed = collect();
            let want = if registered { 0 } else { GLOBAL_BATCH as i64 };
            assert_eq!(freed, want, "{name} registered={registered}");
        }
    }
    __gc_reset();
}

/// Allocate [`GLOBAL_BATCH`] movable leaves as the elements of one traced parent
/// array, park the parent in `globals[0]`, and return the children's addresses in
/// a Rust-heap `Vec` (scanned by nothing).
#[inline(never)]
fn park_children_behind_a_parent(globals: &mut [i64], kind: u16) -> Vec<i64> {
    let parent_kind = unsafe { crate::__gc_register_ref_array_kind(core::ptr::null(), 0, 0) };
    let parent = crate::__gc_alloc_kind(8 * GLOBAL_BATCH as i64, parent_kind as u16);
    assert!(parent != 0);
    let mut children = Vec::with_capacity(GLOBAL_BATCH);
    for i in 0..GLOBAL_BATCH {
        let c = crate::__gc_alloc_kind(16, kind);
        unsafe { *((parent as *mut i64).add(i)) = c };
        children.push(c);
    }
    globals[0] = parent;
    children
}

/// Move every child out of the heap and into the global block: `globals[i + 1] = child`,
/// then clear the parent's slot (a heap store of 0 — nothing for the barrier to shade).
#[inline(never)]
fn move_children_into_globals(globals: &mut [i64], children: &[i64]) {
    let parent = globals[0];
    for (i, &c) in children.iter().enumerate() {
        globals[i + 1] = c;
        unsafe { *((parent as *mut i64).add(i)) = 0 };
    }
}

/// **Incremental cycles re-scan the roots at `finish`.** The start snapshot sees the
/// children only through their parent. During the phase the mutator moves every child
/// into a global (a root store: no barrier) and clears the parent. `finish` must
/// re-scan the roots — here the registered global slots — or it sweeps all of them
/// while the globals still name them. A batch, as elsewhere, so stray stack words
/// cannot make the test pass by accident: before the re-scan existed nearly all
/// `GLOBAL_BATCH` children were freed.
#[test]
fn incremental_finish_rescans_roots_stored_during_the_phase() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    let kind = movable_leaf_kind();
    let mut globals = vec![0i64; GLOBAL_BATCH + 1];
    let _reset = crate::global_roots::ResetOnDrop;
    let n = globals.len() as i64;
    assert_eq!(unsafe { crate::__gc_register_global_roots(globals.as_mut_ptr(), n) }, n);
    let children = park_children_behind_a_parent(&mut globals, kind);

    unsafe { __gc_collect_incremental_start() };
    move_children_into_globals(&mut globals, &children);
    while unsafe { __gc_collect_incremental_step(1_000) } == 0 {}
    let freed = unsafe { __gc_collect_incremental_finish() };

    assert_eq!(freed, 0, "every child is named by a global, so none may be swept");
    for (i, &c) in children.iter().enumerate() {
        assert_eq!(unsafe { crate::__gc_kind_of(c) }, kind as i64, "child {i} is still live");
    }
    __gc_reset();
}

/// Mid-phase "constructor": for each child, allocate a fresh 2-word pair cell whose
/// car is that child — written straight into the block, with no write barrier, as
/// `__dyn_pair_new` does — park the cell in `globals[i + 1]`, and clear the parent's
/// slot (so the child is reachable only through the new cell).
#[inline(never)]
fn wrap_children_in_fresh_pairs(globals: &mut [i64], children: &[i64], pair_kind: u16) {
    let parent = globals[0];
    for (i, &c) in children.iter().enumerate() {
        let cell = crate::__gc_alloc_kind(16, pair_kind);
        assert!(cell != 0);
        unsafe {
            *(cell as *mut i64) = c; // car = child, no barrier
            *((parent as *mut i64).add(i)) = 0;
        }
        globals[i + 1] = cell;
    }
}

/// **Constructors bypass the barrier; newborns are born grey** (review of #18789). Each
/// child is reachable at `start` only through a traced parent. Mid-phase, a fresh pair
/// cell is built around it (fields written without a barrier), the parent's slot is
/// cleared, and the cell is published to a registered global. While newborns were born
/// black the finish re-scan stopped at the cells and swept every child; now the cells
/// are scanned, so every child survives. A batch, so stray stack words cannot make it
/// pass by accident.
#[test]
fn incremental_cycle_traces_fields_of_cells_built_mid_phase() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    let kind = movable_leaf_kind();
    let offsets = [0i64, 8];
    let pair_kind = unsafe { crate::__gc_register_kind(offsets.as_ptr(), 2) } as u16;
    let mut globals = vec![0i64; GLOBAL_BATCH + 1];
    let _reset = crate::global_roots::ResetOnDrop;
    let n = globals.len() as i64;
    assert_eq!(unsafe { crate::__gc_register_global_roots(globals.as_mut_ptr(), n) }, n);
    let children = park_children_behind_a_parent(&mut globals, kind);

    unsafe { __gc_collect_incremental_start() };
    wrap_children_in_fresh_pairs(&mut globals, &children, pair_kind);
    while unsafe { __gc_collect_incremental_step(1_000) } == 0 {}
    let freed = unsafe { __gc_collect_incremental_finish() };

    assert_eq!(freed, 0, "every child is the car of a published cell");
    for (i, &c) in children.iter().enumerate() {
        assert_eq!(unsafe { crate::__gc_kind_of(c) }, kind as i64, "child {i} is still live");
    }
    __gc_reset();
}

/// `FlatHeap` is the type the scan collects over — a direct sanity check that
/// the module's import is the real collector, not a stray re-export.
#[test]
fn uses_real_flatheap() {
    let mut h = FlatHeap::new();
    let _ = h.alloc(8, 0);
    assert_eq!(h.object_count(), 1);
}
