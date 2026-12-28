//! # Precise stack walk — building the root set from a live frame-pointer chain
//!
//! This is the platform layer that turns a running machine stack into the two
//! root inputs [`gc_core::FlatHeap::collect_mixed`] consumes: **precise slots** for
//! the frames a backend stack-mapped, and **conservative regions** for the frames
//! it did not. It is the precise-root analogue of [`stack_scan`](crate::stack_scan)
//! (the fully-conservative C-stack scan): where that hands the whole `[sp, base)`
//! span to `collect_region`, this classifies the stack **frame by frame**.
//!
//! ## Frame links
//!
//! A native adapter decodes each frame and provides the caller's frame base
//! and return PC. The walk checks that the caller advances up the readable
//! stack and resolves the PC in the registered stack maps. A mapped frame
//! contributes its precise slots. An unmapped frame contributes its full
//! conservative span. On a decode failure the remaining stack is scanned
//! conservatively.
//!
//! ## Why this is sound — no live root is ever missed
//!
//! The union of everything the walk emits **covers every stack word that could be
//! a heap reference**:
//!
//! - `[sp, start_fp)` — the collector's own frames, below the first walked frame
//!   pointer — is always emitted as one conservative region (those frames are never
//!   stack-mapped).
//! - A frame map contributes its exact reference slots. For an unmapped frame,
//!   both intervals adjacent to its frame pointer are scanned conservatively.
//!   Native ABIs and compiler frame layouts can place live words above or below
//!   that pointer.
//! - If the chain breaks (a `caller_fp` fails the sanity check), the **entire
//!   remaining span** `[fp, base)` is scanned conservatively before stopping.
//!
//! So precision is strictly additive: a mapped frame contributes only its real
//! references (removing floating garbage), while everything else — and any frame we
//! cannot trust — stays as safe as today's fully-conservative scan. A false
//! positive from a conservative span only retains a dead object one cycle; a missed
//! root would be a use-after-free, and the coverage argument above shows one cannot
//! occur.
//!
//! This module does the **walk logic only** — it takes the frame pointer, stack
//! pointer and stack base as plain integers, so it is exhaustively unit-testable
//! against *synthetic* stacks (arrays that simulate frames and return addresses)
//! with no `asm!` and no real thread stack. The real `fp`/`sp`/`base` of the running
//! thread come from [`stack_scan`](crate::stack_scan). Each native ABI provides
//! an entry trampoline that constructs a valid anchor record.

use gc_native_contracts::FrameDecoder;
use crate::stackmap_registry;
use core::ptr;
use gc_core::{frame_root_slots, FlatHeap, GcError};

/// Upper bound on frame-pointer-chain length, a corruption backstop. The strictly-
/// increasing `caller_fp` check already forces termination (each step moves `fp`
/// strictly toward `base`), so this only fences off a pathologically deep or
/// adversarial chain. Real stacks are thousands of frames at most; a million is
/// unreachable in practice yet bounds the loop unconditionally.
const MAX_FRAMES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WalkFallback {
    InvalidBounds,
    InvalidAnchor,
    FrameUnavailable,
    InvalidCaller,
    InvalidRootSlot,
    FrameLimit,
}

/// Walk a captured stack and append its precise slots and conservative
/// regions. A returned reason identifies why the remaining readable span
/// was covered conservatively. Invalid bounds emit no roots and are refused
/// by the stack-bounds driver before it calls into this walk.
///
/// ## Running out of memory
///
/// The two lists are the collector's working memory, so every growth goes
/// through [`FlatHeap::reserve_roots`] and the walk reports [`GcError::Roots`]
/// instead of aborting when one cannot grow (#22846). That is a different
/// thing from a [`WalkFallback`]:
///
/// | Outcome | Meaning | What the caller does |
/// |---|---|---|
/// | `Ok(None)` | the whole chain was classified | collect |
/// | `Ok(Some(reason))` | the rest of the stack was covered conservatively | collect |
/// | `Err(error)` | a list could not grow; the lists are **incomplete** | do not collect |
///
/// A fallback still names every root, so collecting is sound. An error does
/// not: the lists may stop short of live frames, and a collection rooted in
/// them could free a reachable object.
///
/// # Safety
/// `[sp, base)` must remain readable while the mutator is stopped. The decoder
/// must describe this stack's ABI. Stack-map producers must supply valid
/// writable root slots for their frames when moving collection is enabled.
pub(crate) unsafe fn build_precise_roots(
    heap: &mut FlatHeap,
    decoder: &impl FrameDecoder,
    start_fp: usize,
    sp: usize,
    base: usize,
    slots: &mut Vec<usize>,
    regions: &mut Vec<(*const u8, usize)>,
) -> Result<Option<WalkFallback>, GcError> {
    // SAFETY: all arguments carry the caller's stopped-stack contract.
    unsafe { build_precise_roots_bounded(heap, decoder, start_fp, sp, base, MAX_FRAMES, slots, regions) }
}

