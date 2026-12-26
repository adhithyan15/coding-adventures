//! A declared length buys no memory. Its own binary, with one test, because it
//! installs a counting allocator.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use http1_client::{HttpClient, HttpClientError, DEFAULT_MAX_BODY_BYTES};
use support::Fake;
use tcp_client::TcpError;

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

/// What one `get` allocates at its peak, and what it returns.
fn measured(client: &HttpClient, response: &[u8]) -> (usize, Result<Vec<u8>, HttpClientError>) {
    let fake = Fake::serving(&[response]);
    let before = LIVE.load(SeqCst);
    PEAK.store(before, SeqCst);
    let got = fake.get(client).map(|response| response.body);
    (PEAK.load(SeqCst) - before, got)
}

#[test]
fn cwe_789_a_declared_length_allocates_nothing() {
    let small = 64 * 1024;
    // Over the default body limit: refused on the declaration alone.
    let huge = b"HTTP/1.0 200 OK\r\nContent-Length: 100000000\r\n\r\nabc";
    let (peak, got) = measured(&HttpClient::new(), huge);
    assert!(matches!(
        got,
        Err(HttpClientError::ResponseBodyTooLarge {
            limit: DEFAULT_MAX_BODY_BYTES
        })
    ));
    assert!(peak < small, "{peak}");
    // With the limit raised past it, it is read, and still buys no memory.
    let roomy = HttpClient {
        max_body_bytes: 200_000_000,
        ..HttpClient::new()
    };
    let (peak, got) = measured(&roomy, huge);
    assert!(matches!(
        got,
        Err(HttpClientError::Tcp(TcpError::UnexpectedEof {
            expected: 100_000_000,
            received: 3
        }))
    ));
    assert!(peak < small, "{peak}");

    // Control: one input, refused under a limit and accepted over it.
    let mut body = b"HTTP/1.0 200 OK\r\nContent-Length: 200000\r\n\r\n".to_vec();
    body.resize(body.len() + 200_000, b'a');
    let tight = HttpClient {
        max_body_bytes: 199_999,
        ..HttpClient::new()
    };
    let (peak, got) = measured(&tight, &body);
    assert!(matches!(
        got,
        Err(HttpClientError::ResponseBodyTooLarge { limit: 199_999 })
    ));
    assert!(peak < small, "{peak}");
    let (peak, got) = measured(&HttpClient::new(), &body);
    assert_eq!(got.unwrap().len(), 200_000);
    assert!(peak >= 200_000, "the counter sees a body: {peak}");
}
