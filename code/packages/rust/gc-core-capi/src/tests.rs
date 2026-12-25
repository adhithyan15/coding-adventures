use super::*;

/// `__gc_register_stackmap_module` registers every function in one flat table —
/// the exact shape a native-AOT image emits into `.rodata`. Each entry must land
/// as if `__gc_register_stackmap` had been called for it, and a later
/// `resolve(func_start + pc_offset)` must recover that entry's slots.
#[test]
fn module_registration_registers_every_entry() {
    // Serialise against every other registry-touching test (shared REGISTRY).
    let _g = stackmap_registry::REG_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    __gc_stackmap_reset();
    assert_eq!(__gc_stackmap_count(), 0);

    // Two functions, at disjoint (fake) code ranges. Function 0 has one safepoint
    // at pc 4 naming slots [-8, -16]; function 1 has one at pc 8 naming [16].
    let pcs0 = [4u32];
    let counts0 = [2i32];
    let slots0 = [-8i32, -16];
    let pcs1 = [8u32];
    let counts1 = [1i32];
    let slots1 = [16i32];

    let entries = [
        GcStackmapModuleEntry {
            func_start: 0x1_0000,
            func_len: 0x100,
            num_records: 1,
            pc_offsets: pcs0.as_ptr(),
            frame_sizes: core::ptr::null(),
            callee_masks: core::ptr::null(),
            slot_counts: counts0.as_ptr(),
            slots_flat: slots0.as_ptr(),
        },
        GcStackmapModuleEntry {
            func_start: 0x2_0000,
            func_len: 0x80,
            num_records: 1,
            pc_offsets: pcs1.as_ptr(),
            frame_sizes: core::ptr::null(),
            callee_masks: core::ptr::null(),
            slot_counts: counts1.as_ptr(),
            slots_flat: slots1.as_ptr(),
        },
    ];

    let n = unsafe { __gc_register_stackmap_module(entries.as_ptr(), 2) };
    assert_eq!(n, 2, "two records registered (one per function)");
    assert_eq!(__gc_stackmap_count(), 2, "both functions are in the registry");

    // Each function's record resolves at its own address.
    let r0 = stackmap_registry::resolve(0x1_0000 + 4).expect("fn0 record");
    assert_eq!(r0.slots, vec![-8, -16]);
    let r1 = stackmap_registry::resolve(0x2_0000 + 8).expect("fn1 record");
    assert_eq!(r1.slots, vec![16]);
    // An address in neither range resolves to nothing.
    assert!(stackmap_registry::resolve(0x9_9999).is_none());

    __gc_stackmap_reset();
}

/// Degenerate inputs are inert: a null table or non-positive count is a no-op,
/// matching the "image upholds the contract" stance without trapping.
#[test]
fn module_registration_tolerates_degenerate_inputs() {
    let _g = stackmap_registry::REG_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    __gc_stackmap_reset();
    assert_eq!(unsafe { __gc_register_stackmap_module(core::ptr::null(), 0) }, 0);
    assert_eq!(unsafe { __gc_register_stackmap_module(core::ptr::null(), 5) }, 0);
    let empty: [GcStackmapModuleEntry; 0] = [];
    assert_eq!(unsafe { __gc_register_stackmap_module(empty.as_ptr(), 0) }, 0);
    assert_eq!(__gc_stackmap_count(), 0);
}

