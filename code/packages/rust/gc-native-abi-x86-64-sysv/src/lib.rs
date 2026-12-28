#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(all(target_arch = "x86_64", not(windows)))]

use gc_native_contracts::LinkedFrameDecoder;

pub const SPILL_SLOTS: usize = 18;
pub type RegisterSpill = [usize; SPILL_SLOTS];
const _: () = assert!(core::mem::size_of::<usize>() == 8);

pub const FRAME_DECODER: LinkedFrameDecoder = LinkedFrameDecoder::new(0, 8);

/// Spill the preserved integer and floating-point register roots and return SP.
///
/// # Safety
/// The caller owns the stopped mutator stack on the current thread and
/// keeps the spill live until collection finishes.
#[inline(never)]
pub unsafe fn spill_and_sp(registers: &mut RegisterSpill) -> usize {
    let buf = registers.as_mut_ptr();
    // System V AMD64 callee-saved integer registers: rbx, rbp, r12–r15 (6).
    let sp: usize;
    // SAFETY: the ABI preserves these registers, and the typed buffer
    // covers every fixed offset written by the assembly.
    unsafe {
        core::arch::asm!(
            "mov [r10 + 0],  rbx",
            "mov [r10 + 8],  rbp",
            "mov [r10 + 16], r12",
            "mov [r10 + 24], r13",
            "mov [r10 + 32], r14",
            "mov [r10 + 40], r15",
            "mov r11, rsp",
            in("r10") buf,
            out("r11") sp,
            options(nostack, preserves_flags),
        );
    }
    sp
}

/// Build a canonical anchor frame before entering the portable Rust driver.
/// The frame records RBP and the return PC even when the compiler omits frame
/// pointers in ordinary Rust functions. The push aligns the stack for the
/// call, and CFI describes the frame to the system unwinder.
#[macro_export]
macro_rules! anchor_trampoline {
    ($entry:path, $body:path) => {
        core::arch::naked_asm!(
            ".cfi_startproc",
            "push rbp",
            ".cfi_def_cfa_offset 16",
            ".cfi_offset rbp, -16",
            "mov rbp, rsp",
            ".cfi_def_cfa_register rbp",
            "mov rdi, rbp",
            "call {body}",
            "pop rbp",
            ".cfi_def_cfa rsp, 8",
            "ret",
            ".cfi_endproc",
            body = sym $body,
        )
    };
}
