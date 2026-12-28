//! Bounded direct compacting-entry tests. The naked fixture initializes only
//! its own allocated scratch area, then releases it normally before collection.
//! It never writes caller storage or writes into the scratch area after release.

use core::sync::atomic::{AtomicUsize, Ordering};

static LIVE_HANDLE: AtomicUsize = AtomicUsize::new(0);
static DEAD_HANDLE: AtomicUsize = AtomicUsize::new(0);
static SETUP_ERROR: AtomicUsize = AtomicUsize::new(0);
const PAYLOAD_BYTES: usize = 1024 * 1024;
const FIRST: u8 = 0x51;
const LAST: u8 = 0x6b;

#[repr(C)]
struct Pair {
    live: usize,
    dead: usize,
}

extern "C" fn prepare_pair() -> Pair {
    let (live, dead) = crate::with_heap(|heap| {
        let kind = heap.register_kind(&[]);
        // Train the real policy with five actual cycles. Each cycle keeps its
        // NEW first allocation and discards the second; no freed handle is
        // carried into the next cycle as a supposed live root.
        for _ in 0..5 {
            let keep = heap.alloc(16, kind) as usize;
            let dead = heap.alloc(16, kind) as usize;
            if keep == 0 || dead == 0 {
                SETUP_ERROR.store(1, Ordering::SeqCst);
                return (0, 0);
            }
            let _ = heap.collect(&[keep]);
        }
        // Raw FlatHeap allocations do not call the C API's allocation-time
        // collector. The next real entry, including a safepoint, sees this due
        // full/moving policy state without a private profile override.
        let live = heap.alloc(PAYLOAD_BYTES, kind) as usize;
        let dead = heap.alloc(PAYLOAD_BYTES, kind) as usize;
        if live == 0 || dead == 0 {
            SETUP_ERROR.store(2, Ordering::SeqCst);
            return (0, 0);
        }
        if !heap.should_collect() || !heap.should_compact() || heap.should_collect_minor() {
            SETUP_ERROR.store(3, Ordering::SeqCst);
            return (0, 0);
        }
        // Both allocations just succeeded; the leaf kind has no pointer fields.
        unsafe {
            *(live as *mut u8) = FIRST;
            *((live + PAYLOAD_BYTES - 1) as *mut u8) = LAST;
        }
        (live, dead)
    });
    // These unregistered, test-owned diagnostic atomics are not GC root slots.
    // No Rust caller receives either handle before the actual collection.
    LIVE_HANDLE.store(live, Ordering::SeqCst);
    DEAD_HANDLE.store(dead, Ordering::SeqCst);
    Pair { live, dead }
}

