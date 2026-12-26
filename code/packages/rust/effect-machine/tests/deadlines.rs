//! Every effect has a deadline, on the injected clock. Too late to start: it
//! is not performed. Late coming back, or never coming back: it is in doubt.
//! Either way the machine is told, and the driver never tries again.

#[path = "../src/test_support.rs"]
mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use effect_machine::{run_blocking, End, Outbox};
use support::{Host, In, Job, Jobs, Note};

fn jobs_within(micros: u64) -> Jobs {
    Jobs {
        within: Some(Duration::from_micros(micros)),
        ..Jobs::default()
    }
}

/// Recovery: the fault is gone and a new request, a person's decision, works.
fn recovers(machine: &mut Jobs, host: &mut Host, out: &mut Outbox<Job, Note>) {
    host.takes = Duration::ZERO;
    host.stalled = false;
    host.panic_at = None;
    machine.within = None;
    let before = host.performed.len();
    assert_eq!(
        run_blocking(machine, host, out, &mut Some(In::Start(1)), 10),
        End::Idle
    );
    assert_eq!(host.performed.len(), before + 1);
    assert_eq!(host.notes.last(), Some(&Note::Done(0)));
}

#[test]
fn a_clock_that_jumps_forward_leaves_nothing_pending_and_sends_nothing_late() {
    let (mut machine, mut host, mut out) = (jobs_within(1_000), Host::default(), Outbox::new());
    // Inject: the first job takes an hour.
    host.takes = Duration::from_secs(3_600);
    let end = run_blocking(
        &mut machine,
        &mut host,
        &mut out,
        &mut Some(In::Start(3)),
        100,
    );
    // Handle.
    assert_eq!(end, End::Idle);
    assert_eq!(host.performed.len(), 1, "the queued jobs were too late");
    assert_eq!(
        host.notes,
        [Note::NeedsPerson(0), Note::NotDone(1), Note::NotDone(2)]
    );
    assert!(machine.outstanding.is_empty());
    recovers(&mut machine, &mut host, &mut out);
}

#[test]
fn a_clock_that_stalls_times_nothing_out_and_hides_nothing() {
    let (mut machine, mut host, mut out) = (jobs_within(5), Host::default(), Outbox::new());
    host.stalled = true;
    // The budget, not the clock, ends the run; what did not go is still queued.
    let end = run_blocking(
        &mut machine,
        &mut host,
        &mut out,
        &mut Some(In::Start(3)),
        2,
    );
    assert_eq!(end, End::OutOfSteps);
    assert_eq!(host.notes, [Note::Done(0)]);
    // The clock comes back far ahead: the queued jobs are reported, not sent.
    host.stalled = false;
    host.clock.advance(Duration::from_secs(1));
    let end = run_blocking(&mut machine, &mut host, &mut out, &mut Some(In::Timer), 100);
    assert_eq!(end, End::Idle);
    assert_eq!(host.performed.len(), 1);
    assert_eq!(
        host.notes[1..],
        [Note::NotDone(1), Note::NotDone(2)],
        "each one reported"
    );
    recovers(&mut machine, &mut host, &mut out);
}

#[test]
fn a_deadline_exactly_at_now_is_passed() {
    // A zero wait is expired at once: nothing is sent.
    let (mut machine, mut host, mut out) = (jobs_within(0), Host::default(), Outbox::new());
    let end = run_blocking(
        &mut machine,
        &mut host,
        &mut out,
        &mut Some(In::Start(1)),
        10,
    );
    assert_eq!(end, End::Idle);
    assert!(host.performed.is_empty());
    assert_eq!(host.notes, [Note::NotDone(0)]);
    recovers(&mut machine, &mut host, &mut out);
}

#[test]
fn a_deadline_is_never_early_and_the_last_tick_counts() {
    // `Wait::after(1 us)` at tick 0 is tick 2.
    for (takes, expected) in [(1, Note::Done(0)), (2, Note::NeedsPerson(0))] {
        let (mut machine, mut host, mut out) = (jobs_within(1), Host::default(), Outbox::new());
        host.takes = Duration::from_micros(takes);
        run_blocking(
            &mut machine,
            &mut host,
            &mut out,
            &mut Some(In::Start(1)),
            10,
        );
        assert_eq!(host.notes, [expected], "returned after {takes} us");
        recovers(&mut machine, &mut host, &mut out);
    }
}

#[test]
fn a_host_that_dies_past_the_budget_still_reports_the_doubt() {
    let (mut machine, mut host, mut out) = (jobs_within(1_000), Host::default(), Outbox::new());
    host.panic_at = Some(0);
    let died = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(
            &mut machine,
            &mut host,
            &mut out,
            &mut Some(In::Start(1)),
            10,
        )
    }));
    assert!(died.is_err());
    // One step is not enough to hand the report over: not `Idle`.
    host.panic_at = None;
    let end = run_blocking(&mut machine, &mut host, &mut out, &mut Some(In::Timer), 1);
    assert_eq!(end, End::OutOfSteps);
    let end = run_blocking(&mut machine, &mut host, &mut out, &mut Some(In::Timer), 10);
    assert_eq!(end, End::Idle);
    assert_eq!(host.notes, [Note::NeedsPerson(0)]);
    assert_eq!(host.performed.len(), 1);
    recovers(&mut machine, &mut host, &mut out);
}
