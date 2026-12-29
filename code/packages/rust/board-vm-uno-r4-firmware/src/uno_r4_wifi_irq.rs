//! # A short stretch with interrupts masked
//!
//! For a read-modify-write an interrupt handler must not land inside: the
//! pin write-protect sequence and the clock's running total. The RA4M1 is one
//! core, so masking is all the exclusion needed.
//!
//! These are the two instructions we need, written here because the usual
//! crate for them (`cortex-m`) is admitted only for test code.

use core::arch::asm;

/// Run `f` with interrupts masked, then put the mask back as it was: a caller
/// that already had them masked keeps them masked.
pub fn free<R>(f: impl FnOnce() -> R) -> R {
    let primask: u32;
    // No `nomem` on the mask changes: the compiler must not move memory
    // accesses across them.
    unsafe {
        asm!("mrs {}, PRIMASK", out(reg) primask, options(nomem, nostack, preserves_flags));
        asm!("cpsid i", options(nostack, preserves_flags));
    }
    let result = f();
    if primask & 1 == 0 {
        unsafe { asm!("cpsie i", options(nostack, preserves_flags)) };
    }
    result
}
