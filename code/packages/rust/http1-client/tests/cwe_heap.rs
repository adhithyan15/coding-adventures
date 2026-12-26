//! A declared length buys no memory. Its own binary, with one test, because it
//! installs a counting allocator.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use http1_client::HttpClient;
use support::Fake;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded unchanged to the system allocator; the
// counters do not touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
        PEAK.fetch_max(live, SeqCst);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn cwe_789_a_declared_length_allocates_nothing() {
    let fake = Fake::serving(&[b"HTTP/1.0 200 OK\r\nContent-Length: 60000000\r\n\r\nabc"]);
    let client = HttpClient::new();
    let before = LIVE.load(SeqCst);
    PEAK.store(before, SeqCst);
    let got = fake.get(&client);
    let peak = PEAK.load(SeqCst) - before;
    assert!(got.is_err());
    assert!(peak < 64 * 1024, "{peak}");
}
