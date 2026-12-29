//! Linux x86-64 plain-minor entry tests. R12 is a live control; ambient frames
//! may also retain it, so these tests make no sole-root claim for the thread.

use core::sync::atomic::{AtomicUsize, Ordering};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static DEAD: AtomicUsize = AtomicUsize::new(0);
static ERROR: AtomicUsize = AtomicUsize::new(0);
const OBJECT_BYTES: usize = 1024 * 1024;
const FIRST: u8 = 0x29;
const LAST: u8 = 0xb4;

#[repr(C)]
struct Pair(usize, usize);

extern "C" fn prepare_pair() -> Pair {
    let (live, dead) = crate::with_heap(|heap| {
        let kind = heap.register_kind(&[]);
        // Five zero-survival cycles followed by 70% survival yield EMA 0.14;
        // the final cycle leaves seven of ten objects, so fragmentation is 0.30.
        for _ in 0..5 {
            for _ in 0..10 {
                if heap.alloc(16, kind).is_null() {
                    ERROR.store(2, Ordering::SeqCst);
                    return (0, 0);
                }
            }
            let cycle = heap.collect(&[]);
            if cycle.freed != 10 || cycle.survived != 0 {
                ERROR.store(3, Ordering::SeqCst);
                return (0, 0);
            }
        }
        let mut batch = [0usize; 10];
        for slot in &mut batch {
            *slot = heap.alloc(16, kind) as usize;
            if *slot == 0 {
                ERROR.store(4, Ordering::SeqCst);
                return (0, 0);
            }
        }
        let cycle = heap.collect(&batch[..7]);
        if cycle.freed != 3 || cycle.survived != 7 {
            ERROR.store(5, Ordering::SeqCst);
            return (0, 0);
        }
        let live = heap.alloc(OBJECT_BYTES, kind) as usize;
        let dead = heap.alloc(OBJECT_BYTES, kind) as usize;
        if live == 0 || dead == 0 {
            ERROR.store(6, Ordering::SeqCst);
            return (0, 0);
        }
        unsafe {
            *(live as *mut u8) = FIRST;
            *((live + OBJECT_BYTES - 1) as *mut u8) = LAST;
        }
        (live, dead)
    });
    crate::__gc_set_auto_minor(1);
    if !crate::with_heap(|heap| {
        heap.profile().total_collections == 6
            && heap.profile().ema_survival_ratio < 0.15
            && heap.profile().last_fragmentation <= 0.40
            && heap.should_collect()
            && heap.should_collect_minor()
            && !heap.should_compact_minor()
    }) {
        ERROR.store(7, Ordering::SeqCst);
    }
    // These diagnostic atomics are not collector roots.
    LIVE.store(live, Ordering::SeqCst);
    DEAD.store(dead, Ordering::SeqCst);
    Pair(live, dead)
}

macro_rules! plain_minor_caller {
    ($name:ident, $entry:path) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $name() -> usize {
            core::arch::naked_asm!(
                ".cfi_startproc", "push rbp", ".cfi_def_cfa_offset 16",
                ".cfi_offset rbp, -16", "mov rbp, rsp",
                ".cfi_def_cfa_register rbp", "push r12", ".cfi_offset r12, -24",
                "sub rsp, 8", "call {prepare}", "test rax, rax", "jz 2f",
                "test rdx, rdx", "jz 2f", "mov r12, rax", "mov r10, rdx",
                // Initialize only this owned, currently allocated caller region.
                "sub rsp, 4096", "mov rdi, rsp", "mov rax, r10",
                "mov ecx, 512", "rep stosq", "add rsp, 4096",
                "xor r10d, r10d", "xor edx, edx", "xor edi, edi",
                "xor ecx, ecx", "xor eax, eax", "call {entry}",
                "mov rax, r12", "jmp 3f", "2:", "xor eax, eax", "3:",
                "add rsp, 8", "pop r12", ".cfi_restore r12", "pop rbp",
                ".cfi_def_cfa rsp, 8", ".cfi_restore rbp", "ret", ".cfi_endproc",
                prepare = sym prepare_pair, entry = sym $entry,
            )
        }
    };
}

