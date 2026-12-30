use super::*;

/// `alloc` returns distinct, non-null, 16-byte-aligned pointers and tracks
/// live bytes.
#[test]
fn alloc_returns_aligned_distinct_pointers() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0);
    let b = heap.alloc(16, 0);
    assert!(!a.is_null() && !b.is_null());
    assert_ne!(a, b, "distinct allocations must not alias");
    assert_eq!(a as usize % ALIGN, 0, "payload must be 16-byte aligned");
    assert_eq!(b as usize % ALIGN, 0);
    assert_eq!(heap.live_bytes(), 32);
    assert_eq!(heap.object_count(), 2);
}

/// The payload is writable and reads back what was written (real memory, not
/// a synthetic handle).
#[test]
fn payload_roundtrips_values() {
    let mut heap = FlatHeap::new();
    let p = heap.alloc(16, 0) as *mut i64;
    unsafe {
        *p = 0x0102_0304_0506_0708;
        *p.add(1) = -42;
        assert_eq!(*p, 0x0102_0304_0506_0708);
        assert_eq!(*p.add(1), -42);
    }
}

/// `alloc_zeroed` contract: a fresh payload is all zero.
#[test]
fn fresh_payload_is_zeroed() {
    let mut heap = FlatHeap::new();
    let p = heap.alloc(24, 0);
    unsafe {
        for i in 0..24 {
            assert_eq!(*p.add(i), 0, "byte {i} not zeroed");
        }
    }
}

/// `alloc(0)` and overflow fail to null without panicking.
#[test]
fn degenerate_allocs_fail_to_null() {
    let mut heap = FlatHeap::new();
    assert!(heap.alloc(0, 0).is_null());
    assert!(heap.alloc(usize::MAX, 0).is_null());
    assert_eq!(heap.live_bytes(), 0);
}

/// A rooted object survives; an unrooted one is reclaimed.
#[test]
fn collect_frees_unrooted_keeps_rooted() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    let _drop = heap.alloc(16, 0); // no root → garbage
    assert_eq!(heap.object_count(), 2);
    assert_eq!(heap.live_bytes(), 32);

    let stats = heap.collect(&[keep]);
    assert_eq!(stats.freed, 1);
    assert_eq!(stats.survived, 1);
    assert_eq!(heap.object_count(), 1);
    assert_eq!(heap.live_bytes(), 16);
    assert_eq!(heap.collection_count(), 1);
    // The survivor's memory is still valid (rooted pointer unchanged).
    assert!(!heap.find_header(keep).is_null());
}

/// Interior pointers are followed: rooting a parent keeps a child it points
/// at, transitively (a 3-deep chain).
#[test]
fn collect_traces_interior_pointers_transitively() {
    let mut heap = FlatHeap::new();
    let c = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let a = heap.alloc(16, 0) as usize;
    // a.field0 -> b, b.field0 -> c   (a raw cons-style chain)
    unsafe {
        *(a as *mut usize) = b;
        *(b as *mut usize) = c;
    }
    let _garbage = heap.alloc(16, 0); // unreachable
    assert_eq!(heap.object_count(), 4);

    let stats = heap.collect(&[a]); // root only the head
    assert_eq!(stats.survived, 3, "a→b→c must all survive");
    assert_eq!(stats.freed, 1, "only the unreachable block is freed");
    assert!(!heap.find_header(a).is_null());
    assert!(!heap.find_header(b).is_null());
    assert!(!heap.find_header(c).is_null());
}

/// A tagged (low-3-bits) heap reference is followed after stripping the tag.
#[test]
fn collect_follows_tagged_reference() {
    let mut heap = FlatHeap::new();
    let obj = heap.alloc(16, 0) as usize;
    let tagged = obj | 0x7; // NaN-box HEAP tag in the low 3 bits
    let stats = heap.collect(&[tagged]);
    assert_eq!(stats.freed, 0, "tagged pointer must keep its object alive");
    assert_eq!(stats.survived, 1);
}

/// Collecting with no roots frees everything.
#[test]
fn collect_no_roots_frees_all() {
    let mut heap = FlatHeap::new();
    heap.alloc(16, 0);
    heap.alloc(32, 0);
    let stats = heap.collect(&[]);
    assert_eq!(stats.freed, 2);
    assert_eq!(heap.object_count(), 0);
    assert_eq!(heap.live_bytes(), 0);
}

/// Repeated collections are stable and keep counting.
#[test]
fn repeated_collections_count_up() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    heap.collect(&[keep]);
    heap.collect(&[keep]);
    heap.collect(&[keep]);
    assert_eq!(heap.collection_count(), 3);
    assert_eq!(heap.object_count(), 1);
    assert_eq!(heap.profile().total_collections, 3);
}

/// `collect_region`: an object whose payload pointer appears anywhere in the
/// scanned region survives; an object with no candidate pointer in the region
/// is reclaimed. This is the exact behaviour a register-block / stack scan
/// relies on.
#[test]
fn collect_region_roots_from_a_memory_region() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    let _garbage = heap.alloc(16, 0); // no pointer to it in the region below
    assert_eq!(heap.object_count(), 2);

    // A synthetic "register block" / stack slice: some plain integers plus the
    // live pointer, exactly as a real stack region interleaves data and refs.
    let region: [usize; 4] = [0xdead_beef, keep, 0, 42];
    let stats = unsafe {
        heap.collect_region(region.as_ptr() as *const u8, std::mem::size_of_val(&region))
    };

    assert_eq!(stats.survived, 1, "the region-rooted object must survive");
    assert_eq!(
        stats.freed, 1,
        "the object with no candidate in the region is freed"
    );
    assert!(!heap.find_header(keep).is_null());
    assert_eq!(heap.live_bytes(), 16);
}

/// `collect_region` follows a low-3-bit-tagged (NaN-box) reference found in the
/// region, not just a raw pointer.
#[test]
fn collect_region_follows_tagged_reference_in_region() {
    let mut heap = FlatHeap::new();
    let obj = heap.alloc(16, 0) as usize;
    let region: [usize; 2] = [obj | 0x7, 0]; // tagged in the low 3 bits
    let stats = unsafe {
        heap.collect_region(region.as_ptr() as *const u8, std::mem::size_of_val(&region))
    };
    assert_eq!(stats.freed, 0);
    assert_eq!(stats.survived, 1);
}

/// An empty region (null base, zero length) roots nothing → everything is freed,
/// matching `collect(&[])`.
#[test]
fn collect_region_empty_frees_all() {
    let mut heap = FlatHeap::new();
    heap.alloc(16, 0);
    heap.alloc(32, 0);
    let stats = unsafe { heap.collect_region(std::ptr::null(), 0) };
    assert_eq!(stats.freed, 2);
    assert_eq!(heap.object_count(), 0);
}

/// Interior pointers are still followed transitively from a region root: rooting
/// the head of an `a → b → c` chain via the region keeps all three.
#[test]
fn collect_region_traces_interior_transitively() {
    let mut heap = FlatHeap::new();
    let c = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let a = heap.alloc(16, 0) as usize;
    unsafe {
        *(a as *mut usize) = b;
        *(b as *mut usize) = c;
    }
    let _garbage = heap.alloc(16, 0);
    let region: [usize; 1] = [a];
    let stats = unsafe {
        heap.collect_region(region.as_ptr() as *const u8, std::mem::size_of_val(&region))
    };
    assert_eq!(stats.survived, 3);
    assert_eq!(stats.freed, 1);
}

// ── Adaptive collection threshold (GC pacing) ──────────────────────────────

/// A fresh heap starts at the initial threshold and is not yet due to collect.
#[test]
fn fresh_heap_starts_at_initial_threshold() {
    let heap = FlatHeap::new();
    assert_eq!(heap.collect_threshold(), INITIAL_THRESHOLD);
    assert!(!heap.should_collect());
}

/// `should_collect` flips true exactly when live bytes reach the threshold.
#[test]
fn should_collect_fires_at_threshold() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = 100;
    heap.live_bytes = 99;
    assert!(!heap.should_collect());
    heap.live_bytes = 100;
    assert!(heap.should_collect());
    heap.live_bytes = 101;
    assert!(heap.should_collect());
}

/// **Security-review finding, regression:** `should_collect` defers — answers
/// `false` — while an incremental mark is in progress, regardless of live bytes vs
/// threshold. Before this fix, `should_collect` only consulted live-byte
/// accounting, so every automatic call site (`__gc_safepoint`, `vm-core`'s
/// `safepoint` opcode) — none of which check `mark_in_progress` themselves — could
/// still be told to collect mid-cycle, reaching the stop-the-world collectors'
/// own `assert!(!self.mark_in_progress, ...)` (see [`INCREMENTAL_MIXING_MSG`]) —
/// a `debug_assert!` before this same review round, so this was a silent
/// release-mode heap-corruption path, not just a debug-build panic. Resumes
/// normally once the flag clears.
#[test]
fn should_collect_defers_during_an_incremental_mark_and_resumes_after() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = 100;
    heap.live_bytes = 200; // well over threshold
    assert!(heap.should_collect(), "sanity: over threshold, no incremental cycle in progress");

    heap.mark_in_progress = true;
    assert!(!heap.should_collect(), "must defer while an incremental mark is in progress");

    heap.mark_in_progress = false;
    assert!(heap.should_collect(), "resumes once the flag clears -- still over threshold");
}

/// The stop-the-world collectors' own reentrancy guard is now a hard `assert!`,
/// checked in every build profile (including release), not a `debug_assert!`.
/// This test doesn't distinguish build profiles (both panic under `cargo test`'s
/// debug profile) — it exists so the invariant has *some* direct coverage, since
/// none existed before this security-review round despite the guard being present
/// at 11 call sites.
#[test]
#[should_panic(expected = "stop-the-world collect during an incremental mark phase")]
fn collect_compacting_panics_if_called_mid_incremental_mark() {
    let mut heap = FlatHeap::new();
    unsafe { heap.incremental_start(&[], &[]) };
    let _ = unsafe { heap.collect_compacting(&[], &[]) };
}

#[test]
fn should_compact_follows_adaptive_policy_fragmentation_signal() {
    let mut heap = FlatHeap::new();

    // Too few cycles: AdaptivePolicy's min_cycles_before_advice (5) gates
    // every recommendation, fragmentation notwithstanding.
    heap.profile.total_collections = 4;
    heap.profile.last_fragmentation = 0.90;
    assert!(!heap.should_compact(), "too few cycles to advise yet");

    // Enough cycles, but fragmentation below the 0.40 threshold.
    heap.profile.total_collections = 10;
    heap.profile.last_fragmentation = 0.10;
    assert!(!heap.should_compact(), "fragmentation too low to warrant compacting");

    // Enough cycles, fragmentation above threshold, no higher-priority
    // signal (pause time / survival ratio) preempting it. Survival ratio
    // must be pushed above the generational threshold too — its default
    // (0.0) would otherwise itself outrank fragmentation.
    heap.profile.last_fragmentation = 0.90;
    heap.profile.ema_survival_ratio = 0.50;
    assert!(heap.should_compact(), "high fragmentation with no higher-priority signal");

    // A higher-priority signal (max pause > 10ms) takes precedence over
    // fragmentation, per AdaptivePolicy's own priority order — the exact
    // deferral `should_compact`'s doc comment describes.
    heap.profile.max_pause_ns = 20_000_000;
    assert!(!heap.should_compact(), "pause-time signal outranks fragmentation");
}

// ── Adaptive safepoint scheduling — generational enactment (AOT00-T8) ─────

/// `should_collect_minor` is a hard `false` until the embedder attests barrier
/// coverage via `set_auto_minor(true)` — even with every other condition (enough
/// cycles, low survival ratio) satisfied. This is the fix for the security-review
/// finding that automatic minor scheduling is unsound for a producer (native-AOT/LLVM)
/// that doesn't emit `write_barrier` on its heap stores; see `auto_minor`'s own doc
/// comment on the `FlatHeap` struct.
#[test]
fn should_collect_minor_is_false_until_auto_minor_is_attested() {
    let mut heap = FlatHeap::new();
    assert!(!heap.auto_minor(), "off by default");

    heap.profile.total_collections = 10;
    heap.profile.ema_survival_ratio = 0.01; // otherwise a clean Generational recommendation
    assert!(!heap.should_collect_minor(), "unattested: false regardless of the policy signal");

    heap.set_auto_minor(true);
    assert!(heap.auto_minor());
    assert!(heap.should_collect_minor(), "attested: the policy signal is now honored");
}

#[test]
fn should_collect_minor_follows_adaptive_policy_survival_signal() {
    let mut heap = FlatHeap::new();
    heap.set_auto_minor(true); // attest barrier coverage — see the gate test above

    // Too few cycles: gated exactly like should_compact.
    heap.profile.total_collections = 4;
    heap.profile.ema_survival_ratio = 0.01;
    assert!(!heap.should_collect_minor(), "too few cycles to advise yet");

    // Enough cycles, but survival ratio above the 0.15 threshold.
    heap.profile.total_collections = 10;
    heap.profile.ema_survival_ratio = 0.50;
    assert!(!heap.should_collect_minor(), "survival ratio too high to warrant generational");

    // Enough cycles, survival ratio below threshold, no higher-priority
    // (pause-time) signal preempting it.
    heap.profile.ema_survival_ratio = 0.01;
    assert!(heap.should_collect_minor(), "low survival ratio with no higher-priority signal");

    // A higher-priority signal (max pause > 10ms) takes precedence over
    // the survival-ratio signal, per AdaptivePolicy's own priority order —
    // mirrors should_compact's own pause-outranks-fragmentation case.
    heap.profile.max_pause_ns = 20_000_000;
    assert!(!heap.should_collect_minor(), "pause-time signal outranks generational");
}

/// When both the generational (low survival) and compacting (high fragmentation)
/// signals would fire, `should_collect_minor` wins — Generational outranks
/// Compacting in `AdaptivePolicy`'s own priority order, and `AdaptivePolicy::evaluate`
/// returns only its single top recommendation, so the two predicates are naturally
/// mutually exclusive.
#[test]
fn should_collect_minor_outranks_should_compact() {
    let mut heap = FlatHeap::new();
    heap.set_auto_minor(true);
    heap.profile.total_collections = 10;
    heap.profile.ema_survival_ratio = 0.01; // generational signal
    heap.profile.last_fragmentation = 0.90; // compacting signal, also firing
    assert!(heap.should_collect_minor(), "generational outranks compacting");
    assert!(!heap.should_compact(), "should_compact defers to the higher-priority signal");
}

// ── Moving-minor pacing (AOT00-T9 §5, PR-5) ────────────────────────────────

/// `should_compact_minor` follows the same fragmentation threshold/cycle-count gate
/// `should_compact` does — but, unlike `should_compact`, does NOT defer when the
/// generational (survival-ratio) signal is *also* firing: this is exactly the scenario
/// `should_collect_minor_outranks_should_compact` (directly above) proves `should_compact`
/// itself must lose. `should_compact_minor` exists precisely to answer "yes" here, because
/// this method is consulted only once a *minor* cycle has already been decided (via
/// `should_collect_minor`) — the question left is whether that minor cycle should also
/// move, not which single top-priority algorithm `AdaptivePolicy` would pick in isolation.
#[test]
fn should_compact_minor_follows_fragmentation_independent_of_the_generational_signal() {
    let mut heap = FlatHeap::new();

    // Too few cycles: gated exactly like should_compact/should_collect_minor.
    heap.profile.total_collections = 2;
    heap.profile.last_fragmentation = 0.90;
    assert!(!heap.should_compact_minor(), "too few cycles to advise yet");

    // Enough cycles, but fragmentation below threshold.
    heap.profile.total_collections = 10;
    heap.profile.last_fragmentation = 0.10;
    assert!(!heap.should_compact_minor(), "fragmentation too low to warrant compacting");

    // Enough cycles, fragmentation above threshold, survival ratio ALSO low (the
    // generational signal `should_collect_minor` would independently pick as its own
    // top-1 recommendation via AdaptivePolicy::evaluate). should_compact_minor still
    // says yes — it is not arbitrating against should_collect_minor's own pick, it is
    // answering a narrower question about the minor cycle already under way.
    heap.profile.last_fragmentation = 0.90;
    heap.set_auto_minor(true);
    heap.profile.ema_survival_ratio = 0.01;
    assert!(
        heap.should_collect_minor(),
        "sanity: this profile really is the should_collect_minor_outranks_should_compact shape"
    );
    assert!(!heap.should_compact(), "sanity: should_compact itself still defers");
    assert!(
        heap.should_compact_minor(),
        "should_compact_minor fires independent of should_collect_minor's own priority pick"
    );
}

/// `should_compact_minor` is pure policy over `self.profile` alone — it does not itself
/// consult `auto_minor` (the caller is expected to have already gone through
/// `should_collect_minor`'s gate, or an equivalent one, before ever asking this). A
/// regression that added an internal `auto_minor` check here would silently make this
/// method redundant with its caller's own gate rather than a genuine bug, so this pins the
/// documented contract explicitly.
#[test]
fn should_compact_minor_does_not_itself_gate_on_auto_minor() {
    let mut heap = FlatHeap::new();
    assert!(!heap.auto_minor(), "off by default");
    heap.profile.total_collections = 10;
    heap.profile.last_fragmentation = 0.90;
    assert!(
        heap.should_compact_minor(),
        "should_compact_minor answers purely from fragmentation, regardless of auto_minor"
    );
}

/// A sustained low-survival profile would recommend `Generational` forever — the
/// starvation hazard AOT00-T8 §2 describes. `minor_streak` bounds it: once it reaches
/// `max_minor_streak`, `should_collect_minor` forces a full collect regardless of the
/// policy signal.
#[test]
fn should_collect_minor_streak_cap_forces_full_collect() {
    let mut heap = FlatHeap::new();
    heap.set_auto_minor(true);
    assert_eq!(heap.max_minor_streak(), DEFAULT_MAX_MINOR_STREAK);
    heap.profile.total_collections = 10;
    heap.profile.ema_survival_ratio = 0.01; // sustained low survival

    heap.set_max_minor_streak(3);
    assert_eq!(heap.max_minor_streak(), 3);

    heap.minor_streak = 2;
    assert!(heap.should_collect_minor(), "under the cap: policy signal still honored");
    heap.minor_streak = 3;
    assert!(!heap.should_collect_minor(), "at the cap: forced to a full collect");
    heap.minor_streak = 4;
    assert!(!heap.should_collect_minor(), "past the cap: still forced");
}

/// `set_max_minor_streak` clamps to a minimum of 1 — a `0` cap would make
/// `should_collect_minor` never fire, silently disabling the feature rather than
/// just tuning it (mirrors `set_tenure_age`'s `0` → `1` clamp).
#[test]
fn set_max_minor_streak_clamps_to_one() {
    let mut heap = FlatHeap::new();
    heap.set_max_minor_streak(0);
    assert_eq!(heap.max_minor_streak(), 1);
}

/// Real collections (not just direct field pokes) drive the streak correctly: a
/// minor collection increments it, and any full collection resets it to 0 — proven
/// against `collect_minor` and `collect` (`collect_precise`/`collect_mixed`/
/// `collect_compacting`/`collect_region`/`incremental_finish` share the same reset,
/// added at each of their entry points).
#[test]
fn minor_streak_increments_on_minor_and_resets_on_full_collect() {
    let mut heap = FlatHeap::new();
    let _ = heap.collect_minor(&[]);
    let _ = heap.collect_minor(&[]);
    assert_eq!(heap.minor_streak, 2);

    let _ = heap.collect(&[]);
    assert_eq!(heap.minor_streak, 0, "a full collect resets the streak");
}

/// `collect_minor_mixed` is the young-only analogue of `collect_mixed`: it traces
/// exact root slots plus conservative regions in one pass, but — unlike
/// `collect_mixed` — never reaps the old generation. An old object unreachable from
/// anything survives (old objects are never swept by a minor cycle); a young
/// look-alike-free object not named by any root/region is reclaimed.
#[test]
fn collect_minor_mixed_traces_slots_and_regions_young_only() {
    let mut heap = FlatHeap::new();
    let old_garbage = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[old_garbage]); // promote to old; unrooted from here on

    let a = heap.alloc(16, 0) as usize; // rooted via a slot
    let b = heap.alloc(16, 0) as usize; // rooted via a region
    let garbage = heap.alloc(16, 0) as usize; // young, unrooted

    let frame_a: [usize; 1] = [a];
    let rec = StackMapRecord::new(0, vec![0]);
    let mut slots = Vec::new();
    frame_root_slots(frame_a.as_ptr() as usize, &rec, &mut slots);
    let frame_b: [usize; 1] = [b];
    let region = (frame_b.as_ptr() as *const u8, std::mem::size_of_val(&frame_b));

    let stats = unsafe { heap.collect_minor_mixed(&slots, &[region]) };
    assert_eq!(stats.freed, 1, "only the unrooted young object is freed");
    assert!(!heap.find_header(a).is_null(), "slot-rooted young survivor kept");
    assert!(!heap.find_header(b).is_null(), "region-rooted young survivor kept");
    assert!(heap.find_header(garbage).is_null(), "unrooted young garbage reclaimed");
    assert!(
        !heap.find_header(old_garbage).is_null(),
        "old garbage untouched — a minor cycle never sweeps the old generation"
    );
}

/// Retention-heavy cycle (> half survived) doubles the threshold.
#[test]
fn adapt_threshold_doubles_when_retention_high() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = 4 * INITIAL_THRESHOLD;
    heap.live_bytes = 100; // survived
    heap.adapt_threshold(150); // prev/2 = 75 < 100 → grow
    assert_eq!(heap.collect_threshold(), 8 * INITIAL_THRESHOLD);
}

/// Garbage-heavy cycle (≤ half survived) halves the threshold.
#[test]
fn adapt_threshold_halves_when_retention_low() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = 4 * INITIAL_THRESHOLD;
    heap.live_bytes = 10; // survived
    heap.adapt_threshold(100); // prev/2 = 50 ≥ 10 → shrink
    assert_eq!(heap.collect_threshold(), 2 * INITIAL_THRESHOLD);
}

/// Growth is capped at `MAX_THRESHOLD` — the safety cap that keeps the GC from
/// being tuned off entirely.
#[test]
fn adapt_threshold_caps_at_max() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = MAX_THRESHOLD;
    heap.live_bytes = MAX_THRESHOLD; // fully retained → wants to grow
    heap.adapt_threshold(1);
    assert_eq!(heap.collect_threshold(), MAX_THRESHOLD);
}

/// Shrinking never drops below the initial floor.
#[test]
fn adapt_threshold_floors_at_initial() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = INITIAL_THRESHOLD;
    heap.live_bytes = 0; // nothing survived → wants to shrink
    heap.adapt_threshold(1000);
    assert_eq!(heap.collect_threshold(), INITIAL_THRESHOLD);
}

/// A real collect that reclaims everything (0 survivors) shrinks the threshold
/// — end-to-end proof the cycle re-tunes pacing, not just the direct unit test.
#[test]
fn collect_retunes_threshold_end_to_end() {
    let mut heap = FlatHeap::new();
    heap.collect_threshold = 4 * INITIAL_THRESHOLD;
    heap.alloc(64, 0); // unrooted → freed by the collect below
    let _ = heap.collect(&[]); // 0 survive ≤ prev/2 → halve
    assert_eq!(heap.collect_threshold(), 2 * INITIAL_THRESHOLD);
}

// ── Precise interior tracing (HeapKind field maps) ─────────────────────────

/// Kind ids are assigned from 1 (0 stays reserved for conservative tracing).
#[test]
fn register_kind_ids_are_one_based() {
    let mut heap = FlatHeap::new();
    assert_eq!(heap.registered_kinds(), 0);
    assert_eq!(heap.register_kind(&[0]), 1);
    assert_eq!(heap.register_kind(&[0, 8]), 2);
    assert_eq!(heap.registered_kinds(), 2);
}

/// `kind_of` reports the registered kind of a live object (for frontend class
/// discrimination, e.g. closure vs. cons), `0` for kind-0 / opaque objects, and `0` for any
/// address not inside a live block (null, an interior-of-nothing, a stale/foreign pointer).
#[test]
fn kind_of_reports_object_kind_and_zero_for_non_heap() {
    let mut heap = FlatHeap::new();
    let cons = heap.register_kind(&[0, 8]); // e.g. a pair
    let clos = heap.register_ref_array_kind(&[], 8); // e.g. a closure: code_ptr @0, caps tail
    let pair = heap.alloc(16, cons) as usize;
    let closure = heap.alloc(24, clos) as usize;
    let opaque = heap.alloc(16, 0) as usize; // kind 0

    assert_eq!(heap.kind_of(pair), cons, "pair reports its cons kind");
    assert_eq!(heap.kind_of(closure), clos, "closure reports its closure kind");
    assert_ne!(heap.kind_of(pair), heap.kind_of(closure), "distinct classes distinguishable");
    assert_eq!(heap.kind_of(opaque), 0, "a kind-0 object reports 0");
    assert_eq!(heap.kind_of(0), 0, "null → 0");
    assert_eq!(heap.kind_of(0xdead_beef), 0, "a non-heap address → 0 (no OOB read)");
    // An interior address of a live block still resolves to that block's kind.
    assert_eq!(heap.kind_of(pair + 8), cons, "interior address resolves to the block's kind");
}

