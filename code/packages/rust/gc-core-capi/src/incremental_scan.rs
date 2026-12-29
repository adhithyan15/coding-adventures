//! Incremental collection entry lifecycle, including its platform fallbacks.

use super::*;

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(crate) use collect_incremental_start_from_entry_snapshot as collect_incremental_start_from;
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
pub(crate) use collect_incremental_finish_from_entry_snapshot as collect_incremental_finish_from;

/// **Begin** an incremental (bounded-pause) collection rooted precisely at this thread's
/// stack — the first of the three-call cooperative cycle (spec
/// `AOT00-T4-incremental-collector.md` §6). Captures the precise roots **once**, via the
/// *same* frame-pointer walk as [`__gc_collect_precise`] (precise slots for stack-mapped
/// frames, conservative regions for the rest, plus the spilled callee-saved registers), and
/// shades them grey. On Linux x86-64, start instead consumes the already-captured
/// and validated six-word trampoline snapshot through `build_entry_precise_roots`;
/// finish uses its own fresh snapshot before sweeping. The original spill-based
/// entry path remains the fallback on other supported targets. The mutator then runs *between* [`__gc_collect_incremental_step`] calls;
/// its reference stores are caught by [`__gc_write_barrier`]'s incremental shading (the
/// Dijkstra insertion barrier). With no stack maps registered the walk tiles the stack
/// conservatively, exactly as `__gc_collect_precise` degrades.
///
/// **Root-snapshot contract (spec §6).** Roots are captured here; a reference that becomes
/// reachable only *after* this call is retained iff it passed through a barriered store or is
/// still reachable from this snapshot. The driver must not pop a frame holding the sole
/// reference to a white object without that reference having been stored. The gc-core mark
/// re-reads neither the snapshotted slots nor regions (it drains only the grey worklist), so
/// the fact that they point into *this* frame is safe.
///
/// **Untrustworthy stack ⇒ no-op cycle.** If the stack range can't be trusted (base
/// undetectable, or an absurd span), no phase is entered — [`__gc_collect_incremental_step`]
/// then reports "done" immediately and [`__gc_collect_incremental_finish`] reclaims nothing,
/// so no live object is ever freed (the same bias-to-leak as `__gc_collect_precise`).
///
/// # Safety
/// Same contract as [`__gc_collect_precise`]: the calling thread owns its stack; single
/// mutator; **no other collection runs between `start` and `finish`** (enforced by gc-core's
/// mixing guard). The driver loops `step` to "done" before calling `finish`.
#[no_mangle]
#[unsafe(naked)]
pub unsafe extern "C" fn __gc_collect_incremental_start() {
    anchor_trampoline!(
        __gc_collect_incremental_start,
        collect_incremental_start_from
    )
}

/// The body of [`__gc_collect_incremental_start`]: runs below the frame record its trampoline built
/// at `fp`, which is the precise walk's anchor (see section 2b).
#[inline(never)]
#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
pub(crate) unsafe extern "C" fn collect_incremental_start_from(fp: usize) {
    // Spill callee-saved registers into a stack buffer (in this frame), then SP.
    let mut regs = [0usize; SPILL_SLOTS];
    let sp = spill_and_sp(regs.as_mut_ptr());
    let base = stack_base();

    if base != 0 && sp < base && base - sp <= MAX_STACK_SCAN {
        let mut slots: Vec<usize> = Vec::new();
        let mut regions: Vec<(*const u8, usize)> = Vec::new();
        // Walk the frame-pointer chain into precise slots + conservative regions.
        crate::precise_walk::build_precise_roots(fp, sp, base, &mut slots, &mut regions);
        crate::global_roots::extend_slots(&mut slots); // globals (#18765)
        // Always scan the spilled callee-saved registers (a ref live only in one is named by
        // no stack map). Valid here because `incremental_start` greys these roots NOW, while
        // `regs` and the walked frames are still live.
        regions.push((
            regs.as_ptr() as *const u8,
            SPILL_SLOTS * core::mem::size_of::<usize>(),
        ));
        with_heap(|h| h.incremental_start(&slots, &regions));
    }
    // else: untrustworthy stack → don't enter a phase (see the bias-to-leak note above).

    core::hint::black_box(&regs);
}

/// **Advance** an in-progress incremental mark by up to `budget` objects — the bounded-pause
/// primitive (spec §6). Returns `1` when marking is complete (the caller should then call
/// [`__gc_collect_incremental_finish`]), `0` if more steps remain. A negative `budget` is
/// treated as `0`. If no incremental phase is in progress (e.g. an untrustworthy-stack
/// `start`, or a spurious call), returns `1` ("done") without touching the heap — so the
/// driver's `step`-to-done loop terminates and a no-op cycle stays safe.
///
/// # Safety
/// Single-threaded; no other collection runs mid-cycle. Called only after
/// [`__gc_collect_incremental_start`].
#[no_mangle]
#[inline(never)]
pub unsafe extern "C" fn __gc_collect_incremental_step(budget: i64) -> i64 {
    let budget = if budget < 0 { 0 } else { budget as usize };
    with_heap(|h| {
        if !h.incremental_in_progress() {
            return 1; // no phase → nothing to mark → "done"
        }
        if h.incremental_step(budget) {
            1
        } else {
            0
        }
    })
}

