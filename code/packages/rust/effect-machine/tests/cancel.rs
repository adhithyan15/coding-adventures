//! Cancelling queued effects (EM-P16): a job whose first part is in doubt, or
//! never started, must be able to stop the rest from being sent.

use std::panic::{catch_unwind, AssertUnwindSafe};

use effect_machine::{run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox, Timed};
use mono_clock::Ticks;

/// A chunk of a job, and when it must be done by.
struct Chunk(u32, Ticks);

impl Timed for Chunk {
    fn deadline(&self) -> Ticks {
        self.1
    }
}

enum In {
    Start,
    Done,
    Lapsed(Lapsed<In>),
}

/// What the machine was told about its chunks.
#[derive(PartialEq, Eq, Debug)]
enum Heard {
    Done,
    NotStarted(u64),
    InDoubt(u64),
    Abandoned(u64),
    Cancelled(u64),
}

/// Queues two chunks and cancels the second if the first is in doubt or never
/// started.
#[derive(Default)]
struct Job {
    first_deadline: u64,
    /// The step that cancels unwinds this many times.
    tears: u32,
    heard: Vec<Heard>,
    second: Option<EffectId>,
}

impl Job {
    fn stop_the_rest(&mut self, out: &mut Outbox<Chunk, ()>) {
        let second = self.second.expect("queued");
        let cancelled = out.cancel(second);
        // Once is enough, and saying it again changes nothing.
        assert!(!out.cancel(second));
        if self.tears > 0 {
            self.tears -= 1;
            panic!("injected: after the cancel");
        }
        assert!(cancelled);
    }
}

impl Machine for Job {
    type Input = In;
    type Effect = Chunk;
    type Event = ();

    fn lapsed(lapsed: Lapsed<In>) -> In {
        In::Lapsed(lapsed)
    }

    fn handle(&mut self, input: In, _now: Ticks, out: &mut Outbox<Chunk, ()>) {
        match input {
            In::Start => {
                out.effect(Chunk(1, Ticks(self.first_deadline)));
                self.second = Some(out.effect(Chunk(2, Ticks(u64::MAX))));
            }
            In::Done => self.heard.push(Heard::Done),
            In::Lapsed(Lapsed::InDoubt { id, .. }) => {
                self.stop_the_rest(out);
                self.heard.push(Heard::InDoubt(id.0));
            }
            In::Lapsed(Lapsed::NotStarted { id }) => {
                self.stop_the_rest(out);
                self.heard.push(Heard::NotStarted(id.0));
            }
            In::Lapsed(Lapsed::Abandoned { id }) => self.heard.push(Heard::Abandoned(id.0)),
            In::Lapsed(Lapsed::Cancelled { id }) => self.heard.push(Heard::Cancelled(id.0)),
            In::Lapsed(Lapsed::CommandLost) => unreachable!("no command is torn here"),
        }
    }
}

/// Takes 10 ticks over each chunk.
#[derive(Default)]
struct Printer {
    now: u64,
    sent: Vec<u32>,
    dies: bool,
}

impl Driver<Job> for Printer {
    fn now(&mut self) -> Ticks {
        Ticks(self.now)
    }
    fn perform(&mut self, _: EffectId, chunk: Chunk) -> In {
        self.sent.push(chunk.0);
        self.now += 10;
        assert!(!std::mem::take(&mut self.dies), "injected: in perform");
        In::Done
    }
    fn wait_until(&mut self, _: Ticks) -> In {
        unreachable!("the job arms no timer")
    }
    fn event(&mut self, _: &()) {}
}

fn run(job: &mut Job, printer: &mut Printer) -> u32 {
    let mut out = Outbox::new();
    let mut first = Some(In::Start);
    let mut unwinds = 0;
    loop {
        let end = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(job, printer, &mut out, &mut first, 20)
        }));
        match end {
            Ok(end) => {
                assert_eq!(end, End::Idle);
                return unwinds;
            }
            Err(_) => unwinds += 1,
        }
        assert!(unwinds < 5);
    }
}

#[test]
fn an_in_doubt_first_chunk_stops_the_second() {
    let mut job = Job {
        first_deadline: 5,
        ..Job::default()
    };
    let mut printer = Printer::default();
    assert_eq!(run(&mut job, &mut printer), 0);
    assert_eq!(printer.sent, [1]);
    assert_eq!(job.heard, [Heard::InDoubt(1), Heard::Cancelled(2)]);
}

#[test]
fn a_first_chunk_that_never_started_stops_the_second() {
    let mut job = Job::default();
    let mut printer = Printer::default();
    run(&mut job, &mut printer);
    assert!(printer.sent.is_empty());
    assert_eq!(job.heard, [Heard::NotStarted(1), Heard::Cancelled(2)]);
}