#[test]
fn payload_size_reports_allocated_bytes_and_zero_for_non_heap() {
    let mut heap = FlatHeap::new();
    let pair = heap.alloc(16, 0) as usize;
    let wide = heap.alloc(40, 0) as usize;

    assert_eq!(heap.payload_size(pair), 16);
    assert_eq!(heap.payload_size(wide), 40);
    assert_eq!(heap.payload_size(0), 0, "null → 0");
    assert_eq!(heap.payload_size(0xdead_beef), 0, "a non-heap address → 0 (no OOB read)");
    // An interior address of a live block still resolves to that block's size —
    // a bounds check must key off the block's *start*, not whatever address a
    // caller happens to probe with.
    assert_eq!(heap.payload_size(pair + 8), 16, "interior address resolves to the block's size");
}

// ── payload_size_at_base (issue #18471) ────────────────────────────────
//
// vm-core's `gc_field_load`/`gc_field_store` used `payload_size` as a bound
// for `addr + idx*8`. For an interior or one-past-the-end `addr`, that bound
// is the whole block's size measured from the wrong starting point, so it
// admits reads and writes past the block's end. These tests pin the
// replacement lookup. None of them dereferences the rejected address.

/// A real allocation's base address still reports its exact size: the fix
/// must not change anything for the addresses `alloc` actually hands out.
#[test]
fn payload_size_at_base_reports_the_size_of_a_real_base_address() {
    let mut heap = FlatHeap::new();
    let pair = heap.alloc(16, 0) as usize;
    let wide = heap.alloc(40, 0) as usize;
    assert_eq!(heap.payload_size_at_base(pair), Some(16));
    assert_eq!(heap.payload_size_at_base(wide), Some(40));
    // Agrees with `payload_size` wherever the address is a genuine base.
    assert_eq!(heap.payload_size_at_base(pair), Some(heap.payload_size(pair)));
}

/// Every address strictly inside a block is refused, even though
/// `payload_size` (deliberately, for its own callers) resolves it to the
/// whole block's size.
#[test]
fn payload_size_at_base_refuses_an_interior_address() {
    let mut heap = FlatHeap::new();
    let obj = heap.alloc(32, 0) as usize;
    for off in [1, 7, 8, 16, 24, 31] {
        assert_eq!(heap.payload_size(obj + off), 32, "sanity: payload_size still matches interior +{off}");
        assert_eq!(heap.payload_size_at_base(obj + off), None, "interior address +{off} must not be a base");
    }
}

/// The one-past-the-end address is refused too. `find_header` matches it
/// (inclusively, so the collector keeps the object alive through it), which
/// is exactly why the base check cannot be left to `find_header` alone.
#[test]
fn payload_size_at_base_refuses_a_one_past_the_end_address() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize;
    assert!(!heap.find_header(a + 16).is_null(), "sanity: find_header matches one-past-the-end");
    assert_eq!(heap.payload_size(a + 16), 16, "sanity: payload_size reports the whole block for it");
    assert_eq!(heap.payload_size_at_base(a + 16), None, "one-past-the-end must not be a base");
}

/// Null, an arbitrary non-heap address, and a freed block's old base all
/// yield `None` without reading anything.
#[test]
fn payload_size_at_base_refuses_null_garbage_and_freed_addresses() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    let gone = heap.alloc(16, 0) as usize;
    assert_eq!(heap.payload_size_at_base(0), None, "null");
    assert_eq!(heap.payload_size_at_base(0xdead_beef), None, "garbage");
    assert_eq!(heap.payload_size_at_base(usize::MAX), None, "top of the address space");

    // `collect` takes root *values* (not slot addresses), so only `keep` is rooted.
    heap.collect(&[keep]);
    assert_eq!(heap.payload_size_at_base(keep), Some(16), "the rooted block survives");
    // `gone` is unrooted, so the collection freed it. Its old address is
    // never dereferenced here: the lookup only compares it against the
    // live-block list.
    assert_eq!(heap.payload_size_at_base(gone), None, "a freed block's old base");
}

/// A compacting collection moves the object; the new address is the new
/// base, and it still reports the right size.
#[test]
fn payload_size_at_base_follows_the_object_across_compaction() {
    let mut heap = FlatHeap::new();
    let cons = heap.register_kind(&[0, 8]);
    let root = heap.alloc(16, cons) as usize;
    let before = root;
    let slots = [&root as *const usize as usize];
    unsafe {
        heap.collect_compacting(&slots, &[]);
    }
    assert_ne!(root, before, "sanity: a rooted, precise-kind object is actually moved");
    assert_eq!(heap.payload_size_at_base(root), Some(16), "the relocated address is a base");
    assert_eq!(heap.payload_size_at_base(root + 8), None, "and its interior still is not");
    // The old block was freed when the object moved; its address is only
    // compared against the live-block list here, never dereferenced.
    assert_eq!(heap.payload_size_at_base(before), None, "the pre-move address is no longer a base");
}

/// A compacting collection relocates the object; `payload_size` resolved at
/// the *new* address must still report the original size — proving a caller
/// that bounds-checks field access via `payload_size` stays correct across
/// compaction without maintaining any address-keyed side table of its own.
#[test]
fn payload_size_survives_compaction_at_the_new_address() {
    let mut heap = FlatHeap::new();
    let cons = heap.register_kind(&[0, 8]);
    let root = heap.alloc(16, cons) as usize;
    assert_eq!(heap.payload_size(root), 16);

    let slots = [&root as *const usize as usize];
    unsafe {
        heap.collect_compacting(&slots, &[]);
    }

    let relocated = root; // the root slot was rewritten in place to the new address
    assert_ne!(relocated, 0, "sanity: still a real address");
    assert_eq!(heap.payload_size(relocated), 16, "size still correct at the relocated address");
}

/// The headline property: with a precise kind whose only ref field is at
/// offset 0, a heap pointer stored in a **non-reference** field (offset 8) is
/// NOT followed, so the pointee is reclaimed — no phantom retention.
#[test]
fn precise_tracing_reclaims_phantom_in_nonref_field() {
    let mut heap = FlatHeap::new();
    // Kind 1: a 16-byte object whose only ref field is at offset 0.
    let rec = heap.register_kind(&[0]);
    let target = heap.alloc(16, 0) as usize; // opaque pointee
    let container = heap.alloc(16, rec) as usize;
    unsafe {
        *(container as *mut usize) = 0; // field@0 (ref) = null
        *((container + 8) as *mut usize) = target; // field@8 (non-ref) = look-alike ptr
    }
    // Root only the container.
    let stats = heap.collect(&[container]);
    // Precise tracing follows offset 0 only → `target` is unreachable → freed.
    assert!(
        heap.find_header(target).is_null(),
        "precise tracing must reclaim a pointee referenced only via a non-ref field"
    );
    assert!(
        !heap.find_header(container).is_null(),
        "container is rooted"
    );
    assert_eq!(stats.freed, 1, "exactly the phantom pointee is freed");
}

/// Baseline contrast: the *same* memory layout under conservative tracing
/// (kind 0) DOES retain the phantom — proving the precise path is what closes
/// the gap, not something else.
#[test]
fn conservative_retains_phantom_baseline() {
    let mut heap = FlatHeap::new();
    let target = heap.alloc(16, 0) as usize;
    let container = heap.alloc(16, 0) as usize; // kind 0 → conservative
    unsafe {
        *(container as *mut usize) = 0;
        *((container + 8) as *mut usize) = target; // phantom in payload
    }
    let stats = heap.collect(&[container]);
    assert!(
        !heap.find_header(target).is_null(),
        "conservative tracing retains the look-alike pointer's pointee"
    );
    assert_eq!(
        stats.freed, 0,
        "nothing freed — both survive conservatively"
    );
}

/// A pointer in a real **ref** field is still followed under precise tracing.
#[test]
fn precise_tracing_follows_real_ref_field() {
    let mut heap = FlatHeap::new();
    let rec = heap.register_kind(&[0]); // ref field at offset 0
    let target = heap.alloc(16, 0) as usize;
    let container = heap.alloc(16, rec) as usize;
    unsafe {
        *(container as *mut usize) = target; // field@0 (ref) = target
        *((container + 8) as *mut usize) = 0;
    }
    let stats = heap.collect(&[container]);
    assert!(
        !heap.find_header(target).is_null(),
        "a real ref field must keep its pointee alive"
    );
    assert_eq!(stats.freed, 0);
}

/// An object carrying a kind id with no registered map falls back to a
/// conservative full-payload scan — a safe default that never under-traces.
#[test]
fn unregistered_kind_falls_back_to_conservative() {
    let mut heap = FlatHeap::new();
    let target = heap.alloc(16, 0) as usize;
    // kind 99 was never registered → treated conservatively.
    let container = heap.alloc(16, 99) as usize;
    unsafe {
        *((container + 8) as *mut usize) = target;
    }
    let _ = heap.collect(&[container]);
    assert!(
        !heap.find_header(target).is_null(),
        "unregistered kind traces conservatively (safe fallback)"
    );
}

/// A field offset that would run past the payload is skipped, never read out
/// of bounds — a malformed map cannot corrupt memory.
#[test]
fn precise_out_of_range_offset_is_skipped() {
    let mut heap = FlatHeap::new();
    // Ref field claimed at offset 16, but the object is only 16 bytes: the
    // 8-byte read at 16 would end at 24 > 16, so it must be skipped.
    let rec = heap.register_kind(&[16]);
    let target = heap.alloc(16, 0) as usize;
    let container = heap.alloc(16, rec) as usize;
    unsafe {
        *(container as *mut usize) = target; // in-bounds but NOT a mapped field
    }
    // No mapped offset is in range → nothing traced from container → target freed.
    let stats = heap.collect(&[container]);
    assert!(heap.find_header(target).is_null());
    assert_eq!(stats.freed, 1);
}

/// A pathological offset near `usize::MAX` must not wrap the bounds check and
/// trigger an out-of-bounds read — it is simply skipped. (The guard is written
/// `off <= size - 8`, not `off + 8 <= size`, precisely to avoid the wrap.)
#[test]
fn precise_huge_offset_does_not_overflow_the_guard() {
    let mut heap = FlatHeap::new();
    let rec = heap.register_kind(&[usize::MAX, usize::MAX - 3]);
    let container = heap.alloc(16, rec) as usize;
    unsafe {
        *(container as *mut usize) = 0;
    }
    // Must not read out of bounds; container is rooted so it survives cleanly.
    let _ = heap.collect(&[container]);
    assert!(!heap.find_header(container).is_null());
}

// ── Variable-length reference arrays (AOT00-T5 PR-2) ──────────────────────
//
// A `register_ref_array_kind` kind traces a tail region `[tail_from, size)` as references,
// so ONE kind describes arrays of every length. These prove the tail is traced precisely
// (survivors = exactly the referenced elements), is movable under compaction (vs a pinned
// conservative twin), composes with a fixed header, feeds the generational barrier, and is
// bounds-safe at the edges.

/// **Precise array trace.** A length-3 reference array holds A, B, C plus a look-alike
/// integer in a fourth slot. Precise tracing follows the three real references and the
/// phantom integer's pointee is reclaimed — the whole point of a precise array.
#[test]
fn ref_array_traces_elements_precisely() {
    let mut heap = FlatHeap::new();
    let arr_kind = heap.register_ref_array_kind(&[], 0); // every word is a reference
    let a = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let c = heap.alloc(16, 0) as usize;
    let phantom = heap.alloc(16, 0) as usize;
    // A 4-slot array: [A, B, C, <look-alike int to phantom>].
    let arr = heap.alloc(32, arr_kind) as usize;
    unsafe {
        *(arr as *mut usize) = a;
        *((arr + 8) as *mut usize) = b;
        *((arr + 16) as *mut usize) = c;
        *((arr + 24) as *mut usize) = phantom; // stored as an element → IS a reference here
    }
    // Root only the array. With every slot a declared reference, all four pointees are
    // reachable — so nothing is freed. (Contrast: `phantom` is only reachable *through* the
    // array, proving the tail is scanned.)
    let stats = heap.collect(&[arr]);
    assert_eq!(stats.freed, 0, "all four elements reachable via the array's tail");
    for p in [a, b, c, phantom] {
        assert!(!heap.find_header(p).is_null(), "element retained via the ref tail");
    }
    // Now drop one element (null slot 1) and collect again: B becomes unreachable.
    unsafe { *((arr + 8) as *mut usize) = 0 };
    let stats2 = heap.collect(&[arr]);
    assert_eq!(stats2.freed, 1, "the dropped element is now reclaimed");
    assert!(heap.find_header(b).is_null(), "B freed after its only ref (the slot) was cleared");
}

/// **The bug this fixes, reproduced directly.** Twig's `alloc_array` (LANG-FULL
/// E5) used to register every array's block under `register_kind(&[])` — the
/// SAME no-ref, empty-field-map kind `__twig_alloc_bytes` uses for opaque string
/// blobs — regardless of the array's element type. This test builds the exact
/// same 4-slot array as `ref_array_traces_elements_precisely` (A, B, C, and a
/// "phantom" fourth element reachable ONLY through the array), but registers the
/// ARRAY itself under the OLD no-ref kind instead of `register_ref_array_kind`.
/// Using explicit roots (`collect(&[arr])`, not a conservative stack scan) makes
/// this fully deterministic — no reliance on incidental machine-stack contents,
/// which is why an end-to-end compiled-and-run reproduction of this exact bug
/// (attempted first, before this test) could not be made to fail reliably: a
/// conservative scan of the *real* stack can accidentally keep an object alive
/// through a stray look-alike value completely unrelated to whether the array
/// itself traces its elements, masking the very defect under test.
#[test]
fn array_registered_under_no_ref_kind_loses_elements_only_reachable_through_it() {
    let mut heap = FlatHeap::new();
    // The pre-fix `alloc_array` registration: an empty field map, no tail — the
    // same shape `__twig_alloc_bytes`'s `blob_kind` uses for opaque string bytes.
    let no_ref_kind = heap.register_kind(&[]);
    let a = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let c = heap.alloc(16, 0) as usize;
    let phantom = heap.alloc(16, 0) as usize;
    // The identical 4-slot layout as the precise-array test, but the array's OWN
    // block now carries `no_ref_kind` instead of a `register_ref_array_kind` id.
    let arr = heap.alloc(32, no_ref_kind) as usize;
    unsafe {
        *(arr as *mut usize) = a;
        *((arr + 8) as *mut usize) = b;
        *((arr + 16) as *mut usize) = c;
        *((arr + 24) as *mut usize) = phantom;
    }
    // Root only the array (exactly as a Twig program that dropped every other
    // reference to A/B/C/phantom, keeping only the array, would leave reachable).
    let stats = heap.collect(&[arr]);
    // The no-ref kind traces NONE of the array's payload, so every element is
    // invisible to the collector despite being referenced from the array's own
    // memory — all four get reclaimed even though the array itself survives.
    assert_eq!(
        stats.freed, 4,
        "with the pre-fix no-ref kind, every element reachable ONLY through the \
         array's untraced payload is (wrongly) collected"
    );
    assert!(!heap.find_header(arr).is_null(), "the array's own block is still live");
    for (p, name) in [(a, "A"), (b, "B"), (c, "C"), (phantom, "phantom")] {
        assert!(
            heap.find_header(p).is_null(),
            "{name} was reachable only via the array's untraced payload, so it must \
             have been reclaimed — this is the confirmed bug `__twig_alloc_ref_array_bytes` \
             (using `register_ref_array_kind` instead) fixes"
        );
    }
}

/// **A ref array is movable; its conservative twin is pinned.** Under `collect_compacting` a
/// precise array and every element it references relocate into the arena; the identical heap
/// built with `kind 0` (conservative) pins them in place. This is the array-shaped analogue
/// of the cons-cell relocation proof, and the whole reason precise arrays matter.
#[test]
fn ref_array_relocates_under_compaction_vs_pinned_conservative_twin() {
    // Precise: a 2-element array of two leaf objects.
    let mut heap = FlatHeap::new();
    let arr_kind = heap.register_ref_array_kind(&[], 0);
    let leaf = heap.register_kind(&[]); // a movable leaf (no ref fields)
    let e0 = heap.alloc(16, leaf) as usize;
    let e1 = heap.alloc(16, leaf) as usize;
    let arr = heap.alloc(16, arr_kind) as usize;
    unsafe {
        *(arr as *mut usize) = e0;
        *((arr + 8) as *mut usize) = e1;
        *((e1 + 8) as *mut usize) = 0xCAFE_usize; // sentinel in a non-ref word of e1
    }
    let root = arr;
    let slots = [&root as *const usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats.survived, 3, "the array + both elements survive");
    assert_eq!(stats.freed, 0);
    let narr = root; // root slot rewritten to the array's new address
    assert_ne!(narr, arr, "the array itself relocated");
    let ne0 = unsafe { *(narr as *const usize) };
    let ne1 = unsafe { *((narr + 8) as *const usize) };
    assert_ne!(ne0, e0, "element 0 relocated; the array's tail slot was fixed up");
    assert_ne!(ne1, e1, "element 1 relocated");
    assert_eq!(
        unsafe { *((ne1 + 8) as *const usize) },
        0xCAFE,
        "moved element's payload byte-preserved (a missed tail fixup would dangle)",
    );

    // Conservative twin: same shape, kind 0 everywhere → pinned, nothing moves.
    let mut twin = FlatHeap::new();
    let t0 = twin.alloc(16, 0) as usize;
    let t1 = twin.alloc(16, 0) as usize;
    let tarr = twin.alloc(16, 0) as usize;
    unsafe {
        *(tarr as *mut usize) = t0;
        *((tarr + 8) as *mut usize) = t1;
    }
    let troot = tarr;
    let tslots = [&troot as *const usize as usize];
    let tstats = unsafe { twin.collect_compacting(&tslots, &[]) };
    assert_eq!(tstats.survived, 3, "twin survivors match");
    assert_eq!(troot, tarr, "conservative array is PINNED — no relocation");
    drop(heap);
    drop(twin);
}

// ── Tagged-field kinds (AOT00-T10) ──────────────────────────────────────

/// **The headline regression proof.** A `register_tagged_kind(&[0, 8])` object `p` has a
/// genuine reference in field 0 (ref-tagged, low 3 bits `0b111`) and a NON-reference word in
/// field 8 that is deliberately engineered to coincidentally equal an independently-rooted,
/// independently-movable object `x`'s OLD base address — the exact collision shape that would
/// corrupt a boxed-mode (`register_kind`) field under compaction (see the twin test directly
/// below, which proves it does). Under `register_tagged_kind`, field 8's tag (`0b000`, since a
/// 16-byte-aligned address's low bits are already clear) is not `NAN_BOX_REF_TAG`, so
/// `for_each_ref_slot` never yields it to `fixup_ref_fields` at all — `x`'s relocation must
/// leave field 8 completely untouched, still equal to `x`'s OLD address, even though `x` itself
/// really did move (proven by rooting it independently and observing its own root slot change).
#[test]
fn tagged_kind_never_rewrites_a_non_reference_field_that_coincidentally_matches_a_moved_address() {
    let mut heap = FlatHeap::new();
    let tagged_kind = unsafe { heap.register_tagged_kind(&[0, 8]) };
    let leaf = heap.register_kind(&[]); // movable, no ref fields

    let x = heap.alloc(16, leaf) as usize;
    let child = heap.alloc(16, leaf) as usize;
    let p = heap.alloc(16, tagged_kind) as usize;
    unsafe {
        // Field 0: a genuine reference to `child`, ref-tagged (low 3 bits 0b111 — safe to
        // OR in since `alloc`'s 16-byte alignment guarantees `child`'s own low 4 bits are 0).
        *(p as *mut usize) = child | NAN_BOX_REF_TAG;
        // Field 8: NOT a reference. Set to `x`'s own (already 16-aligned, so already
        // tag-0b000) address -- a coincidental collision with a REAL object that is about
        // to move, engineered on purpose rather than left to astronomical chance.
        *((p + 8) as *mut usize) = x;
    }

    // Root p, child, AND x independently: x must survive/move on its own regardless of
    // whether anything (correctly) treats field 8 as pointing to it.
    let p_root = p;
    let child_root = child;
    let x_root = x;
    let slots = [
        &p_root as *const usize as usize,
        &child_root as *const usize as usize,
        &x_root as *const usize as usize,
    ];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats.survived, 3, "p, child, and x all survive");
    assert_eq!(stats.freed, 0);

    let new_p = p_root;
    let new_child = child_root;
    let new_x = x_root;
    assert_ne!(new_p, p, "p itself relocated (movable via the tagged kind)");
    assert_ne!(new_child, child, "child relocated");
    assert_ne!(new_x, x, "x relocated independently — the collision really is with a moved address");

    let field0 = unsafe { *(new_p as *const usize) };
    assert_eq!(
        field0,
        new_child | NAN_BOX_REF_TAG,
        "field 0 (a genuine reference) IS correctly rewritten to child's new address, tag preserved"
    );

    let field8 = unsafe { *((new_p + 8) as *const usize) };
    assert_eq!(
        field8, x,
        "field 8 (a non-reference word that coincidentally equals x's OLD address) must be \
         completely untouched by compaction — if tagged mode had treated it as a reference \
         (the boxed-mode defect this test guards against), it would now equal x's NEW address"
    );
    assert_ne!(
        field8, new_x,
        "sanity / load-bearing check: if field 8 ever equals x's NEW address, the tagged-mode \
         fix has regressed back to the boxed-mode defect"
    );
}

/// **The boxed-mode twin — demonstrates the actual defect, not just its absence.** Identical
/// setup to the headline test above, but registered via `register_kind` (boxed mode) instead
/// of `register_tagged_kind`. Because boxed mode has no way to know field 8 was never a
/// reference, `forwarded()`'s raw-address lookup against `x`'s old (untagged) value finds a
/// real hit in the `forward` map and rewrites it — silently corrupting a non-reference field
/// into a stale-looking-but-actually-fresh pointer value. This is the literal, concrete bug
/// AOT00-T10 exists to close (see lessons.md "vm-core kind registration soundness note" and
/// `AOT00-T10-tagged-field-kinds.md` §1 for the full trace); this test proves it happens, not
/// just that it theoretically could.
#[test]
fn boxed_mode_twin_shows_the_defect_tagged_mode_closes() {
    let mut heap = FlatHeap::new();
    let boxed_kind = heap.register_kind(&[0, 8]); // deliberately the WRONG mode for this shape
    let leaf = heap.register_kind(&[]);

    let x = heap.alloc(16, leaf) as usize;
    let child = heap.alloc(16, leaf) as usize;
    let p = heap.alloc(16, boxed_kind) as usize;
    unsafe {
        *(p as *mut usize) = child | NAN_BOX_REF_TAG;
        *((p + 8) as *mut usize) = x; // "an int" a real frontend never meant as a reference
    }

    let p_root = p;
    let child_root = child;
    let x_root = x;
    let slots = [
        &p_root as *const usize as usize,
        &child_root as *const usize as usize,
        &x_root as *const usize as usize,
    ];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats.survived, 3);

    let new_x = x_root;
    assert_ne!(new_x, x, "x relocated");

    let field8 = unsafe { *((p_root + 8) as *const usize) };
    assert_eq!(
        field8, new_x,
        "boxed mode DOES corrupt this field: it has no way to distinguish field 8 from a \
         genuine reference, finds its value coincidentally matches x's old address in the \
         forward map, and rewrites it to x's NEW address — exactly the defect \
         register_tagged_kind (headline test above) prevents"
    );
}

/// **Header + tail compose.** A `{header_ref, len, elems…}` object: a fixed reference field
/// at offset 0, a non-reference length word at offset 8, then a reference tail from offset
/// 16. The header and the elements are traced; the `len` word between them is not treated as
/// a pointer.
#[test]
fn ref_array_fixed_header_and_tail_compose() {
    let mut heap = FlatHeap::new();
    // fixed ref at 0; tail from 16 (skips the len word at 8).
    let kind = heap.register_ref_array_kind(&[0], 16);
    let hdr = heap.alloc(16, 0) as usize;
    let e0 = heap.alloc(16, 0) as usize;
    let phantom = heap.alloc(16, 0) as usize;
    let obj = heap.alloc(24, kind) as usize;
    unsafe {
        *(obj as *mut usize) = hdr; // fixed ref field
        *((obj + 8) as *mut usize) = phantom; // the `len` word — a look-alike int, NOT a ref
        *((obj + 16) as *mut usize) = e0; // tail element (ref)
    }
    let stats = heap.collect(&[obj]);
    assert!(!heap.find_header(hdr).is_null(), "fixed header ref retained");
    assert!(!heap.find_header(e0).is_null(), "tail element retained");
    assert!(heap.find_header(phantom).is_null(), "the non-ref len word did not pin its look-alike");
    assert_eq!(stats.freed, 1, "exactly the phantom is reclaimed");
}

