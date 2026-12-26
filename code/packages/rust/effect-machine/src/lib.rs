//! # effect-machine
//!
//! State machines that do no I/O of their own (spec PRN32 section 6).
//!
//! ## The idea
//!
//! A thread may block on a printer. A browser tab may not. So the logic that
//! both must share cannot call the printer at all. It is written as a
//! *machine*: hand it an input, and it answers with a list of things it wants
//! done (**effects**) and things worth telling somebody (**events**).
//!
//! ```text
//!              input + now
//!                   │
//!                   ▼
//!            ┌────────────┐──► effects  ("write these bytes", with an id)
//!            │  Machine   │──► events   ("the cover is open")
//!            └────────────┘──► wake_at  ("call me again no later than t")
//!                   ▲
//!                   └── the result of an effect comes back as a later input
//! ```
//!
//! Think of a chef who never leaves the kitchen: they write orders on slips,
//! somebody else runs the errand, and the answer comes back on the same slip
//! number. The chef never stands waiting at the door.
//!
//! Three consequences, all useful:
//!
//! * the same machine runs on a thread, in a browser and on bare metal;
//! * a test is a list of inputs and the expected effects, with no threads and
//!   no real time;
//! * a seeded simulation replays exactly.
//!
//! ## Time
//!
//! A machine never reads a clock. `now` arrives with every input, and if it
//! needs to hear from the clock it asks with [`Outbox::wake_at`]. The host
//! then owes it a timer input, so nothing waits forever.
//!
//! ## Two drivers
//!
//! [`run_blocking`] performs effects one at a time on the calling thread. The
//! other driver is a C ABI, where a shell performs them and reports back; it
//! lives in another crate and needs nothing from this one beyond [`Outbox`].
//!
//! ```
//! use effect_machine::{run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox, Timed};
//! use mono_clock::Ticks;
//!
//! /// Asks for one number, then announces its double.
//! struct Doubler;
//! enum Input { Start, Got(u32), Late }
//! /// "Read a number, and give up at this instant."
//! struct Ask(Ticks);
//! impl Timed for Ask {
//!     fn deadline(&self) -> Ticks { self.0 }
//! }
//! impl Machine for Doubler {
//!     type Input = Input;
//!     type Effect = Ask;
//!     type Event = u32;
//!     fn lapsed(_: Lapsed<Input>) -> Input { Input::Late }
//!     fn handle(&mut self, input: Input, _now: Ticks, out: &mut Outbox<Ask, u32>) {
//!         match input {
//!             Input::Start => {
//!                 out.effect(Ask(Ticks(1_000)));
//!             }
//!             Input::Got(n) => out.event(n * 2),
//!             Input::Late => {}
//!         }
//!     }
//! }
//!
//! struct Host(Vec<u32>);
//! impl Driver<Doubler> for Host {
//!     fn now(&mut self) -> Ticks { Ticks(0) }
//!     fn perform(&mut self, _id: EffectId, _effect: Ask) -> Input { Input::Got(21) }
//!     fn wait_until(&mut self, _at: Ticks) -> Input { Input::Start }
//!     fn event(&mut self, event: u32) { self.0.push(event) }
//! }
//!
//! let mut host = Host(Vec::new());
//! let end = run_blocking(&mut Doubler, &mut host, &mut Outbox::new(), Input::Start, 10);
//! assert_eq!((end, host.0), (End::Idle, vec![42]));
//! ```

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use mono_clock::{Ticks, Wait};

mod table_machine;
pub use table_machine::{TableData, TableMachine};

/// The largest id an [`Outbox`] hands out: the largest integer a JSON double
/// holds exactly, because a shell written in JavaScript must send it back
/// unchanged. An id that arrived rounded would answer a different effect.
pub const MAX_EFFECT_ID: u64 = (1 << 53) - 1;

/// The slip number on one requested effect.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct EffectId(pub u64);

/// What every effect of a [`Machine`] must say: when it stops being worth
/// doing. There is no default, so an effect without a deadline does not
/// compile.
///
/// Make it with `mono_clock`'s [`Wait::after`](mono_clock::Wait::after) rule
/// (one extra tick for a nonzero duration), so it is never early. It is reached
/// when `now >= deadline`.
pub trait Timed {
    /// The instant at which this effect is too late.
    fn deadline(&self) -> Ticks;
}