/// The torn step cancelled nothing; its report comes again, and the second
/// try does cancel, once.
#[test]
fn a_cancel_in_a_step_that_tears_is_undone_and_can_be_made_again() {
    let mut job = Job {
        first_deadline: 5,
        tears: 2,
        ..Job::default()
    };
    let mut printer = Printer::default();
    assert_eq!(run(&mut job, &mut printer), 2);
    assert_eq!(printer.sent, [1]);
    assert_eq!(job.heard, [Heard::InDoubt(1), Heard::Cancelled(2)]);
}

/// Between an unwound call and the next one the outbox is not yet sorted out,
/// so a cancel by hand is refused. Once the job is over there is nothing to
/// cancel.
#[test]
fn cancel_by_hand_is_refused_until_an_unwound_call_is_sorted_out() {
    let mut job = Job {
        first_deadline: 100,
        ..Job::default()
    };
    let mut printer = Printer {
        dies: true,
        ..Printer::default()
    };
    let mut out = Outbox::new();
    let mut first = Some(In::Start);
    let end = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(&mut job, &mut printer, &mut out, &mut first, 20)
    }));
    assert!(end.is_err());
    assert!(!out.cancel(job.second.expect("queued")));
    let end = run_blocking(&mut job, &mut printer, &mut out, &mut first, 20);
    assert_eq!(end, End::Idle);
    assert!(!out.cancel(job.second.expect("queued")));
}

/// Outside a step, a cancel takes effect at once.
#[test]
fn cancel_between_calls_takes_effect_at_once() {
    let mut out: Outbox<Chunk, ()> = Outbox::new();
    let mut job = Job {
        first_deadline: 100,
        ..Job::default()
    };
    let mut printer = Printer::default();
    let mut first = Some(In::Start);
    let end = run_blocking(&mut job, &mut printer, &mut out, &mut first, 1);
    assert_eq!(end, End::OutOfSteps);
    assert!(out.cancel(job.second.expect("queued")));
    assert_eq!((out.queued_effects(), out.owed_reports()), (1, 1));
    run_blocking(&mut job, &mut printer, &mut out, &mut first, 20);
    assert_eq!(printer.sent, [1]);
}

/// Queues two chunks and cancels the second when told to stop: by the `Stop`
/// command, by a timer, or on being told a command was lost. The first step
/// that cancels unwinds, `tears` times.
#[derive(Default)]
struct Stoppable {
    timer: bool,
    tears: u32,
    second: Option<EffectId>,
    lost: u32,
}

enum Say {
    Start,
    Stop,
    Timer,
    Done,
    CommandLost,
    Other,
}

impl Machine for Stoppable {
    type Input = Say;
    type Effect = Chunk;
    type Event = ();

    fn lapsed(lapsed: Lapsed<Say>) -> Say {
        match lapsed {
            Lapsed::CommandLost => Say::CommandLost,
            _ => Say::Other,
        }
    }

    fn handle(&mut self, input: Say, now: Ticks, out: &mut Outbox<Chunk, ()>) {
        match input {
            Say::Start => {
                out.effect(Chunk(1, Ticks(u64::MAX)));
                self.second = Some(out.effect(Chunk(2, Ticks(u64::MAX))));
                if self.timer {
                    out.wake_at(now);
                }
                return;
            }
            Say::Done | Say::Other => return,
            Say::CommandLost => self.lost += 1,
            Say::Stop | Say::Timer => {}
        }
        out.cancel(self.second.expect("queued"));
        if self.tears > 0 {
            self.tears -= 1;
            panic!("injected: after the cancel");
        }
    }
}

struct Press(Vec<u32>);

impl Driver<Stoppable> for Press {
    fn now(&mut self) -> Ticks {
        Ticks(1)
    }
    fn perform(&mut self, _: EffectId, chunk: Chunk) -> Say {
        self.0.push(chunk.0);
        Say::Done
    }
    fn wait_until(&mut self, _: Ticks) -> Say {
        Say::Timer
    }
    fn event(&mut self, _: &()) {}
}

/// Handles `Start`, then tears the step that is to stop the job `tears` times,
/// and returns what was sent in the end.
fn stop_and_tear(
    timer: bool,
    tears: u32,
    mut command: Option<Say>,
) -> (Vec<u32>, Stoppable, Outbox<Chunk, ()>) {
    let mut job = Stoppable {
        timer,
        ..Stoppable::default()
    };
    let (mut press, mut out) = (Press(vec![]), Outbox::new());
    run_blocking(&mut job, &mut press, &mut out, &mut Some(Say::Start), 1);
    job.tears = tears;
    loop {
        let end = catch_unwind(AssertUnwindSafe(|| {
            run_blocking(&mut job, &mut press, &mut out, &mut command, 20)
        }));
        match end {
            Ok(end) => {
                assert_eq!(end, End::Idle);
                return (press.0, job, out);
            }
            Err(_) => assert!(press.0.is_empty(), "sent before the step"),
        }
    }
}