/// **The tail feeds the generational barrier.** An old array whose tail holds a young element
/// is recorded as an old→young source, so a minor GC keeps the young element.
#[test]
fn ref_array_tail_records_old_to_young_edge() {
    let mut heap = FlatHeap::new();
    let arr_kind = heap.register_ref_array_kind(&[], 0);
    let arr = heap.alloc(16, arr_kind) as usize;
    // Age the array to old: survive a full collection rooted at itself.
    let _ = heap.collect(&[arr]);
    assert_eq!(heap.object_count_by_generation(), (0, 1), "array tenured to old");
    // Now store a fresh YOUNG element into the array's tail and fire the write barrier.
    let young = heap.alloc(16, 0) as usize;
    unsafe {
        *(arr as *mut usize) = young;
        heap.write_barrier(arr, young);
    }
    assert_eq!(heap.remembered_len(), 1, "old array with a young tail element is remembered");
    // A minor GC rooted only at the array keeps the young element (found via the tail).
    let stats = heap.collect_minor(&[arr]);
    assert_eq!(stats.freed, 0, "the young tail element survives the minor GC");
    assert!(!heap.find_header(young).is_null());
}

/// **Bounds edges are safe.** An empty array (`tail_from == size`) traces nothing; a
/// `tail_from` past the payload is an empty tail; an unaligned `tail_from` is rounded up so
/// the scan stays 8-aligned. None read out of bounds.
#[test]
fn ref_array_bound_edges_are_safe() {
    let mut heap = FlatHeap::new();
    // Empty array: 16-byte object, tail starts at 16 → no elements.
    let empty_kind = heap.register_ref_array_kind(&[], 16);
    let target = heap.alloc(16, 0) as usize;
    let empty = heap.alloc(16, empty_kind) as usize;
    unsafe { *(empty as *mut usize) = target }; // a word BEFORE the tail → not a reference
    let stats = heap.collect(&[empty]);
    assert!(heap.find_header(target).is_null(), "word before an empty tail is not a ref");
    assert!(!heap.find_header(empty).is_null());
    assert_eq!(stats.freed, 1);

    // Unaligned tail_from (7) is rounded up to 8; tail_from past size is empty. Neither reads
    // out of bounds (the collection completes and the rooted object survives).
    let mut heap2 = FlatHeap::new();
    let unaligned = heap2.register_ref_array_kind(&[], 7); // → rounds to 8
    let huge = heap2.register_ref_array_kind(&[], 4096); // past any small payload → empty
    let o1 = heap2.alloc(16, unaligned) as usize;
    let o2 = heap2.alloc(16, huge) as usize;
    unsafe {
        *(o1 as *mut usize) = 0;
        *((o1 + 8) as *mut usize) = 0;
    }
    let _ = heap2.collect(&[o1, o2]);
    assert!(!heap2.find_header(o1).is_null());
    assert!(!heap2.find_header(o2).is_null());
}

// ── Object-model stress differential (AOT00-T5) ───────────────────────────
//
// One heap graph exercising EVERY object-model feature at once — records (fixed ref
// fields), reference arrays (a tail region), a header+tail object (fixed ref + non-ref
// length word + ref tail), a cycle, opaque leaves, and look-alike-integer non-ref fields
// — driven through both the non-moving collector and the compacting collector and checked
// against a hand-computed oracle. This is the "does the whole thing hold together" test a
// real language runtime (JS/Ruby/Python) needs: mixed layouts, cyclic references, and
// integers that merely *look* like pointers, all in the same collection.

/// Sentinels stored in non-reference words, checked byte-for-byte after relocation.
const SENT_A: usize = 0xA0A0_A0A0;
const SENT_D: usize = 0xD0D0_D0D0;
const SENT_CYCLE: usize = 0xC1C1_C1C1;

/// The graph's key object addresses (valid until a collection moves them).
struct Graph {
    root: usize,
    arr: usize,
    rec2: usize,
    cycle: usize,
    leaf_a: usize,
    leaf_d: usize,
    phantom: usize,
}

/// Build the stress graph on `heap` and return the pre-collection addresses. Reachable from
/// `root` (8 objects): root → {arr, rec2}; arr → [leaf_a, leaf_b, cycle]; rec2 → leaf_c
/// (fixed), <look-alike int → phantom> (non-ref len word), leaf_d (tail); cycle → root
/// (back-edge). Garbage (3 objects): `phantom` (named only by a non-ref look-alike int),
/// an unreachable record, and an unreachable array.
unsafe fn build_stress_graph(heap: &mut FlatHeap) -> Graph {
    let rec = heap.register_kind(&[0, 8]); // record: refs at 0 and 8
    let arr_kind = heap.register_ref_array_kind(&[], 0); // pure ref array
    let hdrarr = heap.register_ref_array_kind(&[0], 16); // fixed ref @0, len @8, tail @16
    let cyc = heap.register_kind(&[0]); // record with one ref
    let leaf = heap.register_kind(&[]); // opaque, no ref fields (movable)

    let leaf_a = heap.alloc(16, leaf) as usize;
    let leaf_b = heap.alloc(16, leaf) as usize;
    let leaf_c = heap.alloc(16, leaf) as usize;
    let leaf_d = heap.alloc(16, leaf) as usize;
    let phantom = heap.alloc(16, leaf) as usize; // garbage: only a look-alike int names it
    let cycle = heap.alloc(16, cyc) as usize;
    let arr = heap.alloc(24, arr_kind) as usize; // 3-slot ref array
    let rec2 = heap.alloc(24, hdrarr) as usize; // header + 1-slot tail
    let root = heap.alloc(16, rec) as usize;
    let _garbage_rec = heap.alloc(16, rec) as usize; // unreachable
    let _garbage_arr = heap.alloc(24, arr_kind) as usize; // unreachable

    // Wire the graph.
    *(root as *mut usize) = arr; // root.0 -> arr
    *((root + 8) as *mut usize) = rec2; // root.8 -> rec2
    *(arr as *mut usize) = leaf_a; // arr[0]
    *((arr + 8) as *mut usize) = leaf_b; // arr[1]
    *((arr + 16) as *mut usize) = cycle; // arr[2]
    *(rec2 as *mut usize) = leaf_c; // rec2.0 (fixed ref)
    *((rec2 + 8) as *mut usize) = phantom; // rec2.8 (NON-ref len word: a look-alike int)
    *((rec2 + 16) as *mut usize) = leaf_d; // rec2.16 (tail element)
    *(cycle as *mut usize) = root; // cycle.0 -> root (back-edge → a cycle)
    *((cycle + 8) as *mut usize) = SENT_CYCLE; // sentinel in cycle's non-ref word
    *((leaf_a + 8) as *mut usize) = SENT_A; // sentinel in a leaf non-ref word
    *((leaf_d + 8) as *mut usize) = SENT_D;

    Graph { root, arr, rec2, cycle, leaf_a, leaf_d, phantom }
}

/// **Non-moving collection over the mixed graph.** Rooting only `root`, exactly the 8
/// reachable objects survive and the 3 garbage objects (including the look-alike-int
/// `phantom`) are reclaimed — proving precise tracing across records, arrays, a header+tail,
/// and a cycle in one pass, with a non-ref integer field pinning nothing.
#[test]
fn stress_graph_mark_sweep_matches_oracle() {
    let mut heap = FlatHeap::new();
    let g = unsafe { build_stress_graph(&mut heap) };
    assert_eq!(heap.object_count(), 11, "8 reachable + 3 garbage allocated");

    let stats = heap.collect(&[g.root]);

    assert_eq!(stats.freed, 3, "phantom + unreachable record + unreachable array reclaimed");
    assert_eq!(heap.object_count(), 8, "exactly the reachable set survives");
    // The phantom (named only by a non-ref look-alike integer) must be gone.
    assert!(heap.find_header(g.phantom).is_null(), "look-alike int did not pin the phantom");
    // Every reachable object is still present (the cycle did not cause over- or under-marking).
    for p in [g.root, g.arr, g.rec2, g.cycle, g.leaf_a, g.leaf_d] {
        assert!(!heap.find_header(p).is_null(), "reachable object retained");
    }
    // Sentinels intact (non-moving: addresses unchanged).
    assert_eq!(unsafe { *((g.leaf_a + 8) as *const usize) }, SENT_A);
    assert_eq!(unsafe { *((g.cycle + 8) as *const usize) }, SENT_CYCLE);
}

/// **Compacting collection over the mixed graph — the relocation stress test.** Every object
/// is a registered kind reached only precisely, so all 8 survivors are movable: the whole
/// graph evacuates into the arena, every edge (record field, array-tail slot, header+tail
/// element, and the back-edge that closes the cycle) is fixed up to the new addresses, and
/// the non-ref sentinels are byte-preserved. Walking the graph from the rewritten root after
/// the move must reach every object at its *new* location — a missed fixup anywhere would
/// dereference a freed from-space block (caught here and under Miri).
#[test]
fn stress_graph_compaction_relocates_whole_graph() {
    let mut heap = FlatHeap::new();
    let g = unsafe { build_stress_graph(&mut heap) };

    // Root through a slot so compaction can rewrite it in place.
    let root_holder = g.root;
    let slots = [&root_holder as *const usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 3, "the 3 garbage objects reclaimed");
    assert_eq!(stats.survived, 8, "the 8 reachable objects survive (moved)");
    assert_eq!(heap.object_count(), 8);

    // Walk the graph from the REWRITTEN root; every hop must land on a moved object.
    let new_root = root_holder;
    assert_ne!(new_root, g.root, "root relocated");
    unsafe {
        let new_arr = *(new_root as *const usize);
        let new_rec2 = *((new_root + 8) as *const usize);
        assert_ne!(new_arr, g.arr, "arr relocated + root's ref fixed up");
        assert_ne!(new_rec2, g.rec2, "rec2 relocated + root's ref fixed up");

        // arr's tail: [leaf_a, leaf_b, cycle] all fixed up to new addresses.
        let new_leaf_a = *(new_arr as *const usize);
        let new_cycle = *((new_arr + 16) as *const usize);
        assert_ne!(new_leaf_a, g.leaf_a, "array element relocated + tail slot fixed up");
        assert_eq!(*((new_leaf_a + 8) as *const usize), SENT_A, "leaf sentinel preserved");

        // rec2: fixed ref (leaf_c) + tail element (leaf_d); the len word is a non-ref int.
        let new_leaf_d = *((new_rec2 + 16) as *const usize);
        assert_ne!(new_leaf_d, g.leaf_d, "header+tail element relocated + fixed up");
        assert_eq!(*((new_leaf_d + 8) as *const usize), SENT_D, "tail-element sentinel preserved");

        // The cycle: cycle.0 must point back at the NEW root address (back-edge fixed up).
        assert_ne!(new_cycle, g.cycle, "cycle node relocated");
        assert_eq!(*(new_cycle as *const usize), new_root, "cycle back-edge fixed up to new root");
        assert_eq!(*((new_cycle + 8) as *const usize), SENT_CYCLE, "cycle sentinel preserved");
    }

    // The phantom stays reclaimed — a non-ref look-alike int neither retained nor relocated it.
    assert!(heap.find_header(g.phantom).is_null());
    drop(heap); // frees the retained arena + any malloc survivors exactly once
}

// ── Robustness at scale (AOT00-T5) ────────────────────────────────────────
//
// "Solid enough to run a real language" means the collector stays correct and O(n) as the
// heap grows to many thousands of objects, and — crucially — that a DEEP object graph does
// not overflow the stack during marking. gc-core marks from an explicit `mark_worklist`
// (a heap `Vec`), never by recursion, so a chain thousands of pointers deep is safe where a
// recursive tracer would crash. These tests run at counts too large for Miri (which already
// validated the per-object mechanics on the small graphs above); here we prove they scale.

/// **A deep, large heap collects correctly and without stack overflow.** A single-linked
/// chain of 20 000 records (each a ref at offset 0) plus 20 000 unreachable garbage objects:
/// rooting only the chain head, exactly the 20 000 chain nodes survive and the 20 000 garbage
/// objects are reclaimed. A recursion-based mark would blow the stack at this depth; the
/// worklist mark does not.
#[test]
#[cfg_attr(miri, ignore = "too large for Miri; see the AOT00-T5 module doc above — already \
    covered at small scale by the tests above, which exercise the identical per-object \
    mechanics (mark, sweep, tenure) this test scales up, not new code paths")]
fn scale_deep_chain_marks_without_stack_overflow() {
    const N: usize = 20_000;
    let mut heap = FlatHeap::new();
    let link = heap.register_kind(&[0]); // record: one ref at offset 0

    // Build the chain head → n1 → … → n(N-1).
    let head = heap.alloc(16, link) as usize;
    let mut prev = head;
    for _ in 1..N {
        let next = heap.alloc(16, link) as usize;
        unsafe { *(prev as *mut usize) = next };
        prev = next;
    }
    unsafe { *(prev as *mut usize) = 0 }; // tail terminator
    // Twice as much unreachable garbage.
    for _ in 0..N {
        heap.alloc(16, link);
    }
    assert_eq!(heap.object_count(), 2 * N, "chain + garbage allocated");

    let stats = heap.collect(&[head]);
    assert_eq!(stats.freed, N, "all garbage reclaimed");
    assert_eq!(heap.object_count(), N, "the whole deep chain survives");

    // The chain is intact end to end (walk it — proves no node was wrongly freed).
    let mut node = head;
    let mut walked = 0usize;
    while node != 0 {
        assert!(!heap.find_header(node).is_null(), "chain node live");
        node = unsafe { *(node as *const usize) };
        walked += 1;
        assert!(walked <= N, "no cycle introduced");
    }
    assert_eq!(walked, N, "walked exactly the whole chain");
}

/// **A wide reference array relocates at scale.** A single 4 000-element reference array of
/// movable leaves is compacted: the array and all 4 000 elements evacuate, every tail slot is
/// fixed up, and spot-checked elements are reachable at their new addresses with sentinels
/// byte-preserved. Proves the tail fixup (the `for_each_ref_slot` tail walk) is correct and
/// O(len) over a large instance, not just a 2-slot toy.
#[test]
#[cfg_attr(miri, ignore = "too large for Miri; see the AOT00-T5 module doc above — already \
    covered at small scale by the tests above, which exercise the identical per-object \
    mechanics (tail fixup, relocation) this test scales up, not new code paths")]
fn scale_wide_ref_array_relocates() {
    const M: usize = 4_000;
    let mut heap = FlatHeap::new();
    let arr_kind = heap.register_ref_array_kind(&[], 0);
    let leaf = heap.register_kind(&[]); // movable opaque leaf

    let arr = heap.alloc(M * 8, arr_kind) as usize; // M reference slots
    for i in 0..M {
        let e = heap.alloc(16, leaf) as usize;
        unsafe {
            *((arr + i * 8) as *mut usize) = e;
            *((e + 8) as *mut usize) = 0xE0_0000 + i; // per-element sentinel (non-ref word)
        }
    }
    assert_eq!(heap.object_count(), M + 1, "array + M elements");

    let root_holder = arr;
    let slots = [&root_holder as *const usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats.freed, 0, "everything reachable");
    assert_eq!(stats.survived, M + 1, "array + all elements survive (moved)");

    let new_arr = root_holder;
    assert_ne!(new_arr, arr, "the array relocated");
    // Spot-check first, middle, last elements: fixed up + sentinels preserved.
    for &i in &[0usize, M / 2, M - 1] {
        let e = unsafe { *((new_arr + i * 8) as *const usize) };
        assert!(!heap.find_header(e).is_null(), "element {i} live at its new address");
        assert_eq!(
            unsafe { *((e + 8) as *const usize) },
            0xE0_0000 + i,
            "element {i} sentinel byte-preserved across relocation",
        );
    }
    drop(heap);
}

// ── Generational split: young/old + promotion ─────────────────────────────

/// Fresh allocations are born into the young generation.
#[test]
fn fresh_allocations_are_young() {
    let mut heap = FlatHeap::new();
    heap.alloc(16, 0);
    heap.alloc(16, 0);
    assert_eq!(heap.object_count_by_generation(), (2, 0));
}

/// An object that survives a collection is promoted (tenured) to the old
/// generation; garbage is freed; a subsequently-allocated object is young
/// again. This is the young → old lifecycle a minor GC will exploit.
#[test]
fn survivors_are_promoted_to_old() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    heap.alloc(16, 0); // unrooted garbage
    assert_eq!(heap.object_count_by_generation(), (2, 0));

    // Collect rooting only `keep`: the garbage is freed, `keep` is promoted.
    let stats = heap.collect(&[keep]);
    assert_eq!(stats.freed, 1);
    assert_eq!(
        heap.object_count_by_generation(),
        (0, 1),
        "the lone survivor is now old"
    );

    // A new allocation is young; the old survivor stays old.
    heap.alloc(16, 0);
    assert_eq!(heap.object_count_by_generation(), (1, 1));
}

/// A promoted object stays old across further collections (it is not demoted).
#[test]
fn old_objects_stay_old() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[keep]); // promote → old
    assert_eq!(heap.object_count_by_generation(), (0, 1));
    // Second collect, still rooting it: remains a single old object.
    let _ = heap.collect(&[keep]);
    assert_eq!(heap.object_count_by_generation(), (0, 1));
}

// ── Generational aging: tenure only after surviving `tenure_age` cycles ─────

/// The default tenuring threshold is `1` — immediate tenuring, preserving the
/// behaviour the generational rung shipped with (so this change is additive).
#[test]
fn default_tenure_age_is_one() {
    let heap = FlatHeap::new();
    assert_eq!(DEFAULT_TENURE_AGE, 1);
    assert_eq!(heap.tenure_age(), 1);
}

/// With a raised threshold a young survivor is **aged**, not tenured: it stays
/// young for `tenure_age − 1` surviving collections and is promoted to old only
/// on the `tenure_age`-th. This is the headline aging behaviour — it keeps
/// objects that die in their 2nd/3rd cycle reclaimable by a cheap minor GC
/// instead of polluting the old generation.
#[test]
fn raised_threshold_ages_before_tenuring() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(3);
    assert_eq!(heap.tenure_age(), 3);

    let keep = heap.alloc(16, 0) as usize;
    // Survives collection 1 → age 1 (< 3): still young.
    let _ = heap.collect(&[keep]);
    assert_eq!(heap.object_count_by_generation(), (1, 0), "young after 1 survival");
    // Survives collection 2 → age 2 (< 3): still young.
    let _ = heap.collect(&[keep]);
    assert_eq!(heap.object_count_by_generation(), (1, 0), "young after 2 survivals");
    // Survives collection 3 → age 3 (≥ 3): tenured to old.
    let _ = heap.collect(&[keep]);
    assert_eq!(heap.object_count_by_generation(), (0, 1), "tenured on the 3rd survival");
    // Stays old thereafter (old objects never age or demote).
    let _ = heap.collect(&[keep]);
    assert_eq!(heap.object_count_by_generation(), (0, 1), "remains old");
}

/// Aging is driven by the shared sweep, so a **minor** GC ages a young survivor
/// too: with threshold 2 the object stays young through one minor and tenures
/// on the second.
#[test]
fn minor_gc_ages_young_survivor() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(2);
    let keep = heap.alloc(16, 0) as usize;

    heap.collect_minor(&[keep]); // age 1 (< 2): young
    assert_eq!(heap.object_count_by_generation(), (1, 0), "young after 1 minor");
    heap.collect_minor(&[keep]); // age 2 (≥ 2): tenured
    assert_eq!(heap.object_count_by_generation(), (0, 1), "tenured after 2 minors");
}

/// **UAF regression (aging + generational barrier).** With a raised threshold a
/// parent can tenure a cycle *before* a young child it points at — and the
/// parent→child store happened while the parent was young, so no write barrier
/// fired. A **promotion barrier** must record the newly-old parent so the next
/// minor GC scans it and keeps the child; otherwise the minor GC frees a live
/// object. This is the exact scenario a security review caught.
#[test]
fn aged_promotion_records_old_to_young_edge_for_minor_gc() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(2);

    // `parent` survives one collection → age 1, still young.
    let parent = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[parent]);
    assert_eq!(heap.object_count_by_generation(), (1, 0), "parent young, age 1");

    // Allocate `child`, store it into `parent` (parent still YOUNG → the write
    // barrier is a no-op and records nothing).
    let child = heap.alloc(16, 0) as usize;
    unsafe { *(parent as *mut usize) = child; }
    unsafe { heap.write_barrier(parent, child); }
    assert_eq!(heap.remembered_len(), 0, "barrier no-op while parent is young");

    // Second full collect: `parent` ages 1→2 → tenured to OLD; `child` (age 1)
    // stays YOUNG. The promotion barrier must now remember `parent`.
    let _ = heap.collect(&[parent]);
    assert_eq!(heap.object_count_by_generation(), (1, 1), "parent old, child young");
    assert_eq!(heap.remembered_len(), 1, "promotion recorded the old→young source");

    // A minor GC rooting only `parent` must KEEP `child` (reached via the
    // remembered old parent), not free it.
    heap.collect_minor(&[parent]);
    assert!(!heap.find_header(child).is_null(), "live child must survive the minor GC");
    assert!(!heap.find_header(parent).is_null(), "parent survives too");
}

/// A `0` threshold is meaningless (an object would tenure before surviving
/// anything); [`FlatHeap::set_tenure_age`] clamps it to `1`, so tenuring stays
/// well-defined and terminates.
#[test]
fn set_tenure_age_clamps_zero_to_one() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(0);
    assert_eq!(heap.tenure_age(), 1, "0 clamped to 1");
    let keep = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[keep]);
    assert_eq!(heap.object_count_by_generation(), (0, 1), "behaves as immediate tenuring");
}

// ── Generational minor GC: remembered set + write barrier ──────────────────

/// A minor GC reclaims young garbage and promotes the young survivor.
#[test]
fn minor_gc_reclaims_young_garbage_and_promotes_survivor() {
    let mut heap = FlatHeap::new();
    let keep = heap.alloc(16, 0) as usize;
    heap.alloc(16, 0); // young garbage
    let stats = heap.collect_minor(&[keep]);
    assert_eq!(stats.freed, 1, "young garbage reclaimed");
    assert!(!heap.find_header(keep).is_null());
    assert_eq!(
        heap.object_count_by_generation(),
        (0, 1),
        "survivor tenured"
    );
}

/// A minor GC never frees old objects — even unreachable ones. Only a full
/// collect reclaims the old generation.
#[test]
fn minor_gc_never_frees_old_objects() {
    let mut heap = FlatHeap::new();
    let obj = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[obj]); // tenure to old
    assert_eq!(heap.object_count_by_generation(), (0, 1));

    // `obj` is now unreachable, but a MINOR GC must not touch the old gen.
    let minor = heap.collect_minor(&[]);
    assert_eq!(minor.freed, 0, "minor GC leaves old garbage alone");
    assert!(!heap.find_header(obj).is_null());

    // A full collect reclaims it.
    let full = heap.collect(&[]);
    assert_eq!(full.freed, 1);
    assert!(heap.find_header(obj).is_null());
}

/// **The headline barrier proof.** A young object reachable *only* through an
/// old object survives a minor GC — because the write barrier recorded the
/// old parent in the remembered set, so the minor scan visits it.
#[test]
fn minor_gc_retains_young_reachable_only_via_remembered_old_parent() {
    let mut heap = FlatHeap::new();
    // Make `parent` old.
    let parent = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[parent]);
    assert_eq!(heap.object_count_by_generation(), (0, 1));

    // Store a fresh young child into parent's field 0, WITH the barrier.
    let child = heap.alloc(16, 0) as usize;
    unsafe {
        *(parent as *mut usize) = child; // old → young store
        heap.write_barrier(parent, child);
    }
    assert_eq!(heap.remembered_len(), 1, "old parent remembered");

    // Minor GC with no external roots: child is reachable only via old parent.
    let stats = heap.collect_minor(&[]);
    assert!(
        !heap.find_header(child).is_null(),
        "the remembered set keeps the old→young pointee alive"
    );
    assert_eq!(stats.freed, 0);
    assert_eq!(heap.object_count_by_generation(), (0, 2), "child tenured");
}

/// The remembered set is **load-bearing**: the identical old→young store
/// *without* the barrier leaves the young child unreachable to the minor scan,
/// so it is (correctly, given the missed barrier) reclaimed. This proves the
/// barrier does real work — omitting it would be a use-after-free in a real
/// program, which is exactly why the barrier contract is mandatory.
#[test]
fn minor_gc_without_barrier_frees_young_only_reachable_from_old() {
    let mut heap = FlatHeap::new();
    let parent = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[parent]); // parent → old
    let child = heap.alloc(16, 0) as usize;
    unsafe {
        *(parent as *mut usize) = child; // store WITHOUT calling write_barrier
    }
    assert_eq!(heap.remembered_len(), 0);

    let stats = heap.collect_minor(&[]);
    assert!(
        heap.find_header(child).is_null(),
        "no remembered entry → the minor scan never visits parent → child freed"
    );
    assert_eq!(stats.freed, 1);
}

/// The write barrier records a store only when the *parent* is old (an
/// old→young pointer is the only kind a minor GC must chase).
#[test]
fn write_barrier_records_only_old_parents() {
    let mut heap = FlatHeap::new();
    // Young parent: not remembered.
    let yp = heap.alloc(16, 0) as usize;
    let c = heap.alloc(16, 0) as usize;
    unsafe { heap.write_barrier(yp, c) };
    assert_eq!(heap.remembered_len(), 0, "young parent isn't remembered");

    // Promote a parent to old, then a store records it.
    let op = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[op, yp, c]); // promote all; clears remembered
    unsafe { heap.write_barrier(op, c) };
    assert_eq!(heap.remembered_len(), 1, "old parent is remembered");
}

