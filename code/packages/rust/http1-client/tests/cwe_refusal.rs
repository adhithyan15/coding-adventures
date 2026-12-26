//! An allocator that refuses large requests, as a machine out of memory does.
//! The client must answer with a typed error; an infallible allocation on the
//! way would abort this binary. One test, its own binary (BR10 §4.3).

// Test code may panic; the library may not (BR10 §3.9).
#![allow(clippy::unwrap_used)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use http1_client::{HttpClient, HttpClientError};
use support::{response, Fake, OK};

struct Refusing;

/// Requests above this many bytes return null.
static CEILING: AtomicUsize = AtomicUsize::new(usize::MAX);

// SAFETY: a request is either refused with null, which the contract allows,
// or forwarded unchanged to the system allocator.
unsafe impl GlobalAlloc for Refusing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > CEILING.load(SeqCst) {
            return std::ptr::null_mut();
        }
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Refusing = Refusing;

#[test]
fn cwe_789_a_refused_body_buffer_is_a_typed_error() {
    let body = vec![b'a'; 1_000_000];
    let bytes = response("", &body);
    let fake = Fake::serving(&[&bytes, OK]);
    let client = HttpClient::new();
    CEILING.store(300_000, SeqCst);
    let got = fake.get(&client).map(|response| response.body.len());
    // The same client is as usable afterwards, ceiling and all.
    let next = fake.get(&client).map(|response| response.body.len());
    CEILING.store(usize::MAX, SeqCst);
    assert!(
        matches!(got, Err(HttpClientError::OutOfMemory { bytes }) if bytes > 100_000),
        "{got:?}"
    );
    assert_eq!(next.unwrap(), 2);
}
