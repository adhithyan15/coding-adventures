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