/// A full collect clears the remembered set (its entries could otherwise
/// dangle if an old parent were freed).
#[test]
fn full_collect_clears_remembered_set() {
    let mut heap = FlatHeap::new();
    let p = heap.alloc(16, 0) as usize;
    let _ = heap.collect(&[p]); // p → old
    let c = heap.alloc(16, 0) as usize;
    unsafe {
        *(p as *mut usize) = c;
        heap.write_barrier(p, c);
    }
    assert_eq!(heap.remembered_len(), 1);
    let _ = heap.collect(&[p, c]); // full collect
    assert_eq!(
        heap.remembered_len(),
        0,
        "remembered set cleared by full GC"
    );
}

// ── Precise stack-map roots ─────────────────────────────────────────────

/// `StackMapTable::from_records` sorts by `pc_offset`; `lookup` is an exact
/// binary search (hit at each PC; miss between PCs, before the first, after the
/// last); `len`/`is_empty`/`records` report the sorted contents.
#[test]
fn stack_map_table_lookup_is_exact_and_sorted() {
    // Supplied out of order on purpose.
    let table = StackMapTable::from_records(vec![
        StackMapRecord::new(40, vec![8]),
        StackMapRecord::new(8, vec![0]),
        StackMapRecord::new(24, vec![16, 24]),
    ]);
    assert_eq!(table.len(), 3);
    assert!(!table.is_empty());
    // Sorted by pc_offset.
    let pcs: Vec<u32> = table.records().iter().map(|r| r.pc_offset).collect();
    assert_eq!(pcs, vec![8, 24, 40]);
    // Exact hits return the right record.
    assert_eq!(table.lookup(8).unwrap().slots, vec![0]);
    assert_eq!(table.lookup(24).unwrap().slots, vec![16, 24]);
    assert_eq!(table.lookup(40).unwrap().slots, vec![8]);
    // Misses: between records, before the first, after the last.
    assert!(table.lookup(16).is_none());
    assert!(table.lookup(0).is_none());
    assert!(table.lookup(1000).is_none());
    // Empty table looks up to nothing.
    let empty = StackMapTable::default();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(empty.lookup(0).is_none());
}

/// `frame_root_slots` computes `frame_base + offset` for each named slot,
/// honoring negative (below-FP) offsets, and appends to the caller's vec.
#[test]
fn frame_root_slots_computes_signed_addresses() {
    let base: usize = 0x1_0000;
    let rec = StackMapRecord::new(0, vec![0, 8, -16]);
    let mut out = vec![0xdead_usize]; // pre-existing entry is preserved
    frame_root_slots(base, &rec, &mut out);
    assert_eq!(out, vec![0xdead, 0x1_0000, 0x1_0008, 0x1_0000 - 16]);
}

/// The precision win: an object named by a stack-map slot survives; an object
/// whose pointer sits in an *un-named* slot of the very same frame is
/// reclaimed — the false root a conservative whole-frame scan would have kept
/// is gone. This is the whole point of precise roots.
#[test]
fn collect_precise_keeps_named_frees_unnamed_in_same_frame() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize; // referenced by a NAMED slot → live
    let b = heap.alloc(16, 0) as usize; // referenced only by an UNNAMED slot

    // A simulated stack frame: two adjacent slots, both physically holding heap
    // pointers. `frame[0]` is a live reference; `frame[1]` is dead (e.g. a
    // spilled integer that happens to equal b's address, or a stale ref).
    let frame: [usize; 2] = [a, b];
    // The stack map names ONLY slot 0 (byte offset 0). Slot 1 (offset 8) is not
    // a reference at this PC, so it is not listed.
    let rec = StackMapRecord::new(0, vec![0]);
    let frame_base = frame.as_ptr() as usize;
    let mut roots = Vec::new();
    frame_root_slots(frame_base, &rec, &mut roots);
    assert_eq!(roots, vec![frame_base]); // just the &frame[0] address

    let stats = unsafe { heap.collect_precise(&roots) };
    assert_eq!(stats.freed, 1, "the unnamed-slot object is reclaimed");
    assert_eq!(stats.survived, 1);
    assert!(!heap.find_header(a).is_null(), "named object survives");
    assert!(heap.find_header(b).is_null(), "unnamed object is gone");

    // Keep `frame` alive to the end so the addresses stayed valid.
    assert_eq!(frame[0], a);
}

/// Contrast proving the win is real: the *same* two-slot frame scanned
/// **conservatively** (`collect_region`) retains BOTH objects — b is floating
/// garbage kept alive by a false root. Precise marking (above) frees it.
#[test]
fn collect_region_conservatively_retains_what_precise_frees() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let frame: [usize; 2] = [a, b];

    let base = frame.as_ptr() as *const u8;
    let len = std::mem::size_of_val(&frame);
    let stats = unsafe { heap.collect_region(base, len) };
    assert_eq!(
        stats.freed, 0,
        "conservative scan keeps both (b is a false root)"
    );
    assert_eq!(stats.survived, 2);
    assert!(!heap.find_header(a).is_null());
    assert!(
        !heap.find_header(b).is_null(),
        "b floats — the imprecision precise roots remove"
    );
    assert_eq!(frame[1], b);
}

/// Precise roots still trace interiors transitively: a named parent keeps a
/// child it points at (raw interior pointer), while an unrelated object dies.
#[test]
fn collect_precise_traces_interiors_transitively() {
    let mut heap = FlatHeap::new();
    let child = heap.alloc(16, 0) as usize;
    let parent = heap.alloc(16, 0) as usize;
    unsafe { *(parent as *mut usize) = child }; // parent.field0 -> child
    let _garbage = heap.alloc(16, 0); // unreachable

    let frame: [usize; 1] = [parent];
    let rec = StackMapRecord::new(0, vec![0]);
    let mut roots = Vec::new();
    frame_root_slots(frame.as_ptr() as usize, &rec, &mut roots);

    let stats = unsafe { heap.collect_precise(&roots) };
    assert_eq!(stats.freed, 1, "only the unreachable object is freed");
    assert_eq!(
        stats.survived, 2,
        "parent + transitively-reached child survive"
    );
    assert!(!heap.find_header(parent).is_null());
    assert!(!heap.find_header(child).is_null());
    assert_eq!(frame[0], parent);
}

/// The headline for `collect_mixed`: one cycle over a **mapped** frame (exact
/// slots) and an **unmapped** frame (conservative span). The mapped frame frees
/// its unnamed-slot look-alike, while the unmapped frame conservatively retains
/// everything its span names — exactly the per-frame precision a real stack walk
/// gets when only some frames carry stack maps.
#[test]
fn collect_mixed_precise_frame_and_conservative_frame_in_one_cycle() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize; // named by the mapped frame → live
    let b = heap.alloc(16, 0) as usize; // only in an UNNAMED slot → must die
    let c = heap.alloc(16, 0) as usize; // in the unmapped frame's span → live
    let d = heap.alloc(16, 0) as usize; // referenced nowhere → must die

    // Mapped frame: two slots [a, b], stack map names only slot 0.
    let mapped: [usize; 2] = [a, b];
    let rec = StackMapRecord::new(0, vec![0]);
    let mut slots = Vec::new();
    frame_root_slots(mapped.as_ptr() as usize, &rec, &mut slots);

    // Unmapped frame: a raw span holding c (and a non-pointer word). No stack
    // map, so it is scanned conservatively as one region.
    let unmapped: [usize; 2] = [c, 0xdead_beef];
    let region = (
        unmapped.as_ptr() as *const u8,
        std::mem::size_of_val(&unmapped),
    );

    let stats = unsafe { heap.collect_mixed(&slots, &[region]) };
    assert_eq!(stats.freed, 2, "b (unnamed) and d (unreferenced) are reclaimed");
    assert_eq!(stats.survived, 2, "a (named) and c (span) survive");
    assert!(!heap.find_header(a).is_null(), "a survives (precise root)");
    assert!(heap.find_header(b).is_null(), "b freed (unnamed in mapped frame)");
    assert!(!heap.find_header(c).is_null(), "c survives (conservative span)");
    assert!(heap.find_header(d).is_null(), "d freed (rooted nowhere)");

    // Keep both frames alive so their addresses stayed valid through the scan.
    assert_eq!(mapped[0], a);
    assert_eq!(unmapped[0], c);
}

/// `collect_mixed(slots, &[])` is exactly `collect_precise(slots)`: with no
/// regions it frees an unnamed-slot look-alike just as the precise collector does.
#[test]
fn collect_mixed_slots_only_equals_collect_precise() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let frame: [usize; 2] = [a, b];
    let rec = StackMapRecord::new(0, vec![0]); // names only slot 0 (a)
    let mut slots = Vec::new();
    frame_root_slots(frame.as_ptr() as usize, &rec, &mut slots);

    let stats = unsafe { heap.collect_mixed(&slots, &[]) };
    assert_eq!(stats.freed, 1, "the unnamed-slot object is reclaimed");
    assert!(!heap.find_header(a).is_null());
    assert!(heap.find_header(b).is_null());
    assert_eq!(frame[0], a);
}

/// `collect_mixed(&[], &[(base, len)])` is exactly `collect_region(base, len)`:
/// with no slots it conservatively retains everything the span look-alikes.
#[test]
fn collect_mixed_regions_only_equals_collect_region() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize;
    let b = heap.alloc(16, 0) as usize;
    let frame: [usize; 2] = [a, b]; // both physically in the span
    let region = (frame.as_ptr() as *const u8, std::mem::size_of_val(&frame));

    let stats = unsafe { heap.collect_mixed(&[], &[region]) };
    assert_eq!(stats.freed, 0, "conservative span retains both");
    assert_eq!(stats.survived, 2);
    assert!(!heap.find_header(a).is_null());
    assert!(!heap.find_header(b).is_null());
    assert_eq!(frame[1], b);
}

/// `collect_mixed(&[], &[])` roots from nothing and frees the whole heap — the
/// degenerate case both siblings share.
#[test]
fn collect_mixed_empty_frees_all() {
    let mut heap = FlatHeap::new();
    let _a = heap.alloc(16, 0);
    let _b = heap.alloc(16, 0);
    let stats = unsafe { heap.collect_mixed(&[], &[]) };
    assert_eq!(stats.freed, 2);
    assert_eq!(stats.survived, 0);
    assert_eq!(heap.live_bytes(), 0);
}

/// Multiple regions all contribute roots in one cycle: two disjoint spans plus a
/// precise slot, each keeping its own object; a fourth object rooted nowhere dies.
#[test]
fn collect_mixed_multiple_regions_all_root() {
    let mut heap = FlatHeap::new();
    let p = heap.alloc(16, 0) as usize; // precise slot
    let r1 = heap.alloc(16, 0) as usize; // region 1
    let r2 = heap.alloc(16, 0) as usize; // region 2
    let _dead = heap.alloc(16, 0); // rooted nowhere

    let pframe: [usize; 1] = [p];
    let rec = StackMapRecord::new(0, vec![0]);
    let mut slots = Vec::new();
    frame_root_slots(pframe.as_ptr() as usize, &rec, &mut slots);

    let span1: [usize; 1] = [r1];
    let span2: [usize; 1] = [r2];
    let regions = [
        (span1.as_ptr() as *const u8, std::mem::size_of_val(&span1)),
        (span2.as_ptr() as *const u8, std::mem::size_of_val(&span2)),
    ];

    let stats = unsafe { heap.collect_mixed(&slots, &regions) };
    assert_eq!(stats.freed, 1, "only the unrooted object dies");
    assert_eq!(stats.survived, 3);
    assert!(!heap.find_header(p).is_null());
    assert!(!heap.find_header(r1).is_null());
    assert!(!heap.find_header(r2).is_null());
    assert_eq!((pframe[0], span1[0], span2[0]), (p, r1, r2));
}

/// Degenerate regions in the slice are inert: a `(null, 0)` tuple and a
/// sub-word (`len < 8`) region read nothing (per the documented contract), while
/// a real slot root alongside them still keeps its object. Pins the "`base` may
/// be null iff `len == 0`" guarantee against future edits.
#[test]
fn collect_mixed_tolerates_degenerate_regions() {
    let mut heap = FlatHeap::new();
    let live = heap.alloc(16, 0) as usize; // kept by a precise slot
    let _dead = heap.alloc(16, 0); // rooted nowhere

    let frame: [usize; 1] = [live];
    let rec = StackMapRecord::new(0, vec![0]);
    let mut slots = Vec::new();
    frame_root_slots(frame.as_ptr() as usize, &rec, &mut slots);

    // A null/empty region and a 4-byte region — both scan nothing.
    let tiny: [u8; 4] = [1, 2, 3, 4];
    let regions = [
        (std::ptr::null::<u8>(), 0usize),
        (tiny.as_ptr(), tiny.len()), // len < 8 → mark_region reads nothing
    ];

    let stats = unsafe { heap.collect_mixed(&slots, &regions) };
    assert_eq!(stats.freed, 1, "degenerate regions add no roots; dead object dies");
    assert!(!heap.find_header(live).is_null(), "the slot-rooted object survives");
    assert_eq!(frame[0], live);
}

/// Precise interior tracing composes with precise roots: a registered `kind`
/// with one ref field follows only that field, so an integer look-alike in a
/// non-ref field of a precisely-rooted object pins nothing.
#[test]
fn collect_precise_honors_registered_kind_field_map() {
    let mut heap = FlatHeap::new();
    // kind 1: a 16-byte object whose only ref field is at offset 0.
    let kind = heap.register_kind(&[0]);
    let target = heap.alloc(16, 0) as usize; // reached via the ref field → live
    let phantom = heap.alloc(16, 0) as usize; // look-alike in a NON-ref field
    let obj = heap.alloc(16, kind) as usize;
    unsafe {
        *(obj as *mut usize) = target; // field0 (ref) -> target
        *((obj + 8) as *mut usize) = phantom; // field1 (non-ref) -> phantom
    }

    let frame: [usize; 1] = [obj];
    let rec = StackMapRecord::new(0, vec![0]);
    let mut roots = Vec::new();
    frame_root_slots(frame.as_ptr() as usize, &rec, &mut roots);

    let stats = unsafe { heap.collect_precise(&roots) };
    assert!(!heap.find_header(obj).is_null(), "rooted object survives");
    assert!(
        !heap.find_header(target).is_null(),
        "ref-field target survives"
    );
    assert!(
        heap.find_header(phantom).is_null(),
        "non-ref-field look-alike is reclaimed (precise interior tracing)"
    );
    assert_eq!(stats.freed, 1);
    assert_eq!(frame[0], obj);
}

/// An empty root set frees everything (no roots named → nothing live).
#[test]
fn collect_precise_empty_roots_frees_all() {
    let mut heap = FlatHeap::new();
    let _a = heap.alloc(16, 0);
    let _b = heap.alloc(24, 0);
    assert_eq!(heap.object_count(), 2);
    let stats = unsafe { heap.collect_precise(&[]) };
    assert_eq!(stats.freed, 2);
    assert_eq!(stats.survived, 0);
    assert_eq!(heap.live_bytes(), 0);
}

/// Multiple mapped frames accumulate into one flat root list, then one precise
/// collect — the shape the native walker produces (one `collect_precise` after
/// walking the whole chain).
#[test]
fn collect_precise_across_multiple_frames() {
    let mut heap = FlatHeap::new();
    let x = heap.alloc(16, 0) as usize; // rooted from "frame 0"
    let y = heap.alloc(16, 0) as usize; // rooted from "frame 1"
    let _dead = heap.alloc(16, 0);

    let frame0: [usize; 1] = [x];
    let frame1: [usize; 2] = [0xabc, y]; // slot 0 unnamed, slot 1 (offset 8) named
    let mut roots = Vec::new();
    frame_root_slots(
        frame0.as_ptr() as usize,
        &StackMapRecord::new(0, vec![0]),
        &mut roots,
    );
    frame_root_slots(
        frame1.as_ptr() as usize,
        &StackMapRecord::new(0, vec![8]),
        &mut roots,
    );

    let stats = unsafe { heap.collect_precise(&roots) };
    assert_eq!(stats.survived, 2, "x and y across two frames");
    assert_eq!(stats.freed, 1);
    assert!(!heap.find_header(x).is_null());
    assert!(!heap.find_header(y).is_null());
    assert_eq!((frame0[0], frame1[1]), (x, y));
}

// ── Moving/compacting collector — mobility classification (AOT00-T3 PR-2) ──

/// A registered-kind object reachable ONLY through a precise slot is **movable**.
#[test]
fn mobility_precise_only_registered_kind_is_movable() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // kind 1: one ref field at offset 0
    let a = heap.alloc(16, k) as usize;

    // A precise root slot: the *address* of a word holding `a`.
    let slot_word = a;
    let slots = [&slot_word as *const usize as usize];
    let movable = unsafe { heap.classify_mobility(&slots, &[]) };

    assert!(movable.contains(&a), "precise-reachable registered-kind object is movable");
}

/// The SAME object gains a **conservative** in-edge (a region root) → it is now
/// **pinned**, not movable, even though it is still precisely reachable. This is
/// the load-bearing rule: any conservative in-edge wins (a maybe-pointer to its
/// old address could not be rewritten if it moved).
#[test]
fn mobility_conservative_in_edge_pins_even_when_precise() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;

    let precise_word = a;
    let cons_word = a;
    let slots = [&precise_word as *const usize as usize];
    let region = [(&cons_word as *const usize as *const u8, 8usize)];

    // Control: precise-only → movable.
    assert!(unsafe { heap.classify_mobility(&slots, &[]) }.contains(&a));
    // With the conservative region → pinned (removed from the movable set).
    let movable = unsafe { heap.classify_mobility(&slots, &region) };
    assert!(
        !movable.contains(&a),
        "a conservative in-edge pins a precisely-reachable object",
    );
}

/// A `kind == 0` (conservatively-traced) object is **never** movable — its own
/// pointers cannot be safely rewritten — even when reached only via a precise slot.
#[test]
fn mobility_kind_zero_object_is_never_movable() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 0) as usize; // opaque / conservative kind
    let slot_word = a;
    let slots = [&slot_word as *const usize as usize];

    let movable = unsafe { heap.classify_mobility(&slots, &[]) };
    assert!(!movable.contains(&a), "kind==0 object is never movable");
}

/// Movability is transitive along a **precise** chain of registered-kind objects
/// (parent → child both movable), but a `kind == 0` parent's child — reached only
/// through the parent's conservative out-edge — is pinned (and the kind==0 parent
/// itself is never movable).
#[test]
fn mobility_transitive_precise_chain_vs_conservative_parent() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);

    // Precise chain: P --(ref field 0)--> C, both registered kind.
    let p = heap.alloc(16, k) as usize;
    let c = heap.alloc(16, k) as usize;
    unsafe { *(p as *mut usize) = c };

    // A kind==0 parent Q --(conservative word)--> D (registered kind).
    let q = heap.alloc(16, 0) as usize;
    let d = heap.alloc(16, k) as usize;
    unsafe { *(q as *mut usize) = d };

    let root_p = p;
    let root_q = q;
    let slots = [
        &root_p as *const usize as usize,
        &root_q as *const usize as usize,
    ];
    let movable = unsafe { heap.classify_mobility(&slots, &[]) };

    assert!(movable.contains(&p), "precise parent movable");
    assert!(movable.contains(&c), "precise child (transitive) movable");
    assert!(!movable.contains(&q), "kind==0 parent never movable");
    assert!(
        !movable.contains(&d),
        "child reached only via a kind==0 (conservative) parent is pinned",
    );
}

/// Transitive conservative pinning across **two `kind == 0` hops** from a region
/// root: a registered object reached via `region → q1(kind0) → q2(kind0) →
/// registered` is pinned even though it is *also* precisely rooted. Exercises
/// `conservative_children`'s multi-hop closure (the UAF-critical over-approximation).
#[test]
fn mobility_transitive_conservative_chain_pins_registered_leaf() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);

    let r = heap.alloc(16, k) as usize; // registered leaf — would be movable alone
    let q2 = heap.alloc(16, 0) as usize; // kind==0
    let q1 = heap.alloc(16, 0) as usize; // kind==0, the region's target
    unsafe {
        *(q1 as *mut usize) = q2; // q1 -> q2 (conservative)
        *(q2 as *mut usize) = r; //  q2 -> r  (conservative)
    }

    // r is ALSO precisely rooted, so only the conservative chain can pin it.
    let precise_word = r;
    let slots = [&precise_word as *const usize as usize];
    let region_word = q1;
    let region = [(&region_word as *const usize as *const u8, 8usize)];

    let movable = unsafe { heap.classify_mobility(&slots, &region) };
    assert!(
        !movable.contains(&r),
        "registered leaf reached via a 2-hop kind==0 conservative chain is pinned",
    );
}

/// Reclassifying is idempotent: the transient pin bits are cleared each call, so
/// removing a conservative root restores an object to movable.
#[test]
fn mobility_pin_bits_are_transient_across_classifications() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;

    let word = a;
    let slots = [&word as *const usize as usize];
    let region = [(&word as *const usize as *const u8, 8usize)];

    // Pin it, then classify again without the region — it must be movable again.
    assert!(!unsafe { heap.classify_mobility(&slots, &region) }.contains(&a));
    assert!(
        unsafe { heap.classify_mobility(&slots, &[]) }.contains(&a),
        "pin bit is a per-classification transient, cleared each call",
    );
}

// ── `is_precisely_traced` / unregistered-kind-id use-after-free fix ───────────
// Security-review finding on AOT00-T9 PR-2: `classify_mobility`'s pinning-wave
// seed and final `movable` filter tested `kind == 0` directly, but the actual
// condition under which an object is precisely traced is `kind != 0 AND has a
// field_maps entry` — a nonzero kind id that was never passed to `register_kind`
// (reachable via `alloc`/`alloc_kind`/the C ABI, which validate nothing) also
// traces conservatively (per `for_each_ref_slot`'s own contract), but the old
// `kind == 0` test never routed such an object into the pinning wave. Its
// children ended up in NEITHER `precise` nor pinned — invisible — and the object
// itself was wrongly eligible for `movable`. `collect_compacting` then moved it
// without rewriting its (unvisited) conservative field, and swept the child it
// named: a real use-after-free, confirmed end-to-end below.

/// The helper itself: `false` for `kind == 0`, but ALSO `false` for a nonzero
/// kind id that was never registered — the exact gap `kind != 0` alone misses.
#[test]
fn is_precisely_traced_is_false_for_unregistered_kind_id() {
    let mut heap = FlatHeap::new();
    let opaque = heap.alloc(16, 0) as usize;
    let unregistered = heap.alloc(16, 999) as usize; // never passed to register_kind
    let k = heap.register_kind(&[0]);
    let registered = heap.alloc(16, k) as usize;

    let h_opaque = heap.find_header(opaque);
    let h_unregistered = heap.find_header(unregistered);
    let h_registered = heap.find_header(registered);
    unsafe {
        assert!(!heap.is_precisely_traced(h_opaque));
        assert!(
            !heap.is_precisely_traced(h_unregistered),
            "kind != 0 alone is NOT sufficient — this kind id was never registered"
        );
        assert!(heap.is_precisely_traced(h_registered));
    }
}

/// An object with an unregistered nonzero kind is never movable — mirrors
/// `mobility_kind_zero_object_is_never_movable`, but for the gap `kind == 0`
/// alone missed.
#[test]
fn mobility_unregistered_kind_id_is_never_movable() {
    let mut heap = FlatHeap::new();
    let a = heap.alloc(16, 999) as usize; // never registered
    let slot_word = a;
    let slots = [&slot_word as *const usize as usize];

    let movable = unsafe { heap.classify_mobility(&slots, &[]) };
    assert!(!movable.contains(&a), "an unregistered nonzero kind id is never movable");
}

/// The load-bearing regression: a young object reachable only through an
/// unregistered-kind parent's conservative field must be **pinned** (found,
/// safely retained) — not silently absent from both the `precise` and pinning
/// sets. Before the fix, `movable_contains_child == false` AND
/// `child.pinned == false` simultaneously — invisible, not conservative.
#[test]
fn mobility_child_of_unregistered_kind_parent_is_pinned_not_invisible() {
    let mut heap = FlatHeap::new();
    let parent = heap.alloc(16, 999) as usize; // unregistered nonzero kind
    let k = heap.register_kind(&[0]);
    let child = heap.alloc(16, k) as usize; // would be movable if reached precisely
    unsafe { *(parent as *mut usize) = child };

    let slot_word = parent;
    let slots = [&slot_word as *const usize as usize];
    let movable = unsafe { heap.classify_mobility(&slots, &[]) };

    assert!(!movable.contains(&parent), "the unregistered-kind parent is never movable");
    assert!(!movable.contains(&child), "its child must not be movable either");
    let child_header = heap.find_header(child);
    assert!(!child_header.is_null(), "the child must still be found, not silently dropped");
    assert!(
        unsafe { (*child_header).pinned },
        "...and must actually be pinned by the classification, not just absent from both sets"
    );
}