plain_minor_caller!(collect_gc_direct, crate::stack_scan::__gc_collect_minor_precise);
plain_minor_caller!(collect_twig_direct, crate::twig_compat::__twig_gc_collect_minor_precise);
plain_minor_caller!(collect_gc_safepoint, crate::stack_scan::__gc_safepoint);
plain_minor_caller!(collect_twig_safepoint, crate::twig_compat::__twig_gc_safepoint);

fn check_route(caller: unsafe extern "C" fn() -> usize) {
    crate::__gc_reset();
    LIVE.store(0, Ordering::SeqCst);
    DEAD.store(0, Ordering::SeqCst);
    ERROR.store(0, Ordering::SeqCst);
    let before = crate::__gc_collection_count();
    let result = unsafe { caller() };
    let live = LIVE.load(Ordering::SeqCst);
    let dead = DEAD.load(Ordering::SeqCst);
    assert_eq!(ERROR.load(Ordering::SeqCst), 0, "real policy setup");
    assert_ne!(live, 0);
    assert_ne!(dead, 0);
    assert_eq!(result, live, "incoming R12 control is preserved");
    assert_eq!(crate::__gc_collection_count(), before + 7);
    assert_eq!(crate::with_heap(|h| h.payload_size_at_base(result)), Some(OBJECT_BYTES),
        "live membership must hold before payload reads");
    assert_eq!(crate::with_heap(|h| h.payload_size_at_base(dead)), None,
        "dead young control was reclaimed");
    unsafe {
        assert_eq!(*(result as *const u8), FIRST);
        assert_eq!(*((result + OBJECT_BYTES - 1) as *const u8), LAST);
    }
}

#[test]
fn gc_direct_plain_minor_keeps_r12_and_reclaims_dead() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_route(collect_gc_direct);
    crate::__gc_reset();
}

#[test]
fn twig_direct_plain_minor_keeps_r12_and_reclaims_dead() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_route(collect_twig_direct);
    crate::__gc_reset();
}

#[test]
fn gc_safepoint_selects_plain_minor_and_keeps_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_route(collect_gc_safepoint);
    crate::__gc_reset();
}

#[test]
fn twig_safepoint_selects_plain_minor_and_keeps_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    check_route(collect_twig_safepoint);
    crate::__gc_reset();
}

/// Real root construction and non-moving collector behavior: initialized
/// snapshot/caller/global roots survive in place; the cold young object dies.
#[test]
fn plain_minor_inputs_keep_snapshot_caller_global_and_reclaim_cold() {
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
            anchor, base, snapshot, 6, &mut slots, &mut regions,
        )
    });
    let cycle = unsafe { heap.collect_minor_mixed(&slots, &regions) };
    assert_eq!(cycle.freed, 1, "only the cold young object is reclaimed");
    assert_eq!(heap.payload_size_at_base(snapshot_live), Some(16));
    assert_eq!(heap.payload_size_at_base(caller_live), Some(16));
    assert_eq!(heap.payload_size_at_base(global_live), Some(16));
    assert_eq!(global_slot[0] as usize, global_live, "global stays in place");
    assert_eq!(heap.payload_size_at_base(cold_only), None);
}

#[test]
fn direct_plain_minor_entries_are_noops_without_attestation() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::__gc_reset();
    assert!(!crate::with_heap(|heap| heap.auto_minor()));
    assert_ne!(crate::__gc_alloc(16), 0);
    assert_eq!(unsafe { crate::stack_scan::__gc_collect_minor_precise() }, 0);
    assert_eq!(unsafe { crate::twig_compat::__twig_gc_collect_minor_precise() }, 0);
    assert_eq!(crate::__gc_collection_count(), 0, "no minor cycle ran");
    crate::__gc_reset();
}
