//! The fault matrix: each row injects one fault, checks it is handled, and
//! recovers. The one rule behind every row: a job that may have happened is
//! never sent again by the driver; only a person can decide that.

#[path = "../src/test_support.rs"]
mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use effect_machine::{run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox, Timed};
use mono_clock::Ticks;
use support::{Host, In, Job, Jobs, Note, Reply};

/// Recovery: the fault is gone, and the same machine and outbox carry on.
fn carry_on(machine: &mut Jobs, host: &mut Host, out: &mut Outbox<Job, Note>) -> End {
    host.unknown_at.clear();
    host.panic_at = None;
    host.stalled = false;
    host.gives_up = 0;
    run_blocking(machine, host, out, &mut None, 100)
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
        let end = run_blocking(
            &mut machine,
            &mut host,
            &mut out,
            &mut Some(In::Start(3)),
            100,
        );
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
            run_blocking(
                &mut machine,
                &mut host,
                &mut out,
                &mut Some(In::Start(3)),
                100,
            )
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
        let end = run_blocking(
            &mut machine,
            &mut host,
            &mut out,
            &mut Some(In::Start(3)),
            budget,
        );
        if budget < 4 {
            assert_eq!(end, End::OutOfSteps, "budget {budget}");
        }
        if budget == 0 {
            // Nothing was handled, so there is nothing to carry on with.
            assert!(host.performed.is_empty());
            run_blocking(
                &mut machine,
                &mut host,
                &mut out,
                &mut Some(In::Start(3)),
                100,
            );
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
    let end = run_blocking(
        &mut machine,
        &mut host,
        &mut out,
        &mut Some(In::Start(2)),
        20,
    );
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
    let end = run_blocking(
        &mut machine,
        &mut host,
        &mut out,
        &mut Some(In::Start(0)),
        50,
    );
    assert_eq!((end, machine.handled), (End::OutOfSteps, 50));
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
}

/// Runs until the injected panic, which the host catches.
fn dies(machine: &mut Jobs, host: &mut Host, out: &mut Outbox<Job, Note>, first: In) {
    let died = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(machine, host, out, &mut Some(first), 100)
    }));
    assert!(died.is_err(), "the fault was injected");
}

#[test]
fn a_clock_that_dies_right_after_perform_leaves_the_doubt_owed() {
    let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
    host.unknown_at = vec![0];
    host.dies_on_now = true;
    dies(&mut machine, &mut host, &mut out, In::Start(1));
    // Visibly outstanding until the next run tells the machine.
    assert_eq!(machine.outstanding, vec![0]);
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
    assert_eq!(host.notes, [Note::NeedsPerson(0)]);
    assert_each_job_left_once(&host, 1);
}

#[test]
fn an_event_sink_that_dies_does_not_lose_the_report() {
    let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
    host.unknown_at = vec![0, 1];
    host.dies_on_event = true;
    dies(&mut machine, &mut host, &mut out, In::Start(2));
    assert!(host.notes.is_empty());
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
    assert!(
        host.notes.contains(&Note::NeedsPerson(0)),
        "{:?}",
        host.notes
    );
    assert_each_job_left_once(&host, 2);
}

#[test]
fn a_machine_that_dies_on_a_result_is_told_it_is_in_doubt() {
    let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
    machine.dies_on_report = true;
    dies(&mut machine, &mut host, &mut out, In::Start(1));
    assert_eq!(machine.outstanding, vec![0]);
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
    assert_eq!(host.notes, [Note::NeedsPerson(0)]);
    assert_each_job_left_once(&host, 1);
}

#[test]
fn a_machine_that_dies_on_not_started_is_told_again() {
    let mut machine = Jobs {
        within: Some(Duration::ZERO),
        dies_on_report: true,
        ..Jobs::default()
    };
    let (mut host, mut out) = (Host::default(), Outbox::new());
    dies(&mut machine, &mut host, &mut out, In::Start(1));
    assert_eq!(machine.outstanding, vec![0]);
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
    assert_eq!(host.notes, [Note::NotDone(0)]);
    assert!(host.performed.is_empty());
}

