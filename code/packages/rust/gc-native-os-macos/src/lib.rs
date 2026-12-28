#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(target_os = "macos")]

use gc_native_contracts::{StackBounds, StackBoundsError, StackBoundsSource};

pub struct HostStackBounds;

// SAFETY: the pthread queries describe the same current thread.
unsafe impl StackBoundsSource for HostStackBounds {
    fn current_thread_stack(&self) -> Result<StackBounds, StackBoundsError> {
        // SAFETY: both queries take the handle returned by pthread_self.
        let (high, size) = unsafe {
            let thread = libc::pthread_self();
            (
                libc::pthread_get_stackaddr_np(thread) as usize,
                libc::pthread_get_stacksize_np(thread),
            )
        };
        if high == 0 || size == 0 {
            return Err(StackBoundsError::Unavailable);
        }
        let low = high
            .checked_sub(size)
            .ok_or(StackBoundsError::InvalidRange)?;
        StackBounds::new(low, high)
    }
}
