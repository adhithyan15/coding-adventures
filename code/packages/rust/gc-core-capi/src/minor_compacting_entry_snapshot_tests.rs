//! Linux x86-64 moving-minor entry fixtures. The native callers keep their own
//! R12 live handle across each entry and seed only a private, owned scratch area
//! while that area is allocated. Diagnostic atomics below are not GC roots.
//! The R12 value is a live-register control; ambient frames may independently
//! retain the object, so the test makes no sole-root claim for the whole thread.

use core::sync::atomic::{AtomicUsize, Ordering};

static LIVE_HANDLE: AtomicUsize = AtomicUsize::new(0);
static DEAD_HANDLE: AtomicUsize = AtomicUsize::new(0);
static SETUP_ERROR: AtomicUsize = AtomicUsize::new(0);

const PAYLOAD_BYTES: usize = 1024 * 1024;
const FIRST: u8 = 0x37;
const LAST: u8 = 0xc2;

#[repr(C)]
struct Pair {
    live: usize,
    dead: usize,
}

extern "C" fn prepare_pair() -> Pair {
    let (live, dead) = crate::with_heap(|heap| {
        let kind = heap.register_kind(&[]);

        // Five real full cycles train the real profile. Every cycle keeps one
        // object and releases nine, giving at most a 0.1 survival ratio without a
        // profile override. Keep handles are new on every cycle.
        for _ in 0..5 {
            let keep = heap.alloc(16, kind) as usize;
            if keep == 0 {
                SETUP_ERROR.store(1, Ordering::SeqCst);
                return (0, 0);
            }
            for _ in 0..9 {
                if heap.alloc(16, kind).is_null() {
                    SETUP_ERROR.store(2, Ordering::SeqCst);
                    return (0, 0);
                }
            }
            let _cycle = heap.collect(&[keep]);
        }

        // Both test objects are fresh young leaves. No reference-bearing
        // payload is written, so the later auto-minor attestation is valid.
        let live = heap.alloc(PAYLOAD_BYTES, kind) as usize;
        let dead = heap.alloc(PAYLOAD_BYTES, kind) as usize;
        if live == 0 || dead == 0 {
            SETUP_ERROR.store(3, Ordering::SeqCst);
            return (0, 0);
        }
        unsafe {
            *(live as *mut u8) = FIRST;
            *((live + PAYLOAD_BYTES - 1) as *mut u8) = LAST;
        }
        let profile = heap.profile();
        if profile.total_collections < 5
            || profile.ema_survival_ratio > 0.1
            || profile.last_fragmentation <= 0.9
            || heap.object_count_by_generation().0 < 2
        {
            SETUP_ERROR.store(4, Ordering::SeqCst);
        }
        (live, dead)
    });

    // These handles support post-cycle checks but are not registered roots.
    LIVE_HANDLE.store(live, Ordering::SeqCst);
    DEAD_HANDLE.store(dead, Ordering::SeqCst);
    if live != 0 && dead != 0 {
        // This fixture uses only leaf allocations and performs no reference
        // stores, satisfying the embedder's minor-barrier attestation.
        crate::__gc_set_auto_minor(1);
        if !crate::with_heap(|heap| {
            heap.should_collect() && heap.should_collect_minor() && heap.should_compact_minor()
        }) {
            SETUP_ERROR.store(5, Ordering::SeqCst);
        }
    }
    Pair { live, dead }
}

macro_rules! minor_compacting_caller {
    ($name:ident, $entry:path) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $name() -> usize {
            core::arch::naked_asm!(
                ".cfi_startproc",
                "push rbp",
                ".cfi_def_cfa_offset 16",
                ".cfi_offset rbp, -16",
                "mov rbp, rsp",
                ".cfi_def_cfa_register rbp",
                "push r12",
                ".cfi_offset r12, -24",
                "sub rsp, 8",
                "call {prepare}",
                "test rax, rax",
                "jz 2f",
                "test rdx, rdx",
                "jz 2f",
                "mov r12, rax",
                "mov r10, rdx",
                // Initialize every word while this private 4096-byte fixture
                // region is still allocated and owned by this caller.
                "sub rsp, 4096",
                "mov rdi, rsp",
                "mov rax, r10",
                "mov ecx, 512",
                "rep stosq",
                "add rsp, 4096",
                // Remove known caller-saved copies before releasing the dead
                // address to the collector. R12 remains the live input.
                "xor r10d, r10d",
                "xor edx, edx",
                "xor edi, edi",
                "xor ecx, ecx",
                "xor eax, eax",
                "call {collect_entry}",
                "mov rax, r12",
                "jmp 3f",
                "2:",
                "xor eax, eax",
                "3:",
                "add rsp, 8",
                "pop r12",
                ".cfi_restore r12",
                "pop rbp",
                ".cfi_def_cfa rsp, 8",
                ".cfi_restore rbp",
                "ret",
                ".cfi_endproc",
                prepare = sym prepare_pair,
                collect_entry = sym $entry,
            )
        }
    };
}

minor_compacting_caller!(
    collect_gc_minor_compacting,
    crate::stack_scan::__gc_collect_minor_compacting
);
minor_compacting_caller!(
    collect_twig_minor_compacting,
    crate::twig_compat::__twig_gc_collect_minor_compacting
);
minor_compacting_caller!(
    collect_gc_moving_minor_safepoint,
    crate::stack_scan::__gc_safepoint
);
minor_compacting_caller!(
    collect_twig_moving_minor_safepoint,
    crate::twig_compat::__twig_gc_safepoint
);

