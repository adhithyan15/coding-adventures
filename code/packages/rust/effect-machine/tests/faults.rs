//! The fault matrix: each row injects one fault, checks it is handled, and
//! recovers. The one rule behind every row: a job that may have happened is
//! never sent again by the driver; only a person can decide that.

mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};

use effect_machine::{run_blocking, End, Outbox};
use mono_clock::Ticks;
use support::{Host, In, Job, Jobs, Note};

/// Recovery: the fault is gone, and the same machine and outbox carry on.
fn carry_on(machine: &mut Jobs, host: &mut Host, out: &mut Outbox<Job, Note>) -> End {
    host.unknown_at.clear();
    host.panic_at = None;
    host.stalled = false;
    host.gives_up = 0;
    run_blocking(machine, host, out, In::Timer, 100)
}

fn assert_each_job_left_once(host: &Host, jobs: u32) {
    for job in 0..jobs {
        assert_eq!(host.copies_of(job), 1, "job {job}");
    }
}

#[test]
fn an_unknown_outcome_goes_to_a_person_and_is_never_retried() {
    for doubtful in 0..3 {
        let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
        host.unknown_at = vec![doubtful];
        let end = run_blocking(&mut machine, &mut host, &mut out, In::Start(3), 100);
        assert_eq!(end, End::Idle);
        assert!(host.notes.contains(&Note::NeedsPerson(doubtful as u32)));
        assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
        assert_each_job_left_once(&host, 3);
    }
}

#[test]
fn a_host_that_dies_mid_effect_does_not_get_the_effect_again() {
    for doubtful in 0..3 {
        let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
        host.panic_at = Some(doubtful);
        let died = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(&mut machine, &mut host, &mut out, In::Start(3), 100)
        }));
        assert!(died.is_err());
        assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
        // The later jobs went; the doubtful one did not go twice, and a
        // person is told about it rather than it staying pending.
        assert_each_job_left_once(&host, 3);
        assert!(host.notes.contains(&Note::NeedsPerson(doubtful as u32)));
        assert!(machine.outstanding.is_empty());
    }
}

#[test]
fn running_out_of_steps_leaves_the_rest_to_be_done_once() {
    for budget in 0..6 {
        let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
        let end = run_blocking(&mut machine, &mut host, &mut out, In::Start(3), budget);
        if budget < 4 {
            assert_eq!(end, End::OutOfSteps, "budget {budget}");
        }
        if budget == 0 {
            // Nothing was handled, so there is nothing to carry on with.
            assert!(host.performed.is_empty());
            run_blocking(&mut machine, &mut host, &mut out, In::Start(3), 100);
        } else {
            assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
        }
        assert_each_job_left_once(&host, 3);
    }
}

#[test]
fn a_stalled_clock_with_a_deadline_is_bounded_and_the_deadline_survives() {
    let mut machine = Jobs {
        deadline: Some(Ticks(1_000)),
        ..Jobs::default()
    };
    let (mut host, mut out) = (Host::default(), Outbox::new());
    host.stalled = true;
    let end = run_blocking(&mut machine, &mut host, &mut out, In::Start(2), 20);
    assert_eq!(end, End::OutOfSteps);
    assert_eq!(out.wake(), Some(Ticks(1_000)), "still owed");
    assert_eq!(machine.deadline_seen, None, "never early");
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
    assert!(machine.deadline_seen >= Some(Ticks(1_000)));
    assert_each_job_left_once(&host, 2);
}

#[test]
fn the_latest_instant_on_a_stalled_clock_stays_bounded() {
    let mut machine = Jobs {
        deadline: Some(Ticks(u64::MAX)),
        ..Jobs::default()
    };
    let (mut host, mut out) = (Host::default(), Outbox::new());
    host.stalled = true;
    let end = run_blocking(&mut machine, &mut host, &mut out, In::Start(0), 50);
    assert_eq!((end, machine.handled), (End::OutOfSteps, 50));
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
}
