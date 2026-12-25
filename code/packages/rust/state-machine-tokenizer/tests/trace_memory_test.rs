//! CWE-770: lexing hostile input must not retain memory per code point (#23015).
//!
//! A trace entry is a few hundred bytes and there is one per input code point,
//! so an always-on trace turns 1 MB of markup into hundreds of MB of heap.
//! These tests measure that directly instead of trusting `trace().len()`,
//! because the wrapped state-machine engine keeps a trace of its own that the
//! tokenizer's accessor never shows.
//!
//! The measurement is a counting allocator installed in this test binary only.
//! It tallies the bytes each thread currently holds, so the libtest harness and
//! tests running in parallel cannot disturb one another's numbers.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashSet;

use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};
use state_machine_tokenizer::Tokenizer;

thread_local! {
    // `const` initialised and without a destructor, so reading it from inside
    // the allocator never allocates.
    static LIVE_BYTES: Cell<isize> = const { Cell::new(0) };
}

struct CountingAllocator;

fn tally(delta: isize) {
    LIVE_BYTES.with(|live| live.set(live.get() + delta));
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        tally(layout.size() as isize);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        tally(-(layout.size() as isize));
        System.dealloc(pointer, layout)
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        tally(new_size as isize - layout.size() as isize);
        System.realloc(pointer, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Bytes this thread holds now that it did not hold before `work` ran.
fn retained_by(work: impl FnOnce()) -> isize {
    let before = LIVE_BYTES.with(Cell::get);
    work();
    LIVE_BYTES.with(Cell::get) - before
}

/// A one-state lexer: every code point is appended to the text buffer.
fn text_machine() -> EffectfulStateMachine {
    let data = HashSet::from(["data".to_string()]);
    EffectfulStateMachine::new(
        data,
        HashSet::new(),
        vec![
            EffectfulTransition::new("data", EffectfulMatcher::Any, "data")
                .with_effects(&["append_text(current)"]),
        ],
        "data".to_string(),
        HashSet::new(),
    )
    .unwrap()
}

const INPUT_BYTES: usize = 1 << 20;

#[test]
fn default_tokenizer_retains_only_its_text_for_a_large_input() {
    let input = "a".repeat(INPUT_BYTES);
    let mut tokenizer = Tokenizer::new(text_machine());

    let retained = retained_by(|| tokenizer.push(&input).unwrap());

    assert!(tokenizer.trace().is_empty(), "tracing must be opt-in");
    // The text buffer is the only thing that may grow: at most twice the input.
    assert!(
        retained <= 2 * INPUT_BYTES as isize + 4096,
        "retained {retained} bytes for {INPUT_BYTES} bytes of input"
    );
}

/// Feed `input` and return the inputs recorded in the trace.
fn traced_inputs(mut tokenizer: Tokenizer, input: &str) -> (Tokenizer, String) {
    tokenizer.push(input).unwrap();
    let seen = tokenizer.trace().iter().filter_map(|e| e.input).collect();
    (tokenizer, seen)
}

#[test]
fn opting_in_records_every_transition_while_under_the_cap() {
    let tokenizer = Tokenizer::new(text_machine()).with_tracing();
    let (tokenizer, seen) = traced_inputs(tokenizer, "abc");

    assert_eq!(seen, "abc");
    assert_eq!(tokenizer.discarded_trace_entries(), 0);
}

#[test]
fn a_full_trace_keeps_the_most_recent_entries_and_counts_the_rest() {
    // Walk across several drains so both sides of the 2N boundary are seen.
    let alphabet = "abcdefghij";
    for length in 0..=alphabet.len() {
        let tokenizer = Tokenizer::new(text_machine()).with_trace_capacity(3);
        let (tokenizer, seen) = traced_inputs(tokenizer, &alphabet[..length]);

        assert_eq!(seen, &alphabet[length.saturating_sub(3)..length]);
        assert_eq!(
            tokenizer.discarded_trace_entries(),
            length.saturating_sub(3)
        );
    }
}

#[test]
fn a_zero_capacity_is_treated_as_one() {
    let tokenizer = Tokenizer::new(text_machine()).with_trace_capacity(0);
    let (_, seen) = traced_inputs(tokenizer, "ab");

    assert_eq!(seen, "b");
}

#[test]
fn reset_empties_the_trace_and_keeps_tracing_on() {
    let tokenizer = Tokenizer::new(text_machine()).with_trace_capacity(2);
    let (mut tokenizer, _) = traced_inputs(tokenizer, "abcdef");

    tokenizer.reset();
    assert!(tokenizer.trace().is_empty());
    assert_eq!(tokenizer.discarded_trace_entries(), 0);

    let (_, seen) = traced_inputs(tokenizer, "z");
    assert_eq!(seen, "z");
}

#[test]
fn an_enabled_trace_stays_bounded_on_a_large_input() {
    let input = "a".repeat(INPUT_BYTES);
    let mut tokenizer = Tokenizer::new(text_machine()).with_trace_capacity(1024);

    let retained = retained_by(|| tokenizer.push(&input).unwrap());

    assert_eq!(tokenizer.trace().len(), 1024);
    assert_eq!(tokenizer.discarded_trace_entries(), INPUT_BYTES - 1024);
    // 2N entries of a few hundred bytes each, on top of the text buffer.
    assert!(
        retained <= 2 * INPUT_BYTES as isize + 1024 * 1024,
        "retained {retained} bytes"
    );
}
