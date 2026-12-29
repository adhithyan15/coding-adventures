//! # Running C++ global constructors (#24278)
//!
//! A C++ global such as the Arduino core's `Wire` is zeroed memory until its
//! constructor runs. A C runtime calls them before `main`; cortex-m-rt goes
//! straight to `main`, so every image calls [`board_vm_run_constructors`]
//! first thing.
//!
//! The compiler leaves one function pointer per translation unit in
//! `.init_array`; `board_vm_init_array.x` gathers them in flash between two
//! symbols:
//!
//! ```text
//! __board_vm_ctors_start -> [ ctor | ctor | ... ] <- __board_vm_ctors_end
//! ```
//!
//! [`crate::image_layout`] checks in the linked image that the table is in
//! flash and that the walker is called.
//!
//! The order against the boot clock check (#24266): constructors first. The
//! ones linked (`Wire`, `Wire1`, `SPI`) only store pins and settings; they
//! read no clock and touch no register, so a wrong clock cannot affect them.

/// One entry of the table.
pub type Constructor = unsafe extern "C" fn();

/// Call every entry from `start` up to `end`, in order.
///
/// # Safety
///
/// `start..end` must be a readable table of valid constructors, and each must
/// be safe to call now.
pub unsafe fn run_table(start: *const Constructor, end: *const Constructor) {
    // By address: the two symbols are separate objects to the compiler.
    let mut at = start as usize;
    while at < end as usize {
        unsafe { (*(at as *const Constructor))() };
        at += core::mem::size_of::<Constructor>();
    }
}

/// Run the image's constructors. Never inlined and never renamed, so the
/// image check can find its call.
///
/// # Safety
///
/// Call once, first thing in `main`, before any C++ global is used.
#[cfg(target_arch = "arm")]
#[no_mangle]
#[inline(never)]
pub unsafe extern "C" fn board_vm_run_constructors() {
    extern "C" {
        static __board_vm_ctors_start: Constructor;
        static __board_vm_ctors_end: Constructor;
    }
    unsafe {
        run_table(
            core::ptr::addr_of!(__board_vm_ctors_start),
            core::ptr::addr_of!(__board_vm_ctors_end),
        )
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::sync::Mutex;

    static CALLS: Mutex<std::vec::Vec<u8>> = Mutex::new(std::vec::Vec::new());

    unsafe extern "C" fn first() {
        CALLS.lock().unwrap().push(1);
    }
    unsafe extern "C" fn second() {
        CALLS.lock().unwrap().push(2);
    }

    #[test]
    fn every_entry_runs_once_in_order_and_nothing_past_the_end() {
        let table: [Constructor; 4] = [first, second, first, second];
        let range = table.as_ptr_range();
        unsafe { run_table(range.start, range.start) };
        assert!(CALLS.lock().unwrap().is_empty(), "an empty table");
        unsafe { run_table(range.start, range.start.add(3)) };
        assert_eq!(*CALLS.lock().unwrap(), [1, 2, 1]);
    }
}