#[test]
fn a_wait_that_dies_does_not_lose_the_wake_up() {
    // A wait for a future instant, and the timer of an instant already due.
    for at in [1_000, 0] {
        let mut machine = Jobs {
            deadline: Some(Ticks(at)),
            ..Jobs::default()
        };
        let (mut host, mut out) = (Host::default(), Outbox::new());
        host.dies_in_wait = true;
        dies(&mut machine, &mut host, &mut out, In::Start(0));
        assert_eq!(machine.deadline_seen, None);
        // The host re-enters with an input of its own that neither is a timer
        // nor arms one.
        let stray = In::Done(9, Reply::Confirmed);
        let end = run_blocking(&mut machine, &mut host, &mut out, &mut Some(stray), 100);
        assert_eq!(end, End::Idle);
        assert!(machine.deadline_seen >= Some(Ticks(at)), "at {at}");
    }
}

#[test]
fn a_timer_lost_after_the_wait_is_owed_again() {
    // The instant is ahead (the run waits for it) or already due.
    for at in [1_000, 0] {
        for dies_in_machine in [true, false] {
            let mut machine = Jobs {
                deadline: Some(Ticks(at)),
                dies_on_timer: dies_in_machine,
                ..Jobs::default()
            };
            let (mut host, mut out) = (Host::default(), Outbox::new());
            host.dies_after_wait = !dies_in_machine;
            dies(&mut machine, &mut host, &mut out, In::Start(0));
            assert_eq!(machine.deadline_seen, None);
            let stray = In::Done(9, Reply::Confirmed);
            let end = run_blocking(&mut machine, &mut host, &mut out, &mut Some(stray), 100);
            assert_eq!(end, End::Idle);
            assert!(machine.deadline_seen >= Some(Ticks(at)), "at {at}");
        }
    }
}

/// Prints pages one at a time, and asks again for one that certainly did not
/// happen. It can die right after asking, with its own state already changed.
#[derive(Default)]
struct Pager {
    pages: u32,
    next: u32,
    /// Die once, just after asking for this page.
    dies_after_asking: Option<u32>,
    needs_person: bool,
}

struct Page(u32, Ticks);
impl Timed for Page {
    fn deadline(&self) -> Ticks {
        self.1
    }
}

enum Print {
    /// The first page is asked for with no time left, to be asked for again.
    Start {
        expired: bool,
    },
    Printed,
    Other,
    Lapsed(Lapsed<Print>),
}

impl Pager {
    fn ask(&mut self, deadline: Ticks, out: &mut Outbox<Page, ()>) {
        out.effect(Page(self.next, deadline));
        if self.dies_after_asking == Some(self.next) {
            self.dies_after_asking = None;
            panic!("injected: died after asking");
        }
    }
}

impl Machine for Pager {
    type Input = Print;
    type Effect = Page;
    type Event = ();

    fn lapsed(lapsed: Lapsed<Print>) -> Print {
        Print::Lapsed(lapsed)
    }

    fn handle(&mut self, input: Print, _now: Ticks, out: &mut Outbox<Page, ()>) {
        match input {
            Print::Start { expired } => {
                let deadline = if expired { 0 } else { u64::MAX };
                self.ask(Ticks(deadline), out);
            }
            Print::Printed => {
                self.next += 1;
                if self.next < self.pages {
                    self.ask(Ticks(u64::MAX), out);
                }
            }
            // It did not happen, so asking again is safe.
            Print::Lapsed(Lapsed::NotStarted { .. }) => self.ask(Ticks(u64::MAX), out),
            Print::Lapsed(Lapsed::InDoubt { .. }) => self.needs_person = true,
            Print::Lapsed(Lapsed::Abandoned { .. } | Lapsed::Cancelled { .. }) | Print::Other => {}
            Print::Lapsed(Lapsed::CommandLost) => self.needs_person = true,
        }
    }
}