/// The explicit frame limit lets tests exercise the same fallback with small stacks.
///
/// # Safety
/// Same contract as `build_precise_roots`.
//
// Eight parameters, one over clippy's limit: the walk's seven plus the frame
// budget. They are eight independent things (who admits a reservation, how to
// decode a frame, three stack coordinates, the budget, two output lists), and
// this private function has exactly one production caller, directly above.
#[allow(clippy::too_many_arguments)]
unsafe fn build_precise_roots_bounded(
    heap: &mut FlatHeap,
    decoder: &impl FrameDecoder,
    start_fp: usize,
    sp: usize,
    base: usize,
    max_frames: usize,
    slots: &mut Vec<usize>,
    regions: &mut Vec<(*const u8, usize)>,
) -> Result<Option<WalkFallback>, GcError> {
    let word = core::mem::size_of::<usize>();
    if sp == 0 || sp >= base || !sp.is_multiple_of(word) {
        return Ok(Some(WalkFallback::InvalidBounds));
    }
    if start_fp < sp || start_fp > base || !start_fp.is_multiple_of(word) {
        push_region(heap, regions, (sp as *const u8, base - sp))?;
        return Ok(Some(WalkFallback::InvalidAnchor));
    }
    if start_fp > sp {
        push_region(heap, regions, (sp as *const u8, start_fp - sp))?;
    }

    let mut fp = start_fp;
    let mut frames = 0;
    let mut unmapped_frame = false;
    let fallback = loop {
        if fp == base {
            return Ok(None);
        }
        if frames == max_frames {
            break Some(WalkFallback::FrameLimit);
        }
        frames += 1;

        let mut read_word = |offset| {
            let addr = fp.checked_add(offset)?;
            let end = addr.checked_add(word)?;
            if end > base {
                return None;
            }
            // SAFETY: fp is in [sp, base), and addr and its word extent are
            // checked above. The caller supplies a readable stopped stack.
            Some(unsafe { ptr::read_unaligned(addr as *const usize) })
        };
        let Ok(link) = decoder.decode(&mut read_word) else {
            break Some(WalkFallback::FrameUnavailable);
        };
        if link.caller_fp == 0 {
            break None;
        }
        if link.caller_fp <= fp || link.caller_fp > base || !link.caller_fp.is_multiple_of(word) {
            break Some(WalkFallback::InvalidCaller);
        }

        // The record is borrowed from the registry for the length of the
        // closure and never cloned: a clone would be a collection-time
        // allocation that cannot report failure. The slots it names are
        // reserved through the heap first, so a refused reservation surfaces
        // here as an error before anything is appended for this frame.
        let first = slots.len();
        let appended = stackmap_registry::with_record(link.return_pc, |rec| {
            heap.reserve_roots(slots, rec.slots.len())?;
            frame_root_slots(link.caller_fp, rec, slots)
        });
        let unmapped_caller = match appended {
            Some(appended) => {
                appended?;
                // Validate every slot the map named before publishing any of
                // them (#23916): one outside the stopped stack, or misaligned,
                // discards the whole frame's slots and ends the precise walk.
                if slots[first..].iter().any(|&slot| {
                    slot < sp || slot > base - word || !slot.is_multiple_of(word)
                }) {
                    slots.truncate(first);
                    break Some(WalkFallback::InvalidRootSlot);
                }
                false
            }
            None => true,
        };
        // An unmapped frame may keep locals on either side of its frame
        // pointer. A map for its caller says nothing about those locals.
        if unmapped_frame || unmapped_caller {
            push_region(heap, regions, (fp as *const u8, link.caller_fp - fp))?;
        }
        unmapped_frame = unmapped_caller;
        fp = link.caller_fp;
    };
    // The next frame cannot be classified precisely. Keep the rest of the
    // trustworthy stack so roots in it pin their objects instead of vanishing.
    push_region(heap, regions, (fp as *const u8, base - fp))?;
    Ok(fallback)
}

