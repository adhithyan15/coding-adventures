#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(all(target_arch = "x86_64", windows))]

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
    // Win64 callee-saved registers: integer rbx,rbp,rdi,rsi,r12–r15 (8, bytes
    // 0..64) then FP xmm6–xmm15 (10, bytes 64..144). `movsd` stores the low 64
    // bits of each xmm — a NaN-boxed reference is a scalar `f64` living there, so
    // the low-64 view captures it (the high lanes never hold a mutator reference).
    // 18 words total = SPILL_SLOTS.
    let sp: usize;
    // SAFETY: the ABI preserves these registers, and the typed buffer
    // covers every fixed offset written by the assembly.
    unsafe {
        core::arch::asm!(
            "mov [r10 + 0],  rbx",
            "mov [r10 + 8],  rbp",
            "mov [r10 + 16], rdi",
            "mov [r10 + 24], rsi",
            "mov [r10 + 32], r12",
            "mov [r10 + 40], r13",
            "mov [r10 + 48], r14",
            "mov [r10 + 56], r15",
            "movsd [r10 + 64],  xmm6",
            "movsd [r10 + 72],  xmm7",
            "movsd [r10 + 80],  xmm8",
            "movsd [r10 + 88],  xmm9",
            "movsd [r10 + 96],  xmm10",
            "movsd [r10 + 104], xmm11",
            "movsd [r10 + 112], xmm12",
            "movsd [r10 + 120], xmm13",
            "movsd [r10 + 128], xmm14",
            "movsd [r10 + 136], xmm15",
            "mov r11, rsp",
            in("r10") buf,
            out("r11") sp,
            options(nostack, preserves_flags),
        );
    }
    sp
}

/// Build a canonical anchor frame before entering the portable Rust driver.
/// Win64 compiler frames can put RBP inside the frame. This trampoline makes
/// the record explicit, reserves 32 bytes of shadow space, and describes the
/// prologue to the Windows unwinder.
#[macro_export]
macro_rules! anchor_trampoline {
    ($entry:path, $body:path) => {
        core::arch::naked_asm!(
            ".seh_proc {entry}",
            "push rbp",
            ".seh_pushreg rbp",
            "mov rbp, rsp",
            ".seh_setframe rbp, 0",
            "sub rsp, 32",
            ".seh_stackalloc 32",
            ".seh_endprologue",
            "mov rcx, rbp",
            "call {body}",
            "add rsp, 32",
            "pop rbp",
            "ret",
            ".seh_endproc",
            entry = sym $entry,
            body = sym $body,
        )
    };
}