// The exported functions share one process-wide `HEAP`, so the whole ABI
// flow lives in a SINGLE test — cargo runs tests in parallel threads, and
// interleaving two tests over the shared heap would be nondeterministic.
#[test]
fn c_abi_alloc_collect_flow() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    assert_eq!(__gc_live_bytes(), 0);
    assert_eq!(__gc_collection_count(), 0);

    // Allocate two real, distinct, writable blocks.
    let a = __gc_alloc(16);
    let b = __gc_alloc(16);
    assert!(a != 0 && b != 0 && a != b);
    assert_eq!(__gc_live_bytes(), 32);
    // The pointers are real memory: write and read back.
    unsafe {
        *(a as *mut i64) = 0x1122_3344_5566_7788u64 as i64;
        *(b as *mut i64) = -7;
        assert_eq!(*(a as *mut i64), 0x1122_3344_5566_7788u64 as i64);
        assert_eq!(*(b as *mut i64), -7);
    }

    // Collect rooting only `a`: `b` is reclaimed.
    let roots = [a];
    let freed = unsafe { __gc_collect_roots(roots.as_ptr(), 1) };
    assert_eq!(freed, 1);
    assert_eq!(__gc_live_bytes(), 16);
    assert_eq!(__gc_collection_count(), 1);
    // `a` is still valid memory.
    unsafe {
        assert_eq!(*(a as *mut i64), 0x1122_3344_5566_7788u64 as i64);
    }

    // __gc_collect_region: root from a raw memory region (as a native runtime
    // would scan a register block / stack slice). The region names the two live
    // objects `a` and `c`; `d` has no candidate word in it, so only `d` is
    // reclaimed. (The region must name *every* live object — a real stack scan
    // sees all of them; here we list them explicitly.)
    let c = __gc_alloc(16);
    let d = __gc_alloc(16);
    assert_eq!(__gc_live_bytes(), 48); // a(16) + c(16) + d(16)
    let region: [i64; 4] = [0x1234, a, c, 99];
    let freed_r = unsafe {
        __gc_collect_region(
            region.as_ptr() as *const u8,
            std::mem::size_of_val(&region) as i64,
        )
    };
    assert_eq!(freed_r, 1, "d (no candidate in region) is freed");
    assert_eq!(__gc_live_bytes(), 32); // a + c survive
    let _ = d;

    // Collect with no roots frees the rest (a and c).
    let freed2 = unsafe { __gc_collect_roots(std::ptr::null(), 0) };
    assert_eq!(freed2, 2);
    assert_eq!(__gc_live_bytes(), 0);
    assert_eq!(__gc_collection_count(), 3);

    // Degenerate allocs fail to null.
    assert_eq!(__gc_alloc(0), 0);
    assert_eq!(__gc_alloc(-5), 0);

    // Reset drops everything and zeroes counters.
    __gc_alloc(64);
    assert_eq!(__gc_live_bytes(), 64);
    __gc_reset();
    assert_eq!(__gc_live_bytes(), 0);
    assert_eq!(__gc_collection_count(), 0);
}

/// The generational tenuring age is settable + gettable through the C ABI and
/// clamps the threshold to `1..=255`. (The *behaviour* aging drives — a survivor
/// staying young `threshold-1` collections — is covered by gc-core's own tests;
/// this checks the ABI wiring and the `i64 → u8` clamp.)
#[test]
fn c_abi_set_and_get_tenure_age_clamps() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // Default is immediate tenuring.
    assert_eq!(__gc_tenure_age(), 1, "default threshold is 1");

    // Round-trips a normal value.
    __gc_set_tenure_age(4);
    assert_eq!(__gc_tenure_age(), 4);

    // Clamps: 0 and negatives → 1; > u8::MAX → 255.
    __gc_set_tenure_age(0);
    assert_eq!(__gc_tenure_age(), 1, "0 clamps to 1");
    __gc_set_tenure_age(-9);
    assert_eq!(__gc_tenure_age(), 1, "negative clamps to 1");
    __gc_set_tenure_age(1000);
    assert_eq!(__gc_tenure_age(), 255, "over-large clamps to u8::MAX");

    // `__gc_reset` drops the heap but a fresh heap re-defaults to 1.
    __gc_reset();
    assert_eq!(__gc_tenure_age(), 1, "reset restores the default threshold");
}

/// The minor-streak cap (AOT00-T8) is settable + gettable through the C ABI and
/// clamps to `1..=u32::MAX` — mirrors `c_abi_set_and_get_tenure_age_clamps`.
#[test]
fn c_abi_set_and_get_max_minor_streak_clamps() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    assert_eq!(__gc_max_minor_streak(), 8, "default cap is 8");

    __gc_set_max_minor_streak(3);
    assert_eq!(__gc_max_minor_streak(), 3);

    __gc_set_max_minor_streak(0);
    assert_eq!(__gc_max_minor_streak(), 1, "0 clamps to 1");
    __gc_set_max_minor_streak(-9);
    assert_eq!(__gc_max_minor_streak(), 1, "negative clamps to 1");

    __gc_reset();
    assert_eq!(__gc_max_minor_streak(), 8, "reset restores the default cap");
}

/// `__gc_is_auto_minor`/`__gc_set_auto_minor` forward to `FlatHeap::auto_minor`/
/// `set_auto_minor`, off by default — the security-review fix that keeps
/// `__gc_safepoint` from running an automatic minor collection until the embedder
/// attests barrier coverage.
#[test]
fn c_abi_auto_minor_defaults_off_and_is_settable() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    assert_eq!(__gc_is_auto_minor(), 0, "off by default");
    __gc_set_auto_minor(1);
    assert_eq!(__gc_is_auto_minor(), 1);
    __gc_set_auto_minor(0);
    assert_eq!(__gc_is_auto_minor(), 0);

    __gc_set_auto_minor(1);
    __gc_reset();
    assert_eq!(__gc_is_auto_minor(), 0, "reset restores the default (off)");
}