macro_rules! compacting_caller {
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
                // Fill all 512 words while this private 4096-byte region is allocated.
                "sub rsp, 4096",
                "mov rdi, rsp",
                "mov rax, r10",
                "mov ecx, 512",
                "rep stosq",
                "add rsp, 4096",
                // Clear only known caller-saved copies of the dead handle.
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

compacting_caller!(
    collect_gc_compacting,
    crate::stack_scan::__gc_collect_compacting
);
compacting_caller!(
    collect_twig_compacting,
    crate::twig_compat::__twig_gc_collect_compacting
);
compacting_caller!(
    collect_gc_moving_safepoint,
    crate::stack_scan::__gc_safepoint
);
compacting_caller!(
    collect_twig_moving_safepoint,
    crate::twig_compat::__twig_gc_safepoint
);

fn check_gc_entry(caller: unsafe extern "C" fn() -> usize) {
    crate::__gc_reset();
    LIVE_HANDLE.store(0, Ordering::SeqCst);
    DEAD_HANDLE.store(0, Ordering::SeqCst);
    SETUP_ERROR.store(0, Ordering::SeqCst);
    let before_count = crate::__gc_collection_count();
    let returned_live = unsafe { caller() };
    let live = LIVE_HANDLE.load(Ordering::SeqCst);
    let dead = DEAD_HANDLE.load(Ordering::SeqCst);
    assert_eq!(
        SETUP_ERROR.load(Ordering::SeqCst),
        0,
        "real heap/policy setup succeeded"
    );
    assert_ne!(live, 0);
    assert_ne!(dead, 0);
    assert_eq!(returned_live, live, "incoming R12 live handle is preserved");
    assert_eq!(crate::__gc_collection_count(), before_count + 6);
    let live_size = crate::with_heap(|heap| heap.payload_size_at_base(returned_live));
    assert_eq!(
        live_size,
        Some(PAYLOAD_BYTES),
        "prove membership before payload access"
    );
    let dead_size = crate::with_heap(|heap| heap.payload_size_at_base(dead));
    assert_eq!(
        dead_size, None,
        "released scratch-only dead handle was reclaimed"
    );
    // Payload reads occur only after heap membership established the handle is live.
    unsafe {
        assert_eq!(*(returned_live as *const u8), FIRST);
        assert_eq!(*((returned_live + PAYLOAD_BYTES - 1) as *const u8), LAST);
    }
}

#[test]
fn direct_gc_compacting_entry_keeps_r12_and_reclaims_released_scratch() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_gc_entry(collect_gc_compacting);
    crate::__gc_reset();
}

#[test]
fn direct_twig_compacting_entry_keeps_r12_and_reclaims_released_scratch() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_gc_entry(collect_twig_compacting);
    crate::__gc_reset();
}

#[test]
fn gc_full_moving_safepoint_keeps_r12_and_reclaims_released_scratch() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_gc_entry(collect_gc_moving_safepoint);
    crate::__gc_reset();
}

#[test]
fn twig_full_moving_safepoint_keeps_r12_and_reclaims_released_scratch() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_gc_entry(collect_twig_moving_safepoint);
    crate::__gc_reset();
}

/// Isolate root ownership from the ambient Rust stack: these are the actual
/// production constructor's inputs to the actual moving collector. Snapshot
/// and caller-region words pin their objects; the exact global slot can be
/// rewritten. The colder, initialized word is deliberately outside both inputs.
#[test]
fn compacting_inputs_pin_snapshot_and_caller_move_global_and_reclaim_cold_word() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::global_roots::reset();
    let _reset = crate::global_roots::ResetOnDrop;
    let mut heap = gc_core::FlatHeap::new();
    let kind = heap.register_kind(&[]);
    let snapshot_live = heap.alloc(16, kind) as usize;
    let caller_live = heap.alloc(16, kind) as usize;
    let global_live = heap.alloc(16, kind) as usize;
    let cold_only = heap.alloc(16, kind) as usize;
    assert!(snapshot_live != 0 && caller_live != 0 && global_live != 0 && cold_only != 0);

    #[repr(align(16))]
    struct Stack([usize; 32]);
    let mut stack = Stack([0; 32]);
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
        super::build_entry_precise_roots(anchor, base, snapshot, 6, &mut slots, &mut regions)
    });
    let cycle = unsafe { heap.collect_compacting(&slots, &regions) };
    assert_eq!(cycle.freed, 1, "only the unscanned cold object is dead");
    assert_eq!(heap.live_bytes(), 48);
    assert_eq!(
        heap.payload_size_at_base(snapshot_live),
        Some(16),
        "snapshot pins its handle"
    );
    assert_eq!(
        heap.payload_size_at_base(caller_live),
        Some(16),
        "caller region pins its handle"
    );
    assert_eq!(heap.payload_size_at_base(cold_only), None);
    let relocated_global = global_slot[0] as usize;
    assert_ne!(
        relocated_global, global_live,
        "the precise-only global is movable"
    );
    assert_eq!(heap.payload_size_at_base(relocated_global), Some(16));
    assert_eq!(heap.payload_size_at_base(global_live), None);
}