/// Append one conservative region, reporting rather than aborting if the list
/// cannot grow.
///
/// `Vec::push` on a full vector reallocates, and a reallocation that fails
/// aborts the process. Reserving the one entry through the heap first turns
/// that into a typed error, and lets a test refuse exactly this growth with
/// [`FlatHeap::set_reservation_budget`].
fn push_region(
    heap: &mut FlatHeap,
    regions: &mut Vec<(*const u8, usize)>,
    region: (*const u8, usize),
) -> Result<(), GcError> {
    heap.reserve_roots(regions, 1)?;
    regions.push(region);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::__gc_register_stackmap;
    use crate::native_abi::FRAME_DECODER;
    use gc_core_capi_testkit::{FailNth, SeamId};
    use gc_native_contracts::{FrameLink, FrameUnavailable, LinkedFrameDecoder};

    /// Serialises against every other registry-touching test (the shared
    /// process-wide `REGISTRY`), then resets it so registrations don't leak between
    /// cases. Takes the SAME lock the `stackmap_registry` tests use, so a parallel
    /// test runner cannot interleave registrations underneath us.
    fn with_clean_registry<R>(f: impl FnOnce() -> R) -> R {
        let _guard = stackmap_registry::REG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::__gc_stackmap_reset();
        let r = f();
        crate::__gc_stackmap_reset();
        r
    }

    /// Register a one-record stack map for a synthetic function `[start, start+len)`
    /// whose safepoint at `pc` names `slot_offsets` (FP-relative byte offsets).
    unsafe fn register(start: usize, len: usize, pc: u32, slot_offsets: &[i32]) {
        let pcs = [pc];
        let counts = [slot_offsets.len() as i32];
        let n = __gc_register_stackmap(
            start as u64,
            len as u64,
            1,
            pcs.as_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            counts.as_ptr(),
            slot_offsets.as_ptr(),
        );
        assert_eq!(n, 1, "stackmap registration should succeed");
    }

    /// Build a synthetic down-growing stack in a `usize` array (higher index = higher
    /// address, matching a stack whose caller frames are at higher addresses). Returns
    /// the base address of `stack[0]`. Frame `k` has its frame pointer at index
    /// `2*k + 2`; `[fp]` (that index) holds the next frame pointer and `[fp+8]` (the
    /// next index) holds the return address. The caller fills those in.
    ///
    /// **Miri/Tree-Borrows pitfall, fixed across every test below:** each call exposes
    /// `stack`'s provenance via `.as_ptr() as usize` — required, since the walk under
    /// test dereferences plain integers, so there is no other way to hand it real
    /// addresses. A *subsequent* write to `stack` through the owning binding
    /// (`stack[i] = ...`) invalidates that exposed tag under Stacked/Tree Borrows, so a
    /// later wildcard read through an address exposed *before* the write sees "no
    /// exposed tags have suitable permission" — a real Miri failure, confirmed
    /// reproducible, but a test-authoring bug (wrong exposure ordering), not a
    /// soundness bug in `build_precise_roots` itself. Every test therefore computes its
    /// FINAL `sp`/`fp0`/`fp1`/.../`base` values (the ones passed to `build_precise_roots`
    /// or compared in assertions) via `addr_of` only *after* every `stack[i] = ...`
    /// write is done. An `addr_of` call used only to compute a value to *write* (not to
    /// dereference later) is fine at any point — the write doesn't care about its own
    /// RHS's later tag validity, only about the numeric address value, which doesn't
    /// change based on when it's computed.
    fn addr_of(stack: &[usize], idx: usize) -> usize {
        stack.as_ptr() as usize + idx * core::mem::size_of::<usize>()
    }

    struct FailFrame<D> {
        decoder: D,
        fault: FailNth,
    }

    impl<D: FrameDecoder> FrameDecoder for FailFrame<D> {
        fn decode(
            &self,
            read_word: &mut dyn FnMut(usize) -> Option<usize>,
        ) -> Result<FrameLink, FrameUnavailable> {
            self.fault.call(SeamId::FrameDecode, FrameUnavailable, || self.decoder.decode(read_word))
        }
    }

    #[test]
    fn another_abi_and_a_partial_walk_preserve_reachable_objects() {
        with_clean_registry(|| {
            let word = core::mem::size_of::<usize>();
            let alternate_abi = || LinkedFrameDecoder::new(word, 0);
            let mut heap = gc_core::FlatHeap::new();
            let movable = heap.register_kind(&[]);
            let first = heap.alloc(16, movable) as usize;
            let second = heap.alloc(16, movable) as usize;
            let mut stack = [0usize; 12];
            stack[2] = 0x8000;
            stack[3] = addr_of(&stack, 6);
            stack[5] = first;
            stack[6] = 0x9000;
            stack[7] = addr_of(&stack, 10);
            stack[9] = second;
            let stack_ptr = stack.as_mut_ptr();
            let sp = stack_ptr.expose_provenance();
            let address = |index| sp + index * word;
            let fp = address(2);
            let middle = address(6);
            let base = address(12);
            // SAFETY: both maps name one stack word immediately below their frame base.
            unsafe {
                register(0x8000, 0x100, 0, &[-(word as i32)]);
                register(0x9000, 0x100, 0, &[-(word as i32)]);
            }
            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(stack_ptr);
            // SAFETY: the synthetic stack uses the adapter's reversed record fields.
            let complete = unsafe {
                build_precise_roots(&mut FlatHeap::new(), &alternate_abi(), fp, sp, base, &mut slots, &mut regions).unwrap()
            };
            assert_eq!(complete, None);
            assert_eq!(slots, [address(5), address(9)]);

            let fail_second = FailFrame {
                decoder: alternate_abi(),
                fault: FailNth::new(SeamId::FrameDecode, 2.try_into().unwrap()),
            };
            slots.clear();
            regions.clear();
            // SAFETY: the fault replaces a read with an error and returns no fabricated link.
            let fallback = unsafe {
                build_precise_roots(&mut FlatHeap::new(), &fail_second, fp, sp, base, &mut slots, &mut regions).unwrap()
            };
            assert_eq!(fallback, Some(WalkFallback::FrameUnavailable));
            assert_eq!(slots, [address(5)]);
            assert_eq!(regions.last(), Some(&(middle as *const u8, base - middle)));
            // SAFETY: both the precise slot and fallback region belong to the stopped stack.
            assert_eq!(unsafe { heap.collect_mixed(&slots, &regions) }.unwrap().freed, 0);
            assert_eq!(heap.payload_size_at_base(first), Some(16));
            assert_eq!(heap.payload_size_at_base(second), Some(16));

            // The mapped root can be rewritten. A root seen only through the
            // conservative remainder pins its object at its original address.
            // SAFETY: the precise slot is writable and the ranges are readable.
            assert_eq!(unsafe { heap.collect_compacting(&slots, &regions) }.unwrap().freed, 0);
            assert_ne!(stack[5], first);
            assert_eq!(stack[9], second);
            assert_eq!(heap.payload_size_at_base(second), Some(16));

            // Negative control: dropping the fallback would lose the second root.
            regions.pop();
            // SAFETY: the remaining ranges and slots are still valid. This separate
            // collection deliberately supplies a smaller synthetic root set.
            assert_eq!(unsafe { heap.collect_mixed(&slots, &regions) }.unwrap().freed, 1);
            assert_eq!(heap.payload_size_at_base(second), None);
        });
    }

    #[test]
    fn unmapped_positive_offset_root_survives_a_mapped_outer_frame() {
        with_clean_registry(|| {
            let word = core::mem::size_of::<usize>();
            let decoder = LinkedFrameDecoder::new(0, word);
            let mut heap = gc_core::FlatHeap::new();
            let kind = heap.register_kind(&[]);
            let live = heap.alloc(16, kind) as usize;
            let mut stack = [0usize; 14];
            stack[2] = addr_of(&stack, 5);
            stack[3] = 0xa000; // no map for the middle frame
            stack[5] = addr_of(&stack, 9);
            stack[6] = 0xb000; // the outer frame has a map
            stack[7] = live; // the middle frame's positive FP-relative local
            let stack_ptr = stack.as_mut_ptr();
            let sp = stack_ptr.expose_provenance();
            let middle = sp + 5 * word;
            let base = sp + 14 * word;
            // SAFETY: the stack map's sole slot lies inside this synthetic stack.
            unsafe { register(0xb000, 0x100, 0, &[2 * word as i32]) };
            let mut slots = Vec::new();
            let mut regions = Vec::new();
            // SAFETY: this initialized stack uses the linked-frame layout.
            let _fallback = unsafe {
                build_precise_roots(&mut FlatHeap::new(), &decoder, sp + 2 * word, sp, base, &mut slots, &mut regions).unwrap()
            };
            let upper = (middle as *const u8, 4 * word);
            assert!(regions.contains(&upper));
            assert_eq!(slots, [sp + 11 * word]);
            // SAFETY: the collector's regions are readable and its exact slot is writable.
            assert_eq!(unsafe { heap.collect_mixed(&slots, &regions) }.unwrap().freed, 0);
            // SAFETY: same stopped stack and writable root slot.
            assert_eq!(unsafe { heap.collect_compacting(&slots, &regions) }.unwrap().freed, 0);
            assert_eq!(heap.payload_size_at_base(live), Some(16));
            // Negative control: omit only the range above the unmapped frame pointer.
            regions.retain(|region| *region != upper);
            // SAFETY: the reduced set is readable and writable as appropriate.
            assert_eq!(unsafe { heap.collect_mixed(&slots, &regions) }.unwrap().freed, 1);
        });
    }

    #[test]
    fn generated_unknown_frames_keep_complete_conservative_coverage() {
        with_clean_registry(|| {
            let word = core::mem::size_of::<usize>();
            let layouts = [
                LinkedFrameDecoder::new(0, word),
                LinkedFrameDecoder::new(word, 0),
                LinkedFrameDecoder::new(usize::MAX, 0),
            ];
            let mut seed = 0x4d783ad24ce68f3f_u64;
            let mut slots = Vec::new();
            let mut regions = Vec::new();
            for _ in 0..20_000 {
                let mut stack = [0usize; 16];
                for index in 0..stack.len() {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    // Mix in-stack links, null termination, and numbers that
                    // cannot describe a frame in this synthetic stack.
                    stack[index] = match seed % 4 {
                        0 => 0,
                        1 => usize::MAX,
                        _ => {
                            let address = addr_of(&stack, (seed >> 2) as usize % (stack.len() + 1));
                            address + ((seed >> 7) as usize & 1)
                        }
                    };
                }
                let sp = addr_of(&stack, 0);
                let base = addr_of(&stack, stack.len());
                let fp = addr_of(&stack, seed as usize % (stack.len() + 1));
                let layout = &layouts[(seed >> 8) as usize % layouts.len()];
                let budget = (seed >> 12) as usize % (stack.len() + 1);
                slots.clear();
                regions.clear();
                // SAFETY: every requested frame word is validated by the
                // walker before it reads this live, initialized slice.
                let _fallback = unsafe {
                    build_precise_roots_bounded(&mut FlatHeap::new(), layout, fp, sp, base, budget, &mut slots, &mut regions).unwrap()
                };
                assert!(slots.is_empty());
                let mut cursor = sp;
                for &(ptr, length) in &regions {
                    assert_eq!(ptr as usize, cursor);
                    assert!(length > 0 && length <= base - cursor);
                    cursor += length;
                }
                assert_eq!(cursor, base);
            }
        });
    }

    /// Every growth of the two root lists goes through the heap's reservation
    /// seam, so a test can refuse exactly the Nth one (#22846).
    ///
    /// The synthetic stack below makes the walk take each kind of step once:
    ///
    /// | Step | What the walk does | Reservation |
    /// |---|---|---|
    /// | 1 | covers the collector's own span `[sp, fp)` | one region |
    /// | 2 | frame at index 2: its caller is stack-mapped | one precise slot |
    /// | 3 | frame at index 6: its caller is unmapped | one region |
    /// | 4 | frame at index 10: the link points downward | the remainder region |
    ///
    /// With a budget of `n < 4` the walk must stop at reservation `n + 1` with
    /// [`GcError::Roots`]. It must never answer `Ok` with a list that stops
    /// short: a collection rooted in such a list would free live objects.
    #[test]
    fn a_walk_that_cannot_grow_its_lists_reports_roots_and_never_a_partial_success() {
        with_clean_registry(|| {
            const RESERVATIONS: usize = 4;
            let word = core::mem::size_of::<usize>();
            let mut stack = [0usize; 12];
            stack[2] = addr_of(&stack, 6); // frame 2 → caller frame at 6 …
            stack[3] = 0x8800; //            … whose safepoint is mapped
            stack[6] = addr_of(&stack, 10); // frame 6 → caller frame at 10 …
            stack[7] = 0x9900; //            … whose safepoint is not
            stack[10] = addr_of(&stack, 4); // frame 10 links downward: invalid
            // SAFETY: the registration arrays are readable, and the one slot
            // (the word just below the caller's frame base) is inside `stack`.
            unsafe { register(0x8800, 0x100, 0, &[-(word as i32)]) };
            let sp = addr_of(&stack, 0);
            let fp = addr_of(&stack, 2);
            let base = addr_of(&stack, stack.len());
            core::hint::black_box(&stack);

            let walk = |budget: Option<usize>| {
                let mut heap = FlatHeap::new();
                heap.set_reservation_budget(budget);
                let mut slots = Vec::new();
                let mut regions = Vec::new();
                // SAFETY: the synthetic stack is live, initialized, and uses
                // the selected ABI's linked-frame layout.
                let outcome = unsafe {
                    build_precise_roots(&mut heap, &FRAME_DECODER, fp, sp, base, &mut slots, &mut regions)
                };
                (outcome, slots, regions)
            };

            for refused in 0..RESERVATIONS {
                let (outcome, slots, regions) = walk(Some(refused));
                assert!(
                    matches!(outcome, Err(GcError::Roots { .. })),
                    "refusing reservation {} must be an error, got {outcome:?}",
                    refused + 1
                );
                // Whatever was gathered before the refusal is a strict prefix.
                assert_eq!(slots.len() + regions.len(), refused);
            }

            let complete = [
                (sp as *const u8, 2 * word),
                (addr_of(&stack, 6) as *const u8, 4 * word),
                (addr_of(&stack, 10) as *const u8, 2 * word),
            ];
            for budget in [Some(RESERVATIONS), None] {
                let (outcome, slots, regions) = walk(budget);
                assert_eq!(outcome, Ok(Some(WalkFallback::InvalidCaller)));
                assert_eq!(slots, [addr_of(&stack, 5)]);
                assert_eq!(regions, complete);
            }
        });
    }

    #[test]
    fn invalid_slot_in_a_stack_map_falls_back_without_publishing_partial_roots() {
        with_clean_registry(|| {
            let mut stack = [0usize; 8];
            stack[2] = addr_of(&stack, 6);
            stack[3] = 0x8700;
            // SAFETY: the registration arrays are readable. The walker must
            // reject the offset that lies beyond this synthetic stack.
            unsafe { register(0x8700, 0x100, 0, &[-8, 32]) };
            let sp = addr_of(&stack, 0);
            let fp = addr_of(&stack, 2);
            let base = addr_of(&stack, stack.len());
            let mut slots = Vec::new();
            let mut regions = Vec::new();
            // SAFETY: the synthetic stack is live and has the selected layout.
            let outcome = unsafe {
                build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp, sp, base, &mut slots, &mut regions).unwrap()
            };
            assert_eq!(outcome, Some(WalkFallback::InvalidRootSlot));
            assert!(slots.is_empty());
            assert_eq!(regions, [(sp as *const u8, fp - sp), (fp as *const u8, base - fp)]);
        });
    }

    /// With no stack maps registered, every frame is unmapped: the walk emits only
    /// conservative regions (and no precise slots), and they tile the stack.
    #[test]
    fn all_unmapped_frames_become_conservative_regions() {
        with_clean_registry(|| {
            // stack layout (index → contents):
            //   0,1: collector locals (below first fp)
            //   2:   fp0 → [fp0] = &stack[4] (caller_fp = fp1)
            //   3:            [fp0+8] = ret0 (unmapped)
            //   4:   fp1 → [fp1] = 0 (chain terminates)
            //   5:            [fp1+8] = ret1
            let mut stack = [0usize; 6];
            stack[2] = addr_of(&stack, 4); // [fp0] = fp1
            stack[3] = 0xaaaa; // ret0 (nothing registered → unmapped)
            stack[4] = 0; // [fp1] = 0 → terminate
            stack[5] = 0xbbbb; // ret1

            // Exposed AFTER every write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let fp1 = addr_of(&stack, 4);
            let base = addr_of(&stack, 6); // one past the end

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();

            assert!(slots.is_empty(), "no maps → no precise slots");
            // Expect: [sp, fp0) collector region, then [fp0, fp1) unmapped caller, then
            // the terminator at fp1 emits the remaining [fp1, base).
            let got: Vec<(usize, usize)> =
                regions.iter().map(|&(b, l)| (b as usize, l)).collect();
            assert_eq!(
                got,
                vec![(sp, fp0 - sp), (fp0, fp1 - fp0), (fp1, base - fp1)],
                "conservative regions tile the stack"
            );
        });
    }

    /// A mapped frame contributes precise slots (at `caller_fp + offset`) instead of
    /// a conservative region for that frame.
    #[test]
    fn mapped_frame_becomes_precise_slots() {
        with_clean_registry(|| {
            let mut stack = [0usize; 6];
            stack[2] = addr_of(&stack, 4); // [fp0] = fp1 (caller_fp)
            stack[3] = 0x1000; // ret0 — will be mapped
            stack[4] = 0; // terminate
            stack[5] = 0;

            // Exposed AFTER every write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let fp1 = addr_of(&stack, 4);
            let base = addr_of(&stack, 6);

            // Map ret0 = 0x1000 into a function [0x1000, 0x1100) with a safepoint at
            // pc 0 naming two ref slots at offsets 0 and -8 (relative to caller_fp=fp1).
            unsafe { register(0x1000, 0x100, 0, &[0, -8]) };

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();

            // The mapped caller (fp1) contributes exact slot addresses, not a region.
            assert_eq!(
                slots,
                vec![fp1, (fp1 as isize - 8) as usize],
                "precise slots are caller_fp + offset"
            );
            // Regions: [sp, fp0) collector frame, then the terminator's [fp1, base).
            // The mapped frame's [fp0, fp1) span is NOT scanned conservatively.
            let got: Vec<(usize, usize)> =
                regions.iter().map(|&(b, l)| (b as usize, l)).collect();
            assert_eq!(got, vec![(sp, fp0 - sp), (fp1, base - fp1)]);
        });
    }

    /// A mix: an unmapped inner frame (region) and a mapped outer frame (slots) in the
    /// same walk.
    #[test]
    fn mixed_mapped_and_unmapped_frames() {
        with_clean_registry(|| {
            // Three frames: fp0 (caller ret0 unmapped), fp1 (caller ret1 mapped), then
            // terminate at fp2.
            let mut stack = [0usize; 8];
            stack[2] = addr_of(&stack, 4); // [fp0]=fp1
            stack[3] = 0x2222; // ret0 unmapped
            stack[4] = addr_of(&stack, 6); // [fp1]=fp2
            stack[5] = 0x3000; // ret1 mapped
            stack[6] = 0; // terminate
            stack[7] = 0;

            // Exposed AFTER every write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let fp1 = addr_of(&stack, 4);
            let fp2 = addr_of(&stack, 6);
            let base = addr_of(&stack, 8);

            unsafe { register(0x3000, 0x80, 0, &[-8]) }; // slot immediately below fp2

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();

            assert_eq!(slots, vec![fp2 - 8], "mapped outer frame's precise slot");
            let got: Vec<(usize, usize)> =
                regions.iter().map(|&(b, l)| (b as usize, l)).collect();
            assert_eq!(
                got,
                vec![
                    (sp, fp0 - sp),   // collector frame
                    (fp0, fp1 - fp0), // below the unmapped caller's frame pointer
                    (fp1, fp2 - fp1), // above the unmapped caller's frame pointer
                    (fp2, base - fp2) // terminator remainder
                ]
            );
        });
    }

    /// A `caller_fp` that is not strictly above `fp` (a corrupt or backward link) is
    /// rejected: the walk conservatively scans the rest of the stack and stops,
    /// never following the bad pointer.
    #[test]
    fn backward_caller_fp_scans_remainder_and_stops() {
        with_clean_registry(|| {
            let mut stack = [0usize; 6];
            // [fp0] points BELOW fp0 (backward) — a broken chain. (ret at stack[3] is
            // never read, because the walk breaks on the bad link before resolving it.)
            stack[2] = addr_of(&stack, 1);

            // Exposed AFTER the write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let base = addr_of(&stack, 6);

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();

            assert!(slots.is_empty());
            let got: Vec<(usize, usize)> =
                regions.iter().map(|&(b, l)| (b as usize, l)).collect();
            // [sp, fp0) collector, then the whole remainder [fp0, base) conservatively.
            assert_eq!(got, vec![(sp, fp0 - sp), (fp0, base - fp0)]);
        });
    }

    /// An out-of-range `caller_fp` (above the stack base) is likewise rejected.
    #[test]
    fn out_of_range_caller_fp_scans_remainder_and_stops() {
        with_clean_registry(|| {
            let mut stack = [0usize; 6];
            // Planning-only exposure: only the numeric value matters for a write.
            stack[2] = addr_of(&stack, 6) + 0x1000; // caller_fp beyond the stack base (ret unread)

            // Exposed AFTER the write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let base = addr_of(&stack, 6);

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();

            assert!(slots.is_empty());
            let got: Vec<(usize, usize)> =
                regions.iter().map(|&(b, l)| (b as usize, l)).collect();
            assert_eq!(got, vec![(sp, fp0 - sp), (fp0, base - fp0)]);
        });
    }

    /// A `start_fp` outside `[sp, base]` — which would otherwise walk no frames and
    /// drop every root — falls back to conservatively scanning the whole stack, and
    /// degenerate bounds emit nothing. Defense-in-depth for the `asm!` entry point.
    #[test]
    fn degenerate_start_fp_falls_back_to_full_conservative_scan() {
        with_clean_registry(|| {
            let stack = [0usize; 6];
            let sp = addr_of(&stack, 0);
            let base = addr_of(&stack, 6);

            // start_fp below the stack → full conservative fallback [sp, base).
            let mut slots = Vec::new();
            let mut regions = Vec::new();
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, sp - 64, sp, base, &mut slots, &mut regions) }.unwrap();
            assert!(slots.is_empty());
            assert_eq!(
                regions.iter().map(|&(b, l)| (b as usize, l)).collect::<Vec<_>>(),
                vec![(sp, base - sp)],
                "start_fp below the stack → whole stack scanned, roots never dropped"
            );

            // start_fp above the base → same full fallback.
            let mut slots2 = Vec::new();
            let mut regions2 = Vec::new();
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, base + 64, sp, base, &mut slots2, &mut regions2) }.unwrap();
            assert_eq!(
                regions2.iter().map(|&(b, l)| (b as usize, l)).collect::<Vec<_>>(),
                vec![(sp, base - sp)]
            );

            // Degenerate bounds (sp >= base) emit nothing (no usable stack).
            let mut slots3 = Vec::new();
            let mut regions3 = Vec::new();
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, base, base, sp, &mut slots3, &mut regions3) }.unwrap();
            assert!(slots3.is_empty() && regions3.is_empty());

            core::hint::black_box(&stack);
        });
    }

    /// Exhausting the frame budget mid-stack does NOT drop the unscanned remainder:
    /// the walk falls back to conservatively scanning `[fp, base)` before stopping,
    /// so a pathologically long (or corrupt) chain can never under-mark. Driven with
    /// a `max_frames` of 1 over a two-frame chain.
    #[test]
    fn frame_budget_exhaustion_scans_remainder() {
        with_clean_registry(|| {
            let mut stack = [0usize; 8];
            stack[2] = addr_of(&stack, 4); // [fp0]=fp1
            stack[3] = 0x5555; // ret0 (unmapped)
            stack[4] = addr_of(&stack, 6); // [fp1]=fp2 — a second frame the budget won't reach
            stack[5] = 0x6666;

            // Exposed AFTER every write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let fp1 = addr_of(&stack, 4);
            let base = addr_of(&stack, 8);

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            // Budget of 1: process only frame fp0, then bail — but the remainder
            // [fp1, base) must still be scanned conservatively.
            unsafe { build_precise_roots_bounded(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, 1, &mut slots, &mut regions) }.unwrap();

            assert!(slots.is_empty());
            let got: Vec<(usize, usize)> =
                regions.iter().map(|&(b, l)| (b as usize, l)).collect();
            assert_eq!(
                got,
                vec![
                    (sp, fp0 - sp),   // collector frame
                    (fp0, fp1 - fp0), // the one frame processed (unmapped → region)
                    (fp1, base - fp1) // budget exhausted → remainder scanned, not dropped
                ],
                "the unscanned remainder is conservatively covered"
            );
        });
    }

    /// End-to-end through `collect_mixed`: a synthetic stack precisely names a live
    /// heap object while an adjacent unnamed local's object — sitting *inside the
    /// same mapped frame*, so it is excluded from every conservative region — is
    /// reclaimed. Proves the walk's output drives a correct precise collection.
    #[test]
    fn walk_output_drives_precise_collection() {
        use gc_core::FlatHeap;
        with_clean_registry(|| {
            let mut heap = FlatHeap::new();
            let live = heap.alloc(16, 0) as usize; // named by a slot → survives
            let dead = heap.alloc(16, 0) as usize; // unnamed local of the mapped frame

            // Layout (index → contents):
            //   0,1: collector locals (region [sp, fp0) — both zero, no roots)
            //   2:   fp0 → [fp0] = fp1 (caller_fp)
            //   3:            ret0 = 0x4000 (MAPPED)
            //   4:   `live`  — the mapped frame's local at fp1-16 (NAMED)
            //   5:   `dead`  — the mapped frame's local at fp1-8  (UNNAMED)
            //   6:   fp1 → [fp1] = 0 (terminate)
            //   7:            0
            // The mapped caller has frame pointer fp1 and span [fp0, fp1) = indices
            // 2..6, which holds both `live` and `dead`. Because that span is mapped it
            // is NOT scanned conservatively; only the named slot (fp1-16 → `live`) is
            // rooted, so `dead` at fp1-8 is reclaimed.
            let mut stack = [0usize; 8];
            stack[2] = addr_of(&stack, 6); // [fp0] = fp1
            stack[3] = 0x4000; // ret0 → mapped
            stack[4] = live; // fp1 - 16 : NAMED slot
            stack[5] = dead; // fp1 - 8  : unnamed local
            stack[6] = 0; // [fp1] = 0 → terminate (remainder [fp1, base) is zeros)
            stack[7] = 0;

            // Exposed AFTER every write above — see `addr_of`'s own doc for why.
            let sp = addr_of(&stack, 0);
            let fp0 = addr_of(&stack, 2);
            let fp1 = addr_of(&stack, 6);
            let base = addr_of(&stack, 8);

            unsafe { register(0x4000, 0x80, 0, &[-16]) }; // names only fp1 - 16 (`live`)

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(&stack);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();

            // The one precise slot is fp1 - 16 = &stack[4], which holds `live`.
            assert_eq!(slots, vec![(fp1 as isize - 16) as usize]);

            // Only `live`'s address is rooted (the single named slot); `dead` is in no
            // slot and in no region (it sits inside the excluded mapped span). So
            // exactly one 16-byte object — `live` — must survive.
            let _ = dead; // its address is deliberately rooted nowhere
            let stats = unsafe { heap.collect_mixed(&slots, &regions) }.unwrap();
            assert_eq!(stats.freed, 1, "the unnamed local is reclaimed");
            assert_eq!(heap.object_count(), 1, "exactly one object survives");
            assert_eq!(heap.live_bytes(), 16, "the survivor is the 16-byte `live`");
            assert_eq!(stack[4], live); // keep the stack live to the end
        });
    }

    /// End-to-end through `collect_compacting` (the moving-collector C-ABI path, spec §5):
    /// the *same* walk output that drives a precise collection now drives a **relocating**
    /// one. A precisely-named, registered-kind object with no conservative in-edge is
    /// **evacuated** — its address in the root slot is rewritten in place to the new arena
    /// location — while an unnamed sibling in the same mapped frame is reclaimed. Proves the
    /// walk feeds `collect_compacting` correctly and that precise roots make moving safe.
    #[test]
    fn walk_output_drives_compacting_collection_and_relocates() {
        use gc_core::FlatHeap;
        with_clean_registry(|| {
            let mut heap = FlatHeap::new();
            let k = heap.register_kind(&[]); // registered kind (no ref fields) → movable
            let live = heap.alloc(16, k) as usize; // named by a slot → survives + MOVES
            let dead = heap.alloc(16, k) as usize; // unnamed local of the mapped frame

            // Same synthetic stack as `walk_output_drives_precise_collection`:
            //   2: fp0 → [fp0]=fp1; 3: ret0=0x4000 (mapped); 4: `live` (named fp1-16);
            //   5: `dead` (unnamed fp1-8); 6: fp1 → [fp1]=0 (terminate).
            let mut stack = [0usize; 8];
            stack[2] = addr_of(&stack, 6);
            stack[3] = 0x4000;
            stack[4] = live; // fp1 - 16 : NAMED slot
            stack[5] = dead; // fp1 - 8  : unnamed local
            stack[6] = 0;
            stack[7] = 0;

            // Expose writable provenance for the slots compaction can rewrite.
            let stack_ptr = stack.as_mut_ptr();
            let sp = stack_ptr.expose_provenance();
            let word = core::mem::size_of::<usize>();
            let fp0 = sp + 2 * word;
            let fp1 = sp + 6 * word;
            let base = sp + 8 * word;

            unsafe { register(0x4000, 0x80, 0, &[-16]) }; // names only fp1 - 16 (`live`)

            let mut slots = Vec::new();
            let mut regions = Vec::new();
            core::hint::black_box(stack_ptr);
            unsafe { build_precise_roots(&mut FlatHeap::new(), &FRAME_DECODER, fp0, sp, base, &mut slots, &mut regions) }.unwrap();
            assert_eq!(slots, vec![(fp1 as isize - 16) as usize]);

            let _ = dead;
            let stats = unsafe { heap.collect_compacting(&slots, &regions) }.unwrap();
            assert_eq!(stats.freed, 1, "the unnamed local is reclaimed");
            assert_eq!(heap.object_count(), 1, "exactly one object survives (relocated)");
            assert_eq!(heap.live_bytes(), 16, "live bytes preserved across the move");

            // The relocation differential: the root slot was rewritten in place to the
            // survivor's NEW arena address — distinct from both original malloc'd blocks.
            let relocated = stack[4];
            assert_ne!(relocated, live, "the survivor moved; its root slot was updated");
            assert_ne!(relocated, dead, "and it is not the reclaimed sibling's address");
            assert_ne!(relocated, 0, "the rewritten slot names a real object");
            core::hint::black_box(&stack);
        });
    }
}