fn check_moving_minor_entry(caller: unsafe extern "C" fn() -> usize) {
    crate::__gc_reset();
    LIVE_HANDLE.store(0, Ordering::SeqCst);
    DEAD_HANDLE.store(0, Ordering::SeqCst);
    SETUP_ERROR.store(0, Ordering::SeqCst);
    let before_count = crate::__gc_collection_count();

    let returned_live = unsafe { caller() };
    let live = LIVE_HANDLE.load(Ordering::SeqCst);
    let dead = DEAD_HANDLE.load(Ordering::SeqCst);

    assert_eq!(SETUP_ERROR.load(Ordering::SeqCst), 0, "real policy setup");
    assert_ne!(live, 0);
    assert_ne!(dead, 0);
    assert_eq!(returned_live, live, "incoming R12 live control is preserved");
    assert_eq!(
        crate::__gc_collection_count(),
        before_count + 6,
        "five real training cycles and one moving minor cycle ran"
    );

    let live_size = crate::with_heap(|heap| heap.payload_size_at_base(returned_live));
    assert_eq!(live_size, Some(PAYLOAD_BYTES), "prove membership before reads");
    let dead_size = crate::with_heap(|heap| heap.payload_size_at_base(dead));
    assert_eq!(dead_size, None, "dead young control was reclaimed");
    // This fixture carries the handle in R12; ambient frames may also name it.
    // Conservative incoming-register roots must survive pinned in place.
    assert_eq!(returned_live, live, "incoming-register young control stays pinned");
    unsafe {
        assert_eq!(*(returned_live as *const u8), FIRST);
        assert_eq!(*((returned_live + PAYLOAD_BYTES - 1) as *const u8), LAST);
    }
}

#[test]
fn gc_direct_minor_compacting_entry_keeps_r12_and_reclaims_dead_young() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_moving_minor_entry(collect_gc_minor_compacting);
    crate::__gc_reset();
}

#[test]
fn twig_direct_minor_compacting_entry_keeps_r12_and_reclaims_dead_young() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_moving_minor_entry(collect_twig_minor_compacting);
    crate::__gc_reset();
}

#[test]
fn gc_safepoint_selects_moving_minor_and_keeps_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_moving_minor_entry(collect_gc_moving_minor_safepoint);
    crate::__gc_reset();
}

#[test]
fn twig_safepoint_selects_moving_minor_and_keeps_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_moving_minor_entry(collect_twig_moving_minor_safepoint);
    crate::__gc_reset();
}

/// The concrete minor collector consumes the production entry-root constructor:
/// snapshot and caller conservative roots pin, the global slot moves and is
/// rewritten, and the initialized cold word outside every root input is freed.
#[test]
fn minor_compacting_inputs_pin_snapshot_and_caller_move_global_and_reclaim_cold() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::global_roots::reset();
    let _reset = crate::global_roots::ResetOnDrop;
    let mut heap = gc_core::FlatHeap::new();
    heap.set_auto_minor(true);
    let kind = heap.register_kind(&[]);
    let snapshot_live = heap.alloc(16, kind) as usize;
    let caller_live = heap.alloc(16, kind) as usize;
    let global_live = heap.alloc(16, kind) as usize;
    let cold_only = heap.alloc(16, kind) as usize;
    assert!(snapshot_live != 0 && caller_live != 0 && global_live != 0 && cold_only != 0);

    #[repr(align(16))]
    struct OwnedStack([usize; 32]);
    let mut stack = OwnedStack([0; 32]);
    let start = stack.0.as_mut_ptr() as usize;
    let base = start + core::mem::size_of_val(&stack.0);
    let anchor = start + 8 * core::mem::size_of::<usize>();
    let snapshot = (anchor - 6 * core::mem::size_of::<usize>()) as *const usize;
    stack.0[1] = cold_only;
    stack.0[2] = snapshot_live;
    stack.0[8] = base;
    stack.0[12] = caller_live;
    core::hint::black_box(&stack.0);

    let mut global_slot = [global_live as i64];
    assert_eq!(
        unsafe { crate::global_roots::register(global_slot.as_mut_ptr(), 1) },
        1
    );

    let mut slots = Vec::new();
    let mut regions = Vec::new();
    assert!(unsafe {
        crate::stack_scan::build_entry_precise_roots(
            anchor,
            base,
            snapshot,
            6,
            &mut slots,
            &mut regions,
        )
    });
    let cycle = unsafe { heap.collect_minor_compacting(&slots, &regions) };
    assert_eq!(cycle.freed, 1, "only the cold young object is reclaimed");
    assert_eq!(
        heap.payload_size_at_base(snapshot_live),
        Some(16),
        "snapshot root pins its young handle"
    );
    assert_eq!(
        heap.payload_size_at_base(caller_live),
        Some(16),
        "caller conservative root pins its young handle"
    );
    assert_eq!(heap.payload_size_at_base(cold_only), None);
    let relocated_global = global_slot[0] as usize;
    assert_ne!(relocated_global, global_live, "precise global slot is movable");
    assert_eq!(heap.payload_size_at_base(relocated_global), Some(16));
    assert_eq!(heap.payload_size_at_base(global_live), None);
}

#[test]
fn direct_minor_compacting_entries_are_noops_without_attestation() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::__gc_reset();
    assert!(!crate::with_heap(|heap| heap.auto_minor()));
    assert_ne!(crate::__gc_alloc(16), 0);
    assert_eq!(
        unsafe { crate::stack_scan::__gc_collect_minor_compacting() },
        0
    );
    assert_eq!(
        unsafe { crate::twig_compat::__twig_gc_collect_minor_compacting() },
        0
    );
    assert_eq!(crate::__gc_collection_count(), 0, "no minor cycle ran");
    crate::__gc_reset();
}