/// What became of an effect whose deadline passed, or whose result was lost.
/// The machine is always told; the driver never tries again.
///
/// ```text
///   queued ──(deadline reached)──────────────► NotStarted   nothing happened
///   queued ──► performing ──(returns late)───► InDoubt      may have happened
///                        └──(never returns)──► InDoubt      may have happened
/// ```
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Lapsed<Input> {
    /// It was never performed.
    NotStarted {
        /// The effect.
        id: EffectId,
    },
    /// It was performed and the deadline passed, or the host died while doing
    /// it. Only a person may decide to do it again.
    InDoubt {
        /// The effect.
        id: EffectId,
        /// The result that came back too late, if one came back at all. It is
        /// evidence for the person; it is not a result in time.
        late: Option<Box<Input>>,
    },
}

/// A state machine that does no I/O.
pub trait Machine {
    /// Commands, effect results and timer ticks.
    type Input;
    /// Work the host is asked to do.
    type Effect: Timed;
    /// Things the host is told.
    type Event;

    /// The input that reports a lapsed effect. Required, so that no machine
    /// forgets to decide what a timeout means.
    fn lapsed(lapsed: Lapsed<Self::Input>) -> Self::Input;

    /// Reacts to one input. Must not block, sleep, read a clock or call a
    /// port: everything it wants goes into `out`. A timer input may arrive
    /// early or when nothing is due, so a machine compares `now` itself.
    fn handle(
        &mut self,
        input: Self::Input,
        now: Ticks,
        out: &mut Outbox<Self::Effect, Self::Event>,
    );
}

/// What a machine asked for and said, waiting for the host to take it.
///
/// One outbox lives as long as its machine, so ids are never reused.
pub struct Outbox<Effect, Event> {
    last_id: u64,
    effects: VecDeque<(EffectId, Effect)>,
    events: Vec<Event>,
    wake: Option<Ticks>,
    /// Whether the last thing [`run_blocking`] did was to deliver a due timer
    /// while an effect was waiting. It lives here, not in the loop, so that a
    /// host which lends a few steps at a time still gets its turns.
    timer_jumped: bool,
    /// The effect [`run_blocking`] is performing. Still set on the next call
    /// only if the host died in the middle, so the doubt is not forgotten.
    in_flight: Option<EffectId>,
}

impl<Effect, Event> Default for Outbox<Effect, Event> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Effect, Event> Outbox<Effect, Event> {
    /// An empty outbox.
    pub fn new() -> Self {
        Self::starting_after(0)
    }

    /// An empty outbox whose next id is `last + 1`.
    pub fn starting_after(last: u64) -> Self {
        Outbox {
            last_id: last.min(MAX_EFFECT_ID),
            effects: VecDeque::new(),
            events: Vec::new(),
            wake: None,
            timer_jumped: false,
            in_flight: None,
        }
    }

    /// Asks the host to do `effect`; the result will carry the returned id.
    ///
    /// # Panics
    ///
    /// After [`MAX_EFFECT_ID`] effects, which at a million a second is 285
    /// years. Reusing an id could pair a result with the wrong request, and
    /// for a printer that is worse than stopping.
    pub fn effect(&mut self, effect: Effect) -> EffectId {
        assert!(self.last_id < MAX_EFFECT_ID, "effect ids exhausted");
        self.last_id += 1;
        let id = EffectId(self.last_id);
        self.effects.push_back((id, effect));
        id
    }

    /// Tells the host something. Events keep their order.
    pub fn event(&mut self, event: Event) {
        self.events.push(event);
    }

    /// Asks for a timer input no later than `at`. The earliest request wins
    /// and stays until it is taken.
    pub fn wake_at(&mut self, at: Ticks) {
        self.wake = Some(self.wake.map_or(at, |w| w.min(at)));
    }

    /// The oldest effect not yet taken.
    pub fn next_effect(&mut self) -> Option<(EffectId, Effect)> {
        self.effects.pop_front()
    }

    /// Removes the oldest queued effect whose deadline has been reached at
    /// `now`, wherever it is in the queue. It must not be performed; tell the
    /// machine [`Lapsed::NotStarted`].
    ///
    /// A host that takes effects itself, instead of using [`run_blocking`],
    /// calls this before [`Outbox::next_effect`] and watches the deadlines of
    /// the effects it has taken.
    pub fn take_expired(&mut self, now: Ticks) -> Option<(EffectId, Effect)>
    where
        Effect: Timed,
    {
        let late = |(_, e): &(EffectId, Effect)| Wait::Until(e.deadline()).is_expired(now);
        let at = self.effects.iter().position(late)?;
        self.effects.remove(at)
    }

    /// All effects not yet taken, oldest first.
    pub fn take_effects(&mut self) -> Vec<(EffectId, Effect)> {
        self.effects.drain(..).collect()
    }