/// The ground truth of what was printed.
#[derive(Default)]
struct Tray(Vec<u32>);
impl Driver<Pager> for Tray {
    fn now(&mut self) -> Ticks {
        Ticks(1)
    }
    fn perform(&mut self, _: EffectId, Page(page, _): Page) -> Print {
        self.0.push(page);
        Print::Printed
    }
    fn wait_until(&mut self, _: Ticks) -> Print {
        Print::Other
    }
    fn event(&mut self, _: &()) {}
}

/// Runs a pager that dies once, re-enters, and returns what was printed.
fn print_through_a_death(mut pager: Pager, expired: bool) -> (Vec<u32>, bool, u64) {
    let (mut tray, mut out) = (Tray::default(), Outbox::new());
    let first = Print::Start { expired };
    let died = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(&mut pager, &mut tray, &mut out, &mut Some(first), 100)
    }));
    assert!(died.is_err(), "the fault was injected");
    let end = run_blocking(
        &mut pager,
        &mut tray,
        &mut out,
        &mut Some(Print::Other),
        100,
    );
    assert_eq!(end, End::Idle);
    (tray.0, pager.needs_person, out.torn_steps())
}

#[test]
fn asking_again_after_a_death_prints_one_copy() {
    let mut pager = Pager {
        pages: 1,
        ..Pager::default()
    };
    let (mut tray, mut out) = (Tray::default(), Outbox::new());
    // Expired, so `NotStarted` is owed: ask, die, hear it again, ask again.
    let first = Print::Start { expired: true };
    run_blocking(&mut pager, &mut tray, &mut out, &mut Some(first), 1);
    pager.dies_after_asking = Some(0);
    let died = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(
            &mut pager,
            &mut tray,
            &mut out,
            &mut Some(Print::Other),
            100,
        )
    }));
    assert!(died.is_err(), "the fault was injected");
    let end = run_blocking(
        &mut pager,
        &mut tray,
        &mut out,
        &mut Some(Print::Other),
        100,
    );
    assert_eq!(end, End::Idle);
    assert_eq!(tray.0, [0], "exactly one copy");
    assert_eq!(out.torn_steps(), 1);
}

#[test]
fn a_death_after_asking_for_the_next_page_prints_no_page_twice() {
    let pager = Pager {
        pages: 3,
        dies_after_asking: Some(1),
        ..Pager::default()
    };
    let (printed, needs_person, dropped) = print_through_a_death(pager, false);
    // Page 0 printed; its report was not handled, so it is now in doubt. The
    // half-asked page 1 was never performed.
    assert_eq!((printed, needs_person, dropped), (vec![0], true, 1));
}

#[test]
fn a_death_on_the_first_request_performs_nothing() {
    let pager = Pager {
        pages: 1,
        dies_after_asking: Some(0),
        ..Pager::default()
    };
    let (printed, _, dropped) = print_through_a_death(pager, false);
    assert_eq!((printed, dropped), (vec![], 1));
}

#[test]
fn a_sink_that_always_rejects_does_not_grow_the_queue() {
    let (mut machine, mut host, mut out) = (Jobs::default(), Host::default(), Outbox::new());
    host.rejects_events = true;
    dies(&mut machine, &mut host, &mut out, In::Start(1));
    let (stuck, handled) = (out.pending_events(), machine.handled);
    assert_eq!(stuck, 1);
    for _ in 0..50 {
        let stray = In::Done(9, Reply::Confirmed);
        dies(&mut machine, &mut host, &mut out, stray);
    }
    // Nothing new is handled while the sink is stuck, and it can be seen.
    assert_eq!((out.pending_events(), machine.handled), (stuck, handled));
    host.rejects_events = false;
    assert_eq!(carry_on(&mut machine, &mut host, &mut out), End::Idle);
    assert_eq!(out.pending_events(), 0);
    assert_eq!(host.notes, [Note::Done(0)]);
}

// --- Named scenarios ---------------------------------------------------------

