//! The paced Linux x86-64 safepoints must use their pre-prologue register
//! snapshot on the ordinary full precise path. The observer records only the
//! root-input geometry; the isolated synthetic-stack test checks reclamation
//! without relying on ambient Rust stack contents.

const DEAD_BATCH: usize = 64;
const DEAD_BYTES: usize = DEAD_BATCH * 16;
const LIVE_BYTES: usize = gc_core::flat_heap::INITIAL_THRESHOLD;
const LIVE_FIRST: u8 = 0x51;
const LIVE_LAST: u8 = 0x6b;
const SNAPSHOT_BYTES: usize = 6 * core::mem::size_of::<usize>();

/// Allocate raw heap inputs without invoking allocation-time collection. The
/// returned large handle is consumed directly by the naked caller into R12.
#[inline(never)]
extern "C" fn prepare_due_heap() -> usize {
    crate::with_heap(|heap| {
        for _ in 0..DEAD_BATCH {
            if heap.alloc(16, 0).is_null() {
                return 0;
            }
        }
        heap.alloc(LIVE_BYTES, 0) as usize
    })
}

macro_rules! safepoint_r12_caller {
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
                // The allocator helper returns the handle in RAX. Move it
                // directly to R12 and keep no source-level caller local.
                "call {prepare}",
                "test rax, rax",
                "jz 2f",
                "mov r12, rax",
                "mov byte ptr [r12], {first}",
                "mov byte ptr [r12 + {last_offset}], {last}",
                "xor eax, eax",
                "call {entry}",
                // Return the candidate to Rust; it is checked against the live
                // heap before any post-collection payload read.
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
                prepare = sym prepare_due_heap,
                entry = sym $entry,
                first = const LIVE_FIRST,
                last_offset = const LIVE_BYTES - 1,
                last = const LIVE_LAST,
            )
        }
    };
}

safepoint_r12_caller!(call_gc_safepoint_with_r12, crate::stack_scan::__gc_safepoint);
safepoint_r12_caller!(
    call_twig_safepoint_with_r12,
    crate::twig_compat::__twig_gc_safepoint
);

fn assert_safepoint_snapshot_path(caller: unsafe extern "C" fn() -> usize) {
    crate::__gc_reset();
    crate::stack_scan::arm_entry_root_observation();

    let handle = unsafe { caller() };
    if handle == 0 {
        crate::__gc_reset();
        panic!("the fixture allocation succeeded");
    }
    assert_eq!(crate::__gc_collection_count(), 1, "the due safepoint collected");

    let payload_size = crate::with_heap(|heap| heap.payload_size_at_base(handle));
    assert_eq!(payload_size, Some(LIVE_BYTES), "the R12-only block survived");
    // payload_size_at_base proved the address still belongs to a live block.
    // Only then is it safe to read bytes written before the safepoint.
    assert_eq!(unsafe { *(handle as *const u8) }, LIVE_FIRST);
    assert_eq!(unsafe { *((handle + LIVE_BYTES - 1) as *const u8) }, LIVE_LAST);

    let live_bytes = crate::__gc_live_bytes() as usize;
    assert!(live_bytes >= LIVE_BYTES);
    assert!(
        live_bytes < LIVE_BYTES + DEAD_BYTES,
        "the root-free batch was reclaimed at least in part (live bytes: {live_bytes})"
    );

    let observation = crate::stack_scan::take_entry_root_observation()
        .expect("the test observer was armed");
    assert_eq!(observation.calls, 1, "one full entry root build ran");
    assert_eq!(observation.count, 6, "the complete register snapshot was passed");
    assert_eq!(
        observation.snapshot,
        observation.anchor - SNAPSHOT_BYTES,
        "snapshot is the initialized region immediately below the anchor"
    );
    assert!(!observation.regions_overflowed, "all root regions were observed");
    assert!(observation.region_count <= observation.regions.len());
    assert!(observation.regions[..observation.region_count]
        .iter()
        .any(|&(base, len)| base == observation.snapshot && len == SNAPSHOT_BYTES));

    let cold_prefix_end = observation.anchor;
    let cold_prefix_start = observation.snapshot;
    for &(base, len) in &observation.regions[..observation.region_count] {
        assert!(
            base >= cold_prefix_end || (base == cold_prefix_start && len == SNAPSHOT_BYTES),
            "only the initialized snapshot may cover any bytes below the anchor"
        );
    }

    crate::__gc_reset();
}

#[test]
fn gc_safepoint_uses_snapshot_for_full_collection_and_keeps_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_safepoint_snapshot_path(call_gc_safepoint_with_r12);
}

#[test]
fn twig_safepoint_uses_snapshot_for_full_collection_and_keeps_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_safepoint_snapshot_path(call_twig_safepoint_with_r12);
}
