use super::*;
use crate::__gc_reset;

/// The twig-named aliases drive the same underlying collector as the `__gc_*`
/// ABI: alloc through `__twig_gc_alloc`, observe it via both accessors,
/// collect through the throttled + full entry points.
#[test]
fn twig_aliases_forward_to_gc_core() {
    // Serialise against the other HEAP-touching tests (shared process-wide heap).
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // Allocate through the twig alias; it must return a real, writable pointer
    // and be reflected in both twig-named accessors.
    let p = __twig_gc_alloc(16);
    assert!(p != 0);
    unsafe { *(p as *mut i64) = 0x7161 };
    assert_eq!(__twig_gc_live_bytes(), 16);
    assert_eq!(__twig_gc_collection_count(), 0);

    // Below the 1 MiB threshold, the safepoint is a no-op (throttled).
    unsafe { __twig_gc_safepoint() };
    assert_eq!(__twig_gc_collection_count(), 0);

    // A full collect runs a cycle; `p` is stack-rooted so it survives.
    unsafe { __twig_gc_collect() };
    assert_eq!(__twig_gc_collection_count(), 1);
    assert_eq!(unsafe { *(p as *const i64) }, 0x7161);
    core::hint::black_box(p);

    __gc_reset();
}

/// `__twig_gc_alloc_pair` returns a movable 2-word pair cell: an object it
/// references via a `{0,8}` slot is retained through it and reclaimed once the
/// slot is cleared — proving the two fields are traced precisely (a kind-0
/// block would pin conservatively, not trace).
#[test]
fn twig_alloc_pair_is_a_traced_movable_pair() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // A pair cell, plus a child object referenced only from the pair's field 0.
    let pair = __twig_gc_alloc_pair();
    let child = __twig_gc_alloc(16);
    assert!(pair != 0 && child != 0);
    // The allocator returns a raw (untagged) 16-aligned pointer.
    assert_eq!(pair & 0b1111, 0, "pair payload must be 16-aligned (low bits clear)");
    unsafe {
        *(pair as *mut i64) = child; // field 0 = child (a reference)
        *((pair as usize + 8) as *mut i64) = 0; // field 1 = null
    }

    // Root only the pair: the child survives via field 0 → 32 live bytes.
    let roots = [pair];
    let freed = unsafe { crate::__gc_collect_roots(roots.as_ptr(), 1) };
    assert_eq!(freed, 0, "child retained via the pair's traced field 0");
    assert_eq!(__twig_gc_live_bytes(), 32);

    // Clear field 0 → the child is reclaimed, proving the slot was traced.
    unsafe { *(pair as *mut i64) = 0 };
    let freed2 = unsafe { crate::__gc_collect_roots(roots.as_ptr(), 1) };
    assert_eq!(freed2, 1, "clearing field 0 reclaims the child (the slot is traced, not pinned)");

    __gc_reset();
}

/// `__twig_gc_register_ref_array_kind` forwards to the ref-array kind registration: an array
/// allocated under the returned kind has its reference **tail** traced, so an element stored
/// in a tail slot is retained via the array and reclaimed once that slot is cleared.
#[test]
fn twig_register_ref_array_kind_alias_forwards() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();

    // Register a pure reference array (no fixed fields, tail from offset 0) via the twig alias.
    let kind = unsafe { __twig_gc_register_ref_array_kind(core::ptr::null(), 0, 0) };
    assert!(kind >= 1, "kind ids are 1-based");

    let elem = __twig_gc_alloc(16);
    let arr = crate::__gc_alloc_kind(16, kind as u16); // a 2-slot array of the registered kind
    assert!(elem != 0 && arr != 0);
    unsafe {
        *(arr as *mut i64) = elem; // arr[0] = elem (a reference in the tail)
        *((arr as usize + 8) as *mut i64) = 0; // arr[1] = null
    }

    // Root only the array: `elem` survives via the tail → 32 live bytes.
    let roots = [arr];
    let freed = unsafe { crate::__gc_collect_roots(roots.as_ptr(), 1) };
    assert_eq!(freed, 0, "the element is retained via the array's reference tail");
    assert_eq!(__twig_gc_live_bytes(), 32);

    // Clear the tail slot → the element is reclaimed, proving the tail was traced.
    unsafe { *(arr as *mut i64) = 0 };
    let freed2 = unsafe { crate::__gc_collect_roots(roots.as_ptr(), 1) };
    assert_eq!(freed2, 1, "clearing the tail slot reclaims the element");

    __gc_reset();
}

/// The increment-C aliases forward to the precise/observability entry points:
/// `__twig_gc_collect_precise` runs a (stack-rooted) collection and returns a
/// count, and `__twig_gc_stackmap_count` reports the stack-map registry size.
#[test]
fn twig_precise_and_count_aliases_forward() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    __gc_reset();
    crate::__gc_stackmap_reset();

    // No functions registered yet → the count alias reads zero.
    assert_eq!(__twig_gc_stackmap_count(), 0);

    // A stack-rooted allocation survives a precise collect (no maps registered →
    // the walk degrades to a conservative scan, which roots `p` on this stack).
    let p = __twig_gc_alloc(16);
    assert!(p != 0);
    unsafe { *(p as *mut i64) = 0x5150 };
    let _freed = unsafe { __twig_gc_collect_precise() };
    assert_eq!(unsafe { *(p as *const i64) }, 0x5150, "precise collect kept the live root");
    core::hint::black_box(p);

    __gc_reset();
}
