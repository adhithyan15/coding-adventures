//! Regression cases for malformed or incomplete frame geometry. These tests
//! provide their own fully initialized stack buffers and local heaps so root
//! coverage does not depend on the process's ambient stack.

use gc_core::FlatHeap;
use std::sync::MutexGuard;

struct CleanRegistry {
    _guard: MutexGuard<'static, ()>,
}

impl CleanRegistry {
    fn new() -> Self {
        let guard = crate::stackmap_registry::REG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::__gc_stackmap_reset();
        Self { _guard: guard }
    }
}

impl Drop for CleanRegistry {
    fn drop(&mut self) {
        crate::__gc_stackmap_reset();
    }
}

fn addr(stack: &[usize], index: usize) -> usize {
    stack.as_ptr().wrapping_add(index) as usize
}

fn assert_one_live_one_freed(heap: &FlatHeap, live: usize, cold: usize, freed: usize) {
    assert_eq!(heap.payload_size_at_base(live), Some(16));
    assert_eq!(heap.payload_size_at_base(cold), None);
    assert_eq!(freed, 1);
}

#[test]
fn short_frame_record_tails_preserve_candidate_word_coverage() {
    let _registry = CleanRegistry::new();

    // Sweep all eight absolute alignments for sp, while keeping the frame and
    // caller boundaries on the word grid relative to sp. Vary base through all
    // short-tail lengths, including tails that are too short for a full word.
    for sp_skew in 0..8 {
        for tail_len in 0..16 {
            let mut stack = [0u8; 80];
            let stack_base = stack.as_mut_ptr();
            let caller_offset = sp_skew + 32;
            unsafe {
                // No stack map is registered for this synthetic return address.
                core::ptr::write_unaligned(
                    stack_base.add(sp_skew + 24).cast::<usize>(),
                    0x7fff_0000 + tail_len + sp_skew,
                );
                // The saved caller link is the final write into this buffer.
                core::ptr::write_unaligned(
                    stack_base.add(sp_skew + 16).cast::<usize>(),
                    stack_base.add(caller_offset) as usize,
                );
            }

            // All final bounds are exposed after the buffer writes. The chain
            // uses sp-relative word boundaries even when absolute sp is skewed.
            let sp = stack.as_ptr() as usize + sp_skew;
            let start_fp = sp + 16;
            let caller_fp = sp + 32;
            let base = caller_fp + tail_len;
            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { super::build_precise_roots(start_fp, sp, base, &mut slots, &mut regions) };

            assert!(slots.is_empty());
            assert_eq!(regions.len(), if tail_len == 0 { 2 } else { 3 });
            assert_eq!(regions[0], (sp as *const u8, 16));
            assert_eq!(regions[1], (start_fp as *const u8, 16));
            if tail_len != 0 {
                assert_eq!(regions[2], (caller_fp as *const u8, tail_len));
            }
            // Every complete candidate word in the span is covered by a
            // readable region that starts on the same sp-relative word grid.
            let span_len = base - sp;
            for offset in (0..span_len.saturating_sub(7)).step_by(8) {
                let word = sp + offset;
                assert!(regions.iter().any(|(region, len)| {
                    let region = *region as usize;
                    region <= word
                        && word + core::mem::size_of::<usize>() <= region + *len
                        && (region - sp).is_multiple_of(core::mem::size_of::<usize>())
                }));
            }
            // The tail word at caller_fp is complete only for sizes eight
            // through fifteen; the coverage loop must include it then.
            assert_eq!(
                tail_len >= 8,
                (0..span_len.saturating_sub(7))
                    .step_by(8)
                    .any(|off| sp + off == caller_fp)
            );
        }
    }
}

