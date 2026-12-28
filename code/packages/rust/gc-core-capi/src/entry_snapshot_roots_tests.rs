//! Synthetic root-set checks for the Linux x86-64 entry snapshot contract.
//! These exercise the root constructor and heap inputs without running the
//! machine-stack trampoline or making claims about an ambient Rust stack.

use super::build_entry_precise_roots;
use crate::global_roots;
use gc_core::FlatHeap;

#[repr(align(16))]
struct SyntheticStack([usize; 32]);

#[test]
fn entry_snapshot_and_caller_roots_survive_but_cold_prefix_does_not() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    global_roots::reset();

    let mut heap = FlatHeap::new();
    let snapshot_live = heap.alloc(16, 0) as usize;
    let caller_live = heap.alloc(16, 0) as usize;
    let global_live = heap.alloc(16, 0) as usize;
    let cold_only = heap.alloc(16, 0) as usize;
    assert!(snapshot_live != 0 && caller_live != 0 && global_live != 0 && cold_only != 0);

    let mut stack = SyntheticStack([0; 32]);
    let base = stack.0.as_mut_ptr() as usize + core::mem::size_of_val(&stack.0);
    let anchor = stack.0.as_mut_ptr() as usize + 8 * core::mem::size_of::<usize>();
    let snapshot = (anchor - 6 * core::mem::size_of::<usize>()) as *const usize;
    stack.0[1] = cold_only;
    stack.0[2] = snapshot_live;
    stack.0[8] = base;
    stack.0[9] = 0;
    stack.0[12] = caller_live;
    core::hint::black_box(stack.0[12]);

    let mut global_slot = [global_live as i64];
    let _reset = global_roots::ResetOnDrop;
    assert_eq!(
        unsafe { global_roots::register(global_slot.as_mut_ptr(), 1) },
        1
    );

    let mut slots = Vec::new();
    let mut regions = Vec::new();
    assert!(unsafe {
        build_entry_precise_roots(anchor, base, snapshot, 6, &mut slots, &mut regions)
    });
    assert!(regions
        .iter()
        .any(|&(p, len)| { p == snapshot.cast() && len == 6 * core::mem::size_of::<usize>() }));
    assert!(slots.contains(&(global_slot.as_ptr() as usize)));

    let cycle = unsafe { heap.collect_mixed(&slots, &regions) };
    assert_eq!(
        cycle.freed, 1,
        "only the unscanned cold-prefix object is reclaimed"
    );
    assert_eq!(heap.live_bytes(), 3 * 16);
    assert_eq!(heap.payload_size_at_base(snapshot_live), Some(16));
    assert_eq!(heap.payload_size_at_base(caller_live), Some(16));
    assert_eq!(heap.payload_size_at_base(global_live), Some(16));
    assert_eq!(heap.payload_size_at_base(cold_only), None);
}

#[test]
fn malformed_entry_snapshot_is_refused_before_outputs_change() {
    let mut stack = SyntheticStack([0; 32]);
    let base = stack.0.as_mut_ptr() as usize + core::mem::size_of_val(&stack.0);
    let anchor = stack.0.as_mut_ptr() as usize + 8 * core::mem::size_of::<usize>();
    let snapshot = (anchor - 6 * core::mem::size_of::<usize>()) as *const usize;
    let mut slots = vec![0x1234];
    let mut regions = vec![(core::ptr::null(), 0)];

    assert!(!unsafe {
        build_entry_precise_roots(anchor, base, core::ptr::null(), 6, &mut slots, &mut regions)
    });
    assert!(!unsafe {
        build_entry_precise_roots(anchor, base, snapshot, 5, &mut slots, &mut regions)
    });
    assert!(!unsafe {
        build_entry_precise_roots(
            anchor,
            base,
            snapshot.wrapping_add(1),
            6,
            &mut slots,
            &mut regions,
        )
    });
    assert!(!unsafe {
        build_entry_precise_roots(anchor, anchor, snapshot, 6, &mut slots, &mut regions)
    });
    assert!(!unsafe {
        build_entry_precise_roots(anchor, anchor + 8, snapshot, 6, &mut slots, &mut regions)
    });
    assert!(!unsafe {
        build_entry_precise_roots(
            anchor,
            anchor + super::MAX_STACK_SCAN + 1,
            snapshot,
            6,
            &mut slots,
            &mut regions,
        )
    });
    let unaligned_anchor = anchor + 1;
    let unaligned_snapshot = (unaligned_anchor - 6 * core::mem::size_of::<usize>()) as *const usize;
    assert!(!unsafe {
        build_entry_precise_roots(
            unaligned_anchor,
            base,
            unaligned_snapshot,
            6,
            &mut slots,
            &mut regions,
        )
    });
    assert_eq!(slots, [0x1234]);
    assert_eq!(regions.len(), 1);
    assert!(regions[0].0.is_null());
    assert_eq!(regions[0].1, 0);
}