/// `__gc_register_kind` + `__gc_alloc_kind` give **precise** interior tracing
/// through the C ABI: a heap pointer in a non-reference field of a typed
/// object is not followed, so its pointee is reclaimed.
#[test]
fn c_abi_register_kind_precise_trace() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // A kind whose only ref field is at byte offset 0.
    let offsets = [0i64];
    let rec = unsafe { __gc_register_kind(offsets.as_ptr(), 1) };
    assert!(rec >= 1, "kind ids are 1-based");

    let target = __gc_alloc(16); // opaque pointee
    let container = __gc_alloc_kind(16, rec as u16);
    assert!(target != 0 && container != 0);
    unsafe {
        *(container as *mut i64) = 0; // field@0 (ref) = null
        *((container as usize + 8) as *mut i64) = target; // field@8 (non-ref) = phantom
    }
    assert_eq!(__gc_live_bytes(), 32);

    // Root only the container; precise tracing follows offset 0 only.
    let roots = [container];
    let freed = unsafe { __gc_collect_roots(roots.as_ptr(), 1) };
    assert_eq!(freed, 1, "the non-ref-field pointee is reclaimed precisely");
    assert_eq!(__gc_live_bytes(), 16, "the container survives");
    // Container memory is still valid.
    assert_eq!(unsafe { *(container as *const i64) }, 0);

    __gc_reset();
}

/// `__gc_register_ref_array_kind` + `__gc_alloc_kind` trace a **variable-length reference
/// array** through the C ABI: every word of the tail region is followed, so an element is
/// retained while it is referenced and reclaimed once its only slot is cleared — and one kind
/// serves arrays of different lengths.
#[test]
fn c_abi_register_ref_array_kind_traces_tail() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // A pure reference array: no fixed fields, tail from offset 0 (every word is a ref).
    let arr_kind = unsafe { __gc_register_ref_array_kind(std::ptr::null(), 0, 0) };
    assert!(arr_kind >= 1, "kind ids are 1-based");

    // A length-2 array [elem, <cleared>] and a length-3 array — same kind, different sizes.
    let elem = __gc_alloc(16);
    let arr2 = __gc_alloc_kind(16, arr_kind as u16);
    let arr3 = __gc_alloc_kind(24, arr_kind as u16); // same kind, longer instance
    assert!(elem != 0 && arr2 != 0 && arr3 != 0);
    unsafe {
        *(arr2 as *mut i64) = elem; // arr2[0] = elem (a real reference in the tail)
        *((arr2 as usize + 8) as *mut i64) = 0; // arr2[1] = null
        *(arr3 as *mut i64) = 0;
        *((arr3 as usize + 8) as *mut i64) = 0;
        *((arr3 as usize + 16) as *mut i64) = 0; // arr3 all-null (its 3-slot tail is scanned)
    }

    // Root both arrays: `elem` is reachable via arr2's tail → nothing freed. Live bytes =
    // elem(16) + arr2(16) + arr3(24) = 56.
    let roots = [arr2, arr3];
    let freed = unsafe { __gc_collect_roots(roots.as_ptr(), 2) };
    assert_eq!(freed, 0, "the element is retained via the array's reference tail");
    assert_eq!(__gc_live_bytes(), 56, "elem + both arrays survive");

    // Clear arr2[0] and collect again: `elem` is now unreferenced → reclaimed, proving the
    // tail slot (not some other path) was what kept it alive.
    unsafe { *(arr2 as *mut i64) = 0 };
    let freed2 = unsafe { __gc_collect_roots(roots.as_ptr(), 2) };
    assert_eq!(freed2, 1, "clearing the tail slot reclaims the element");
    assert_eq!(__gc_live_bytes(), 40, "only the two arrays remain (16 + 24)");

    __gc_reset();
}