#[test]
fn short_frame_record_tail_retains_live_and_reclaims_cold() {
    let _registry = CleanRegistry::new();

    for tail_len in 8..16 {
        let mut heap = FlatHeap::new();
        let live_ptr = heap.alloc(16, 0);
        let cold_ptr = heap.alloc(16, 0);
        assert!(!live_ptr.is_null());
        assert!(!cold_ptr.is_null());
        let live = live_ptr as usize;
        let cold = cold_ptr as usize;

        let mut stack = [0usize; 10];
        let caller_fp = addr(&stack, 4);
        stack[2] = caller_fp;
        stack[3] = 0x7ffe_0000 + tail_len; // unmapped frame
        stack[4] = live;
        stack[9] = cold;

        let sp = addr(&stack, 0);
        let start_fp = addr(&stack, 2);
        let base = caller_fp + tail_len; // cold at word 9 remains outside
        let mut slots = Vec::new();
        let mut regions = Vec::new();
        core::hint::black_box(&stack);
        unsafe { super::build_precise_roots(start_fp, sp, base, &mut slots, &mut regions) };
        let cycle = unsafe { heap.collect_mixed(&slots, &regions) };
        assert_one_live_one_freed(&heap, live, cold, cycle.freed);
    }
}

#[test]
fn unaligned_start_preserves_live_word_and_reclaims_cold() {
    let _registry = CleanRegistry::new();

    for start_offset in 1..8 {
        let mut heap = FlatHeap::new();
        let live_ptr = heap.alloc(16, 0);
        let cold_ptr = heap.alloc(16, 0);
        assert!(!live_ptr.is_null());
        assert!(!cold_ptr.is_null());
        let live = live_ptr as usize;
        let cold = cold_ptr as usize;

        let mut stack = [0usize; 10];
        stack[4] = live; // complete candidate word on the sp-relative grid
        stack[9] = cold;
        let caller_fp = addr(&stack, 8);
        let fp_byte_offset = start_offset;
        // The link is the final stack write. The byte buffer is owned and fully
        // initialized; the frame walker uses unaligned reads by contract.
        let stack_base = stack.as_mut_ptr().cast::<u8>();
        unsafe {
            core::ptr::write_unaligned(
                stack_base.add(fp_byte_offset + 8).cast::<usize>(),
                0x7ffd_0000 + start_offset,
            );
            core::ptr::write_unaligned(
                stack_base.add(fp_byte_offset).cast::<usize>(),
                caller_fp,
            );
        }

        let sp = addr(&stack, 0);
        let start_fp = sp + start_offset;
        let base = addr(&stack, 9); // cold at word 9 is outside the span
        let mut slots = Vec::new();
        let mut regions = Vec::new();
        core::hint::black_box(&stack);
        unsafe { super::build_precise_roots(start_fp, sp, base, &mut slots, &mut regions) };
        let cycle = unsafe { heap.collect_mixed(&slots, &regions) };
        assert_one_live_one_freed(&heap, live, cold, cycle.freed);
    }
}

#[test]
fn unaligned_forward_link_preserves_live_word_and_reclaims_cold() {
    let _registry = CleanRegistry::new();

    for link_offset in 1..8 {
        let mut heap = FlatHeap::new();
        let live_ptr = heap.alloc(16, 0);
        let cold_ptr = heap.alloc(16, 0);
        assert!(!live_ptr.is_null());
        assert!(!cold_ptr.is_null());
        let live = live_ptr as usize;
        let cold = cold_ptr as usize;

        let mut stack = [0usize; 10];
        stack[3] = live; // return-address-sized candidate at sp + 24
        stack[9] = cold;
        let caller_fp = addr(&stack, 2) + link_offset;
        // Store the misaligned link last, after all other synthetic-stack writes.
        stack[2] = caller_fp;

        let sp = addr(&stack, 0);
        let start_fp = addr(&stack, 2);
        let base = addr(&stack, 8); // cold at word 9 is outside the span
        let mut slots = Vec::new();
        let mut regions = Vec::new();
        core::hint::black_box(&stack);
        unsafe { super::build_precise_roots(start_fp, sp, base, &mut slots, &mut regions) };
        let cycle = unsafe { heap.collect_mixed(&slots, &regions) };
        assert_one_live_one_freed(&heap, live, cold, cycle.freed);
    }
}