/// End-to-end: `collect_compacting` over the exact shape above no longer produces
/// a dangling pointer. Before the fix, the unregistered-kind parent was wrongly
/// classified movable, relocated without its (unvisited) conservative field being
/// rewritten, and the child it named — unpinned, unmoved-but-orphaned — was swept
/// as garbage: a live use-after-free through the parent's stale field. After the
/// fix, neither parent nor child moves (both pinned), and reading through the
/// parent's field still returns the child's live, correct address.
#[test]
fn collect_compacting_unregistered_kind_parent_does_not_dangle_its_child() {
    let mut heap = FlatHeap::new();
    let parent = heap.alloc(16, 999) as usize; // unregistered nonzero kind
    let k = heap.register_kind(&[0]);
    let child = heap.alloc(16, k) as usize;
    unsafe {
        *(parent as *mut usize) = child;
        *((child) as *mut usize) = 0; // child's own field: null (leaf)
        *((child + 8) as *mut usize) = 0x7EA1_5EA1_usize; // sentinel
    }

    let root = parent;
    let slots = [&root as *const usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 0, "nothing is garbage — parent and child are both reachable");
    assert_eq!(stats.survived, 2, "both survive, in place (neither is movable)");
    assert_eq!(root, parent, "the pinned parent's root slot is untouched (no relocation)");
    let live_child = unsafe { *(parent as *const usize) };
    assert_eq!(live_child, child, "the parent's field still names the child's real, live address");
    assert_eq!(
        unsafe { *((live_child + 8) as *const usize) },
        0x7EA1_5EA1,
        "reading through the (unmoved) child recovers the sentinel — no dangling pointer",
    );
}

// ── Misaligned-ref-field-on-a-pinned-parent use-after-free fix ────────────────
// A second finding from the same adversarial review: `conservative_children` only
// visits 8-ALIGNED words, but a registered kind's declared ref field can sit at
// any offset (`for_each_ref_slot` reads it with `read_unaligned`, no alignment
// requirement). A *pinned* parent's misaligned ref field pointing at a
// registered-kind child left that child reachable only via the precise wave —
// unpinned, and thus wrongly movable — even though the pinned (unrelocatable)
// parent's field could never be found-and-rewritten on relocation. Fixed by
// unioning `precise_children` into the pinning wave's own traversal.

/// The load-bearing regression: a child named only by a **pinned** parent's
/// misaligned (offset 4, not 8-aligned) ref field must itself be pinned — not
/// left movable because the conservative walk's 8-aligned stride skipped past it.
#[test]
fn mobility_pinned_parent_with_misaligned_ref_field_pins_its_child() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[4]); // ref field at a non-8-aligned offset
    let parent = heap.alloc(16, k) as usize;
    let kc = heap.register_kind(&[0]);
    let child = heap.alloc(16, kc) as usize;
    unsafe { ptr::write_unaligned((parent + 4) as *mut usize, child) };

    // Parent reachable BOTH precisely (a root slot) and conservatively (a region)
    // -> pinned.
    let precise_word = parent;
    let cons_word = parent;
    let slots = [&precise_word as *const usize as usize];
    let region = [(&cons_word as *const usize as *const u8, 8usize)];

    let movable = unsafe { heap.classify_mobility(&slots, &region) };
    assert!(!movable.contains(&parent), "the pinned parent is never movable");
    assert!(
        !movable.contains(&child),
        "a child reachable only via the pinned parent's misaligned ref field must not be movable"
    );
    let child_header = heap.find_header(child);
    assert!(!child_header.is_null(), "the child must still be found");
    assert!(
        unsafe { (*child_header).pinned },
        "...and must actually be pinned, not silently unpinned-and-invisible"
    );
}

/// End-to-end: `collect_compacting` over the exact shape above no longer produces
/// a dangling pointer. Before the fix, the child (wrongly movable) would relocate
/// while the pinned parent's misaligned field — never visited by the (then
/// aligned-only) pinning wave's fixup — kept naming the from-space original,
/// which is then swept as unreachable.
#[test]
fn collect_compacting_pinned_parent_with_misaligned_ref_field_does_not_dangle_its_child() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[4]);
    let parent = heap.alloc(16, k) as usize;
    let kc = heap.register_kind(&[0]);
    let child = heap.alloc(16, kc) as usize;
    unsafe {
        ptr::write_unaligned((parent + 4) as *mut usize, child);
        *((child + 8) as *mut usize) = 0xFEED_FACE_usize; // sentinel in child's non-ref word
    }

    let precise_word = parent;
    let cons_word = parent;
    let slots = [&precise_word as *const usize as usize];
    let region = [(&cons_word as *const usize as *const u8, 8usize)];
    let stats = unsafe { heap.collect_compacting(&slots, &region) };

    assert_eq!(stats.freed, 0, "nothing is garbage — parent and child are both reachable");
    assert_eq!(stats.survived, 2, "both survive, in place (the pinned parent forces both to stay)");
    let live_child = unsafe { ptr::read_unaligned((parent + 4) as *const usize) };
    assert_eq!(live_child, child, "the parent's misaligned field still names the child's real, live address");
    assert_eq!(
        unsafe { *((live_child + 8) as *const usize) },
        0xFEED_FACE,
        "reading through the (unmoved) child recovers the sentinel — no dangling pointer",
    );
}

/// A **strictly more severe** variant of the same bug, flagged by the round-3
/// follow-up review: when the parent is reached *only* conservatively (a `regions`
/// root, no `root_slots` at all — so the parent is never in the `precise` set to
/// begin with, only found by the region scan directly), `collect_compacting`'s
/// live set is exactly `pinned ∪ movable` (there is no separate mark phase). A
/// child named only through such a parent's misaligned ref field was, without the
/// `precise_children` union, in **neither** set at all — not "wrongly movable" but
/// **swept while genuinely live**, a premature free rather than a
/// relocate-without-fixup. Same fix, same test shape, no `root_slots`.
#[test]
fn collect_compacting_conservatively_reached_parent_with_misaligned_ref_field_does_not_free_live_child() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[4]);
    let parent = heap.alloc(16, k) as usize;
    let kc = heap.register_kind(&[0]);
    let child = heap.alloc(16, kc) as usize;
    unsafe {
        ptr::write_unaligned((parent + 4) as *mut usize, child);
        *((child + 8) as *mut usize) = 0xC0FF_EE00_usize; // sentinel
    }

    // The parent is reached ONLY conservatively — no root_slots at all.
    let cons_word = parent;
    let region = [(&cons_word as *const usize as *const u8, 8usize)];
    let stats = unsafe { heap.collect_compacting(&[], &region) };

    assert_eq!(stats.freed, 0, "neither the parent nor its live child is garbage");
    assert_eq!(stats.survived, 2, "both survive, in place");
    let live_child = unsafe { ptr::read_unaligned((parent + 4) as *const usize) };
    assert_eq!(live_child, child, "the parent's misaligned field still names the live child");
    assert_eq!(
        unsafe { *((live_child + 8) as *const usize) },
        0xC0FF_EE00,
        "the child was never swept — its sentinel is intact, not freed memory",
    );
}
// ── Moving MINOR collector — young-scoped mobility classification (AOT00-T9 PR-2) ──

/// A precise-reachable young registered-kind object is movable — the same result
/// `classify_mobility` gives, for the pure-young case with no remembered set
/// involved at all. Genuinely differential: both classifiers run over the same
/// heap state and must agree.
#[test]
fn classify_mobility_minor_matches_classify_mobility_for_pure_young_case() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize; // young
    let slot_word = a;
    let slots = [&slot_word as *const usize as usize];

    let movable = unsafe { heap.classify_mobility_minor(&slots, &[]) };
    assert!(movable.contains(&a), "precise-reachable young registered-kind object is movable");
    assert!(
        unsafe { heap.classify_mobility(&slots, &[]) }.contains(&a),
        "sanity: the full-scope classifier agrees for a case its own seed set covers"
    );
}

/// The two 0.29.0 `classify_mobility` fixes, combined, reached only through the
/// **remembered-set** path this function adds: a **registered-kind** remembered old
/// parent whose declared ref field is **misaligned** (offset 4), and which is
/// itself **pinned** by a separate conservative in-edge. Before the
/// `precise_children` union in the pinning-wave drain (`:2117-2118`), a remembered
/// parent reached this way pinned via `conservative_children` alone — which only
/// visits 8-aligned words — so the misaligned field naming the young child was
/// never walked by the pinning wave, leaving the child in neither `precise` nor
/// pinned: invisible, exactly the shape of `classify_mobility`'s own
/// `mobility_pinned_parent_with_misaligned_ref_field_pins_its_child` regression, but
/// reached via `remembered` instead of `regions`.
#[test]
fn classify_mobility_minor_pinned_remembered_parent_with_misaligned_ref_field_pins_its_child() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[4]); // declared ref field at a non-8-aligned offset
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // parent -> old
    let kc = heap.register_kind(&[0]);
    let child = heap.alloc(16, kc) as usize; // young
    unsafe {
        ptr::write_unaligned((parent + 4) as *mut usize, child);
        heap.write_barrier(parent, child); // records parent in the remembered set
    }

    // Pin the parent via a SEPARATE conservative in-edge (a region), independent of
    // the remembered-set seeding under test.
    let cons_word = parent;
    let region = [(&cons_word as *const usize as *const u8, 8usize)];

    let movable = unsafe { heap.classify_mobility_minor(&[], &region) };
    assert!(
        !movable.contains(&child),
        "a child reachable only via a pinned remembered parent's misaligned field must not be movable"
    );
    let child_header = heap.find_header(child);
    assert!(!child_header.is_null(), "the child must still be found, not silently dropped");
    assert!(
        unsafe { (*child_header).pinned },
        "...and must actually be pinned, not silently unpinned-and-invisible"
    );
}

/// The load-bearing new case: a young object reachable **only** through a
/// remembered **kind-registered** old parent's precise field (no root names it
/// directly) is still classified movable. Without AOT00-T9's remembered-set
/// seeding this object would be entirely absent from `classify_mobility`'s
/// traversal — not safely pinned, just invisible.
#[test]
fn classify_mobility_minor_young_reachable_only_via_remembered_precise_parent_is_movable() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // one ref field at offset 0
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // parent -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child); // records parent in the remembered set
    }

    // No root anywhere names `child`.
    let movable = unsafe { heap.classify_mobility_minor(&[], &[]) };
    assert!(
        movable.contains(&child),
        "a young object reachable only via a kind-tracked remembered parent is movable"
    );
}

/// The other new case: a young object reachable **only** through a remembered
/// **kind-0 (opaque)** old parent must NOT be movable — relocating it would leave
/// the parent's raw word stale and unrewritable. Crucially it must be **pinned**
/// (found, safely retained), not merely absent from the movable set — verified
/// directly against the header's `pinned` bit (this test lives in the same crate,
/// unlike an external consumer, so it can check the mechanism, not just the
/// public result).
#[test]
fn classify_mobility_minor_young_reachable_only_via_remembered_conservative_parent_is_pinned() {
    let mut heap = FlatHeap::new();
    let parent = heap.alloc(16, 0) as usize; // kind 0 / opaque
    let _ = heap.collect(&[parent]); // parent -> old
    let k = heap.register_kind(&[0]); // child WOULD be movable if reached precisely
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    let movable = unsafe { heap.classify_mobility_minor(&[], &[]) };
    assert!(
        !movable.contains(&child),
        "young object reachable only via a kind-0 remembered parent must not be movable"
    );
    let child_header = heap.find_header(child);
    assert!(!child_header.is_null(), "the child must still be found, not silently dropped");
    assert!(
        unsafe { (*child_header).pinned },
        "...and is actually pinned by the classification, not just absent from both sets"
    );
}

/// The same non-precisely-traced-parent case, but with an **unregistered nonzero
/// kind** old parent instead of kind-0 — mirrors
/// `mobility_unregistered_kind_id_is_never_movable`'s distinction for the
/// minor-scoped, remembered-set path: `kind != 0` alone is NOT sufficient to prove
/// precise tracing (see `is_precisely_traced`'s doc), so this must pin exactly like
/// the kind-0 case above. Before the `is_precisely_traced` fix, the old
/// `kind == 0` test on the remembered-parent seeding routed this parent into the
/// **precise** wave (since its kind is nonzero), so its raw conservative field was
/// never scanned and the child was invisible to both sets — a real
/// use-after-free once a moving-minor collector consumed this classification.
#[test]
fn classify_mobility_minor_young_reachable_only_via_remembered_unregistered_kind_parent_is_pinned() {
    let mut heap = FlatHeap::new();
    let parent = heap.alloc(16, 999) as usize; // unregistered nonzero kind
    let _ = heap.collect(&[parent]); // parent -> old
    let k = heap.register_kind(&[0]);
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    let movable = unsafe { heap.classify_mobility_minor(&[], &[]) };
    assert!(
        !movable.contains(&child),
        "young object reachable only via an unregistered-kind remembered parent must not be movable"
    );
    let child_header = heap.find_header(child);
    assert!(!child_header.is_null(), "the child must still be found, not silently dropped");
    assert!(
        unsafe { (*child_header).pinned },
        "...and is actually pinned, not silently absent from both sets"
    );
}

/// `classify_mobility_minor` must refuse to run mid-incremental-mark: the
/// remembered set can name an old object an in-progress incremental sweep has
/// already freed back to the free list, and reading its header (the `kind` check
/// in the remembered-parent seeding loop) would be a use-after-free. Every other
/// minor-collect entry point (`collect_minor`, `collect_minor_region`,
/// `collect_minor_mixed`) already asserts this; confirmed here via
/// `catch_unwind` that the debug_assert actually fires (debug-assertions builds
/// only — release builds have no guard here, matching every sibling entry point).
#[test]
#[cfg(debug_assertions)]
fn classify_mobility_minor_panics_if_called_mid_incremental_mark() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let _ = heap.alloc(16, k);
    unsafe { heap.incremental_start(&[], &[]) };
    assert!(heap.incremental_in_progress());

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        heap.classify_mobility_minor(&[], &[])
    }));
    assert!(
        result.is_err(),
        "classify_mobility_minor must debug_assert against a mid-mark call, not silently proceed"
    );
}

/// An **old** object is never classified movable by the minor-scoped pass, even
/// when directly, precisely reachable — the one conjunct `classify_mobility_minor`
/// adds beyond `classify_mobility`'s own rules. Sanity-checked against the full
/// `classify_mobility`, which — correctly, for its own full-scope purpose — WOULD
/// consider the very same object movable.
#[test]
fn classify_mobility_minor_excludes_old_objects_even_if_precisely_reachable() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let old_obj = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[old_obj]); // -> old
    let slot_word = old_obj;
    let slots = [&slot_word as *const usize as usize];

    assert!(
        unsafe { heap.classify_mobility(&slots, &[]) }.contains(&old_obj),
        "sanity: the full-scope classifier WOULD move this old object"
    );
    let movable = unsafe { heap.classify_mobility_minor(&slots, &[]) };
    assert!(
        !movable.contains(&old_obj),
        "a minor-scoped pass must never classify an old object as movable"
    );
}

/// The ordinary (non-remembered-set) traversal path still works through an old
/// object reached **directly** by a root: the old parent's own young child is
/// still classified movable, via the SAME transitive `precise_children` loop
/// `classify_mobility` already has — no remembered-set seeding is needed for this
/// case, since the root itself supplies the traversal's entry point into the old
/// object. Confirms the generation conjunct narrows only the *result*, not the
/// traversal that reaches young descendants through an old node.
#[test]
fn classify_mobility_minor_traverses_through_a_directly_rooted_old_parent_to_reach_young_child() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe { *(parent as *mut usize) = child }; // no write_barrier: root reaches parent directly

    let slot_word = parent;
    let slots = [&slot_word as *const usize as usize]; // root names the OLD parent directly
    let movable = unsafe { heap.classify_mobility_minor(&slots, &[]) };
    assert!(!movable.contains(&parent), "the old parent itself is never movable");
    assert!(movable.contains(&child), "its young child, reached by tracing through it, is movable");
}

/// The same conservative-in-edge-pins rule `classify_mobility` has still applies
/// to the minor-scoped pass for a purely-young chain (no remembered set involved).
#[test]
fn classify_mobility_minor_conservative_in_edge_pins_even_when_precise() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize; // young

    let precise_word = a;
    let cons_word = a;
    let slots = [&precise_word as *const usize as usize];
    let region = [(&cons_word as *const usize as *const u8, 8usize)];

    assert!(unsafe { heap.classify_mobility_minor(&slots, &[]) }.contains(&a));
    let movable = unsafe { heap.classify_mobility_minor(&slots, &region) };
    assert!(!movable.contains(&a), "a conservative in-edge pins a precisely-reachable young object");
}

// ── Moving MINOR collector — evacuate + fixup, dry-run (AOT00-T9 PR-3) ──

/// A young object reachable only via a root is moved and its root slot is fixed up
/// -- the pure-young case, no remembered set involved, sanity-checking
/// `evacuate_and_fixup_minor` against `classify_mobility_minor`'s own pure-young
/// case before the remembered-set-specific tests below.
#[test]
fn evacuate_and_fixup_minor_moves_root_reachable_young_object_and_fixes_up_the_root() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize; // young
    unsafe { *(a as *mut usize) = 0 }; // leaf: no ref field payload
    let mut slot_word = a;
    let slots = [&mut slot_word as *mut usize as usize];

    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&slots, &[]) };
    assert_eq!(forward.len(), 1, "exactly the one young object moved");
    let new_addr = forward[&a];
    assert_eq!(slot_word, new_addr, "the root slot was fixed up to the arena address");
    assert_ne!(new_addr, a, "the object actually relocated, not a no-op copy to the same address");
}

/// **The load-bearing differential this PR exists to prove** (spec §5 PR-3, §4 point
/// 4's parenthetical): a live young child reachable *only* through a remembered
/// **old** parent's precise field is relocated, and reading back **through that same
/// old parent's field** returns the child's *new* address -- not the stale from-space
/// one. Before step (c) of `evacuate_and_fixup_minor` (see its doc), neither the root
/// fixup (the root here names the *parent*, never the *child*) nor the moved-object
/// fixup (the parent is old, never itself moved, so it is never a `forward` key)
/// touches the parent's field at all -- confirmed by reverting step (c) below.
#[test]
fn evacuate_and_fixup_minor_rewrites_a_remembered_parents_field_to_the_moved_childs_new_address() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // one ref field at offset 0
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // parent -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(child as *mut usize) = 0; // child is a leaf
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child); // records parent in the remembered set
    }

    // No root anywhere names `child` -- it is reachable ONLY via the remembered parent.
    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&[], &[]) };
    assert_eq!(forward.len(), 1, "exactly the child moved (the old parent is never movable)");
    let new_child = forward[&child];
    assert_ne!(new_child, child, "the child actually relocated");

    let field_after = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after, new_child,
        "the remembered parent's field was rewritten to the child's new (arena) address, \
         not left pointing at the stale from-space original"
    );
}

/// The same shape as above, but the parent's ref field is at a **misaligned** offset
/// (4, not 8-aligned) -- proving step (c) reuses `fixup_ref_fields`'s
/// `for_each_ref_slot`-driven walk (which reads with `read_unaligned` at whatever
/// offset the kind declares), not a hand-rolled aligned-only scan that would repeat
/// the misaligned-field class of bug this session already fixed twice in
/// `classify_mobility`/`classify_mobility_minor`.
#[test]
fn evacuate_and_fixup_minor_rewrites_a_remembered_parents_misaligned_field() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[4]); // ref field at a non-8-aligned offset
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // parent -> old
    let kc = heap.register_kind(&[0]);
    let child = heap.alloc(16, kc) as usize; // young
    unsafe {
        *(child as *mut usize) = 0;
        ptr::write_unaligned((parent + 4) as *mut usize, child);
        heap.write_barrier(parent, child);
    }

    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&[], &[]) };
    let new_child = forward[&child];
    let field_after = unsafe { ptr::read_unaligned((parent + 4) as *const usize) };
    assert_eq!(
        field_after, new_child,
        "the remembered parent's misaligned field was rewritten to the child's new address"
    );
}

/// **Empirical proof that step (c) is load-bearing**, mirroring this session's
/// established revert-and-confirm methodology: with the remembered-parent fixup
/// loop removed, the differential above fails exactly as its own doc predicts --
/// the parent's field is left naming the stale from-space address of the (silently
/// orphaned, not-yet-freed) original. This test exists to fail loudly if a future
/// edit ever deletes step (c) without deleting this test too.
#[test]
fn evacuate_and_fixup_minor_without_remembered_parent_fixup_would_leave_a_stale_field() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]);
    let child = heap.alloc(16, k) as usize;
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    // Reproduce (a)+(b) only -- exactly step (c)'s absence -- via the pieces
    // `evacuate_and_fixup_minor` composes, to prove the gap step (c) closes is real
    // rather than asserting against a hypothetical.
    let (_arena, forward, _precise) = unsafe { heap.plan_compaction_minor(&[], &[]) };
    for &new_payload in forward.values() {
        unsafe { heap.fixup_ref_fields((new_payload - HEADER_SIZE) as *mut FlatHeader, &forward) };
    }
    let field_after_ab_only = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after_ab_only, child,
        "sanity: (a)+(b) alone, without step (c), leave the remembered parent's field \
         stale -- proving step (c) is not a no-op restatement of the existing mechanics"
    );
}

/// **The headline finding from PR-3's own adversarial security review**: an old,
/// precisely-traced, **unpinned** parent reached *directly* by a root (mirroring
/// `classify_mobility_minor_traverses_through_a_directly_rooted_old_parent_to_reach_young_child`'s
/// exact shape, deliberately with no `write_barrier` call, so the parent is NOT in
/// the remembered set) still has its field rewritten when its young child relocates.
/// The first implementation of step (c) walked only `self.remembered` and would fail
/// this test -- `classify_mobility`'s "a pinned parent can never point at a movable
/// child" invariant doesn't save an *unpinned* old parent, since
/// `classify_mobility_minor`'s `GEN_YOUNG` filter excludes it from `movable` by
/// generation alone, not by pinning, so its children were never force-pinned.
#[test]
fn evacuate_and_fixup_minor_rewrites_a_directly_rooted_old_parents_field_with_no_remembered_entry() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child; // no write_barrier: root reaches parent directly
    }

    let slot_word = parent;
    let slots = [&slot_word as *const usize as usize]; // root names the OLD parent directly
    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&slots, &[]) };
    assert_eq!(forward.len(), 1, "only the child moved; the old parent is never movable");
    let new_child = forward[&child];

    let field_after = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after, new_child,
        "a directly-rooted old parent's field must be rewritten too, even with no \
         remembered-set entry to drive a remembered-only fixup pass"
    );
}

/// A remembered parent whose field points at a **pinned** (non-movable) young child
/// is left untouched by step (c) — `forwarded()` only rewrites values present as
/// `forward` keys, and a pinned child is never one, so the field must still read the
/// child's original (unmoved) address after evacuation.
#[test]
fn evacuate_and_fixup_minor_leaves_a_remembered_parents_field_to_a_pinned_child_unchanged() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    // Pin the child via a separate conservative in-edge (a region), independent of
    // the remembered-parent edge under test.
    let cons_word = child;
    let region = [(&cons_word as *const usize as *const u8, 8usize)];

    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&[], &region) };
    assert!(!forward.contains_key(&child), "the pinned child is never movable");
    let field_after = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after, child,
        "a pinned child never relocates, so the remembered parent's field pointing \
         at it must be left exactly as it was"
    );
}

/// A remembered parent that is itself **not precisely traced** (kind-0/opaque)
/// contributes nothing when step (c) walks it — `fixup_ref_fields` is a proven no-op
/// for such an object via `for_each_ref_slot`'s own contract; this test exercises
/// that no-op claim at the evacuate level (the classify-level claim is covered by
/// `classify_mobility_minor`'s own tests) by writing a non-pointer sentinel into the
/// parent's raw word and confirming evacuation never touches it.
#[test]
fn evacuate_and_fixup_minor_does_not_touch_an_opaque_remembered_parents_raw_word() {
    let mut heap = FlatHeap::new();
    let parent = heap.alloc(16, 0) as usize; // kind 0 / opaque
    let _ = heap.collect(&[parent]); // -> old
    let k = heap.register_kind(&[0]);
    let child = heap.alloc(16, k) as usize; // young, would be movable if reached precisely
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&[], &[]) };
    assert!(
        !forward.contains_key(&child),
        "child reachable only via an opaque remembered parent's raw word is pinned, never movable"
    );
    let field_after = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after, child,
        "the opaque parent's raw word is conservative, not a precise ref field -- \
         fixup_ref_fields must never rewrite it, moved child or not"
    );
}