/// `__gc_kind_of` reports an object's kind id through the C ABI, so a frontend can tell a
/// closure kind from a cons kind (e.g. for `procedure?` / `pair?`), and returns `0` for
/// kind-0 / null / non-heap addresses without an out-of-bounds read.
#[test]
fn c_abi_kind_of_discriminates_classes() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    let cons_offsets = [0i64, 8];
    let cons_kind = unsafe { __gc_register_kind(cons_offsets.as_ptr(), 2) };
    // A closure kind: code_ptr @0 (non-ref), captured refs tail from offset 8.
    let closure_kind = unsafe { __gc_register_ref_array_kind(std::ptr::null(), 0, 8) };
    assert!(cons_kind >= 1 && closure_kind >= 1 && cons_kind != closure_kind);

    let pair = __gc_alloc_kind(16, cons_kind as u16);
    let closure = __gc_alloc_kind(24, closure_kind as u16);
    let opaque = __gc_alloc(16); // kind 0
    assert!(pair != 0 && closure != 0 && opaque != 0);

    assert_eq!(unsafe { __gc_kind_of(pair) }, cons_kind, "pair → cons kind");
    assert_eq!(unsafe { __gc_kind_of(closure) }, closure_kind, "closure → closure kind");
    assert_eq!(unsafe { __gc_kind_of(opaque) }, 0, "kind-0 object → 0");
    assert_eq!(unsafe { __gc_kind_of(0) }, 0, "null → 0");
    assert_eq!(unsafe { __gc_kind_of(0x1234) }, 0, "non-heap address → 0 (no OOB read)");

    __gc_reset();
}

/// The generational C ABI is wired end-to-end: `__gc_write_barrier` records an
/// old→young store and `__gc_collect_minor` (stack-rooted) runs a minor cycle
/// that retains the barrier-reachable child while reclaiming young garbage.
#[test]
fn c_abi_generational_barrier_and_minor() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // Allocate a parent and tenure it to the old generation with a full collect.
    let parent = __gc_alloc(16);
    assert!(parent != 0);
    let roots = [parent];
    let _ = unsafe { __gc_collect_roots(roots.as_ptr(), 1) };

    // Store a fresh young child into the (now old) parent, through the barrier.
    let child = __gc_alloc(16);
    assert!(child != 0);
    unsafe {
        *(parent as *mut i64) = child; // old → young store
        __gc_write_barrier(parent, child);
    }
    // Also allocate some young garbage that nothing references.
    let _ = __gc_alloc(16);

    // A minor collect must not crash and must keep the barrier-reachable child
    // (its bytes stay live) while reclaiming the young garbage.
    let _ = unsafe { stack_scan::__gc_collect_minor() };
    assert!(
        __gc_live_bytes() >= 32,
        "parent + child survive the minor cycle"
    );
    // `child` memory is still valid.
    assert_eq!(unsafe { *(child as *const i64) }, 0);
    core::hint::black_box((parent, child));

    __gc_reset();
}

/// Exercise the public C ABI with the same kinds the native runtime registers.
#[test]
fn checked_byte_abi_distinguishes_buffer_failures() {
    let _serial = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    __gc_reset();
    let buffer = __gc_alloc_byte_buffer(3);
    let empty = __gc_alloc_byte_buffer(0);
    let unrelated = __gc_alloc(3);
    assert_eq!(__gc_load_byte(buffer, 2), 0);
    assert_eq!(__gc_store_byte(buffer, 2, 511), 0);
    assert_eq!(__gc_load_byte(buffer, 2), 255);
    assert_eq!(__gc_load_byte(buffer, 1), 0);
    assert_eq!(__gc_load_byte(0, 0), BYTE_NULL);
    assert_eq!(__gc_store_byte(unrelated, 0, 42), BYTE_TYPE);
    assert_eq!(__gc_load_byte(empty, 0), BYTE_BOUNDS);
    assert_eq!(__gc_store_byte(buffer, 3, 42), BYTE_BOUNDS);
    assert_eq!(__gc_load_byte(buffer, -1), BYTE_BOUNDS);
    __gc_reset();
    // An unrelated kind can now reuse a former numeric ID. The new heap
    // accepts only buffers allocated from its own dedicated kinds.
    let unrelated_kind = with_heap(|heap| heap.register_kind(&[]));
    let unrelated = __gc_alloc_kind(3, unrelated_kind);
    let buffer = __gc_alloc_byte_buffer(3);
    assert_eq!(__gc_load_byte(unrelated, 0), BYTE_TYPE);
    assert_eq!(__gc_store_byte(buffer, 0, 1), 0);
    assert_eq!(__gc_load_byte(buffer, 0), 1);
    __gc_reset();
}

