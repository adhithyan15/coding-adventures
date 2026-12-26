//! A small job machine and a host that misbehaves on request, shared by the
//! fault matrix and the numbered properties.
//!
//! Think of a label printer: each effect is one job. When the host cannot say
//! whether the job happened, it is **in doubt**: the machine tells a person
//! and asks for nothing again. A second copy is worse than a missing one.

#![allow(dead_code)] // Each test binary uses a different part.

use std::time::Duration;

use effect_machine::{Driver, EffectId, End, Machine, Outbox};
use mono_clock::{MonoClock, SimClock, Ticks};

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
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Note {
    Done(u32),
    NeedsPerson(u32),
}

#[derive(Default)]
pub struct Jobs {
    /// Asked for and not yet answered: visible to a person if it stays here.
    pub outstanding: Vec<u32>,
    /// The deadline to arm with the first input, and again while it is early.
    pub deadline: Option<Ticks>,
    pub deadline_seen: Option<Ticks>,
    /// Ask to be woken "now" on every turn.
    pub storm: bool,
    pub handled: usize,
}

impl Machine for Jobs {
    type Input = In;
    type Effect = u32;
    type Event = Note;

    fn handle(&mut self, input: In, now: Ticks, out: &mut Outbox<u32, Note>) {
        self.handled += 1;
        match input {
            In::Start(n) => {
                for job in 0..n {
                    self.outstanding.push(job);
                    out.effect(job);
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
    /// The ground truth: every job that left, with its effect id.
    pub performed: Vec<(EffectId, u32)>,
    pub notes: Vec<Note>,
}

impl Host {
    pub fn copies_of(&self, job: u32) -> usize {
        self.performed.iter().filter(|(_, j)| *j == job).count()
    }
}

impl Driver<Jobs> for Host {
    fn now(&mut self) -> Ticks {
        self.clock.now()
    }
    fn perform(&mut self, id: EffectId, job: u32) -> In {
        let call = self.performed.len();
        self.performed.push((id, job));
        self.clock.advance(Duration::from_micros(1));
        assert!(self.panic_at != Some(call), "injected: the host died");
        let reply = if self.unknown_at.contains(&call) {
            Reply::Unknown
        } else {
            Reply::Confirmed
        };
        In::Done(job, reply)
    }
    fn wait_until(&mut self, at: Ticks) -> In {
        if self.gives_up > 0 {
            self.gives_up -= 1;
        } else if !self.stalled {
            self.clock.advance(at.saturating_since(self.clock.now()));
        }
        In::Timer
    }
    fn event(&mut self, note: Note) {
        self.notes.push(note);
    }
}

/// The signature of [`effect_machine::run_blocking`], so that a property can
/// be handed a deliberately broken loop instead. Nothing is patched.
pub type Run = fn(&mut Jobs, &mut Host, &mut Outbox<u32, Note>, In, usize) -> End;
