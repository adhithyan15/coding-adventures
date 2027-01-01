#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(target_os = "windows")]

use gc_native_contracts::{StackBounds, StackBoundsError, StackBoundsSource};

pub struct HostStackBounds;

// SAFETY: the Win32 query reports the stack bounds for this thread.
unsafe impl StackBoundsSource for HostStackBounds {
    fn current_thread_stack(&self) -> Result<StackBounds, StackBoundsError> {
        extern "system" {
            fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
        }
        let mut low = 0;
        let mut high = 0;
        // SAFETY: both arguments point to distinct writable machine words.
        unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
        if high == 0 {
            return Err(StackBoundsError::Unavailable);
        }
        StackBounds::new(low, high)
    }
}
