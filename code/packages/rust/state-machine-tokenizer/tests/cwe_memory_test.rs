//! CWE-400: heap use stays in proportion to the input.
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

use state_machine_tokenizer::Tokenizer;
use support::{hostile_inputs, markup_machine};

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

/// Peak heap bytes while lexing, per input byte, with every token still queued.
const BYTES_PER_INPUT_BYTE: usize = 256;
/// Fixed cost: the compiled machine and small buffers.
const FIXED: usize = 128 * 1024;

/// The attack goes through a tokenizer as it comes (`trace: None`), so the
/// default itself is under test.
fn peak_while_lexing(input: &str, trace: Option<usize>) -> usize {
    let mut tokenizer = Tokenizer::new(markup_machine());
    if let Some(limit) = trace {
        tokenizer.set_trace_limit(limit);
    }
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    tokenizer.push(input).expect("input is accepted");
    tokenizer.finish().expect("end of input is accepted");
    PEAK.load(Ordering::SeqCst) - before
}

#[test]
fn cwe_400_heap_is_bounded_per_input_byte() {
    for size in [50_000, 200_000] {
        for (name, input) in hostile_inputs(size) {
            let peak = peak_while_lexing(&input, None);
            let bound = FIXED + BYTES_PER_INPUT_BYTE * input.len();
            assert!(
                peak <= bound,
                "{name}: {peak} bytes for {} input bytes",
                input.len()
            );
        }
    }

    // Control: an unlimited trace, which every tokenizer used to keep, breaks
    // the bound on plain text.
    let text = "lorem ipsum ".repeat(4_000);
    assert!(peak_while_lexing(&text, Some(usize::MAX)) > FIXED + BYTES_PER_INPUT_BYTE * text.len());
}