/// The command is gone, but the machine hears so before anything is sent.
#[test]
fn a_torn_stop_command_still_stops_the_job() {
    for tears in 1..4 {
        let (sent, job, out) = stop_and_tear(false, tears, Some(Say::Stop));
        assert_eq!(sent, [1], "{tears}");
        assert_eq!((out.accepted(), out.torn_steps()), (1, u64::from(tears)));
        // The first tear is the command; the later ones are the notice.
        assert_eq!(job.lost, tears);
    }
}

#[test]
fn a_torn_timer_step_is_given_again_before_anything_is_sent() {
    for tears in 1..4 {
        let (sent, job, _) = stop_and_tear(true, tears, None);
        assert_eq!(sent, [1], "{tears}");
        assert_eq!(job.lost, 0);
    }
}

/// Between an unwound `handle` and the next call a cancel is refused; after
/// [`Outbox::recover`] it can be made by hand.
#[test]
fn a_torn_step_refuses_a_cancel_until_recover() {
    let mut job = Stoppable::default();
    let (mut press, mut out) = (Press(vec![]), Outbox::new());
    run_blocking(&mut job, &mut press, &mut out, &mut Some(Say::Start), 1);
    let second = job.second.expect("queued");
    job.tears = 1;
    let mut stop = Some(Say::Stop);
    let end = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(&mut job, &mut press, &mut out, &mut stop, 20)
    }));
    assert!(end.is_err());
    // The first chunk, which the torn step did not touch: only the unwound
    // step itself can be why this is refused.
    let first = EffectId(second.0 - 1);
    assert!(!out.cancel(first));
    out.recover();
    assert!(out.cancel(first));
    assert!(out.cancel(second));
    assert_eq!((out.queued_effects(), out.torn_steps()), (0, 1));
}

/// [`Outbox::recover`] from inside a step does nothing: the step is running,
/// not torn, so what it cancelled still applies when it commits.
#[test]
fn recover_inside_a_step_does_nothing() {
    struct Recovers;
    impl Machine for Recovers {
        type Input = ();
        type Effect = Chunk;
        type Event = ();
        fn lapsed(_: Lapsed<()>) {}
        fn handle(&mut self, (): (), _: Ticks, out: &mut Outbox<Chunk, ()>) {
            if out.accepted() == 0 && out.owed_reports() == 0 {
                let id = out.effect(Chunk(1, Ticks(u64::MAX)));
                assert!(out.cancel(id));
                out.recover();
            }
        }
    }
    impl Driver<Recovers> for () {
        fn now(&mut self) -> Ticks {
            Ticks(1)
        }
        fn perform(&mut self, _: EffectId, _: Chunk) {
            unreachable!("it was cancelled")
        }
        fn wait_until(&mut self, _: Ticks) {}
        fn event(&mut self, _: &()) {}
    }
    let mut out = Outbox::new();
    let end = run_blocking(&mut Recovers, &mut (), &mut out, &mut Some(()), 20);
    assert_eq!(end, End::Idle);
    assert_eq!((out.accepted(), out.torn_steps()), (1, 0));
}

/// A torn timer is heard again before a command that arrives afterwards: were
/// the command first, it could queue or send ahead of the machine's reaction.
#[test]
fn a_torn_timer_is_heard_before_a_new_command() {
    #[derive(Default)]
    struct Order {
        die: bool,
        heard: Vec<&'static str>,
    }
    impl Machine for Order {
        type Input = &'static str;
        type Effect = Chunk;
        type Event = ();
        fn lapsed(_: Lapsed<&'static str>) -> &'static str {
            "lapse"
        }
        fn handle(&mut self, input: &'static str, now: Ticks, out: &mut Outbox<Chunk, ()>) {
            if input == "start" {
                out.wake_at(now);
                return;
            }
            assert!(!std::mem::take(&mut self.die), "injected");
            self.heard.push(input);
        }
    }
    impl Driver<Order> for () {
        fn now(&mut self) -> Ticks {
            Ticks(1)
        }
        fn perform(&mut self, _: EffectId, _: Chunk) -> &'static str {
            "done"
        }
        fn wait_until(&mut self, _: Ticks) -> &'static str {
            "timer"
        }
        fn event(&mut self, _: &()) {}
    }
    let (mut machine, mut out) = (Order::default(), Outbox::new());
    run_blocking(&mut machine, &mut (), &mut out, &mut Some("start"), 1);
    machine.die = true;
    let end = catch_unwind(AssertUnwindSafe(|| {
        run_blocking(&mut machine, &mut (), &mut out, &mut None, 20)
    }));
    assert!(end.is_err());
    run_blocking(&mut machine, &mut (), &mut out, &mut Some("command"), 20);
    assert_eq!(machine.heard, ["timer", "command"]);
}
