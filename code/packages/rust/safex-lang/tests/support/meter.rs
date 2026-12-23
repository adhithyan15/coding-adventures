//! A meter of work that does not depend on the clock: every byte the running
//! thread asks the allocator for. A wall-clock limit fails on a loaded machine
//! and says nothing about the compiler; this count is the same however fast
//! the machine is. It sees work that allocates, and only that.
//!
//! The counter is per thread, so tests running beside each other do not count
//! one another. A test binary takes it with
//! `#[path = "support/meter.rs"] mod meter;`, which installs the allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

struct Meter;

// SAFETY: every call is passed to the system allocator unchanged; the counter
// is a plain thread-local integer and allocates nothing.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|asked| asked.set(asked.get() + layout.size() as u64));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        System.dealloc(pointer, layout);
    }
}

#[global_allocator]
static METER: Meter = Meter;

/// The bytes `work` asked for on this thread, freed or not.
pub fn asked(work: impl FnOnce()) -> u64 {
    let before = ASKED.with(Cell::get);
    work();
    ASKED.with(Cell::get) - before
}