    /// All events not yet taken, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        core::mem::take(&mut self.events)
    }

    /// The pending wake-up time, left in place.
    pub fn wake(&self) -> Option<Ticks> {
        self.wake
    }

    /// Removes and returns the pending wake-up time.
    pub fn take_wake(&mut self) -> Option<Ticks> {
        self.wake.take()
    }
}

/// The host side of [`run_blocking`]: the errand runner.
///
/// This crate knows nothing about printers or HTTP, so the host says how an
/// effect is performed and how its result becomes an input. `host-ports`
/// provides the driver for the six real ports.
pub trait Driver<M: Machine> {
    /// The current instant, from a clock that never goes back.
    fn now(&mut self) -> Ticks;
    /// Performs one effect, blocking, and returns its result as an input. It
    /// should give up at the effect's deadline: the loop cannot interrupt it,
    /// only mark what comes back late as [`Lapsed::InDoubt`].
    fn perform(&mut self, id: EffectId, effect: M::Effect) -> M::Input;
    /// Waits until `at` (or gives up trying) and returns the timer input.
    /// If the clock has not reached `at` by then, [`run_blocking`] keeps the
    /// wake-up pending and asks again, within its step budget.
    fn wait_until(&mut self, at: Ticks) -> M::Input;
    /// Delivers one event.
    fn event(&mut self, event: M::Event);
}

/// Why [`run_blocking`] returned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// Nothing left to do: no effect pending or unreported, and no wake-up
    /// asked for.
    Idle,
    /// The step budget ran out. Undelivered effects stay in the outbox.
    OutOfSteps,
}

/// Runs `machine` on the calling thread until it has nothing left to ask for,
/// or until it has handled `max_steps` inputs.
///
/// The order, each time round:
///
/// | waiting                  | next input                        |
/// |--------------------------|-----------------------------------|
/// | an effect the host died in | [`Lapsed::InDoubt`], no result  |
/// | else a wake-up now due \* | the timer                         |
/// | else a queued effect past its deadline | [`Lapsed::NotStarted`] |
/// | else an effect           | its result, or [`Lapsed::InDoubt`] if it came back at or after the deadline |
/// | else a wake-up           | wait for it, then the timer       |
/// | else nothing             | return [`End::Idle`]              |
///
/// \* A due wake-up and a waiting effect **take turns**: after a timer that
/// went ahead of an effect, the effect goes next. A machine that asks to be
/// woken "now" on every turn would otherwise keep its own effects waiting for
/// ever. So a due timer is late by at most one effect, and an effect by at
/// most one timer.
///
/// A wait that returns before the instant asked for does not use up the
/// wake-up: the machine hears the early timer, and another follows.
///
/// The budget is what makes this loop bounded even if a machine spins or the
/// clock stops.
pub fn run_blocking<M: Machine, D: Driver<M> + ?Sized>(
    machine: &mut M,
    driver: &mut D,
    out: &mut Outbox<M::Effect, M::Event>,
    first: M::Input,
    max_steps: usize,
) -> End {
    let mut input = first;
    for step in 1..=max_steps {
        let now = driver.now();
        machine.handle(input, now, out);
        for event in out.take_events() {
            driver.event(event);
        }
        // Do not perform an effect whose result nobody will be handed.
        if step == max_steps {
            let idle = out.effects.is_empty() && out.wake.is_none() && out.in_flight.is_none();
            return if idle { End::Idle } else { End::OutOfSteps };
        }
        let now = driver.now();
        let due = out.wake.is_some_and(|at| at <= now);
        let effects_turn = out.timer_jumped && !out.effects.is_empty();
        input = if let Some(id) = out.in_flight.take() {
            M::lapsed(Lapsed::InDoubt { id, late: None })
        } else if due && !effects_turn {
            out.wake = None;
            out.timer_jumped = !out.effects.is_empty();
            driver.wait_until(now)
        } else if let Some((id, _)) = out.take_expired(now) {
            out.timer_jumped = false;
            M::lapsed(Lapsed::NotStarted { id })
        } else if let Some((id, effect)) = out.next_effect() {
            out.timer_jumped = false;
            let deadline = Wait::Until(effect.deadline());
            out.in_flight = Some(id);
            let result = driver.perform(id, effect);
            out.in_flight = None;
            if deadline.is_expired(driver.now()) {
                let late = Some(Box::new(result));
                M::lapsed(Lapsed::InDoubt { id, late })
            } else {
                result
            }
        } else if let Some(at) = out.take_wake() {
            let timer = driver.wait_until(at);
            // The driver gave up early: the wake-up is still owed.
            if driver.now() < at {
                out.wake_at(at);
            }
            timer
        } else {
            return End::Idle;
        };
    }
    End::OutOfSteps
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
