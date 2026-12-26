//! CWE-407: work must not grow faster than the input. Its own binary, with one
//! test, because it installs a counting allocator.
//!
//! Two counts, neither of them time:
//!
//! * the bytes the head reader looks at, from the injected `WorkMeter`, which
//!   catches a rescan that allocates nothing;
//! * every byte allocated during a call, which catches work that copies what
//!   it has already done (joining folds, rebuilding values), the passes the
//!   meter does not report included.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::integer_division_remainder_used
)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use http1_client::{HttpClient, WorkMeter, MAX_HEAD_LIMIT};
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

/// Adds up the reader's work and stops the test as soon as it passes `bound`,
/// so that a quadratic reader fails in moments instead of running for hours.
struct Meter {
    scanned: Cell<usize>,
    bound: usize,
}

impl WorkMeter for Meter {
    fn scanned(&self, bytes: usize) {
        self.scanned.set(self.scanned.get() + bytes);
        assert!(
            self.scanned.get() <= self.bound,
            "more than {} bytes scanned",
            self.bound
        );
    }
}

/// A meter allowing each byte of a response to be looked at twice: once by
/// the search for a line end and once by the look at its line.
fn meter(bytes: &[u8]) -> Meter {
    Meter {
        scanned: Cell::new(0),
        bound: 2 * bytes.len(),
    }
}

/// The bytes allocated by one call, whose work is held to the meter's bound.
fn get_cost(bytes: &[u8], segment: usize) -> usize {
    let client = HttpClient {
        max_head_bytes: MAX_HEAD_LIMIT,
        ..HttpClient::new()
    };
    let fake = Fake::serving(&[bytes]);
    fake.0.borrow_mut().segment = segment;
    let meter = meter(bytes);
    let cost = allocated(|| {
        let got = client.get_metered_with(&fake, &fake, &meter, support::URL);
        assert_eq!(got.unwrap().head.status, 200);
    });
    // The meter was fed: at least the whole head went through the search.
    assert!(meter.scanned.get() >= bytes.len() - 2);
    cost
}

/// Bytes a call may allocate for the largest head, arriving a byte a read.
const ONE_BYTE_BOUND: usize = 64 * MAX_HEAD_LIMIT;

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

    // Control: a reader that searches from the start after every read, as one
    // with no `scanned` mark would, spends the same meter's bound.
    let response = head("", "X: a\r\n", 50);
    let spent = std::panic::catch_unwind(|| {
        let meter = meter(&response);
        for arrived in 1..=response.len() {
            let buffered = &response[..arrived];
            meter.scanned(buffered.len());
            if buffered.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
    });
    assert!(spent.is_err());

    // The largest head there can be, a byte a read, in one line and in many:
    // the meter holds the scanning linear, and this holds the memory.
    let value = "a".repeat(MAX_HEAD_LIMIT - 64);
    for widest in [
        head(&format!("X: {value}\r\n"), "", 0),
        head("", "X: a\r\n", (MAX_HEAD_LIMIT - 64) / 6),
    ] {
        let cost = get_cost(&widest, 1);
        assert!(cost <= ONE_BYTE_BOUND, "{cost}");
    }
}
