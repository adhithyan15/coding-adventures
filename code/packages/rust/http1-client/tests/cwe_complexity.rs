//! CWE-407: work must not grow faster than the input. Its own binary, with one
//! test, because it installs a counting allocator.
//!
//! What is counted is every byte allocated during a call, which catches work
//! that copies what it has already done (joining folds, rebuilding values). A
//! quadratic scan that allocates nothing is not counted; it is met only by the
//! last part, where a head of the largest size allowed arrives a byte a read
//! and a quadratic scan would not finish.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used
)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use http1_client::{HttpClient, MAX_HEAD_LIMIT};
use support::Fake;

struct Counting;

static TOTAL: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded unchanged to the system allocator; the
// counter does not touch the memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TOTAL.fetch_add(layout.size(), SeqCst);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocated(work: impl FnOnce()) -> usize {
    let before = TOTAL.load(SeqCst);
    work();
    TOTAL.load(SeqCst) - before
}

/// A head of `count` copies of `line` under a `first` line.
fn head(first: &str, line: &str, count: usize) -> Vec<u8> {
    format!("HTTP/1.0 200 OK\r\n{first}{}\r\nok", line.repeat(count)).into_bytes()
}

fn get_cost(bytes: &[u8], segment: usize) -> usize {
    let client = HttpClient {
        max_head_bytes: MAX_HEAD_LIMIT,
        ..HttpClient::new()
    };
    let fake = Fake::serving(&[bytes]);
    fake.0.borrow_mut().segment = segment;
    allocated(|| {
        assert_eq!(fake.get(&client).unwrap().head.status, 200);
    })
}

#[test]
fn cwe_407_twice_the_head_costs_about_twice() {
    // The shapes where a later line could make earlier ones be done again.
    let shapes = [
        ("X: a\r\n", " b\r\n"),
        ("X: a\r\n", "X: a\r\n"),
        ("", "Location: /a\r\n"),
        ("", "Content-Length: 2\r\n"),
        ("", "junk\rjunk\r\n"),
    ];
    for (first, line) in shapes {
        for segment in [1, 0] {
            let small = get_cost(&head(first, line, 2_000), segment);
            let large = get_cost(&head(first, line, 4_000), segment);
            assert!(2 * large <= 5 * small, "{line:?} {segment}: {small} {large}");
        }
    }
    // Control: unfolding by rebuilding the value at each fold costs four times
    // as much for twice the folds, and this count shows it.
    let naive = |folds: usize| {
        allocated(|| {
            let mut value = String::from("a");
            for _ in 0..folds {
                value = format!("{value} b");
            }
            assert_eq!(value.len(), 1 + 2 * folds);
        })
    };
    let (small, large) = (naive(2_000), naive(4_000));
    assert!(2 * large > 5 * small, "{small} {large}");

    // The largest head there can be, a byte a read.
    let value = "a".repeat(MAX_HEAD_LIMIT - 64);
    let widest = head(&format!("X: {value}\r\n"), "", 0);
    get_cost(&widest, 1);
}
