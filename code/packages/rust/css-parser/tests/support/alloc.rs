//! A counting allocator for test binaries: it forwards to the system
//! allocator, counts requests, records the high-water mark and can refuse
//! one large request. A binary that uses it holds a single test.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static REQUESTS: AtomicUsize = AtomicUsize::new(0);
static REFUSE_FROM: AtomicUsize = AtomicUsize::new(usize::MAX);

fn record(size: usize) {
    REQUESTS.fetch_add(1, Ordering::SeqCst);
    let live = LIVE.fetch_add(size, Ordering::SeqCst) + size;
    PEAK.fetch_max(live, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() >= REFUSE_FROM.load(Ordering::SeqCst) {
            return std::ptr::null_mut();
        }
        record(layout.size());
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        System.dealloc(pointer, layout)
    }
}

/// The bytes allocated above the starting level while `work` ran, and the
/// number of allocation requests it made.
#[allow(dead_code)]
pub fn measure<T>(work: impl FnOnce() -> T) -> (T, usize, usize) {
    let start = LIVE.load(Ordering::SeqCst);
    PEAK.store(start, Ordering::SeqCst);
    let requests = REQUESTS.load(Ordering::SeqCst);
    let result = work();
    (
        result,
        PEAK.load(Ordering::SeqCst).saturating_sub(start),
        REQUESTS.load(Ordering::SeqCst) - requests,
    )
}

/// Run `work` while every request of `size` bytes or more fails.
#[allow(dead_code)]
pub fn refusing<T>(size: usize, work: impl FnOnce() -> T) -> T {
    REFUSE_FROM.store(size, Ordering::SeqCst);
    let result = work();
    REFUSE_FROM.store(usize::MAX, Ordering::SeqCst);
    result
}