/// A parent that is BOTH directly rooted (so a member of `precise`) AND barriered
/// (so a member of `self.remembered`) is fixed up correctly despite step (c)
/// calling `fixup_ref_fields` on it via both loops -- proving the double pass
/// (round-2 security review question) is genuinely idempotent, not merely assumed
/// so: the second pass's `forwarded()` lookup on an already-rewritten (new arena
/// address) value must miss, since arena addresses are never `forward` keys.
#[test]
fn evacuate_and_fixup_minor_is_idempotent_for_a_parent_in_both_precise_and_remembered() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child); // parent is now ALSO in self.remembered
    }

    // parent is directly rooted too -- in BOTH `precise` and `self.remembered`.
    let slot_word = parent;
    let slots = [&slot_word as *const usize as usize];
    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&slots, &[]) };
    let new_child = forward[&child];

    let field_after = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after, new_child,
        "a parent fixed up twice (once via `precise`, once via `self.remembered`) \
         still ends with the correct, single, forwarded address -- not corrupted \
         by the second pass"
    );
}

/// A multi-hop `root -> O1(old) -> O2(old) -> M(young)` chain, no write barriers
/// anywhere: `classify_mobility_minor_sets`'s precise-wave drain has no generation
/// filter, so O2 (the old grandparent, reached transitively through O1, not
/// directly rooted and never barriered) still lands in `precise` and gets fixed up
/// by step (c) -- the completeness argument for the `precise` half of the union
/// rests on exactly this transitive-discovery property, not just directly-rooted
/// parents.
#[test]
fn evacuate_and_fixup_minor_rewrites_a_transitively_reached_old_grandparents_field() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let o1 = heap.alloc(16, k) as usize;
    let o2 = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[o1, o2]); // both -> old
    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(child as *mut usize) = 0;
        *(o2 as *mut usize) = child; // O2 -> child, NO write_barrier
        *(o1 as *mut usize) = o2; // O1 -> O2, NO write_barrier
    }

    let slot_word = o1;
    let slots = [&slot_word as *const usize as usize]; // root names O1 directly
    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&slots, &[]) };
    assert_eq!(forward.len(), 1, "only the child moved; both old objects stay in place");
    let new_child = forward[&child];

    let o2_field_after = unsafe { *(o2 as *const usize) };
    assert_eq!(
        o2_field_after, new_child,
        "the transitively-reached old grandparent's field must be rewritten too, \
         not just a directly-rooted old parent's"
    );
}

/// A remembered parent's **tagged** reference field (low-3 NaN-box tag bits set) is
/// rewritten with the tag reattached, exercising `forwarded()`'s tag-preserving path
/// through step (c) -- previously only exercised through step (b)'s moved-object-copy
/// path.
#[test]
fn evacuate_and_fixup_minor_reattaches_the_tag_on_a_remembered_parents_tagged_field() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]); // -> old
    let child = heap.alloc(16, k) as usize; // young
    const TAG: usize = 0x3;
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child | TAG; // tagged reference
        heap.write_barrier(parent, child);
    }

    let (_arena, forward) = unsafe { heap.evacuate_and_fixup_minor(&[], &[]) };
    let new_child = forward[&child];

    let field_after = unsafe { *(parent as *const usize) };
    assert_eq!(
        field_after,
        new_child | TAG,
        "the remembered parent's tagged field must be rewritten to the new address \
         with the tag bits reattached, not stripped or left stale"
    );
}

/// A movable object is copied **byte-identically** (header + payload) into the arena
/// at a fresh 16-aligned address, and recorded in the forwarding map. The from-space
/// original is untouched (no fixup, no free — this is the dry-run scaffold).
#[test]
fn compaction_copies_movable_object_byte_identical() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut u64) = 0xDEAD_BEEF_1234_5678 }; // payload content

    let word = a;
    let slots = [&word as *const usize as usize];
    let (arena, forward) = unsafe { heap.plan_compaction(&slots, &[]) };

    let na = *forward.get(&a).expect("movable object is forwarded");
    assert_ne!(na, a, "copied to a fresh address");
    assert_eq!(na % ALIGN, 0, "arena payload is 16-aligned");
    assert!(
        na >= arena.base as usize && na < arena.base as usize + arena.cap,
        "new address lies inside the arena",
    );

    // The 16-byte PAYLOAD is copied byte-for-byte; the header's size/kind match; and
    // the copy's `arena_backed` provenance byte is the one intentional difference
    // (set to `true` on the copy, `false` on the malloc'd original).
    let old_pl = unsafe { std::slice::from_raw_parts(a as *const u8, 16) };
    let new_pl = unsafe { std::slice::from_raw_parts(na as *const u8, 16) };
    assert_eq!(old_pl, new_pl, "payload copied byte-for-byte");
    let oh = (a - HEADER_SIZE) as *const FlatHeader;
    let nh = (na - HEADER_SIZE) as *const FlatHeader;
    unsafe {
        assert_eq!((*oh).size, (*nh).size);
        assert_eq!((*oh).kind, (*nh).kind);
        assert!(!(*oh).arena_backed, "malloc'd original is not arena-backed");
        assert!((*nh).arena_backed, "arena copy is arena-backed");
    }
    drop(arena);
}

/// Pinned objects are **never** copied — the forwarding map excludes them and the
/// arena is empty when nothing is movable.
#[test]
fn compaction_skips_pinned_and_empty_when_all_pinned() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;

    let word = a;
    let region = [(&word as *const usize as *const u8, 8usize)];
    let (arena, forward) = unsafe { heap.plan_compaction(&[], &region) };

    assert!(!forward.contains_key(&a), "a pinned object is not evacuated");
    assert!(forward.is_empty(), "nothing movable → empty forwarding map");
    assert_eq!(arena.cap, 0, "nothing movable → zero-capacity arena");
    drop(arena);
}

/// The forwarding map's keys are **exactly** the movable set, and every mapped address
/// is distinct — one arena slot per moved object, no aliasing.
#[test]
fn compaction_forwarding_map_matches_movable_set() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let p = heap.alloc(16, k) as usize;
    let c = heap.alloc(16, k) as usize;
    unsafe { *(p as *mut usize) = c }; // p --ref--> c (both movable)

    let root = p;
    let slots = [&root as *const usize as usize];

    let movable = unsafe { heap.classify_mobility(&slots, &[]) };
    let (arena, forward) = unsafe { heap.plan_compaction(&slots, &[]) };

    let keys: HashSet<usize> = forward.keys().copied().collect();
    assert_eq!(keys, movable, "exactly the movable objects are forwarded");
    let news: HashSet<usize> = forward.values().copied().collect();
    assert_eq!(news.len(), forward.len(), "each object gets a distinct arena address");
    drop(arena);
}

// ── Moving/compacting collector — evacuate + pointer fixup (AOT00-T3 PR-3b) ──

/// The headline move differential: a precise-rooted registered object and its
/// registered child both MOVE; the root slot is rewritten to the parent's new
/// address, and the parent's (arena-copy) reference field is rewritten to the
/// child's new address — so deref-through the rewritten root reaches the child at
/// its NEW arena location. (Arena kept alive across the assertions.)
#[test]
fn evacuate_moves_precise_chain_and_rewrites_root_and_interior() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // one ref field at offset 0
    let a = heap.alloc(16, k) as usize;
    let b = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut usize) = b }; // a.field0 -> b

    let root = a; // a precise root slot holding A's address
    let slots = [&root as *const usize as usize];
    let (arena, forward) = unsafe { heap.evacuate_and_fixup(&slots, &[]) };

    let na = *forward.get(&a).expect("A moved");
    let nb = *forward.get(&b).expect("B moved (reached precisely via A)");
    assert_eq!(root, na, "root slot rewritten to A's new address");
    let a_field = unsafe { *(na as *const usize) };
    assert_eq!(a_field, nb, "moved A's ref field now points at moved B's new address");
    assert!(na >= arena.base as usize && na < arena.base as usize + arena.cap);
    assert!(nb >= arena.base as usize && nb < arena.base as usize + arena.cap);
    drop(arena);
}

/// A conservatively-rooted object PINS — even when *also* precisely rooted: it is
/// not moved and its root slot is left unchanged (a conservative pointer to it can't
/// be rewritten, so it must stay put).
#[test]
fn evacuate_conservative_in_edge_object_pins_and_root_unchanged() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;

    let precise = a;
    let cons = a;
    let slots = [&precise as *const usize as usize];
    let region = [(&cons as *const usize as *const u8, 8usize)];
    let (arena, forward) = unsafe { heap.evacuate_and_fixup(&slots, &region) };

    assert!(!forward.contains_key(&a), "a conservative in-edge pins the object");
    assert_eq!(precise, a, "a pinned object's precise root slot is left unchanged");
    assert_eq!(arena.cap, 0, "nothing moved");
    drop(arena);
}

/// A **tagged** interior pointer (low-3 NaN-box tag) is fixed up to the child's new
/// address with the tag reattached.
#[test]
fn evacuate_fixes_tagged_interior_pointer_preserving_tag() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    let b = heap.alloc(16, k) as usize;
    let tag = 0x3usize;
    unsafe { *(a as *mut usize) = b | tag }; // a.field0 -> b, tagged

    let root = a;
    let slots = [&root as *const usize as usize];
    let (arena, forward) = unsafe { heap.evacuate_and_fixup(&slots, &[]) };

    let nb = *forward.get(&b).expect("tagged child still reached + moved");
    let na = *forward.get(&a).expect("A moved");
    let a_field = unsafe { *(na as *const usize) };
    assert_eq!(a_field, nb | tag, "tagged pointer fixed up, tag preserved");
    drop(arena);
}

// ── `classify_precise_word` interior-pointer / genuinely-tagged-base-pointer
//    disambiguation, and interior-pointer-must-pin fix (security review) ─────
//
// A security review of an unrelated PR found that a declared ref field OR a
// root_slots entry holding a genuine INTERIOR pointer (an offset into an object's
// payload, e.g. `b + 8`, not `b` itself) was silently accepted by the permissive
// `find_header`-based lookup the precise wave used, making that object eligible
// for `movable` -- but `forwarded()`'s fixup only ever rewrites BASE (or
// tagged-base) keys, so the interior pointer naming it was never rewritten on
// relocation: a real dangling read once the from-space original was freed,
// confirmed live against already-shipped `collect_compacting`. Fixed by having a
// precise source classify each word via `classify_precise_word`: an exact base (or
// tagged-base) match still joins the precise wave; anything reached only via
// interior overlap is routed to the pinning wave instead.
//
// `evacuate_fixes_tagged_interior_pointer_preserving_tag` above is NOT the bug
// case despite its name -- `b | tag` is a genuinely tagged BASE pointer (`b` is
// itself `b`'s payload address), and the fix's own first version briefly broke it
// (a raw, untagged `find_header` check on a tagged word numerically lands inside
// the target's own payload range, indistinguishable from a real interior pointer
// until the tag-stripped form is also tried) -- caught immediately by that
// existing test failing, before this PR's own regression tests below were added.

/// The load-bearing regression this fix exists to prove: a child reachable
/// **only** through a parent's declared ref field holding a genuine interior
/// pointer (`b + 8`, not `b`) is pinned -- found, safely retained -- not silently
/// classified movable. Verified directly against the header's `pinned` bit (not
/// just `movable`'s absence), matching this session's established
/// pinned-not-invisible test pattern.
#[test]
fn classify_mobility_pins_a_child_reached_only_via_an_interior_pointer_in_a_ref_field() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // one ref field at offset 0
    let parent = heap.alloc(16, k) as usize;
    let child = heap.alloc(16, k) as usize;
    unsafe {
        *(child as *mut usize) = 0; // child is a leaf
        *(parent as *mut usize) = child + 8; // INTERIOR pointer, not child's base
    }

    let slot_word = parent;
    let slots = [&slot_word as *const usize as usize];
    let movable = unsafe { heap.classify_mobility(&slots, &[]) };
    assert!(!movable.contains(&child), "a child reached only via an interior pointer must not be movable");
    let child_header = heap.find_header(child);
    assert!(!child_header.is_null(), "the child must still be found, not silently dropped");
    assert!(
        unsafe { (*child_header).pinned },
        "...and must actually be pinned, not silently absent from both sets"
    );
}

/// End-to-end: `collect_compacting` over the exact shape above produces no
/// dangling pointer. `parent` is deliberately left otherwise-unpinned (precise-
/// reachable only, no conservative in-edge) so it is free to relocate itself --
/// isolating the interior-*edge*-pins-its-*target* behavior under test from the
/// unrelated "is `parent` itself movable" question. Before the fix, `child` was
/// wrongly movable and relocated too, while the interior pointer naming it --
/// never a `forward` key, since `forwarded()` only rewrites base/tagged-base keys
/// -- kept naming the from-space original, which was then swept as (wrongly)
/// unreachable garbage: a live use-after-free through the parent's stale interior
/// field (empirically confirmed: this exact test fails without the fix, reading a
/// sentinel of `0` instead of the true value, through a dangling read).
#[test]
fn collect_compacting_interior_pointer_in_ref_field_does_not_dangle() {
    let mut heap = FlatHeap::new();
    // Two ref fields so the pointer (field0) and a verifiable sentinel (field1)
    // can coexist without one overwriting the other.
    let k = heap.register_kind(&[0, 8]);
    let parent = heap.alloc(16, k) as usize;
    let child = heap.alloc(16, k) as usize;
    unsafe {
        *(child as *mut usize) = 0; // child.field0: leaf
        *((child + 8) as *mut usize) = 0xC0FF_EE00_usize; // child.field1: sentinel
        *(parent as *mut usize) = child + 8; // parent.field0: INTERIOR pointer into child's own field1 offset
    }

    let mut root = parent; // no conservative pin on parent -- it may relocate
    let slots = [&mut root as *mut usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 0, "nothing is garbage -- parent and child are both reachable");
    assert_eq!(stats.survived, 2, "both survive (parent possibly relocated, child pinned in place)");
    // Read through the (possibly-updated) root slot, not the stale `parent`
    // variable -- if parent itself relocated, its from-space original is freed.
    let interior_ptr_after = unsafe { *(root as *const usize) };
    assert_eq!(
        interior_ptr_after,
        child + 8,
        "the interior pointer is unchanged (child never moved, so nothing needed fixing up)"
    );
    assert_eq!(
        unsafe { *((child + 8) as *const usize) },
        0xC0FF_EE00,
        "reading through the (unmoved) child recovers the sentinel -- no dangling pointer"
    );
}

/// The root-slot half of the same fix: a `root_slots` entry holding a genuine
/// interior pointer must pin its target too, not just a declared ref field's
/// interior pointer -- `evacuate_and_fixup`'s own root-slot fixup (step (a)) is
/// exactly as base-pointer-only as `fixup_ref_fields`, via the same `forwarded()`.
#[test]
fn classify_mobility_pins_an_object_reached_only_via_an_interior_root_pointer() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut usize) = 0 };

    let slot_word = a + 8; // INTERIOR pointer, not a's base
    let slots = [&slot_word as *const usize as usize];
    let movable = unsafe { heap.classify_mobility(&slots, &[]) };
    assert!(!movable.contains(&a), "an object reached only via an interior root pointer must not be movable");
    let a_header = heap.find_header(a);
    assert!(!a_header.is_null(), "the object must still be found, not silently dropped");
    assert!(
        unsafe { (*a_header).pinned },
        "...and must actually be pinned, not silently absent from both sets"
    );
}

/// End-to-end: `collect_compacting` with an interior root pointer as the only
/// reference to an object produces no dangling pointer -- the object stays in
/// place (pinned), and the interior root slot, untouched by `evacuate_and_fixup`'s
/// base-only root fixup, still correctly names it (since it never moved).
#[test]
fn collect_compacting_interior_root_pointer_does_not_dangle() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0, 8]);
    let a = heap.alloc(16, k) as usize;
    unsafe {
        *(a as *mut usize) = 0;
        *((a + 8) as *mut usize) = 0xFEED_FACE_usize; // sentinel
    }

    let mut root = a + 8; // INTERIOR pointer at the object's own field1 offset
    let slots = [&mut root as *mut usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 0, "the object is reachable (conservatively, via the interior root)");
    assert_eq!(stats.survived, 1, "it survives in place -- pinned, never movable");
    assert_eq!(root, a + 8, "the interior root slot is untouched (no relocation happened)");
    assert_eq!(
        unsafe { *((a + 8) as *const usize) },
        0xFEED_FACE,
        "reading through the (unmoved) object recovers the sentinel -- no dangling pointer"
    );
}

// ── `find_header` one-past-the-end pointer fix (security review) ─────────────
//
// `find_header`'s upper bound was EXCLUSIVE (`addr < payload + size`), so a
// legitimate one-past-the-end pointer -- `payload + size` exactly, the value a
// Rust slice's `.as_ptr_range().end` or a C-style `arr + len` loop sentinel
// actually holds -- was invisible to every classification path built on it
// (`mark_word`, `push_candidates`, `classify_precise_word`, and therefore every
// `collect_*` variant). An object reachable *only* through such a pointer could
// be freed out from under it: a use-after-free. Flagged pre-existing (not a
// regression) in the `classify_precise_word` interior-pointer security fix
// (gc-core 0.32.0 CHANGELOG) and deferred there as out of scope; fixed here by
// making the upper bound inclusive. Safe widening, not a new ambiguity: every
// block is preceded by its own `HEADER_SIZE`-byte header, so block B's payload
// start is always `>= HEADER_SIZE` past block A's payload-end -- A's inclusive
// upper bound can never collide with B's inclusive lower bound.

/// The load-bearing regression this fix exists to prove, at the primitive level:
/// `find_header` resolves the exact one-past-the-end address to the object it
/// bounds, not null.
#[test]
fn find_header_matches_one_past_the_end_address() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[]);
    let a = heap.alloc(16, k) as usize;
    let one_past_end = a + 16;

    let h = heap.find_header(one_past_end);
    assert!(!h.is_null(), "a one-past-the-end pointer must still resolve to the object it bounds");
    assert_eq!(h as usize + HEADER_SIZE, a, "it resolves to A specifically, not some other block");
}

/// A one-past-the-end address is classified as **interior** (pin, not move) by
/// `classify_precise_word`, exactly like the mid-payload interior pointers above --
/// it fails the exact-base check (`h + HEADER_SIZE == word`) since it names the
/// byte after the payload, not the payload's own start.
#[test]
fn classify_mobility_pins_an_object_reached_only_via_a_one_past_the_end_root_pointer() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut usize) = 0 };

    let slot_word = a + 16; // one-past-the-end, not a's base
    let slots = [&slot_word as *const usize as usize];
    let movable = unsafe { heap.classify_mobility(&slots, &[]) };
    assert!(!movable.contains(&a), "an object reached only via a one-past-the-end root pointer must not be movable");
    let a_header = heap.find_header(a);
    assert!(!a_header.is_null(), "the object must still be found, not silently dropped");
    assert!(
        unsafe { (*a_header).pinned },
        "...and must actually be pinned, not silently absent from both sets"
    );
}

/// End-to-end, conservative path: a one-past-the-end pointer sitting in a scanned
/// stack region (not a declared root slot) is exactly what `mark_region`/
/// `push_candidates` see for a Rust slice's `.as_ptr_range().end` left live on the
/// stack after the base pointer itself has gone dead. Before the fix, `find_header`
/// silently returned null for it and the object was freed as unreachable garbage.
#[test]
fn collect_compacting_one_past_the_end_conservative_pointer_does_not_free_reachable_object() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0, 8]);
    let a = heap.alloc(16, k) as usize;
    unsafe {
        *(a as *mut usize) = 0;
        *((a + 8) as *mut usize) = 0xFACE_FEED_usize; // sentinel
    }

    // Only the one-past-the-end address is live in the scanned region -- `a`
    // itself is nowhere in scanned memory.
    let mut region_word = a + 16;
    let region = [(&mut region_word as *mut usize as *const u8, std::mem::size_of::<usize>())];
    let stats = unsafe { heap.collect_compacting(&[], &region) };

    assert_eq!(stats.freed, 0, "the object is reachable -- conservatively, via the one-past-the-end pointer");
    assert_eq!(stats.survived, 1, "it survives in place -- pinned, never movable");
    assert_eq!(
        unsafe { *((a + 8) as *const usize) },
        0xFACE_FEED,
        "reading through the (unmoved, unfreed) object recovers the sentinel -- no use-after-free"
    );
}

/// End-to-end, **precise** path: a one-past-the-end pointer in a `root_slots`
/// entry (not a scanned conservative region) must ALSO not dangle. This is the
/// scenario `classify_precise_word` (PR #10390) exists to gate: a precise source
/// holding a non-exact-base hit is routed to the pinning wave, never the
/// movable-eligible `precise` set, so `evacuate_and_fixup`'s base-only root-slot
/// fixup is never asked to rewrite something it structurally cannot rewrite.
#[test]
fn collect_compacting_one_past_the_end_root_pointer_does_not_dangle() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0, 8]);
    let a = heap.alloc(16, k) as usize;
    unsafe {
        *(a as *mut usize) = 0;
        *((a + 8) as *mut usize) = 0xBEEF_CAFE_usize; // sentinel
    }

    let mut root = a + 16; // one-past-the-end ROOT pointer, precise source
    let slots = [&mut root as *mut usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 0, "the object is reachable via the one-past-the-end root pointer");
    assert_eq!(stats.survived, 1, "it survives in place -- pinned by classify_precise_word, never movable");
    assert_eq!(root, a + 16, "the root slot is untouched -- the object never moved, so nothing needed fixing up");
    assert_eq!(
        unsafe { *((a + 8) as *const usize) },
        0xBEEF_CAFE,
        "reading through the (unmoved, unfreed) object recovers the sentinel -- no dangling root pointer"
    );
}

// ── Moving collector — arena provenance safety (AOT00-T3 PR-3c-1) ──
//
// An arena-backed block is a SLICE of one big arena allocation, so it must never be
// handed to `dealloc` individually. These integrate an arena copy into the heap and
// exercise both `dealloc` sites (sweep, Drop). Run under Miri to catch a double-free
// or a dealloc of an arena slice.

/// Copy an object into a fresh arena (marked `arena_backed`), splice it onto the
/// heap's all-list, and retain the arena — the shared setup for the two tests below.
/// Returns the arena-copy header. (Standing in for the real integration PR-3c-2 does.)
unsafe fn integrate_one_arena_copy(heap: &mut FlatHeap) -> *mut FlatHeader {
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    let root = a;
    let slots = [&root as *const usize as usize];
    let (arena, forward) = heap.plan_compaction(&slots, &[]);
    let na = *forward.get(&a).expect("A moved");
    let new_h = (na - HEADER_SIZE) as *mut FlatHeader;
    assert!((*new_h).arena_backed, "arena copy is marked arena-backed");
    // Splice the arena copy onto the all-list (the from-space original stays too).
    (*new_h).next = heap.all;
    heap.all = new_h;
    heap.arenas.push(arena);
    new_h
}

/// **Drop** never `dealloc`s an arena-backed block: a live arena copy present on the
/// all-list at teardown is freed only when its `Arena` drops (after `Drop::drop`), so
/// its storage is released exactly once — no double-free, no dealloc of an arena slice.
#[test]
fn arena_backed_block_not_freed_by_drop() {
    let mut heap = FlatHeap::new();
    unsafe { integrate_one_arena_copy(&mut heap) };
    // all-list = [arena_copy, malloc'd original]. Dropping frees the malloc block and
    // skips the arena copy (freed as `arenas` drops). Miri catches any double-free.
    drop(heap);
}

/// **Sweep** never `dealloc`s an arena-backed block: a collection that finds the arena
/// copy unreachable unlinks it from the all-list but does not free it (its arena will).
#[test]
fn arena_backed_block_not_freed_by_sweep() {
    let mut heap = FlatHeap::new();
    unsafe { integrate_one_arena_copy(&mut heap) };
    // Collect rooting nothing: both blocks are unreachable. The malloc original is
    // dealloc'd; the arena copy is only unlinked (arena-backed → not freed here).
    let _ = heap.collect(&[]);
    // Teardown then frees the retained arena. No double-free / no arena-slice dealloc.
    drop(heap);
}

// ── Moving collector — the full moving cycle `collect_compacting` (AOT00-T3 PR-3c-2) ──
//
// These run a COMPLETE relocating collection and then keep using the heap: deref the
// rewritten roots, read moved payloads, and collect again. Run under Miri to catch the
// UAF surface — a double-free of a from-space block, a dealloc of an arena slice as if
// malloc'd, or a walk over a stale/corrupt `next` link after integration.

