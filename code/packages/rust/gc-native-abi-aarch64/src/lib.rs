#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(target_arch = "aarch64")]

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
    // AAPCS64 callee-saved registers: integer x19–x28 (10, bytes 0..80) then
    // floating-point d8–d15 (8, bytes 80..144). x29 = frame pointer, x30 = link
    // register; neither carries a mutator GC value. 18 words total = SPILL_SLOTS.
    // `stp d,d` stores a 64-bit FP pair; a NaN-boxed reference is the full 64-bit
    // value, so the low-64 `d` view captures it.
    let sp: usize;
    // SAFETY: the ABI preserves these registers, and the typed buffer
    // covers every fixed offset written by the assembly.
    unsafe {
        core::arch::asm!(
            "stp x19, x20, [x8, #0]",
            "stp x21, x22, [x8, #16]",
            "stp x23, x24, [x8, #32]",
            "stp x25, x26, [x8, #48]",
            "stp x27, x28, [x8, #64]",
            "stp d8,  d9,  [x8, #80]",
            "stp d10, d11, [x8, #96]",
            "stp d12, d13, [x8, #112]",
            "stp d14, d15, [x8, #128]",
            "mov x9, sp",
            in("x8") buf,
            out("x9") sp,
            // No options(nomem): the stores through x8 must be visible as memory
            // writes so the compiler materialises `buf` and does not reorder past it.
            options(nostack),
        );
    }
    sp
}

/// Build a canonical anchor frame before entering the portable Rust driver.
/// Store X29 and X30 together to preserve 16-byte stack alignment. The CFI
/// records both saved registers for callers that unwind through the trampoline.
#[macro_export]
macro_rules! anchor_trampoline {
    ($entry:path, $body:path) => {
        core::arch::naked_asm!(
            ".cfi_startproc",
            "stp x29, x30, [sp, #-16]!",
            ".cfi_def_cfa_offset 16",
            ".cfi_offset x30, -8",
            ".cfi_offset x29, -16",
            "mov x29, sp",
            ".cfi_def_cfa w29, 16",
            "mov x0, x29",
            "bl {body}",
            "ldp x29, x30, [sp], #16",
            ".cfi_def_cfa sp, 0",
            ".cfi_restore x30",
            ".cfi_restore x29",
            "ret",
            ".cfi_endproc",
            body = sym $body,
        )
    };
}
