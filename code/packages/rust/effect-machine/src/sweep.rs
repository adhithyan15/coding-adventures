//! The sweep (a unit test, so that it can switch on a deliberate defect).
//!
//! Every call the loop makes into somebody else's code is numbered, and the
//! Nth (and then an Mth, so that recovery itself faults) panics. After every
//! unwind the host calls again, and the invariants EM-P7 to EM-P16 must hold.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::{run_blocking, Driver, EffectId, End, Flaw, Lapsed, Machine, Outbox, Timed};
use mono_clock::Ticks;

/// Which calls die, and where the ones that did were.
#[derive(Default)]
struct Bomb {
    calls: u32,
    at: Vec<u32>,
    fired: Vec<&'static str>,
    /// An injected panic is on its way up: a `drop` it passes must not add
    /// another, which would abort the test.
    unwinding: bool,
    /// A step was torn and no step has committed since.
    torn_open: bool,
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
            bomb.unwinding = true;
            bomb.torn_open |= matches!(site, "handle entry" | "handle exit" | "lapsed");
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
    /// The rest of the job: cancelled if `Slow` ends in doubt.
    Rest,
}

struct Work(Kind, Ticks);
impl Timed for Work {
    fn deadline(&self) -> Ticks {
        self.1
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        if !BOMB.with(|bomb| bomb.borrow().unwinding) {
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
    Cancelled,
}

const ENDLESS: Ticks = Ticks(u64::MAX);
// Four effects, and the notice of a lost command.
const PER_STEP: u64 = 5;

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
    /// Cancelled by a step that returned.
    cancelled: Vec<u64>,
    /// The rest of the job, while it may still be queued.
    rest: Option<u64>,
    first_entered: bool,
    first_returned: bool,
    lost_commands: u32,
}

impl Script {
    fn ask(&mut self, kind: Kind, deadline: Ticks, out: &mut Outbox<Work, u32>) {
        let id = out.effect(Work(kind, deadline));
        self.kinds.insert(id.0, kind);
        self.pending.push(id.0);
        if kind == Kind::Rest {
            self.rest = Some(id.0);
        }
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
        let mut cancel = None;
        let mut lost = 0;
        match input {
            In::Start => {
                self.ask(Kind::Page(0), ENDLESS, out);
                self.ask(Kind::Slow, Ticks(now.0 + 4), out);
                self.ask(Kind::Brief, Ticks(now.0 + 5), out);
                self.ask(Kind::Rest, ENDLESS, out);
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
            In::Lapsed(Lapsed::InDoubt { id, .. }) => {
                report = Some((id.0, Report::InDoubt));
                // The first part is in doubt: do not send the rest.
                if self.kinds[&id.0] == Kind::Slow {
                    cancel = self.rest.filter(|&rest| out.cancel(EffectId(rest)));
                }
            }
            In::Lapsed(Lapsed::Cancelled { id }) => report = Some((id.0, Report::Cancelled)),
            In::Lapsed(Lapsed::Abandoned { id }) => report = Some((id.0, Report::Abandoned)),
            In::Lapsed(Lapsed::CommandLost) => lost = 1,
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
        BOMB.with(|bomb| bomb.borrow_mut().torn_open = false);
        self.lost_commands += lost;
        self.reports.extend(report);
        self.cancelled.extend(cancel);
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
    sent_late: bool,
    sent_unheard: bool,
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
        self.sent_late |= Ticks(self.now) >= work.1;
        self.sent_unheard |= BOMB.with(|bomb| bomb.borrow().torn_open);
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
    ensure(!press.sent_late, "P11 nothing performed at its deadline")?;
    ensure(
        !press.sent_unheard,
        "P17 nothing performed after a torn step",
    )?;
    // What the outbox holds stays bounded (part of EM-P13; the order it is
    // drained in is checked by the named tests, not here).
    ensure(out.pending_events() <= 1, "backlog: one step's events")?;
    ensure(
        out.owed_reports() <= PER_STEP * torn.max(1),
        "backlog: one step's reports",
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
            Report::NotStarted | Report::Abandoned | Report::Cancelled => !performed,
            Report::InDoubt => true,
        };
        ensure(agrees, "P11 report matches what was done")?;
        if script.asked_by_torn_steps.contains(&id) {
            ensure(reports[0] == Report::Abandoned, "P10 torn step abandoned")?;
        }
    }
    for (&id, &kind) in &script.kinds {
        let said = script.reports.contains(&(id, Report::Cancelled));
        ensure(
            said == script.cancelled.contains(&id),
            "P16 cancelled exactly what a committed step cancelled",
        )?;
        let in_doubt = script
            .reports
            .iter()
            .any(|r| r.1 == Report::InDoubt && script.kinds[&r.0] == Kind::Slow);
        ensure(
            !(in_doubt && kind == Kind::Rest && press.performed.contains(&id)),
            "P16 the rest is not sent after doubt",
        )?;
    }
    let torn_command = script.first_entered && !script.first_returned;
    ensure(
        script.lost_commands == u32::from(torn_command),
        "P17 a torn command is reported once",
    )?;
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
        BOMB.with(|bomb| bomb.borrow_mut().unwinding = false);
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
        Flaw::SkipsExpired,
        Flaw::CancelAtOnce,
        Flaw::CancelIgnored,
        Flaw::ForgetsCommand,
        Flaw::ForgetsTornTimer,
    ] {
        let found = all(Some(flaw));
        assert!(found.is_err(), "{flaw:?} went unnoticed");
    }
}