/// The sink dies after `first` was handled: `first` is gone, so a caller that
/// resends only what is still there prints once.
#[test]
fn a_sink_that_dies_after_the_command_does_not_invite_a_second_print() {
    let (mut pager, mut tray, mut out) = (
        Announcer::default(),
        Printer::default(),
        Outbox::<Page, ()>::new(),
    );
    tray.sink_fails = 1;
    let mut first = Some(Print::Start { expired: false });
    let died = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20)
    }));
    assert!(died.is_err());
    assert!(first.is_none(), "handled: not to be sent again");
    assert_eq!(out.accepted(), 1);
    let end = run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20);
    assert_eq!((end, tray.printed), (End::Idle, 1));
}

#[test]
fn a_sink_that_always_fails_leaves_the_next_command_untouched() {
    let (mut pager, mut tray, mut out) = (
        Announcer::default(),
        Printer::default(),
        Outbox::<Page, ()>::new(),
    );
    tray.sink_fails = u32::MAX;
    let mut first = Some(Print::Start { expired: false });
    for _ in 0..2 {
        let died = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20)
        }));
        assert!(died.is_err());
        first.get_or_insert(Print::Start { expired: false });
    }
    let stuck = out.pending_events();
    for _ in 0..50 {
        let died = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20)
        }));
        assert!(died.is_err());
    }
    assert!(first.is_some(), "never reached");
    assert_eq!((out.pending_events(), out.accepted()), (stuck, 1));
}

/// Asks for one page and announces it; `always_dies` after asking, every time,
/// on a command and on every report.
#[derive(Default)]
struct Announcer {
    always_dies: bool,
}

impl Machine for Announcer {
    type Input = Print;
    type Effect = Page;
    type Event = ();

    fn lapsed(lapsed: Lapsed<Print>) -> Print {
        Print::Lapsed(lapsed)
    }

    fn handle(&mut self, input: Print, _now: Ticks, out: &mut Outbox<Page, ()>) {
        if matches!(input, Print::Start { .. } | Print::Lapsed(_)) {
            out.effect(Page(0, Ticks(u64::MAX)));
            out.event(());
            assert!(!self.always_dies, "injected: died after asking");
        }
    }
}

#[derive(Default)]
struct Printer {
    printed: u32,
    /// How many more deliveries fail.
    sink_fails: u32,
}

impl Driver<Announcer> for Printer {
    fn now(&mut self) -> Ticks {
        Ticks(1)
    }
    fn perform(&mut self, _: EffectId, _: Page) -> Print {
        self.printed += 1;
        Print::Other
    }
    fn wait_until(&mut self, _: Ticks) -> Print {
        Print::Other
    }
    fn event(&mut self, _: &()) {
        if self.sink_fails > 0 {
            self.sink_fails -= 1;
            panic!("injected: the sink died");
        }
    }
}

#[test]
fn a_report_that_always_tears_grows_torn_steps_and_accepts_nothing() {
    let (mut pager, mut tray, mut out) = (
        Announcer { always_dies: true },
        Printer::default(),
        Outbox::<Page, ()>::new(),
    );
    // The first command is torn, which leaves the notice of it and its effect
    // to be reported; the notice then tears every time, ahead of any new
    // command.
    for call in 1..=50u64 {
        let mut first = Some(Print::Start { expired: false });
        let died = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20)
        }));
        assert!(died.is_err(), "call {call}");
        assert_eq!(first.is_some(), call > 1, "call {call}");
        assert_eq!((out.torn_steps(), out.accepted()), (call, 0));
        // Every id issued before this call is owed, and the notice that the
        // command was lost; nothing was performed.
        let owed = if call == 1 { 0 } else { call };
        assert_eq!((tray.printed, out.owed_reports()), (0, owed));
    }
}

/// Taking effects by hand is refused while a step is torn, so what it queued
/// cannot be performed by a host that looks before calling again.
#[test]
fn what_a_torn_step_queued_cannot_be_taken_by_hand() {
    let (mut pager, mut tray, mut out) = (
        Announcer { always_dies: true },
        Printer::default(),
        Outbox::<Page, ()>::new(),
    );
    let mut first = Some(Print::Start { expired: false });
    let died = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20)
    }));
    assert!(died.is_err());
    assert_eq!(out.queued_effects(), 1);
    assert!(out.next_effect().is_none() && out.take_effects().is_empty());
}
