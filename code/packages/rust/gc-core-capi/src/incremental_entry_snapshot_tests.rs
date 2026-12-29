//! Native incremental-entry liveness controls for Linux x86-64.
//!
//! R12 is a live-register control. Ambient frames may retain the same handle;
//! these tests make no whole-thread sole-root claim. Each test isolates one
//! native entry by using core-only operations for the other phase boundary.
#![cfg(all(target_arch = "x86_64", target_os = "linux"))]

use core::sync::atomic::{AtomicUsize, Ordering};

const DEAD_BATCH: usize = 64;
const STRAY_TOLERANCE: usize = 8;
const MARKER: u8 = 0x6d;

static LIVE_HANDLE: AtomicUsize = AtomicUsize::new(0);
static DEAD_HANDLE: AtomicUsize = AtomicUsize::new(0);
static FREED_COUNT: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct Pair {
    live: usize,
    dead: usize,
}

extern "C" fn prepare_start_case() -> Pair {
    let (live, dead) = crate::with_heap(|heap| {
        let live = heap.alloc(16, 0) as usize;
        let dead = heap.alloc(16, 0) as usize;
        assert!(live != 0 && dead != 0);
        for _ in 2..DEAD_BATCH {
            assert!(!heap.alloc(16, 0).is_null());
        }
        unsafe { *(live as *mut u8) = MARKER };
        (live, dead)
    });
    LIVE_HANDLE.store(live, Ordering::SeqCst);
    DEAD_HANDLE.store(dead, Ordering::SeqCst);
    Pair { live, dead }
}

extern "C" fn prepare_finish_case() -> Pair {
    let (live, dead) = crate::with_heap(|heap| {
        let live = heap.alloc(16, 0) as usize;
        let dead = heap.alloc(16, 0) as usize;
        assert!(live != 0 && dead != 0);
        for _ in 2..DEAD_BATCH {
            assert!(!heap.alloc(16, 0).is_null());
        }
        unsafe { *(live as *mut u8) = MARKER };
        // The otherwise-white object predates this rootless mark, so the
        // newborn-grey allocation rule cannot rescue it.
        assert!(!heap.incremental_in_progress());
        unsafe { heap.incremental_start(&[], &[]) };
        while !unsafe { heap.incremental_step(usize::MAX) } {}
        assert!(heap.incremental_in_progress());
        (live, dead)
    });
    LIVE_HANDLE.store(live, Ordering::SeqCst);
    DEAD_HANDLE.store(dead, Ordering::SeqCst);
    Pair { live, dead }
}

extern "C" fn finish_start_case_without_entry_roots() {
    let freed = crate::with_heap(|heap| unsafe {
        while !heap.incremental_step(usize::MAX) {}
        // The actual native start entry supplied this phase's only roots.
        heap.incremental_finish().freed
    });
    FREED_COUNT.store(freed, Ordering::SeqCst);
}

extern "C" fn record_finish_count(count: i64) {
    FREED_COUNT.store(count.max(0) as usize, Ordering::SeqCst);
}

macro_rules! native_caller {
    ($name:ident, $prepare:path, $entry:path, $after:path) => {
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
                "mov r12, rax",
                "mov r10, rdx",
                // Seed only this allocated, caller-owned scratch region.
                "sub rsp, 4096",
                "mov rdi, rsp",
                "mov rax, r10",
                "mov ecx, 512",
                "rep stosq",
                "add rsp, 4096",
                "xor r10d, r10d",
                "xor edx, edx",
                "xor edi, edi",
                "xor ecx, ecx",
                "xor eax, eax",
                "call {entry}",
                "mov rdi, rax",
                "call {after}",
                "mov rax, r12",
                "add rsp, 8",
                "pop r12",
                ".cfi_restore r12",
                "pop rbp",
                ".cfi_def_cfa rsp, 8",
                ".cfi_restore rbp",
                "ret",
                ".cfi_endproc",
                prepare = sym $prepare,
                entry = sym $entry,
                after = sym $after,
            )
        }
    };
}

native_caller!(
    gc_incremental_start_caller,
    prepare_start_case,
    crate::stack_scan::__gc_collect_incremental_start,
    finish_start_case_without_entry_roots
);
native_caller!(
    twig_incremental_start_caller,
    prepare_start_case,
    crate::twig_compat::__twig_gc_collect_incremental_start,
    finish_start_case_without_entry_roots
);
native_caller!(
    gc_incremental_finish_caller,
    prepare_finish_case,
    crate::stack_scan::__gc_collect_incremental_finish,
    record_finish_count
);
native_caller!(
    twig_incremental_finish_caller,
    prepare_finish_case,
    crate::twig_compat::__twig_gc_collect_incremental_finish,
    record_finish_count
);

fn check_live_and_dead(returned_live: usize) {
    let live = LIVE_HANDLE.load(Ordering::SeqCst);
    let dead = DEAD_HANDLE.load(Ordering::SeqCst);
    assert_ne!(live, 0);
    assert_ne!(dead, 0);
    assert_eq!(returned_live, live, "incoming R12 control is preserved");
    assert_eq!(
        crate::with_heap(|heap| heap.payload_size_at_base(returned_live)),
        Some(16),
        "prove live heap membership before reading its payload"
    );
    assert_eq!(
        crate::with_heap(|heap| heap.payload_size_at_base(dead)),
        None,
        "the dead control was reclaimed"
    );
    assert_eq!(unsafe { *(returned_live as *const u8) }, MARKER);
    assert!(
        crate::with_heap(|heap| heap.object_count()) <= 1 + STRAY_TOLERANCE,
        "the dead batch is reclaimed despite bounded conservative strays"
    );
    assert!(
        FREED_COUNT.load(Ordering::SeqCst) >= DEAD_BATCH - STRAY_TOLERANCE,
        "the cycle reports batch reclamation"
    );
}

macro_rules! native_entry_test {
    ($test:ident, $caller:ident) => {
        #[test]
        fn $test() {
            let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            crate::global_roots::reset();
            let _global_root_reset = crate::global_roots::ResetOnDrop;
            crate::__gc_reset();
            LIVE_HANDLE.store(0, Ordering::SeqCst);
            DEAD_HANDLE.store(0, Ordering::SeqCst);
            FREED_COUNT.store(0, Ordering::SeqCst);
            check_live_and_dead(unsafe { $caller() });
            crate::__gc_reset();
        }
    };
}

native_entry_test!(gc_incremental_start_captures_r12_and_reclaims_dead, gc_incremental_start_caller);
native_entry_test!(twig_incremental_start_captures_r12_and_reclaims_dead, twig_incremental_start_caller);
native_entry_test!(gc_incremental_finish_rescans_r12_and_reclaims_dead, gc_incremental_finish_caller);
native_entry_test!(twig_incremental_finish_rescans_r12_and_reclaims_dead, twig_incremental_finish_caller);
