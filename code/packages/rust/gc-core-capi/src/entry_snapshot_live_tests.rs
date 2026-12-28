//! Direct entry-point liveness controls with a newly allocated handle in R12.
//! The naked wrapper does not store that handle in its own frame; outer
//! conservative test-runner frames can still contain stale matching addresses.
//! The synthetic constructor test separately checks an isolated root set.

macro_rules! r12_collect_caller {
    ($name:ident, $entry:path) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $name() -> i64 {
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
                // Keep the newly allocated handle only in the callee-saved R12.
                "mov edi, 16",
                "call {alloc}",
                "mov r12, rax",
                "xor eax, eax",
                "call {collect_entry}",
                "call {live_bytes}",
                "add rsp, 8",
                "pop r12",
                ".cfi_restore r12",
                "pop rbp",
                ".cfi_def_cfa rsp, 8",
                ".cfi_restore rbp",
                "ret",
                ".cfi_endproc",
                alloc = sym crate::__gc_alloc,
                collect_entry = sym $entry,
                live_bytes = sym crate::__gc_live_bytes,
            )
        }
    };
}

r12_collect_caller!(
    collect_via_gc_entry,
    crate::stack_scan::__gc_collect_precise
);
r12_collect_caller!(
    collect_via_twig_entry,
    crate::twig_compat::__twig_gc_collect_precise
);

#[test]
fn both_full_precise_entries_keep_a_handle_held_in_r12() {
    let _guard = crate::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    crate::__gc_reset();
    assert_eq!(unsafe { collect_via_gc_entry() }, 16);
    assert_eq!(crate::__gc_collection_count(), 1);

    crate::__gc_reset();
    assert_eq!(unsafe { collect_via_twig_entry() }, 16);
    assert_eq!(crate::__gc_collection_count(), 1);
    crate::__gc_reset();
}