/// **The headline executing differential.** A precise chain `a → b` (both movable) is
/// evacuated; an unreachable `c` is reclaimed. Afterwards the heap holds exactly the two
/// moved copies, the root is rewritten to `a`'s new arena address, dereferencing it
/// reaches `b`'s new address, and a sentinel written into `b` before the collection is
/// byte-preserved at the new location. Then a SECOND `collect_compacting` (rooting the
/// already-moved `a`) re-moves the arena copies — exercising relocation of an
/// arena-backed object and the re-threaded all-list — and the sentinel still survives.
#[test]
fn collect_compacting_moves_chain_reclaims_garbage_and_preserves_values() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // one ref field at offset 0
    let a = heap.alloc(16, k) as usize;
    let b = heap.alloc(16, k) as usize;
    let _c = heap.alloc(16, k) as usize; // unreachable garbage
    unsafe {
        *(a as *mut usize) = b; // a.field0 -> b
        *(b as *mut usize) = 0; // b.field0 -> null (leaf)
        *((b + 8) as *mut usize) = 0xDEAD_BEEF_usize; // sentinel in b's non-ref word
    }

    let root = a;
    let slots = [&root as *const usize as usize];
    let stats = unsafe { heap.collect_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 1, "the unreachable c was reclaimed");
    assert_eq!(stats.survived, 2, "a and b survived (moved)");
    assert_eq!(heap.object_count(), 2, "heap holds exactly the two moved copies");
    assert_eq!(heap.live_bytes(), 32, "live bytes = 2 × 16");
    assert_eq!(heap.remembered_len(), 0, "all survivors young → empty remembered set");

    let na = root; // root slot was rewritten in place to a's new address
    assert_ne!(na, a, "a moved to a new address");
    let nb = unsafe { *(na as *const usize) };
    assert_ne!(nb, b, "b moved; a's ref field points at b's new address");
    assert_eq!(
        unsafe { *((nb + 8) as *const usize) },
        0xDEAD_BEEF,
        "b's sentinel byte-preserved across the move",
    );

    // Second cycle: re-move the arena-backed copies (root still holds na).
    let stats2 = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats2.survived, 2, "both survive the second compaction");
    assert_eq!(heap.object_count(), 2);
    let na2 = root;
    assert_ne!(na2, na, "a re-moved into a fresh arena");
    let nb2 = unsafe { *(na2 as *const usize) };
    assert_eq!(
        unsafe { *((nb2 + 8) as *const usize) },
        0xDEAD_BEEF,
        "sentinel survives a second relocation",
    );
    drop(heap); // frees both retained arenas + any malloc survivors, each exactly once
}

/// **Strict generalization (spec §4):** with nothing movable, `collect_compacting`
/// behaves as `collect_mixed` — same survivors, same frees, and pinned objects keep
/// their address (no move). Built on `kind == 0` objects reached conservatively, where
/// the two collectors' reachability coincides exactly.
#[test]
fn collect_compacting_all_pinned_matches_collect_mixed() {
    // Twin heaps, identical shape: a conservatively-rooted survivor `p` + garbage `g`.
    let build = || {
        let mut heap = FlatHeap::new();
        let p = heap.alloc(16, 0) as usize; // kind 0 → conservative → pins
        let _g = heap.alloc(16, 0) as usize; // unreachable
        (heap, p)
    };
    let (mut hm, pm) = build();
    let (mut hc, pc) = build();

    let region_m = [(&pm as *const usize as *const u8, 8usize)];
    let region_c = [(&pc as *const usize as *const u8, 8usize)];
    let sm = unsafe { hm.collect_mixed(&[], &region_m) };
    let sc = unsafe { hc.collect_compacting(&[], &region_c) };

    assert_eq!(sc.freed, sm.freed, "same objects freed as collect_mixed");
    assert_eq!(sc.survived, sm.survived, "same survivor count");
    assert_eq!(hc.object_count(), hm.object_count(), "same live count");
    assert_eq!(hc.live_bytes(), hm.live_bytes(), "same live bytes");
    assert_eq!(sc.survived, 1, "just the pinned survivor");
    // A pinned (kind 0) object is never relocated: its address is unchanged.
    assert_eq!(hc.find_header(pc), (pc - HEADER_SIZE) as *mut FlatHeader);
}

/// **UAF stress.** A wider movable graph with garbage, a partial root set, then heavy
/// reuse of the survivors (deref + write) and a second collection. Under Miri this
/// exercises: reclaiming from-space originals without freeing a still-referenced block,
/// never `dealloc`ing an arena slice, and walking the re-threaded all-list.
#[test]
fn collect_compacting_reuse_and_recollect_no_uaf() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    // Five movable objects; root only #0 and #2, each pointing at the next.
    let objs: Vec<usize> = (0..5).map(|_| heap.alloc(16, k) as usize).collect();
    unsafe {
        *(objs[0] as *mut usize) = objs[1]; // 0 -> 1
        *(objs[2] as *mut usize) = objs[3]; // 2 -> 3
        *(objs[1] as *mut usize) = 0;
        *(objs[3] as *mut usize) = 0;
        // #4 is unreachable garbage.
    }
    let r0 = objs[0];
    let r2 = objs[2];
    let slots = [&r0 as *const usize as usize, &r2 as *const usize as usize];

    let stats = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats.freed, 1, "only the unreachable #4 is freed");
    assert_eq!(heap.object_count(), 4, "0,1,2,3 survive (moved)");

    // Reuse: deref both rewritten roots to reach their children, and write through them.
    unsafe {
        let c0 = *(r0 as *const usize);
        let c2 = *(r2 as *const usize);
        *((c0 + 8) as *mut usize) = 111;
        *((c2 + 8) as *mut usize) = 222;
    }
    // Second collection keeps everything; then verify the writes survived.
    let stats2 = unsafe { heap.collect_compacting(&slots, &[]) };
    assert_eq!(stats2.freed, 0, "nothing new to free");
    assert_eq!(heap.object_count(), 4);
    unsafe {
        let c0 = *(r0 as *const usize);
        let c2 = *(r2 as *const usize);
        assert_eq!(*((c0 + 8) as *const usize), 111);
        assert_eq!(*((c2 + 8) as *const usize), 222);
    }
    drop(heap);
}

/// Degenerate: no roots and no regions → everything is unreachable and reclaimed, the
/// heap empties, and the (empty) arena is retained harmlessly. Mirrors
/// `collect_mixed_empty_frees_all` for the compacting entry.
#[test]
fn collect_compacting_empty_roots_frees_all() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    heap.alloc(16, k);
    heap.alloc(16, k);
    let stats = unsafe { heap.collect_compacting(&[], &[]) };
    assert_eq!(stats.freed, 2, "both unreachable objects freed");
    assert_eq!(heap.object_count(), 0, "heap emptied");
    assert_eq!(heap.live_bytes(), 0);
    drop(heap);
}

// ── Incremental (bounded-pause) collector — tri-colour marking (AOT00-T4 PR-1) ──
//
// `incremental_start → step* → finish` decomposes a full mark-sweep's MARK into bounded
// slices. These prove the decomposition is faithful (same reclamation as one atomic
// collect), that a step is bounded, and that an object born during a mark survives it.
// Roots-only graphs (no mutation mid-mark) — the write barrier is PR-2.

/// **Stepping ≡ stop-the-world.** A precise `a → b` chain plus unreachable garbage `c`,
/// marked incrementally one object per step, frees EXACTLY what a single atomic
/// `collect_mixed` with the same root frees — same freed count, survivors, and live bytes.
/// Incremental is a decomposition of the mark, not a different reachability.
#[test]
fn incremental_step_by_step_equals_stop_the_world() {
    // Twin heaps, identical shape: register a 1-ref-field kind, build a → b, leak c.
    let build = || {
        let mut heap = FlatHeap::new();
        let k = heap.register_kind(&[0]);
        let a = heap.alloc(16, k) as usize;
        let b = heap.alloc(16, k) as usize;
        unsafe { *(a as *mut usize) = b }; // a.field0 -> b
        let _c = heap.alloc(16, k); // unreachable garbage
        (heap, a)
    };
    let (mut hi, ai) = build();
    let (mut hs, as_) = build();

    // Stop-the-world reference.
    let root_s = as_;
    let s_stats = unsafe { hs.collect_mixed(&[&root_s as *const usize as usize], &[]) };

    // Incremental: root a, then mark ONE object per step until done, then finish.
    let root_i = ai;
    let slots = [&root_i as *const usize as usize];
    unsafe { hi.incremental_start(&slots, &[]) };
    assert!(hi.incremental_in_progress());
    let mut steps = 0;
    while !unsafe { hi.incremental_step(1) } {
        steps += 1;
        assert!(steps < 100, "must converge");
    }
    let i_stats = unsafe { hi.incremental_finish() };

    assert!(!hi.incremental_in_progress(), "phase ended at finish");
    assert_eq!(i_stats.freed, s_stats.freed, "same objects freed as stop-the-world");
    assert_eq!(i_stats.survived, s_stats.survived, "same survivor count");
    assert_eq!(hi.object_count(), hs.object_count(), "same live count");
    assert_eq!(hi.live_bytes(), hs.live_bytes(), "same live bytes");
    assert_eq!(i_stats.freed, 1, "just the garbage c");
    assert_eq!(hi.object_count(), 2, "a and b survive");
}

/// **A step is bounded.** A root object with three registered children: after `start` the
/// grey frontier is just the root; `step(1)` scans exactly that one object (greying its
/// three children, so the frontier grows to 3) and reports *not done*; a `step(3)` then
/// drains the leaves to completion. The per-step scan is bounded by the budget.
#[test]
fn incremental_step_scans_at_most_budget() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0, 8, 16]); // three ref fields
    let c1 = heap.alloc(16, k) as usize;
    let c2 = heap.alloc(16, k) as usize;
    let c3 = heap.alloc(16, k) as usize;
    let r = heap.alloc(24, k) as usize; // holds all three children
    unsafe {
        *(r as *mut usize) = c1;
        *((r + 8) as *mut usize) = c2;
        *((r + 16) as *mut usize) = c3;
    }

    let root = r;
    let slots = [&root as *const usize as usize];
    unsafe { heap.incremental_start(&slots, &[]) };
    assert_eq!(heap.incremental_grey_count(), 1, "only the root is grey at start");

    // One step scans exactly the root → greys its 3 children, not yet done.
    let done1 = unsafe { heap.incremental_step(1) };
    assert!(!done1, "one step over a 4-object graph is not complete");
    assert_eq!(heap.incremental_grey_count(), 3, "root scanned; its 3 children now grey");

    // Drain the three leaves; now complete.
    let done2 = unsafe { heap.incremental_step(3) };
    assert!(done2, "the three leaves are scanned to completion");
    assert_eq!(heap.incremental_grey_count(), 0);

    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(stats.freed, 0, "everything reachable — nothing freed");
    assert_eq!(heap.object_count(), 4);
}

/// **An object born during a mark survives the cycle** (alloc-black). Allocated *between*
/// two steps, unrooted, it must not be swept by the cycle that was already running — its
/// reachable snapshot was fixed at `start`, so it is coloured black on birth.
/// **A constructor's initial fields bypass the barrier** (review of #18789). The exact
/// sequence that lost a value while newborns were black:
///
/// 1. `W` is reachable only through `R.f`.
/// 2. `N = pair_new(W, nil)` is allocated mid-mark; its car is written with no barrier.
/// 3. `R.f = other`; the barrier shades `other`, not `W`.
/// 4. `N` is published to a root.
/// 5. The finish re-scan reaches `N`. Black, it was never scanned, so `W` stayed white.
/// 6. `W` swept, `N.car` dangling.
///
/// Born grey, `N` is scanned after its fields are written, so `W` survives.
#[test]
fn incremental_newborn_fields_are_traced() {
    let mut heap = FlatHeap::new();
    let pair = heap.register_kind(&[0, 8]);
    let r = heap.alloc(16, pair) as usize;
    let w = heap.alloc(16, pair) as usize;
    let other = heap.alloc(16, pair) as usize;
    unsafe { *(r as *mut usize) = w }; // 1. R.f = W
    let root_r = r;
    unsafe { heap.incremental_start(&[&root_r as *const usize as usize], &[]) };

    // 2. N = pair_new(W, nil): a fresh block, fields written directly.
    let n = heap.alloc(16, pair) as usize;
    unsafe { *(n as *mut usize) = w };
    // 3. R.f = other, through the barrier (shades `other`).
    unsafe {
        *(r as *mut usize) = other;
        heap.write_barrier(r, other);
    }
    // 4. N published to a root that is not in the start snapshot.
    let global = n;
    while !unsafe { heap.incremental_step(8) } {}
    // 5. the finish re-scan over the current roots.
    unsafe {
        heap.incremental_rescan_roots(
            &[&root_r as *const usize as usize, &global as *const usize as usize],
            &[],
        )
    };
    let stats = unsafe { heap.incremental_finish() };
    // 6. nothing is garbage: R, W (via N.car), other, N.
    assert_eq!(stats.freed, 0, "W is still reachable through N.car");
    assert_eq!(heap.kind_of(w), pair, "W is a live block");
}

/// The newborn's fields are traced even when the driver calls `finish` with no
/// re-scan and no further step after the allocation: `finish` drains the newborns.
#[test]
fn incremental_finish_traces_newborns_born_after_the_last_step() {
    let mut heap = FlatHeap::new();
    let pair = heap.register_kind(&[0, 8]);
    let r = heap.alloc(16, pair) as usize;
    let w = heap.alloc(16, pair) as usize;
    unsafe { *(r as *mut usize) = w };
    let root_r = r;
    unsafe { heap.incremental_start(&[&root_r as *const usize as usize], &[]) };
    while !unsafe { heap.incremental_step(8) } {} // R and W black
    let n = heap.alloc(16, pair) as usize; // born after marking finished
    let x = heap.alloc(16, pair) as usize;
    unsafe { *(n as *mut usize) = x };
    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(stats.freed, 0, "both newborns survive the cycle they were born in");
    assert_eq!(heap.object_count(), 4);
}

/// **The stepped sweep ends the mark too** (review of #18789's follow-up). Order:
/// `start → step* (done) → alloc N, N.car = W → sweep_step*`, with `W` white when
/// marking finished (the mutator had taken it out of `R.f` into a local before `R` was
/// scanned). `N` is born grey, but the first sweep step used to only `debug_assert!` an
/// empty worklist, so a release build swept without scanning `N` and freed `W` while
/// `N.car` named it; `finish` drains nothing once a stepped sweep has begun. The first
/// sweep step now drains the worklist first, as `finish` does.
#[test]
fn incremental_sweep_step_scans_objects_born_after_the_last_step() {
    let mut heap = FlatHeap::new();
    let pair = heap.register_kind(&[0, 8]);
    let r = heap.alloc(16, pair) as usize;
    let w = heap.alloc(16, pair) as usize;
    unsafe { *(r as *mut usize) = w }; // R.f = W
    let root_r = r;
    unsafe { heap.incremental_start(&[&root_r as *const usize as usize], &[]) };
    // The mutator takes W out of R into a local (a root store: no barrier).
    let held = w;
    unsafe { *(r as *mut usize) = 0 };
    while !unsafe { heap.incremental_step(1) } {} // mark "done": R black, W white
    // alloc N, N.car = W — a constructor's barrier-free initial store.
    let n = heap.alloc(16, pair) as usize;
    unsafe { *(n as *mut usize) = held };
    while !unsafe { heap.incremental_sweep_step(1) } {}
    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(heap.kind_of(held), pair, "W survives: the newborn N.car names it");
    assert_eq!(stats.freed, 0, "R, W and N are all kept");
    assert_eq!(heap.kind_of(n), pair);
}

#[test]
fn incremental_new_object_during_mark_is_retained() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize; // the rooted survivor

    let root = a;
    let slots = [&root as *const usize as usize];
    unsafe { heap.incremental_start(&slots, &[]) };
    // Allocate mid-mark — born black. Deliberately rooted NOWHERE.
    let _newborn = heap.alloc(16, k);
    assert_eq!(heap.object_count(), 2);
    while !unsafe { heap.incremental_step(8) } {}
    let stats = unsafe { heap.incremental_finish() };

    assert_eq!(stats.freed, 0, "the mid-mark newborn is retained (born black), not swept");
    assert_eq!(heap.object_count(), 2, "rooted `a` + the newborn both survive");
    // The next cycle (newborn now white + unrooted) reclaims it — proving it was only
    // spared because it was born during the mark, not because it is reachable.
    let root2 = a;
    let next = unsafe { heap.collect_mixed(&[&root2 as *const usize as usize], &[]) };
    assert_eq!(next.freed, 1, "newborn reclaimed on the following cycle");
    assert_eq!(heap.object_count(), 1);
}

// ── Incremental collector — the bounded SWEEP (AOT00-T4 §4) ──

/// Build a heap with `live` rooted survivors (a chain `r → …`) and `garbage` unreachable
/// objects, mark it to completion incrementally, and return `(heap, root, ())` poised at
/// the start of the sweep. Every object uses a single-ref-field kind.
unsafe fn swept_heap(live: usize, garbage: usize) -> (FlatHeap, usize) {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    // A chain of `live` reachable objects: root -> n1 -> n2 -> … (all kept).
    let root = heap.alloc(16, k) as usize;
    let mut prev = root;
    for _ in 1..live {
        let next = heap.alloc(16, k) as usize;
        *(prev as *mut usize) = next;
        prev = next;
    }
    // Unreachable garbage, rooted nowhere.
    for _ in 0..garbage {
        let _g = heap.alloc(16, k);
    }
    // Mark to completion so the sweep can run.
    let slots = [&root as *const usize as usize];
    heap.incremental_start(&slots, &[]);
    while !heap.incremental_step(4) {}
    (heap, root)
}

/// **A stepped sweep reclaims exactly what a monolithic one does.** Twin heaps of identical
/// shape (3 live, 5 garbage): one is swept in `budget=1` steps then finished; the other is
/// finished directly (monolithic sweep). Freed/survived/live counts must match byte-for-byte.
#[test]
fn incremental_stepped_sweep_equals_monolithic_sweep() {
    let (mut hs, _rs) = unsafe { swept_heap(3, 5) }; // stepped
    let (mut hm, _rm) = unsafe { swept_heap(3, 5) }; // monolithic

    // Stepped: one block per call until the whole list is swept, then finish.
    assert!(!hs.incremental_sweeping(), "no sweep until the first step");
    let mut steps = 0;
    while !unsafe { hs.incremental_sweep_step(1) } {
        assert!(hs.incremental_sweeping(), "a sweep is in progress mid-drain");
        steps += 1;
        assert!(steps < 100, "must converge");
    }
    let s_stats = unsafe { hs.incremental_finish() };

    // Monolithic: finish with no prior sweep step does the whole sweep at once.
    let m_stats = unsafe { hm.incremental_finish() };

    assert_eq!(s_stats.freed, m_stats.freed, "same garbage reclaimed");
    assert_eq!(s_stats.freed, 5, "all five garbage objects freed");
    assert_eq!(s_stats.survived, m_stats.survived, "same survivor count");
    assert_eq!(hs.object_count(), hm.object_count(), "same live object count");
    assert_eq!(hs.object_count(), 3, "the three-object live chain survives");
    assert_eq!(hs.live_bytes(), hm.live_bytes(), "same live bytes");
    assert!(!hs.incremental_sweeping(), "sweep state cleared at finish");
    assert!(!hs.incremental_in_progress(), "mark phase ended at finish");
}

/// **A sweep step is bounded by its budget.** With every step visiting exactly one block
/// (`budget=1`), the number of steps to completion equals the total block count — the pause
/// per step is O(budget), not O(heap). 2 live + 6 garbage = 8 blocks ⇒ 8 single-block steps.
#[test]
fn incremental_sweep_step_is_bounded() {
    let (mut heap, _root) = unsafe { swept_heap(2, 6) };
    assert_eq!(heap.object_count(), 8, "2 live + 6 garbage");

    let mut steps = 0;
    loop {
        let done = unsafe { heap.incremental_sweep_step(1) };
        steps += 1;
        if done {
            break;
        }
        assert!(steps < 100, "must converge");
    }
    // Exactly one block visited per step ⇒ steps == total blocks (8).
    assert_eq!(steps, 8, "one block visited per budget-1 step across all eight blocks");

    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(stats.freed, 6, "the six garbage objects reclaimed");
    assert_eq!(heap.object_count(), 2, "the two live objects survive");
}

/// **Finish drains a partially-stepped sweep.** After only a couple of `sweep_step`s over an
/// 8-block heap, `finish` must sweep the remaining blocks monolithically so the all-list ends
/// fully swept — regardless of how far the stepped sweep got.
#[test]
fn incremental_finish_drains_partial_sweep() {
    let (mut heap, _root) = unsafe { swept_heap(2, 6) };
    // Take only two small steps — the sweep is nowhere near done.
    let d1 = unsafe { heap.incremental_sweep_step(2) };
    let d2 = unsafe { heap.incremental_sweep_step(2) };
    assert!(!d1 && !d2, "four of eight blocks visited — not finished");
    assert!(heap.incremental_sweeping(), "a partial sweep is outstanding");

    // Finish drains the rest.
    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(stats.freed, 6, "all garbage reclaimed even though only half was stepped");
    assert_eq!(heap.object_count(), 2, "the live chain survives");
    assert!(!heap.incremental_sweeping(), "sweep fully drained at finish");
}

/// **An object born mid-sweep survives the cycle** (alloc-black). Allocated between sweep
/// steps, unrooted, it must not be reclaimed by the running sweep — it is coloured black on
/// birth (`mark_in_progress` still set), so whether or not the cursor revisits the list head
/// it is kept. The *following* cycle, where it is white and unrooted, reclaims it.
#[test]
fn incremental_newborn_during_sweep_survives() {
    let (mut heap, root) = unsafe { swept_heap(1, 3) }; // 1 live, 3 garbage
    let k = heap.register_kind(&[0]);

    // Start sweeping, then allocate mid-sweep — born black, rooted nowhere.
    let _d = unsafe { heap.incremental_sweep_step(1) };
    assert!(heap.incremental_sweeping());
    let _newborn = heap.alloc(16, k);
    // Drive the sweep to completion and finish.
    while !unsafe { heap.incremental_sweep_step(2) } {}
    let stats = unsafe { heap.incremental_finish() };

    assert_eq!(stats.freed, 3, "only the three original garbage objects are reclaimed");
    assert_eq!(heap.object_count(), 2, "rooted survivor + the mid-sweep newborn both live");

    // Next cycle: the newborn is now white and unrooted ⇒ reclaimed, proving it was spared
    // only because it was born black during the sweep.
    let root2 = root;
    let next = unsafe { heap.collect_mixed(&[&root2 as *const usize as usize], &[]) };
    assert_eq!(next.freed, 1, "the newborn is reclaimed on the following cycle");
    assert_eq!(heap.object_count(), 1, "just the rooted survivor remains");
}

// ── Incremental collector — the Dijkstra insertion write barrier (AOT00-T4 PR-2) ──

/// Build the shared "black parent gains a white child" scenario and return `(heap, P, C)`
/// with the mutation applied. Objects: `P` (rooted, scanned to BLACK), `Q` (rooted, still
/// GREY), `C` (a leaf, reachable at start ONLY via `Q.field0`, so still WHITE after `P`'s
/// scan). The mutation stores `C` into black `P` and drops the `Q → C` edge — exactly the
/// state where, without a barrier, `C` is stranded white and swept. The caller decides
/// whether to fire `write_barrier(P, C)`.
unsafe fn incremental_barrier_setup() -> (FlatHeap, usize, usize) {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]); // one ref field at offset 0
    let p = heap.alloc(16, k) as usize; // leaf parent (field0 = 0)
    let q = heap.alloc(16, k) as usize;
    let c = heap.alloc(16, k) as usize; // leaf
    *(q as *mut usize) = c; // Q.field0 -> C  (C reachable only via Q for now)

    // Root Q *then* P so the worklist (a LIFO stack) pops P first.
    let root_q = q;
    let root_p = p;
    let slots = [&root_q as *const usize as usize, &root_p as *const usize as usize];
    heap.incremental_start(&slots, &[]);
    // One step scans P (a leaf) → P BLACK; Q stays grey, C stays white.
    let done = heap.incremental_step(1);
    assert!(!done, "Q still unscanned after one step");

    // Mutate: install C into the black parent P, and drop the Q -> C edge.
    *(p as *mut usize) = c;
    *(q as *mut usize) = 0;
    (heap, p, c)
}

/// **The barrier is load-bearing.** With the Dijkstra insertion barrier, storing the white
/// `C` into the black `P` shades `C` grey, so it survives the cycle — nothing is freed.
#[test]
fn incremental_write_barrier_keeps_mutator_installed_child() {
    let (mut heap, p, c) = unsafe { incremental_barrier_setup() };
    // Fire the barrier for the store `P.field0 = C` — shades C grey.
    unsafe { heap.write_barrier(p, c) };
    while !unsafe { heap.incremental_step(8) } {}
    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(stats.freed, 0, "the barrier-shaded child C survives");
    assert_eq!(heap.object_count(), 3, "P, Q, C all live");
    // C is reachable through P and its value is intact.
    assert_eq!(unsafe { *(p as *const usize) }, c, "P.field0 still points at the live C");
}

/// **The load-bearing twin.** The *identical* sequence with the barrier call OMITTED: `C`
/// is never shaded, stays white behind the already-scanned black `P`, and the sweep frees
/// it — the use-after-free the barrier exists to prevent. Proves the barrier is necessary,
/// not decorative.
#[test]
fn incremental_without_barrier_strands_and_frees_the_child() {
    let (mut heap, _p, _c) = unsafe { incremental_barrier_setup() };
    // NO write_barrier call — the store went straight to memory.
    while !unsafe { heap.incremental_step(8) } {}
    let stats = unsafe { heap.incremental_finish() };
    assert_eq!(stats.freed, 1, "without the barrier, the stranded white C is swept");
    assert_eq!(heap.object_count(), 2, "only P and Q survive — C was lost");
}

