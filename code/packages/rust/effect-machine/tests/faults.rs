//! The fault matrix: each row injects one fault, checks it is handled, and
//! recovers. The one rule behind every row: a job that may have happened is
//! never sent again by the driver; only a person can decide that.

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
            Print::Lapsed(Lapsed::Abandoned { .. }) | Print::Other => {}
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

// --- The sweep --------------------------------------------------------------

/// Every call the loop makes into somebody else's code is numbered, and the
/// Nth (and then an Mth, so that recovery itself faults) panics. After every
/// unwind the host calls again, and the invariants EM-P7 to EM-P15 must hold.
mod sweep {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use effect_machine::{
        run_blocking, Driver, EffectId, End, Flaw, Lapsed, Machine, Outbox, Timed,
    };
    use mono_clock::Ticks;

    /// Which calls die, and where the ones that did were.
    #[derive(Default)]
    struct Bomb {
        calls: u32,
        at: Vec<u32>,
        fired: Vec<&'static str>,
    }

    thread_local! {
        // `lapsed` has no receiver and `Drop` takes no arguments, so this
        // harness's own counter is the only way to reach them.
        static BOMB: RefCell<Bomb> = RefCell::default();
    }

    fn probe(site: &'static str) {
        let dies = BOMB.with(|bomb| {
            let mut bomb = bomb.borrow_mut();
            bomb.calls += 1;
            let dies = bomb.at.contains(&bomb.calls);
            if dies {
                bomb.fired.push(site);
            }
            dies
        });
        assert!(!dies, "injected: {site}");
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Kind {
        Page(u32),
        /// Comes back after its deadline.
        Slow,
        /// Its deadline passes while it is still queued.
        Brief,
    }

    struct Work(Kind, Ticks);
    impl Timed for Work {
        fn deadline(&self) -> Ticks {
            self.1
        }
    }
    impl Drop for Work {
        fn drop(&mut self) {
            if !std::thread::panicking() {
                probe("drop");
            }
        }
    }

    enum In {
        Start,
        Done(u64, Kind),
        Timer,
        Lapsed(Lapsed<In>),
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Report {
        Done,
        NotStarted,
        InDoubt,
        Abandoned,
    }

    const ENDLESS: Ticks = Ticks(u64::MAX);
    const PER_STEP: u64 = 3;

    /// A two-page print with a command, a slow effect and a brief one, a due
    /// timer and a later one. It keeps the ground truth as it goes.
    #[derive(Default)]
    struct Script {
        kinds: BTreeMap<u64, Kind>,
        /// Asked for by the step now running; left here if it does not return.
        pending: Vec<u64>,
        asked_by_torn_steps: Vec<u64>,
        reports: Vec<(u64, Report)>,
        emitted: Vec<u32>,
        armed_later: bool,
        wakes_wanted: Vec<Ticks>,
        timers_seen: Vec<Ticks>,
        first_entered: bool,
        first_returned: bool,
    }

    impl Script {
        fn ask(&mut self, kind: Kind, deadline: Ticks, out: &mut Outbox<Work, u32>) {
            let id = out.effect(Work(kind, deadline));
            self.kinds.insert(id.0, kind);
            self.pending.push(id.0);
        }
    }

    impl Machine for Script {
        type Input = In;
        type Effect = Work;
        type Event = u32;

        fn lapsed(lapsed: Lapsed<In>) -> In {
            probe("lapsed");
            In::Lapsed(lapsed)
        }

        fn handle(&mut self, input: In, now: Ticks, out: &mut Outbox<Work, u32>) {
            self.asked_by_torn_steps.append(&mut self.pending);
            let first = matches!(input, In::Start);
            self.first_entered |= first;
            probe("handle entry");
            let (mut report, mut wake, mut timer) = (None, None, None);
            match input {
                In::Start => {
                    self.ask(Kind::Page(0), ENDLESS, out);
                    self.ask(Kind::Slow, Ticks(now.0 + 4), out);
                    self.ask(Kind::Brief, Ticks(now.0 + 5), out);
                    out.wake_at(now);
                    wake = Some(now);
                }
                In::Done(id, kind) => {
                    report = Some((id, Report::Done));
                    if kind == Kind::Page(0) {
                        self.ask(Kind::Page(1), ENDLESS, out);
                    }
                }
                In::Lapsed(Lapsed::NotStarted { id }) => {
                    report = Some((id.0, Report::NotStarted));
                    // It did not happen, so asking again is safe.
                    let kind = self.kinds[&id.0];
                    self.ask(kind, ENDLESS, out);
                }
                In::Lapsed(Lapsed::InDoubt { id, .. }) => report = Some((id.0, Report::InDoubt)),
                In::Lapsed(Lapsed::Abandoned { id }) => report = Some((id.0, Report::Abandoned)),
                In::Timer => {
                    timer = Some(now);
                    if !std::mem::replace(&mut self.armed_later, true) {
                        out.wake_at(Ticks(100));
                        wake = Some(Ticks(100));
                    }
                }
            }
            let seq = self.emitted.len() as u32;
            self.emitted.push(seq);
            out.event(seq);
            probe("handle exit");
            // Past the last probe: this step commits.
            self.pending.clear();
            self.reports.extend(report);
            self.wakes_wanted.extend(wake);
            self.timers_seen.extend(timer);
            self.first_returned |= first;
        }
    }

    #[derive(Default)]
    struct Press {
        now: u64,
        performed: Vec<u64>,
        received: Vec<u32>,
        gave_up: bool,
    }

    impl Driver<Script> for Press {
        fn now(&mut self) -> Ticks {
            probe("now");
            Ticks(self.now)
        }
        fn perform(&mut self, id: EffectId, work: Work) -> In {
            probe("perform, before");
            let kind = work.0;
            self.performed.push(id.0);
            self.now += if kind == Kind::Slow { 10 } else { 1 };
            probe("perform, after");
            drop(work);
            In::Done(id.0, kind)
        }
        fn wait_until(&mut self, at: Ticks) -> In {
            probe("wait");
            // Gives up early once.
            if at.0 > self.now && !std::mem::replace(&mut self.gave_up, true) {
                return In::Timer;
            }
            self.now = self.now.max(at.0);
            In::Timer
        }
        fn event(&mut self, seq: &u32) {
            probe("sink, before");
            self.received.push(*seq);
            probe("sink, after");
        }
    }

    fn ensure(holds: bool, what: &str) -> Result<(), String> {
        holds.then_some(()).ok_or_else(|| what.to_string())
    }

    /// What must hold after every return and every unwind.
    fn after_each_call(
        script: &Script,
        press: &Press,
        out: &Outbox<Work, u32>,
        first: &Option<In>,
    ) -> Result<(), String> {
        let torn = BOMB.with(|bomb| {
            let torn = |s: &&&str| matches!(**s, "handle entry" | "handle exit" | "lapsed");
            bomb.borrow().fired.iter().filter(torn).count() as u64
        });
        ensure(out.torn_steps() == torn, "P12 torn steps counted")?;
        let three_way = if first.is_some() {
            !script.first_entered && out.accepted() == 0
        } else if script.first_returned {
            out.accepted() == 1
        } else {
            out.accepted() == 0 && torn > 0
        };
        ensure(three_way, "P12 what became of `first`")?;
        let mut sent = press.performed.clone();
        sent.sort_unstable();
        sent.dedup();
        ensure(sent.len() == press.performed.len(), "P9 performed once")?;
        ensure(out.pending_events() <= 1, "P13 one step's events")?;
        ensure(
            out.owed_reports() <= PER_STEP * torn.max(1),
            "P13 one step's reports",
        )
    }

    fn at_idle(script: &Script, press: &Press) -> Result<(), String> {
        for &id in script.kinds.keys() {
            let reports: Vec<Report> = script
                .reports
                .iter()
                .filter(|r| r.0 == id)
                .map(|r| r.1)
                .collect();
            ensure(reports.len() == 1, "P7 exactly one report per id")?;
            // In doubt may or may not have run; the others say which.
            let performed = press.performed.contains(&id);
            let agrees = match reports[0] {
                Report::Done => performed,
                Report::NotStarted | Report::Abandoned => !performed,
                Report::InDoubt => true,
            };
            ensure(agrees, "P11 report matches what was done")?;
            if script.asked_by_torn_steps.contains(&id) {
                ensure(reports[0] == Report::Abandoned, "P10 torn step abandoned")?;
            }
        }
        let mut received = press.received.clone();
        received.dedup();
        ensure(received == script.emitted, "P14 every event, in order")?;
        ensure(
            script
                .wakes_wanted
                .iter()
                .all(|at| script.timers_seen.iter().any(|seen| seen >= at)),
            "P15 every wake-up became a timer",
        )
    }

    /// One script with the calls numbered in `at` dying. Returns how many
    /// calls were made.
    fn run(at: &[u32], flaw: Option<Flaw>) -> Result<u32, String> {
        BOMB.with(|bomb| {
            *bomb.borrow_mut() = Bomb {
                at: at.to_vec(),
                ..Bomb::default()
            }
        });
        let (mut script, mut press) = (Script::default(), Press::default());
        let mut out: Outbox<Work, u32> = Outbox::new();
        out.flaw = flaw;
        let mut first = Some(In::Start);
        let mut unwinds = 0;
        let result = loop {
            let end = catch_unwind(AssertUnwindSafe(|| {
                run_blocking(&mut script, &mut press, &mut out, &mut first, 100)
            }));
            if let Err(broken) = after_each_call(&script, &press, &out, &first) {
                break Err(broken);
            }
            match end {
                Ok(End::Idle) => break at_idle(&script, &press),
                Ok(End::OutOfSteps) => break Err("did not settle within the budget".into()),
                Err(_) => unwinds += 1,
            }
            if unwinds > at.len() {
                break Err("a panic that was not injected".into());
            }
        };
        let calls = BOMB.with(|bomb| {
            let mut bomb = bomb.borrow_mut();
            bomb.at.clear();
            bomb.calls
        });
        result
            .map(|()| calls)
            .map_err(|broken| format!("faults at {at:?}: {broken}"))
    }

    /// No fault, then every single one, then every pair.
    fn all(flaw: Option<Flaw>) -> Result<u32, String> {
        let calls = run(&[], flaw)?;
        let mut runs = 1;
        for n in 1..=calls {
            run(&[n], flaw)?;
            runs += 1;
            // A faulted run makes a few more calls than a clean one.
            for m in n + 1..=calls + 20 {
                run(&[n, m], flaw)?;
                runs += 1;
            }
        }
        Ok(runs)
    }

    #[test]
    fn every_fault_and_every_pair_of_faults_keeps_the_invariants() {
        let calls = run(&[], None).expect("clean run");
        assert!(calls > 40, "the script reaches the loop: {calls}");
        let runs = all(None).unwrap_or_else(|broken| panic!("{broken}"));
        assert!(runs > 1_000, "{runs}");
    }

    #[test]
    fn the_sweep_notices_each_deliberate_defect() {
        for flaw in [
            Flaw::PopOwedEarly,
            Flaw::AcceptAfterDeliver,
            Flaw::ClearWakeBeforeWait,
            Flaw::KeepAboveMark,
        ] {
            let found = all(Some(flaw));
            assert!(found.is_err(), "{flaw:?} went unnoticed");
        }
    }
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
    // The first command is torn, which leaves its effect to be reported; that
    // report then tears every time, ahead of any new command.
    for call in 1..=50u64 {
        let mut first = Some(Print::Start { expired: false });
        let died = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(&mut pager, &mut tray, &mut out, &mut first, 20)
        }));
        assert!(died.is_err(), "call {call}");
        assert_eq!(first.is_some(), call > 1, "call {call}");
        assert_eq!((out.torn_steps(), out.accepted()), (call, 0));
        // Every id issued before this call is owed; nothing was performed.
        assert_eq!((tray.printed, out.owed_reports()), (0, call - 1));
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