/// **Finish** an in-progress incremental cycle: re-mark from the **current** roots, sweep the
/// unreachable (white) objects and end the phase (spec §6). Returns the number of objects
/// reclaimed. Marking must be complete (drive [`__gc_collect_incremental_step`] to `1`
/// first). If no phase is in progress, returns `0` without sweeping — so an
/// untrustworthy-stack cycle reclaims nothing.
///
/// **Why the rescan.** `start` snapshots the roots once, and the write barrier shades only
/// what the mutator stores into a *heap* object. A store into a root — a stack slot, a
/// register, or a program global (`global_store` has no barrier) — is invisible to it, so an
/// object the mutator moved out of the heap and into a root during the phase would be swept
/// while the root still names it. So this entry is a frame-building trampoline like `start`:
/// it walks the stack again, adds the registered global slots and the spilled registers, and
/// hands them to `FlatHeap::incremental_rescan_roots` before the sweep. If the stack cannot be
/// trusted now, the cycle is **abandoned** (`FlatHeap::incremental_abandon`): nothing is
/// freed, rather than sweeping on the stale snapshot.
///
/// # Safety
/// Single-threaded; no other collection mid-cycle; called only after marking is complete;
/// the calling thread owns its stack.
#[no_mangle]
#[unsafe(naked)]
pub unsafe extern "C" fn __gc_collect_incremental_finish() -> i64 {
    anchor_trampoline!(
        __gc_collect_incremental_finish,
        collect_incremental_finish_from
    )
}

#[inline(never)]
#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
pub(crate) unsafe extern "C" fn collect_incremental_finish_from(fp: usize) -> i64 {
    if !with_heap(|h| h.incremental_in_progress()) {
        return 0; // no phase → nothing collected (no sweep)
    }
    let mut regs = [0usize; SPILL_SLOTS];
    let sp = spill_and_sp(regs.as_mut_ptr());
    let base = stack_base();

    let freed = if base != 0 && sp < base && base - sp <= MAX_STACK_SCAN {
        let mut slots: Vec<usize> = Vec::new();
        let mut regions: Vec<(*const u8, usize)> = Vec::new();
        crate::precise_walk::build_precise_roots(fp, sp, base, &mut slots, &mut regions);
        crate::global_roots::extend_slots(&mut slots); // globals (#18765)
        regions.push((
            regs.as_ptr() as *const u8,
            SPILL_SLOTS * core::mem::size_of::<usize>(),
        ));
        with_heap(|h| {
            h.incremental_rescan_roots(&slots, &regions);
            h.incremental_finish().freed as i64
        })
    } else {
        // Cannot enumerate today's roots: freeing on the start-of-cycle snapshot alone could
        // drop an object the mutator moved into a root. Leak this cycle instead.
        with_heap(|h| h.incremental_abandon());
        0
    };

    core::hint::black_box(&regs);
    freed
}


/// Linux x86-64 incremental start consumes the trampoline's validated pre-prologue snapshot.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[inline(never)]
pub(crate) unsafe extern "C" fn collect_incremental_start_from_entry_snapshot(
    anchor: usize, snapshot: *const usize, count: usize,
) {
    let base = unsafe { stack_base() };
    let mut slots = Vec::new();
    let mut regions = Vec::new();
    if !unsafe { build_entry_precise_roots(anchor, base, snapshot, count, &mut slots, &mut regions) } {
        return;
    }
    with_heap(|h| unsafe { h.incremental_start(&slots, &regions) });
}

/// Linux x86-64 incremental finish rescans a fresh validated entry snapshot before sweep.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[inline(never)]
pub(crate) unsafe extern "C" fn collect_incremental_finish_from_entry_snapshot(
    anchor: usize, snapshot: *const usize, count: usize,
) -> i64 {
    if !with_heap(|h| h.incremental_in_progress()) {
        return 0;
    }
    let base = unsafe { stack_base() };
    let mut slots = Vec::new();
    let mut regions = Vec::new();
    if !unsafe { build_entry_precise_roots(anchor, base, snapshot, count, &mut slots, &mut regions) } {
        with_heap(|h| h.incremental_abandon());
        return 0;
    }
    with_heap(|h| {
        unsafe {
            h.incremental_rescan_roots(&slots, &regions);
            h.incremental_finish().freed as i64
        }
    })
}