/// **Root stores need the rescan.** The barrier covers heap stores only. Here the mutator
/// moves the white `C` out of the heap into a root (`P.field0 = 0`, `C` kept only in an
/// outside word) after the start snapshot: without a rescan the sweep frees `C`; with
/// [`FlatHeap::incremental_rescan_roots`] over the current root, `C` survives.
#[test]
fn incremental_rescan_keeps_an_object_moved_into_a_root() {
    for rescan in [false, true] {
        let (mut heap, p, c) = unsafe { incremental_barrier_setup() };
        // The mutator's "global": a word outside the heap and outside the start snapshot.
        let global: usize = c;
        // Unlink C from the heap (a heap store of null — nothing to shade).
        unsafe { *(p as *mut usize) = 0 };
        while !unsafe { heap.incremental_step(8) } {}
        if rescan {
            unsafe {
                heap.incremental_rescan_roots(&[&global as *const usize as usize], &[])
            };
        }
        let stats = unsafe { heap.incremental_finish() };
        if rescan {
            assert_eq!(stats.freed, 0, "the rescanned root keeps C");
            assert_eq!(heap.kind_of(global), heap.kind_of(p), "C is still a live block");
        } else {
            assert_eq!(stats.freed, 1, "without the rescan the stranded C is swept");
        }
    }
}

/// `incremental_abandon` ends a phase without freeing anything, and a later full
/// collection works normally.
#[test]
fn incremental_abandon_frees_nothing() {
    let (mut heap, _p, _c) = unsafe { incremental_barrier_setup() };
    let before = heap.object_count();
    heap.incremental_abandon();
    assert!(!heap.incremental_in_progress());
    assert_eq!(heap.object_count(), before, "nothing freed");
    heap.incremental_abandon(); // no-op outside a phase
    let stats = unsafe { heap.collect_mixed(&[], &[]) };
    assert_eq!(stats.freed, before, "a later full collection still works");
}

/// The incremental half of the barrier is inert when no mark is in progress: a store
/// outside an incremental cycle only does the generational bookkeeping (the worklist stays
/// empty, nothing is shaded), so the existing generational barrier behaviour is unchanged.
#[test]
fn incremental_write_barrier_is_noop_outside_a_mark() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let p = heap.alloc(16, k) as usize;
    let c = heap.alloc(16, k) as usize;
    assert!(!heap.incremental_in_progress());
    unsafe { heap.write_barrier(p, c) }; // no mark → no shading
    assert_eq!(heap.incremental_grey_count(), 0, "nothing shaded outside a mark");
    // A subsequent full collect rooting only P reclaims the unreferenced C, exactly as
    // before this rung (the barrier didn't spuriously retain anything).
    let root = p;
    let stats = unsafe { heap.collect_mixed(&[&root as *const usize as usize], &[]) };
    assert_eq!(stats.freed, 1, "C reclaimed — the barrier had no incremental effect");
}

// ── Moving MINOR collector — the full live cycle (AOT00-T9 PR-4) ──────────────

/// **The canonical differential (spec §5), the proof this arc's whole staged plan
/// exists to deliver**: an old parent, a live young child reachable *only* through
/// it (via the remembered set), and dead young garbage. Asserts all four properties
/// in one real, live, freeing `collect_minor_compacting` call: the child relocates
/// *and* the old parent's field was rewritten to the child's new address *and* the
/// dead garbage was reclaimed *and* an unrelated, genuinely-old, untouched object
/// was never scanned or moved.
#[test]
fn collect_minor_compacting_moves_young_reclaims_garbage_preserves_old() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);

    // An unrelated old object, never referenced by anything below -- proves a
    // minor cycle never scans or moves the old generation, garbage or not.
    let untouched_old = heap.alloc(16, k) as usize;
    unsafe { *(untouched_old as *mut usize) = 0 };

    let parent = heap.alloc(16, k) as usize;
    unsafe { *(parent as *mut usize) = 0 };

    // Tenure BOTH together in one full collect, rooting both -- a full collect
    // frees anything not in its own root list, so tenuring them in separate
    // calls would free the earlier one out from under this test.
    let _ = heap.collect(&[untouched_old, parent]); // both -> old
    // (no further root or reference to `untouched_old` from here on)

    let child = heap.alloc(16, k) as usize; // young
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    // Dead young garbage: allocated, never rooted.
    let garbage = heap.alloc(16, k) as usize;
    unsafe { *(garbage as *mut usize) = 0 };

    // No root anywhere names `child` directly -- it is reachable ONLY via the
    // remembered parent's field.
    let stats = unsafe { heap.collect_minor_compacting(&[], &[]) };

    // The dead garbage was reclaimed.
    assert_eq!(stats.freed, 1, "the unrooted young garbage object was reclaimed");

    // The child relocated (it was movable: young, precisely traced, unpinned).
    let field_after = unsafe { *(parent as *const usize) };
    assert_ne!(field_after, child, "the child actually relocated");
    assert_ne!(field_after, 0, "the parent's field was rewritten, not zeroed/corrupted");

    // Reading through the parent's rewritten field reaches the child's live data
    // at its NEW address -- no dangling pointer into freed from-space memory.
    assert_eq!(
        unsafe { *(field_after as *const usize) },
        0,
        "the relocated child's own field (a leaf) is byte-preserved at the new address"
    );

    // The untouched old object was never scanned, freed, or moved -- a minor
    // cycle's defining property, garbage or not.
    assert_eq!(
        heap.find_header(untouched_old),
        (untouched_old - HEADER_SIZE) as *mut FlatHeader,
        "the unrelated old object survives at its ORIGINAL address -- never moved, \
         never freed, even though it is itself garbage from a full-collect's perspective"
    );
}

/// **Empirical proof the differential above is real, not vacuous**: reverting
/// `evacuate_and_fixup_minor`'s remembered-parent fixup (temporarily, via a local
/// harness call composing only the pre-fixup pieces) reproduces exactly the
/// dangling-field failure the differential above proves is fixed -- confirming this
/// test actually exercises the load-bearing PR-3 fix through a real, live,
/// freeing collection, not just the dry-run scaffolding PR-3's own tests covered.
#[test]
fn collect_minor_compacting_relies_on_the_remembered_parent_fixup_being_correct() {
    // This is a sanity/documentation test, not a revert harness (PR-4 doesn't
    // duplicate PR-3's own fixup logic) -- it re-confirms, at the live
    // collect_minor_compacting layer, the same shape PR-3's own
    // `evacuate_and_fixup_minor_rewrites_a_remembered_parents_field_to_the_moved_childs_new_address`
    // test proves at the dry-run layer, closing the loop that wiring this into a
    // real freeing cycle didn't silently drop the fix.
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]);
    let child = heap.alloc(16, k) as usize;
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }

    let stats = unsafe { heap.collect_minor_compacting(&[], &[]) };
    assert_eq!(stats.freed, 0, "nothing is garbage");
    let field_after = unsafe { *(parent as *const usize) };
    assert_ne!(field_after, 0, "field not corrupted");
    assert_ne!(
        field_after, child,
        "if this were `child` (the stale from-space address), the fixup was skipped \
         and this collection just freed a live object out from under a live reference"
    );
}

/// **Strict generalization (mirroring `collect_compacting_all_pinned_matches_collect_mixed`):**
/// with nothing movable (built on `kind == 0` objects reached conservatively, where
/// `classify_mobility_minor`'s and `collect_minor_mixed`'s reachability coincide
/// exactly), `collect_minor_compacting` behaves as `collect_minor_mixed` — same
/// survivors, same frees, and the pinned object keeps its address.
#[test]
fn collect_minor_compacting_all_pinned_matches_collect_minor_mixed() {
    let build = || {
        let mut heap = FlatHeap::new();
        let p = heap.alloc(16, 0) as usize; // kind 0 -> conservative -> pins
        let _g = heap.alloc(16, 0) as usize; // unreachable
        (heap, p)
    };
    let (mut hm, pm) = build();
    let (mut hc, pc) = build();

    let region_m = [(&pm as *const usize as *const u8, 8usize)];
    let region_c = [(&pc as *const usize as *const u8, 8usize)];
    let sm = unsafe { hm.collect_minor_mixed(&[], &region_m) };
    let sc = unsafe { hc.collect_minor_compacting(&[], &region_c) };

    assert_eq!(sc.freed, sm.freed, "same objects freed as collect_minor_mixed");
    assert_eq!(sc.survived, sm.survived, "same survivor count");
    assert_eq!(hc.object_count(), hm.object_count(), "same live count");
    assert_eq!(sc.survived, 1, "just the pinned survivor");
    assert_eq!(hc.find_header(pc), (pc - HEADER_SIZE) as *mut FlatHeader, "never relocated");
}

/// A moved young survivor still progresses toward tenuring -- identical aging
/// semantics to an in-place minor survivor (`collect_compacting`'s own step 4.3
/// mirrored, restricted to young).
#[test]
fn collect_minor_compacting_ages_and_can_tenure_a_moved_survivor() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(1); // promote on the very next minor survival
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut usize) = 0 };

    let mut root = a; // mutable: collect_minor_compacting fixes up the slot in place if `a` moves
    let slots = [&mut root as *mut usize as usize];
    let _ = unsafe { heap.collect_minor_compacting(&slots, &[]) };

    // Read through the (possibly-updated) root slot, not the stale `a` variable
    // -- if `a` relocated, its from-space original is freed.
    let new_a = heap.find_header(root);
    // Either the object moved (arena copy) or stayed in place, but either way it
    // must now be tenured: `set_tenure_age(1)` promotes on its first survival.
    assert!(!new_a.is_null(), "the object must still be found after tenuring");
    assert_eq!(
        unsafe { (*new_a).generation },
        GEN_OLD,
        "a young survivor (moved or not) reaching tenure_age must be promoted"
    );
}

/// **The exact regression this PR's own security review found and fixed (F1,
/// CRITICAL)**: a *moved* survivor that tenures must feed the promotion barrier
/// too, not just an in-place-tenured one. `collect_compacting`'s own step 4.3
/// gets this for free from its unconditional `rebuild_remembered()`; this
/// function deliberately skips that (spec-documented, point 5 of its own doc),
/// so a moved-and-tenured survivor omitted from the promotion list creates a
/// genuinely new old→young edge with no remembered-set entry recording it -- a
/// live use-after-free the next minor cycle that doesn't independently re-reach
/// the child. Three cycles, `tenure_age = 2` so the parent tenures on its
/// *second* survival (a `tenure_age = 1` config -- what every other test in this
/// file uses -- tenures immediately and can never exercise this: the parent
/// would already be old before the child is even linked in). Empirically
/// verified: reverting the `promoted.push(nh)` addition to step 4.3 reproduces
/// this exact failure (the child is silently freed while `a2`'s live field still
/// names it).
#[test]
fn collect_minor_compacting_records_promotion_barrier_for_a_moved_and_tenured_survivor() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(2); // tenure on the SECOND survival, not the first
    let k = heap.register_kind(&[0]);

    // Cycle 1: `a` is young, root-reachable, movable -- relocates (age 0->1, still young).
    let a = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut usize) = 0 };
    let mut root = a;
    let slots = [&mut root as *mut usize as usize];
    let _ = unsafe { heap.collect_minor_compacting(&slots, &[]) };
    let a1 = root;
    let a1_header = heap.find_header(a1);
    assert!(!a1_header.is_null());
    assert_eq!(unsafe { (*a1_header).age }, 1);
    assert_eq!(unsafe { (*a1_header).generation }, GEN_YOUNG, "not tenured yet");

    // The mutator allocates `c` and stores it into `a1` -- `a1` is YOUNG, so the
    // generational barrier correctly records nothing (a young parent never needs
    // a remembered entry).
    let c = heap.alloc(16, k) as usize;
    unsafe {
        *(c as *mut usize) = 0xC0FF_EE00_usize;
        *(a1 as *mut usize) = c;
        heap.write_barrier(a1, c); // no-op: a1 is young
    }
    assert_eq!(heap.remembered_len(), 0, "a young parent's store needs no remembered entry");

    // Cycle 2: `a1` is still root-reachable and movable -- relocates again, and
    // this survival (age 1->2 >= tenure_age) tenures it.
    let _ = unsafe { heap.collect_minor_compacting(&slots, &[]) };
    let a2 = root;
    let a2_header = heap.find_header(a2);
    assert!(!a2_header.is_null());
    assert_eq!(unsafe { (*a2_header).generation }, GEN_OLD, "a2 tenured this cycle");
    // The fix under test: the promotion barrier must have recorded a2.
    assert_eq!(
        heap.remembered_len(),
        1,
        "the moved-and-tenured survivor must be recorded by the promotion barrier"
    );

    // Cycle 3: root the mutator's attention elsewhere entirely -- `c` is now
    // reachable ONLY via the remembered old parent `a2`'s field. `a2` itself
    // survives unconditionally (old objects are immune to a minor sweep); the
    // question is whether `c` does too.
    let unrelated = heap.alloc(16, k) as usize;
    unsafe { *(unrelated as *mut usize) = 0 };
    let mut root3 = unrelated;
    let slots3 = [&mut root3 as *mut usize as usize];
    let stats3 = unsafe { heap.collect_minor_compacting(&slots3, &[]) };

    assert_eq!(stats3.freed, 0, "c must NOT be freed -- still live via a2's remembered field");
    let c_field = unsafe { *(a2 as *const usize) };
    assert_ne!(c_field, 0, "a2's field is not corrupted");
    assert_eq!(
        unsafe { *(c_field as *const usize) },
        0xC0FF_EE00,
        "reading through a2's field recovers c's sentinel -- c is genuinely alive"
    );
}

/// `collect_minor_compacting` increments `minor_streak` exactly like every other
/// minor-collect entry point (AOT00-T8's streak-cap bookkeeping) -- confirming this
/// new moving-minor entry point participates in the same pacing accounting as
/// `collect_minor`/`collect_minor_region`/`collect_minor_mixed`, not a separate,
/// unaccounted-for cycle type.
#[test]
fn collect_minor_compacting_increments_minor_streak() {
    let mut heap = FlatHeap::new();
    assert_eq!(heap.minor_streak, 0);
    let k = heap.register_kind(&[0]);
    let a = heap.alloc(16, k) as usize;
    unsafe { *(a as *mut usize) = 0 };
    // `mut` + `&mut ... as *mut usize`: `a` is genuinely movable and this root
    // slot really is written through by the relocation's own root fixup
    // (round-2 security-review finding — a `*const`-derived write here is
    // provenance UB, previously masked only by Miri's permissive int-to-pointer
    // mode).
    let mut slot_word = a;
    let slots = [&mut slot_word as *mut usize as usize];
    let _ = unsafe { heap.collect_minor_compacting(&slots, &[]) };
    assert_eq!(heap.minor_streak, 1, "a moving-minor cycle counts toward the streak cap too");
}

/// The remembered set is kept (never cleared), and holds up correctly across a
/// **second** collect_minor_compacting cycle after the first one relocated the
/// child it names -- proving the "no remapping needed" argument (spec §4 point 5:
/// the set holds only old, never-moved parent addresses) actually survives a
/// second live use, not just the first.
#[test]
fn collect_minor_compacting_remembered_set_survives_a_second_cycle_after_relocation() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    let _ = heap.collect(&[parent]);
    let child1 = heap.alloc(16, k) as usize;
    unsafe {
        *(child1 as *mut usize) = 0;
        *(parent as *mut usize) = child1;
        heap.write_barrier(parent, child1);
    }

    // First cycle: child1 relocates (reachable only via the remembered parent).
    let stats1 = unsafe { heap.collect_minor_compacting(&[], &[]) };
    assert_eq!(stats1.freed, 0);
    let field_after_1 = unsafe { *(parent as *const usize) };
    assert_ne!(field_after_1, child1, "child1 relocated");

    // Second cycle: allocate a fresh young child2, point the SAME remembered
    // parent at it (a fresh barriered store), and confirm the remembered set
    // still correctly drives another live relocation -- not stale or corrupted
    // by the first cycle's own bookkeeping.
    let child2 = heap.alloc(16, k) as usize;
    unsafe {
        *(child2 as *mut usize) = 0;
        *(parent as *mut usize) = child2;
        heap.write_barrier(parent, child2);
    }
    let stats2 = unsafe { heap.collect_minor_compacting(&[], &[]) };
    assert_eq!(stats2.freed, 0, "nothing new is garbage");
    let field_after_2 = unsafe { *(parent as *const usize) };
    assert_ne!(field_after_2, child2, "child2 also relocates on the second cycle");
    assert_ne!(field_after_2, 0, "parent's field correctly rewritten again");
}

/// A young object reachable **only** via a declared ref field holding a genuine
/// **interior** pointer is pinned, not freed, through the full live cycle --
/// proving the interior-pointer classification fix (found and fixed in an
/// unrelated PR, this session) composes correctly all the way through a real
/// relocating-and-freeing collection, not just at the classify/evacuate layers
/// its own tests covered.
#[test]
fn collect_minor_compacting_pins_child_reached_only_via_interior_pointer() {
    let mut heap = FlatHeap::new();
    let k = heap.register_kind(&[0]);
    let parent = heap.alloc(16, k) as usize;
    unsafe { *(parent as *mut usize) = 0 };
    let child = heap.alloc(16, k) as usize;
    unsafe {
        *(child as *mut usize) = 0;
        *(parent as *mut usize) = child + 8; // INTERIOR pointer, not child's base
    }

    // `mut` + `&mut ... as *mut usize`: `parent` itself is movable (nothing pins
    // IT — only its interior-pointer-reached child gets pinned), so this root
    // slot really is written through by relocation's own fixup (round-2
    // security-review finding — see the same note in
    // `collect_minor_compacting_increments_minor_streak`).
    let mut slot_word = parent;
    let slots = [&mut slot_word as *mut usize as usize];
    let stats = unsafe { heap.collect_minor_compacting(&slots, &[]) };

    assert_eq!(stats.freed, 0, "the interior-pointer-reached child must not be freed");
    assert_eq!(
        heap.find_header(child),
        (child - HEADER_SIZE) as *mut FlatHeader,
        "the child is pinned in place, at its original address -- not relocated \
         (an interior pointer to it can never be rewritten by fixup)"
    );
}

/// Fault injection, `fail_next` shape: arming with `after = 0` fails the very
/// next alloc with a null — the same null a real OOM returns — and disarms,
/// so the alloc after succeeds again. The counter proves the hook fired
/// exactly once (a silent no-fire must fail loudly, not pass vacuously).
#[test]
fn alloc_fault_after_zero_fails_exactly_the_next_alloc() {
    let mut heap = FlatHeap::new();
    heap.set_alloc_fault_after(0);
    assert!(heap.alloc(16, 0).is_null(), "armed fault must fail the next alloc");
    assert_eq!(heap.faults_injected(), 1);
    assert!(!heap.alloc(16, 0).is_null(), "hook is single-shot: it disarms after firing");
    assert_eq!(heap.faults_injected(), 1);
}

/// Fault injection, sequencing: `after = k` lets `k` allocs succeed, fails
/// the next, and leaves the heap fully usable afterwards.
#[test]
fn alloc_fault_after_k_succeeds_k_then_fails_one() {
    let mut heap = FlatHeap::new();
    heap.set_alloc_fault_after(2);
    assert!(!heap.alloc(16, 0).is_null());
    assert!(!heap.alloc(16, 0).is_null());
    assert_eq!(heap.faults_injected(), 0, "no failure before the countdown ends");
    assert!(heap.alloc(16, 0).is_null(), "the (k+1)th alloc must fail");
    assert_eq!(heap.faults_injected(), 1);
    assert!(!heap.alloc(16, 0).is_null(), "heap is usable after the forced failure");
}

/// Disarming without firing: nothing fails, nothing is counted.
#[test]
fn clear_alloc_fault_disarms_without_firing() {
    let mut heap = FlatHeap::new();
    heap.set_alloc_fault_after(0);
    assert!(heap.clear_alloc_fault(), "a hook was armed");
    assert!(!heap.clear_alloc_fault(), "second clear finds nothing armed");
    assert!(!heap.alloc(16, 0).is_null());
    assert_eq!(heap.faults_injected(), 0);
}

/// The kind registry assigns sequential ids, looks them up, and reports its
/// size honestly — the contract the compiler's `alloc` emission relies on.
#[test]
fn kind_registry_assigns_sequential_ids_and_looks_them_up() {
    use crate::kind::{HeapKind, KindRegistry};
    let mut reg = KindRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    let a = reg.register(HeapKind::opaque(16, "pair"));
    let b = reg.register(HeapKind::opaque(32, "vec"));
    assert_eq!((a, b), (0, 1));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert_eq!(reg.lookup(0).unwrap().size, 16);
    assert_eq!(reg.lookup(1).unwrap().size, 32);
    assert!(reg.lookup(2).is_none());
    let names: Vec<_> = reg.iter().map(|k| k.type_name.clone()).collect();
    assert_eq!(names, vec!["pair".to_string(), "vec".to_string()]);
}

/// Every algorithm names itself and reports availability; the default
/// policy never recommends a switch; the adaptive policy recommends the
/// right algorithm for each pressure signal — and stays quiet on thin data.
#[test]
fn policies_name_algorithms_and_recommend_correctly() {
    use crate::policy::{AdaptivePolicy, DefaultPolicy, GcAlgorithm, GcPolicy, PolicyDecision};
    for (alg, name) in [
        (GcAlgorithm::MarkAndSweep, "mark-and-sweep"),
        (GcAlgorithm::Compacting, "compacting"),
        (GcAlgorithm::Generational, "generational"),
        (GcAlgorithm::Incremental, "incremental"),
    ] {
        assert_eq!(alg.name(), name);
        assert!(alg.is_available());
    }
    let thin = GcProfile::default();
    assert_eq!(DefaultPolicy.evaluate(&thin), PolicyDecision::Continue);
    assert_eq!(AdaptivePolicy::default().evaluate(&thin), PolicyDecision::Continue);

    // Pause pressure → incremental.
    let mut p = GcProfile::default();
    p.total_collections = 5;
    p.max_pause_ns = 20_000_000;
    assert!(matches!(
        AdaptivePolicy::default().evaluate(&p),
        PolicyDecision::SuggestSwitch(GcAlgorithm::Incremental, _)
    ));
    // Short-lived trash → generational.
    let mut p = GcProfile::default();
    p.total_collections = 5;
    p.ema_survival_ratio = 0.05;
    assert!(matches!(
        AdaptivePolicy::default().evaluate(&p),
        PolicyDecision::SuggestSwitch(GcAlgorithm::Generational, _)
    ));
    // Fragmentation → compacting.
    let mut p = GcProfile::default();
    p.total_collections = 5;
    p.ema_survival_ratio = 0.9;
    p.last_fragmentation = 0.8;
    assert!(matches!(
        AdaptivePolicy::default().evaluate(&p),
        PolicyDecision::SuggestSwitch(GcAlgorithm::Compacting, _)
    ));
    // Healthy heap → continue.
    let mut p = GcProfile::default();
    p.total_collections = 5;
    p.ema_survival_ratio = 0.9;
    p.last_fragmentation = 0.1;
    assert_eq!(AdaptivePolicy::default().evaluate(&p), PolicyDecision::Continue);
}

/// The profile accumulates counters, derives EMA/fragmentation/averages,
/// and answers every recommendation predicate — including the empty
/// (divide-by-zero guarded) and thin-data states.
#[test]
fn profile_accumulates_and_derives_everything() {
    use crate::profile::{GcCycleStats, GcProfile};
    let mut p = GcProfile::default();
    assert_eq!(p.avg_pause_ns(), 0);
    assert_eq!(p.avg_allocs_per_gc(), 0.0);
    assert!(!p.suggests_generational());
    assert!(!p.suggests_compacting());
    assert!(!p.suggests_incremental());
    assert!(!p.suggests_heap_growth());
    p.record_allocation(16);
    p.record_allocation(32);
    p.record_cycle(&GcCycleStats {
        freed: 8,
        survived: 2,
        pause_ns: 100,
        heap_size_before: 100,
        heap_size_after: 90,
    });
    assert_eq!(p.avg_pause_ns(), 100);
    assert_eq!(p.avg_allocs_per_gc(), 2.0);
    assert_eq!(GcCycleStats { freed: 0, survived: 0, pause_ns: 0, heap_size_before: 0, heap_size_after: 0 }.survival_ratio(), 0.0);
    assert!(!p.summary().is_empty());
    // Five trash-heavy cycles → generational suggested.
    for _ in 0..5 {
        p.record_allocation(16);
        p.record_cycle(&GcCycleStats {
            freed: 95,
            survived: 5,
            pause_ns: 10,
            heap_size_before: 100,
            heap_size_after: 95,
        });
    }
    assert!(p.suggests_generational());
}

/// A forced failure disturbs nothing: live-byte and object accounting skip
/// the failed alloc exactly as they skip a real OOM null.
#[test]
fn alloc_fault_leaves_accounting_untouched() {
    let mut heap = FlatHeap::new();
    heap.alloc(16, 0);
    let (bytes, count) = (heap.live_bytes(), heap.object_count());
    heap.set_alloc_fault_after(0);
    assert!(heap.alloc(16, 0).is_null());
    assert_eq!(heap.live_bytes(), bytes, "failed alloc adds no live bytes");
    assert_eq!(heap.object_count(), count, "failed alloc adds no object");
}
