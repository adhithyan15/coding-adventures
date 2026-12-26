//! CWE-789: a chunk past the input limit is refused before anything is
//! allocated for it.
//!
//! A counting allocator needs `unsafe` and applies to the whole test binary,
//! so this file holds one test and nothing else (BR10 §4.3).

// Test code may relax the library's no-panic and numeric sets (BR10 §3.9).
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::string_slice,
    clippy::unwrap_used
)]
#![allow(unsafe_code)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use state_machine_tokenizer::{Tokenizer, TokenizerError, TokenizerLimits};
use support::markup_machine;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every request is passed to `System` unchanged; the counters only
// observe the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
        PEAK.fetch_max(live, Ordering::SeqCst);
        // SAFETY: the caller's contract for `alloc` is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        // SAFETY: `pointer` came from `System.alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn cwe_789_input_past_the_limit_is_refused_before_allocating() {
    const LIMIT: usize = 100_000;
    let over = "<a>".repeat(LIMIT / 3 + 1);
    assert!(over.len() > LIMIT);
    let used = |max_input_bytes: usize| {
        let mut tokenizer = Tokenizer::new(markup_machine()).with_limits(TokenizerLimits {
            max_input_bytes,
            ..TokenizerLimits::default()
        });
        let before = LIVE.load(Ordering::SeqCst);
        PEAK.store(before, Ordering::SeqCst);
        let outcome = tokenizer.push(&over);
        (outcome, PEAK.load(Ordering::SeqCst) - before)
    };
    assert_eq!(
        used(LIMIT),
        (
            Err(TokenizerError::LimitExceeded {
                max_input_bytes: LIMIT
            }),
            0
        )
    );

    // Control: with the limit at the input's size it is lexed, and allocates.
    let (outcome, peak) = used(over.len());
    assert_eq!(outcome, Ok(()));
    assert!(peak > LIMIT, "{peak}");
}
