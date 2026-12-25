use super::*;
use crate::{__gc_alloc, __gc_alloc_byte_buffer, __gc_alloc_kind, __gc_reset, TEST_LOCK};

fn load(base: i64, index: i64) -> (i64, i64) {
    let mut value = 725;
    // SAFETY: value is an aligned, writable stack word.
    let status = unsafe { __gc_load_field(base, index, &mut value) };
    (status, value)
}

#[test]
fn checked_field_operations_preserve_words_and_reject_invalid_slots() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    __gc_reset();
    let pair = alloc_pair();
    let cell = __twig_gc_alloc_cell(3 * SLOT_BYTES as i64 + 1);
    let bytes = __gc_alloc_byte_buffer(16);
    let pair_kind = with_native_heap(|native| native.cell_pair_kind);
    let same_trace_layout = __gc_alloc_kind(16, pair_kind);
    assert!([pair, cell, bytes, same_trace_layout]
        .into_iter()
        .all(|base| base != 0));

    for (base, index, error) in [
        (0, -1, FieldTrap::Null),
        (bytes, 0, FieldTrap::Type),
        (same_trace_layout, 0, FieldTrap::Type),
        (cell, -1, FieldTrap::Bounds),
        (cell, 3, FieldTrap::Bounds),
        (pair, 2, FieldTrap::Bounds),
    ] {
        assert_eq!(load(base, index), (error as i64, 725));
        assert_eq!(__gc_store_field(base, index, 7), error as i64);
    }
    assert_eq!(load(pair, 0), (0, 0));
    assert_eq!(load(cell, 2), (0, 0));
    for value in [i64::MIN, -8, -2, -1, 0, i64::MAX] {
        assert_eq!(__gc_store_field(cell, 2, value), 0);
        assert_eq!(load(cell, 2), (0, value));
    }
    __gc_reset();
}

#[test]
fn checked_store_retains_a_young_reference_during_minor_collection() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    __gc_reset();
    let parent = alloc_pair();
    with_native_heap(|native| native.heap.collect(&[parent as usize])).unwrap();
    let child = __gc_alloc(8);
    assert_eq!(__gc_store_field(parent, 1, child), 0);
    with_native_heap(|native| {
        native.heap.collect_minor(&[parent as usize]).unwrap();
        assert_eq!(native.heap.payload_size_at_base(child as usize), Some(8));
    });
    assert_eq!(load(parent, 1), (0, child));
    __gc_reset();
}

#[test]
fn cell_class_survives_relocation_and_pair_kind_is_per_heap() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    __gc_reset();
    assert_ne!(alloc_pair(), 0);
    __gc_reset();

    // Give the fresh heap a different first kind. Pair allocation must
    // register its own layout on this heap before using the new kind ID.
    assert_ne!(__gc_alloc_byte_buffer(4), 0);
    let pair = alloc_pair();
    let kind = with_native_heap(|native| native.heap.kind_of(pair as usize));
    assert_eq!(kind, 2);
    assert_eq!(__gc_store_field(pair, 0, -38), 0);

    let mut root = pair as usize;
    let slot = core::ptr::addr_of_mut!(root) as usize;
    with_native_heap(|native| {
        // SAFETY: the stack slot is a live writable root containing the pair.
        unsafe { native.heap.collect_compacting(&[slot], &[]) }.unwrap();
    });
    assert_ne!(root, pair as usize);
    assert_eq!(load(root as i64, 0), (0, -38));
    assert_eq!(load(pair, 0), (FieldTrap::Type as i64, 725));
    __gc_reset();
}

#[test]
fn field_slot_admission_matches_widened_arithmetic() {
    let mut heap = FlatHeap::new();
    let mut random = 0x1741_a651_ef33_e2d5u64;
    for bytes in 1..=100 {
        let payload = heap.alloc_with_class(bytes, 0, CELL_CLASS);
        let base = payload as i64;
        assert_ne!(base, 0);
        for case in 0..=1024 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let index = if case <= 16 {
                i64::from(case) - 2
            } else {
                random as i64
            };
            let full_slot_end = (i128::from(index) + 1) * SLOT_BYTES as i128;
            let admitted = index >= 0 && full_slot_end <= bytes as i128;
            let actual = checked_field(&heap, base, index);
            assert_eq!(actual.is_ok(), admitted, "bytes={bytes}, index={index}");
            if let Ok(pointer) = actual {
                assert_eq!(
                    pointer as usize - payload as usize,
                    index as usize * SLOT_BYTES
                );
            } else {
                assert_eq!(actual, Err(FieldTrap::Bounds));
            }
        }
    }
}
