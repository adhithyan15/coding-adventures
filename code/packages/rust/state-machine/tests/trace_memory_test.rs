//! CWE-770 (#23015): a machine built `without_trace()` records nothing.
//!
//! The engine has no allocator or meter to inject, so this test binary selects
//! its own global allocator, at compile time, and counts per thread (the test
//! harness's other threads do not disturb the tally). It needs `unsafe`, so it
//! lives in a file of its own.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashSet;

use state_machine::{
    EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulStep, EffectfulTransition,
};

struct Counting;

thread_local! {
    // `const` initialisers, so reading them inside `alloc` never allocates.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static LIVE_BYTES: Cell<isize> = const { Cell::new(0) };
}

fn tally(allocations: usize, bytes: isize) {
    // `try_with`: a thread being torn down may still free memory.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + allocations));
    let _ = LIVE_BYTES.try_with(|live| live.set(live.get() + bytes));
}

// SAFETY: every request is passed to `System` unchanged; the counters only
// observe the sizes. `realloc` keeps its default, which calls these two.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        tally(1, layout.size() as isize);
        // SAFETY: the caller's contract for `alloc` is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        tally(0, -(layout.size() as isize));
        // SAFETY: `pointer` came from `System.alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const STEPS: usize = 1_000;

fn machine() -> EffectfulStateMachine {
    EffectfulStateMachine::new(
        HashSet::from(["s".to_string()]),
        HashSet::new(),
        vec![EffectfulTransition::new("s", EffectfulMatcher::Any, "s").with_effects(&["e"])],
        "s".to_string(),
        HashSet::new(),
    )
    .expect("the machine is valid")
}

/// Allocations made, and bytes still held, by `STEPS` steps whose returned
/// values are dropped at once.
fn cost_of_stepping(machine: &mut EffectfulStateMachine) -> (usize, isize) {
    let allocations = ALLOCATIONS.with(Cell::get);
    let live = LIVE_BYTES.with(Cell::get);
    for _ in 0..STEPS {
        machine
            .process(EffectfulInput::event("a"))
            .expect("every input matches");
    }
    (
        ALLOCATIONS.with(Cell::get) - allocations,
        LIVE_BYTES.with(Cell::get) - live,
    )
}

/// What one copy of a step costs, measured rather than assumed.
fn allocations_per_copy(step: &EffectfulStep) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    let copy = step.clone();
    let cost = ALLOCATIONS.with(Cell::get) - before;
    drop(copy);
    cost
}

#[test]
fn a_disabled_trace_allocates_and_retains_nothing() {
    let step = machine()
        .process(EffectfulInput::event("a"))
        .expect("every input matches");
    let per_copy = allocations_per_copy(&step);

    let (quiet_allocations, quiet_bytes) = cost_of_stepping(&mut machine().without_trace());
    let mut recording = machine();
    let (recorded_allocations, recorded_bytes) = cost_of_stepping(&mut recording);

    // Nothing is retained when off...
    assert_eq!(quiet_bytes, 0);
    // ...and no copy of any step is even made: recording pays at least one
    // copy per step on top of exactly what the quiet machine pays.
    assert!(per_copy > 0);
    assert!(recorded_allocations >= quiet_allocations + STEPS * per_copy);
    // Every step costs the same, so nothing amortised is hiding in the total.
    assert_eq!(quiet_allocations % STEPS, 0);
    // Control: the measurement does see a trace.
    assert_eq!(recording.trace().len(), STEPS);
    assert!(recorded_bytes > (STEPS * std::mem::size_of::<EffectfulStep>()) as isize);
}

#[test]
fn switching_the_trace_off_frees_what_was_recorded() {
    let start = LIVE_BYTES.with(Cell::get);
    let untouched = machine().without_trace();
    let baseline = LIVE_BYTES.with(Cell::get) - start;

    let start = LIVE_BYTES.with(Cell::get);
    let mut used = machine();
    cost_of_stepping(&mut used);
    let used = used.without_trace();
    assert_eq!(LIVE_BYTES.with(Cell::get) - start, baseline);

    drop((untouched, used));
}