/// Exhaust all index classes around every length up to 32. Checking a Rust
/// slice supplies an oracle independent of the runtime's allocation lookup.
#[test]
fn checked_byte_matches_slice_indexing_on_small_buffers() {
    let mut heap = FlatHeap::new();
    let kind = heap.register_kind(&[]);
    let empty_kind = heap.register_kind(&[]);
    for len in 0..=32 {
        let physical_kind = if len == 0 { empty_kind } else { kind };
        let base = heap.alloc(len.max(1), physical_kind) as i64;
        let oracle = vec![0_u8; len];
        for index in -2..=34 {
            let expected = usize::try_from(index).ok().and_then(|i| oracle.get(i));
            match expected {
                Some(_) => {
                    let byte = checked_byte(&heap, base, index, kind, empty_kind).unwrap();
                    assert_eq!(byte.addr() - base as usize, index as usize);
                }
                None => assert_eq!(
                    checked_byte(&heap, base, index, kind, empty_kind), Err(BYTE_BOUNDS),
                ),
            }
        }
    }
}

/// Seeded fuzzing keeps the allocations small and varies the full signed index
/// word. Every other sample falls near a real buffer so successful paths get
/// comparable coverage to large-index boundary failures.
#[test]
fn checked_byte_fuzz_matches_the_safe_slice_oracle() {
    let mut heap = FlatHeap::new();
    let kind = heap.register_kind(&[]);
    let empty_kind = heap.register_kind(&[]);
    let buffers: Vec<_> = (1..=32).map(|len| (heap.alloc(len, kind) as i64, vec![0_u8; len])).collect();
    let mut state = 0x4e17_9d5b_839a_6241_u64;
    for iteration in 0..100_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let (base, oracle) = &buffers[((state >> 32) as usize) % buffers.len()];
        let index = if iteration % 2 == 0 {
            (state % (oracle.len() as u64 + 4)) as i64 - 2
        } else {
            state as i64
        };
        let expected = usize::try_from(index).ok().and_then(|index| oracle.get(index));
        let actual = checked_byte(&heap, *base, index, kind, empty_kind);
        if expected.is_some() {
            assert_eq!(actual.unwrap().addr() - *base as usize, index as usize);
        } else {
            assert_eq!(actual, Err(BYTE_BOUNDS));
        }
    }
}

/// Out of collector memory reaches a C caller as `-GcError::code()`, with the
/// heap left alone, and the next call works.
#[test]
fn a_collection_that_runs_out_of_memory_returns_a_negative_code() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    let kept = __gc_alloc(16);
    let _garbage = __gc_alloc(16);
    let roots = [kept];
    let budget = |n| with_heap(|h| h.set_reservation_budget(n));
    // SAFETY: `roots` is one readable word.
    unsafe {
        budget(Some(0)); // the root list
        assert_eq!(__gc_collect_roots(roots.as_ptr(), 1), -3);
        budget(Some(1)); // the worklist
        assert_eq!(__gc_collect_roots(roots.as_ptr(), 1), -1);
        budget(Some(0));
        // A raw region has no root list to build, so the worklist is first.
        assert_eq!(__gc_collect_region(roots.as_ptr().cast(), 8), -1);
        assert_eq!(__gc_live_bytes(), 32, "nothing was freed");
        assert_eq!(__gc_collection_count(), 0);
        budget(None);
        assert_eq!(__gc_collect_roots(roots.as_ptr(), 1), 1);
    }
    assert_eq!(__gc_live_bytes(), 16);
    __gc_reset();
}

/// The stack-walking entry points report the same way, and a finish that fails
/// does not leave the incremental cycle open (which would stop paced
/// collection for good).
#[test]
fn stack_rooted_collections_report_exhaustion_too() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    let _object = __gc_alloc(16);
    let budget = |n| with_heap(|h| h.set_reservation_budget(n));
    // SAFETY: the test thread owns its stack.
    unsafe {
        budget(Some(0));
        assert_eq!(stack_scan::__gc_collect_precise(), -3);
        assert_eq!(stack_scan::__gc_collect_compacting(), -3);
        assert_eq!(stack_scan::__gc_collect(), -1, "no globals: the worklist is first");
        assert_eq!(stack_scan::__gc_collect_incremental_start(), -3);
        assert!(!with_heap(|h| h.incremental_in_progress()));

        budget(None);
        assert_eq!(stack_scan::__gc_collect_incremental_start(), 0);
        budget(Some(0));
        assert_eq!(stack_scan::__gc_collect_incremental_finish(), -3);
        assert!(!with_heap(|h| h.incremental_in_progress()));
        assert_eq!(__gc_collection_count(), 0);

        budget(None);
        assert!(stack_scan::__gc_collect_precise() >= 0);
    }
    assert_eq!(__gc_collection_count(), 1);
    __gc_reset();
}
