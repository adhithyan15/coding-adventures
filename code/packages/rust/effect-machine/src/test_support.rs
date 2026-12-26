//! A small job machine and a host that misbehaves on request, shared by the
//! fault matrix and the numbered properties.
//!
//! Think of a label printer: each effect is one job. When the host cannot say
//! whether the job happened, it is **in doubt**: the machine tells a person
//! and asks for nothing again. A second copy is worse than a missing one.

#![allow(dead_code)] // Each test binary uses a different part.

use std::time::Duration;

use effect_machine::{Driver, EffectId, End, Lapsed, Machine, Outbox, Timed};
use mono_clock::{MonoClock, SimClock, Ticks, Wait};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reply {
    Confirmed,
    Unknown,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum In {
    Start(u32),
    Done(u32, Reply),
    Timer,
    Lapsed(Lapsed<In>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Job {
    pub job: u32,
    pub deadline: Ticks,
}

impl Timed for Job {
    fn deadline(&self) -> Ticks {
        self.deadline
    }
}

/// A deadline `within` of `now`, made by the clock crate's never-early rule.
fn after(now: Ticks, within: Duration) -> Ticks {
    struct At(Ticks);
    impl MonoClock for At {
        fn now(&self) -> Ticks {
            self.0
        }
    }
    match Wait::after(&At(now), within) {
        Wait::Until(deadline) => deadline,
        Wait::NoWait => now,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Note {
    Done(u32),
    NeedsPerson(u32),
    /// Too late to start: it did not happen.
    NotDone(u32),
}

#[derive(Default)]
pub struct Jobs {
    /// Asked for and not yet answered: visible to a person if it stays here.
    pub outstanding: Vec<u32>,
    /// Which effect id asked for which job.
    pub asked: Vec<(EffectId, u32)>,
    /// How long each job stays worth doing; `None` for no hurry.
    pub within: Option<Duration>,
    /// The deadline to arm with the first input, and again while it is early.
    pub deadline: Option<Ticks>,
    pub deadline_seen: Option<Ticks>,
    /// Ask to be woken "now" on every turn.
    pub storm: bool,
    pub handled: usize,
    /// Dies once while handling a lapsed or finished effect.
    pub dies_on_report: bool,
    /// Dies once on a timer input, before noting anything.
    pub dies_on_timer: bool,
}

impl Machine for Jobs {
    type Input = In;
    type Effect = Job;
    type Event = Note;

    fn lapsed(lapsed: Lapsed<In>) -> In {
        In::Lapsed(lapsed)
    }

    fn handle(&mut self, input: In, now: Ticks, out: &mut Outbox<Job, Note>) {
        self.handled += 1;
        if matches!(input, In::Done(..) | In::Lapsed(_)) && std::mem::take(&mut self.dies_on_report)
        {
            panic!("injected: the machine died on a report");
        }
        if input == In::Timer && std::mem::take(&mut self.dies_on_timer) {
            panic!("injected: the machine died on the timer");
        }
        match input {
            In::Start(n) => {
                for job in 0..n {
                    self.outstanding.push(job);
                    let deadline = self.within.map_or(Ticks(u64::MAX), |d| after(now, d));
                    let id = out.effect(Job { job, deadline });
                    self.asked.push((id, job));
                }
                if let Some(at) = self.deadline {
                    out.wake_at(at);
                }
                if self.storm {
                    out.wake_at(now);
                }
            }
            In::Done(job, reply) => {
                self.outstanding.retain(|&j| j != job);
                out.event(match reply {
                    Reply::Confirmed => Note::Done(job),
                    Reply::Unknown => Note::NeedsPerson(job),
                });
            }
            // Only the command was lost; there is no job to report.
            In::Lapsed(Lapsed::CommandLost) => {}
            In::Lapsed(lapsed) => {
                let (id, in_doubt) = match lapsed {
                    Lapsed::NotStarted { id }
                    | Lapsed::Abandoned { id }
                    | Lapsed::Cancelled { id } => (id, false),
                    Lapsed::InDoubt { id, .. } => (id, true),
                    Lapsed::CommandLost => unreachable!("matched above"),
                };
                let job = self.asked.iter().find(|(i, _)| *i == id).expect("asked").1;
                self.outstanding.retain(|&j| j != job);
                out.event(if in_doubt {
                    Note::NeedsPerson(job)
                } else {
                    Note::NotDone(job)
                });
            }
            In::Timer => {
                if self.deadline.is_some_and(|at| at <= now) {
                    self.deadline = None;
                    self.deadline_seen = Some(now);
                }
                if self.storm {
                    out.wake_at(now);
                }
            }
        }
    }
}

/// Every fault is a field, so a test says exactly what goes wrong.
#[derive(Default)]
pub struct Host {
    pub clock: SimClock,
    /// Which calls to `perform` (counted from 0) end in doubt.
    pub unknown_at: Vec<usize>,
    /// Which call to `perform` dies after the job has left.
    pub panic_at: Option<usize>,
    /// How many waits return before time has moved.
    pub gives_up: u32,
    /// A clock that never moves.
    pub stalled: bool,
    /// How long each call to `perform` takes; zero means one tick.
    pub takes: Duration,
    /// The instants at which jobs left.
    pub left_at: Vec<Ticks>,
    /// The ground truth: every job that left, with its effect id.
    pub performed: Vec<(EffectId, u32)>,
    pub notes: Vec<Note>,
    /// A host defect for a negative control: sends a job in doubt again.
    pub retries_unknown: bool,
    /// Dies once in the first `now` after a job has left.
    pub dies_on_now: bool,
    /// Dies once before taking an event.
    pub dies_on_event: bool,
    /// Dies once inside `wait_until`.
    pub dies_in_wait: bool,
    /// Dies once in the first `now` after a wait.
    pub dies_after_wait: bool,
    pub now_is_fatal: bool,
    /// Refuses every event, by dying, for as long as it is set.
    pub rejects_events: bool,
}

impl Host {
    pub fn copies_of(&self, job: u32) -> usize {
        self.performed.iter().filter(|(_, j)| *j == job).count()
    }
}

impl Driver<Jobs> for Host {
    fn now(&mut self) -> Ticks {
        if std::mem::take(&mut self.now_is_fatal) {
            panic!("injected: the clock died after the wait");
        }
        if !self.performed.is_empty() && std::mem::take(&mut self.dies_on_now) {
            panic!("injected: the clock died");
        }
        self.clock.now()
    }
    fn perform(&mut self, id: EffectId, Job { job, .. }: Job) -> In {
        let call = self.performed.len();
        self.performed.push((id, job));
        self.left_at.push(self.clock.now());
        if !self.stalled {
            self.clock.advance(self.takes.max(Duration::from_micros(1)));
        }
        assert!(self.panic_at != Some(call), "injected: the host died");
        let reply = if self.unknown_at.contains(&call) {
            Reply::Unknown
        } else {
            Reply::Confirmed
        };
        if reply == Reply::Unknown && self.retries_unknown {
            self.performed.push((id, job));
        }
        In::Done(job, reply)
    }
    fn wait_until(&mut self, at: Ticks) -> In {
        if std::mem::take(&mut self.dies_in_wait) {
            panic!("injected: the wait died");
        }
        self.now_is_fatal = std::mem::take(&mut self.dies_after_wait);
        if self.gives_up > 0 {
            self.gives_up -= 1;
        } else if !self.stalled {
            self.clock.advance(at.saturating_since(self.clock.now()));
        }
        In::Timer
    }
    fn event(&mut self, note: &Note) {
        assert!(!self.rejects_events, "injected: the sink rejects events");
        if std::mem::take(&mut self.dies_on_event) {
            panic!("injected: the event sink died");
        }
        self.notes.push(*note);
    }
}

/// The signature of [`effect_machine::run_blocking`], so that a property can
/// be handed a deliberately broken loop instead. Nothing is patched.
pub type Run = fn(&mut Jobs, &mut Host, &mut Outbox<Job, Note>, &mut Option<In>, usize) -> End;
