#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(target_os = "linux")]

use gc_native_contracts::{StackBounds, StackBoundsError, StackBoundsSource};

pub struct HostStackBounds;

// SAFETY: the pthread query obtains the bounds of this thread.
unsafe impl StackBoundsSource for HostStackBounds {
    fn current_thread_stack(&self) -> Result<StackBounds, StackBoundsError> {
        let mut attr = core::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
        let mut low = core::ptr::null_mut();
        let mut size = 0;
        // SAFETY: `attr` is correctly sized writable storage. Only a successful
        // call initializes it, and each initialized attribute is destroyed once.
        unsafe {
            if libc::pthread_getattr_np(libc::pthread_self(), attr.as_mut_ptr()) != 0 {
                return Err(StackBoundsError::Unavailable);
            }
            let result = libc::pthread_attr_getstack(attr.as_ptr(), &mut low, &mut size);
            let destroyed = libc::pthread_attr_destroy(attr.as_mut_ptr());
            if result != 0 || destroyed != 0 {
                return Err(StackBoundsError::Unavailable);
            }
        }
        let low = low as usize;
        let high = low
            .checked_add(size)
            .ok_or(StackBoundsError::InvalidRange)?;
        StackBounds::new(low, high)
    }
}
