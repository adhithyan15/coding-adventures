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
//! lives in another crate.
//!
//! **A shell driver gets none of [`run_blocking`]'s guarantees from this
//! crate.** It takes effects by hand ([`Outbox::next_effect`]), which checks
//! no deadline, records nothing in flight and has no recovery: it must supply
//! its own deadlines, its own report of an effect in doubt and its own
//! handling of a step that unwound.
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
//!     fn event(&mut self, event: &u32) { self.0.push(*event) }
//! }
//!
//! let mut host = Host(Vec::new());
//! let mut first = Some(Input::Start);
//! let end = run_blocking(&mut Doubler, &mut host, &mut Outbox::new(), &mut first, 10);
//! assert_eq!((end, host.0), (End::Idle, vec![42]));
//! ```

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use mono_clock::{Ticks, Wait};
use state_machine::table::{ErrorOf, TableRun, TableSpec};

// The unit tests that switch on a deliberate defect of the loop live in the
// crate, under `cfg(test)`, so that no build of a dependent can reach one.
#[cfg(test)]
extern crate self as effect_machine;
#[cfg(test)]
mod properties;
#[cfg(test)]
mod sweep;
#[cfg(test)]
mod test_support;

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
///   queued by a step that unwound ───────────► Abandoned    nothing happened
///   queued, then cancelled by a step ────────► Cancelled    nothing happened
///   queued ──► performing ──(returns late)───► InDoubt      may have happened
///                        └──(unwinds, caught)► InDoubt      may have happened
///   result ──► handle unwinds ───────────────► InDoubt      may have happened
///   command ──► handle unwinds ──────────────► CommandLost  not replayed
/// ```
///
/// **This is memory, not a journal.** The last row holds only for a panic the
/// host catches while keeping the same [`Outbox`]. A process crash, an abort
/// or a power cut loses the outbox and every report in it. A caller that must
/// survive those writes a durable `Began` record before an effect and `Ended`
/// after it (PRN32 I-1), maps a restored "sending" state to in doubt, never to
/// queued, and restores ids with [`Outbox::starting_after`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Lapsed<Input> {
    /// It was never performed.
    NotStarted {
        /// The effect.
        id: EffectId,
    },
    /// The [`Machine::handle`] that asked for it did not return, so it was
    /// never performed. Do not ask again on your own: the machine's state may
    /// be half updated, and the input it was handling may come again. A person
    /// decides.
    Abandoned {
        /// The effect.
        id: EffectId,
    },
    /// The machine cancelled it with [`Outbox::cancel`]; it was never
    /// performed. Do not ask again on your own.
    Cancelled {
        /// The effect.
        id: EffectId,
    },
    /// The step handling a command (`first`) did not return. The command is
    /// not replayed, and it may have been the one that was to cancel queued
    /// effects: the machine hears this before any of them is performed.
    CommandLost,
    /// It was performed and the deadline passed, or its result was lost to
    /// an unwind. Only a person may decide to do it again.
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
    ///
    /// **A step commits when `handle` returns.** If it panics and the host
    /// catches it, nothing the call queued with `out` is performed; each such
    /// effect is reported [`Lapsed::Abandoned`]. A report it was handling is
    /// given again, with the machine's own state possibly half updated; a
    /// result it was handling comes again as [`Lapsed::InDoubt`]; a timer is
    /// given again, and a command is reported [`Lapsed::CommandLost`]. Nothing
    /// queued before is performed until the machine has had that input.
    ///
    /// Nothing in `self` is rolled back, so change your own state only **after**
    /// queuing and cancelling: then a torn step is met in the state it started
    /// from.
    fn handle(
        &mut self,
        input: Self::Input,
        now: Ticks,
        out: &mut Outbox<Self::Effect, Self::Event>,
    );
}

/// Where [`run_blocking`] is. Anything but `Idle` on entry means the last call
/// unwound, and says exactly what was lost.
#[derive(Clone, Copy)]
enum Phase {
    Idle,
    /// Inside [`Driver::perform`], or reading the clock right after it.
    Performing(EffectId),
    /// Making the input and running [`Machine::handle`]. `mark` is the last id
    /// issued before: what is queued above it belongs to this step.
    Handling {
        mark: u64,
        source: Source,
    },
}

/// Where the input of the step being handled came from, and so what is still
/// owed if the step is torn.
#[derive(Clone, Copy)]
enum Source {
    /// The caller's `first`. Already taken: a torn one is not replayed.
    First,
    /// A timer for the wake-up at this instant, which is owed again.
    Timer(Ticks),
    /// The front of the owed reports, which stays there until the commit.
    Owed,
    /// The result of this effect, which becomes a report of doubt.
    Performed(EffectId),
}

/// Why an effect has no result to hand over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    NotStarted,
    InDoubt,
    Abandoned,
    Cancelled,
    /// Not about an effect: the step handling `first` was torn. Its range is
    /// the id 0, which is never issued.
    CommandLost,
}

/// Reports owed to the machine for the ids `first..=last`, all with one
/// outcome. A range, so that a step torn over and over costs no memory.
#[derive(Clone, Copy)]
struct Owed {
    first: u64,
    last: u64,
    outcome: Outcome,
}

/// A deliberate defect of the loop, for the negative controls in the unit
/// tests. Outside them nothing can switch one on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
enum Flaw {
    DueFirst,
    ForgetsEarly,
    SkipsExpired,
    AcceptsLate,
    ExtraStep,
    PopOwedEarly,
    AcceptAfterDeliver,
    ClearWakeBeforeWait,
    KeepAboveMark,
    ForgetsCommand,
    ForgetsTornTimer,
    CancelAtOnce,
    CancelIgnored,
}

/// What a machine asked for and said, waiting for the host to take it.
///
/// One outbox lives as long as its machine, so ids are never reused. It is
/// also the driver's memory between calls: see [`run_blocking`].
pub struct Outbox<Effect, Event> {
    last_id: u64,
    effects: VecDeque<(EffectId, Effect)>,
    events: VecDeque<Event>,
    wake: Option<Ticks>,
    /// Whether the last thing [`run_blocking`] did was to deliver a due timer
    /// while an effect was waiting. It lives here, not in the loop, so that a
    /// host which lends a few steps at a time still gets its turns.
    timer_jumped: bool,
    phase: Phase,
    owed: VecDeque<Owed>,
    accepted: u64,
    torn: u64,
    /// Ids the running step has cancelled; applied only if it commits.
    cancelling: Vec<EffectId>,
    /// The timer of a torn step, to be given again before anything else.
    retimer: Option<Ticks>,
    /// A step unwound and the next call has not yet sorted out what it left.
    unwound: bool,
    /// The defect under test, if any.
    #[cfg(test)]
    flaw: Option<Flaw>,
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
            events: VecDeque::new(),
            wake: None,
            timer_jumped: false,
            phase: Phase::Idle,
            owed: VecDeque::new(),
            accepted: 0,
            torn: 0,
            cancelling: Vec::new(),
            retimer: None,
            unwound: false,
            #[cfg(test)]
            flaw: None,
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
        self.events.push_back(event);
    }

    /// Asks for a timer input no later than `at`. The earliest request wins
    /// and stays until it is taken.
    pub fn wake_at(&mut self, at: Ticks) {
        self.wake = Some(self.wake.map_or(at, |w| w.min(at)));
    }

    /// Cancels a queued effect: it will not be performed, and it is reported
    /// [`Lapsed::Cancelled`]. Returns whether `id` was there to cancel (an
    /// effect already performed, or already cancelled, is not).
    ///
    /// Called from [`Machine::handle`] it is part of the step: it takes effect
    /// when `handle` returns, and a step that unwinds cancels nothing. Refused
    /// while what an unwound call left has not been sorted out.
    pub fn cancel(&mut self, id: EffectId) -> bool {
        let queued = self.effects.iter().any(|(other, _)| *other == id);
        if self.unwound || !queued || self.cancelling.contains(&id) {
            return false;
        }
        match self.phase {
            Phase::Performing(_) => return false,
            Phase::Handling { .. } if !self.has(Flaw::CancelAtOnce) => self.cancelling.push(id),
            _ => {
                self.cancelling.push(id);
                drop(self.apply_cancels());
            }
        }
        true
    }

    /// Moves the cancelled effects to the owed reports and returns their
    /// payloads, so that they are dropped after every field is written.
    fn apply_cancels(&mut self) -> Vec<Effect> {
        let mut ids = core::mem::take(&mut self.cancelling);
        ids.sort_unstable();
        let mut payloads = Vec::with_capacity(ids.len());
        for id in ids {
            let at = self.effects.iter().position(|(other, _)| *other == id);
            if let Some((_, effect)) = at.and_then(|at| self.effects.remove(at)) {
                self.owe(id.0, id.0, Outcome::Cancelled);
                payloads.push(effect);
            }
        }
        payloads
    }

    /// Takes the oldest queued effect, **by hand**: for testing a machine
    /// without a driver. An effect taken this way is outside every guarantee
    /// of [`run_blocking`]: no deadline is checked and it is never reported.
    ///
    /// Gives nothing while a step is running or torn, so that what a torn
    /// step queued cannot be performed.
    pub fn next_effect(&mut self) -> Option<(EffectId, Effect)> {
        match self.phase {
            Phase::Idle => self.effects.pop_front(),
            _ => None,
        }
    }

    /// All queued effects, oldest first, **by hand**: the same warning as
    /// [`Outbox::next_effect`].
    pub fn take_effects(&mut self) -> Vec<(EffectId, Effect)> {
        core::iter::from_fn(|| self.next_effect()).collect()
    }

    /// How many effects are queued and not yet taken.
    pub fn queued_effects(&self) -> usize {
        self.effects.len()
    }

    /// How many `first` inputs [`run_blocking`] has had handled to the end.
    pub fn accepted(&self) -> u64 {
        self.accepted
    }

    /// How many steps did not return: the machine, or the making of its input,
    /// unwound.
    pub fn torn_steps(&self) -> u64 {
        let now = matches!(self.phase, Phase::Handling { .. });
        self.torn + u64::from(now)
    }

    /// How many lapse reports the machine has not yet handled. What the last
    /// call lost to an unwind is added when the next call starts.
    pub fn owed_reports(&self) -> u64 {
        self.owed.iter().map(|o| o.last - o.first + 1).sum()
    }

    /// All events not yet taken, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        core::mem::take(&mut self.events).into()
    }

    /// How many events are still waiting to be delivered. More than zero
    /// after [`run_blocking`] unwound means the sink is stuck.
    pub fn pending_events(&self) -> usize {
        self.events.len()
    }

    /// The pending wake-up time, left in place.
    pub fn wake(&self) -> Option<Ticks> {
        self.wake
    }

    /// Removes and returns the pending wake-up time.
    pub fn take_wake(&mut self) -> Option<Ticks> {
        self.wake.take()
    }

    fn has(&self, flaw: Flaw) -> bool {
        #[cfg(test)]
        return self.flaw == Some(flaw);
        #[cfg(not(test))]
        {
            let _ = flaw;
            false
        }
    }

    fn owe(&mut self, first: u64, last: u64, outcome: Outcome) {
        match self.owed.back_mut() {
            Some(o) if o.outcome == outcome && o.last + 1 == first => o.last = last,
            _ => self.owed.push_back(Owed {
                first,
                last,
                outcome,
            }),
        }
    }

    fn owe_first(&mut self, id: EffectId, outcome: Outcome) {
        self.owed.push_front(Owed {
            first: id.0,
            last: id.0,
            outcome,
        });
    }

    fn settle_one(&mut self) {
        if let Some(front) = self.owed.front_mut() {
            if front.first < front.last {
                front.first += 1;
            } else {
                self.owed.pop_front();
            }
        }
    }

    /// Turns what an unwound call left behind into what is now owed.
    /// [`run_blocking`] does this on entry; a caller does it to
    /// [`cancel`](Outbox::cancel) by hand before calling again. It does nothing
    /// when nothing unwound, in particular from inside [`Machine::handle`].
    /// It calls nobody until every field is written.
    pub fn recover(&mut self) {
        if matches!(self.phase, Phase::Handling { .. }) && !self.unwound {
            return;
        }
        // What a torn step cancelled is not cancelled.
        self.cancelling.clear();
        self.unwound = false;
        match core::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Idle => {}
            Phase::Performing(id) => self.owe_first(id, Outcome::InDoubt),
            Phase::Handling { mark, source } => {
                self.torn += 1;
                let mark = if self.has(Flaw::KeepAboveMark) {
                    MAX_EFFECT_ID
                } else {
                    mark
                };
                let abandoned = self.abandon_above(mark);
                match source {
                    Source::Timer(at) => {
                        self.wake_at(at);
                        if !self.has(Flaw::ForgetsTornTimer) {
                            self.retimer = Some(at);
                        }
                    }
                    Source::Performed(id) => self.owe_first(id, Outcome::InDoubt),
                    Source::First if !self.has(Flaw::ForgetsCommand) => {
                        self.owe_first(EffectId(0), Outcome::CommandLost);
                    }
                    Source::Owed | Source::First => {}
                }
                // A payload's `Drop` is the caller's code: it runs last.
                drop(abandoned);
            }
        }
    }

    /// Moves what was queued after id `mark` to the owed reports, as
    /// [`Lapsed::Abandoned`], and returns the payloads so that they are
    /// dropped after every field is written.
    fn abandon_above(&mut self, mark: u64) -> Option<VecDeque<(EffectId, Effect)>> {
        // Ids only grow along the queue, so they are its tail.
        let at = self.effects.iter().position(|(id, _)| id.0 > mark)?;
        let queue = self.effects.split_off(at);
        if let (Some((low, _)), Some((high, _))) = (queue.front(), queue.back()) {
            self.owe(low.0, high.0, Outcome::Abandoned);
        }
        Some(queue)
    }

    /// Moves the oldest queued effect whose deadline has been reached at `now`
    /// to the owed reports, and returns it to be dropped.
    fn expire(&mut self, now: Ticks) -> Option<Effect>
    where
        Effect: Timed,
    {
        if self.has(Flaw::SkipsExpired) {
            return None;
        }
        let late = |(_, e): &(EffectId, Effect)| Wait::Until(e.deadline()).is_expired(now);
        let at = self.effects.iter().position(late)?;
        let (id, effect) = self.effects.remove(at)?;
        self.owe(id.0, id.0, Outcome::NotStarted);
        Some(effect)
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
    /// Delivers one event. It stays in the outbox until this returns, so one
    /// whose delivery unwinds is offered again: delivery is at least once.
    fn event(&mut self, event: &M::Event);
}

/// Why [`run_blocking`] returned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// Nothing left to do: `first` is gone, no effect is queued or unreported,
    /// every event is delivered and no wake-up is asked for.
    Idle,
    /// The step budget ran out. What is left stays in the outbox (and in
    /// `first`, if it was not reached).
    OutOfSteps,
}

/// What one turn of the loop has ready to hand over.
enum Turn<Input> {
    /// The caller's `first`, still in its `Option`.
    First,
    /// The front of the owed reports.
    Report,
    /// A timer input, or a result that came in time.
    Ready(Input),
    /// A result that came at or after the deadline.
    Late(EffectId, Input),
}

/// Runs `machine` on the calling thread until it has nothing left to ask for,
/// or until it has handled `max_steps` inputs.
///
/// Each turn delivers the waiting events, picks **one** input and hands it to
/// the machine:
///
/// | waiting                  | input                             |
/// |--------------------------|-----------------------------------|
/// | the timer of a torn step | the timer                         |
/// | else a lapse not yet handled | [`Lapsed`]                    |
/// | else `first`             | `first`                           |
/// | else a wake-up now due \* | the timer                         |
/// | else a queued effect past its deadline | [`Lapsed::NotStarted`] |
/// | else an effect           | its result, or [`Lapsed::InDoubt`] if it came back at or after the deadline |
/// | else a wake-up           | wait for it, then the timer       |
/// | else nothing             | return [`End::Idle`]              |
///
/// \* A due wake-up and a waiting effect **take turns**: after a timer that
/// went ahead of an effect, the effect goes next. A machine that asks to be
/// woken "now" on every turn would otherwise keep its own effects waiting for
/// ever. A wait that returns before the instant asked for does not use up the
/// wake-up.
///
/// The budget is what makes this loop bounded even if a machine spins or the
/// clock stops.
///
/// ## A step commits when `handle` returns
///
/// If anything panics and the host catches it and calls again with the same
/// outbox, the call first works out what was lost, from the outbox alone:
///
/// | unwound during | then |
/// |---|---|
/// | `perform`, or the clock after it | the effect is [`Lapsed::InDoubt`] |
/// | `handle` | what it queued is [`Lapsed::Abandoned`], never performed; what it cancelled stays queued |
/// | ... handling a result | and that effect is [`Lapsed::InDoubt`] |
/// | ... handling a report | and the report is given again |
/// | ... handling a timer | and the timer is given again, before any report, `first` or effect |
/// | ... handling `first` | and `first` is gone, not accepted; the machine hears [`Lapsed::CommandLost`] |
/// | the event sink | the event is offered again (at least once) |
///
/// **`first`** tells the caller which of three things happened, after a return
/// or an unwind alike:
///
/// | `first` | [`Outbox::accepted`] | meaning |
/// |---|---|---|
/// | `Some` | unchanged | not touched: it may be sent again |
/// | `None` | one more | handled to the end: never send it again |
/// | `None` | unchanged | torn (see [`Outbox::torn_steps`]): a person decides |
pub fn run_blocking<M: Machine, D: Driver<M> + ?Sized>(
    machine: &mut M,
    driver: &mut D,
    out: &mut Outbox<M::Effect, M::Event>,
    first: &mut Option<M::Input>,
    max_steps: usize,
) -> End {
    out.recover();
    let budget = max_steps.saturating_add(usize::from(out.has(Flaw::ExtraStep)));
    let mut uncounted = 0;
    for _ in 0..budget {
        deliver(driver, out);
        out.accepted += core::mem::take(&mut uncounted);
        let (source, now, turn) = loop {
            if let Some(at) = out.retimer {
                out.timer_jumped = !out.effects.is_empty();
                let before = driver.now();
                let timer = wait(driver, out, before);
                break (Source::Timer(at), driver.now(), Turn::Ready(timer));
            }
            if !out.owed.is_empty() {
                break (Source::Owed, driver.now(), Turn::Report);
            }
            if first.is_some() {
                break (Source::First, driver.now(), Turn::First);
            }
            let before = driver.now();
            let due = out.wake.filter(|&at| at <= before);
            let effects_turn = out.timer_jumped && !out.effects.is_empty();
            if let Some(at) = due.filter(|_| !effects_turn || out.has(Flaw::DueFirst)) {
                out.timer_jumped = !out.effects.is_empty();
                let timer = wait(driver, out, before);
                break (Source::Timer(at), driver.now(), Turn::Ready(timer));
            }
            if let Some(expired) = out.expire(before) {
                out.timer_jumped = false;
                drop(expired);
                continue;
            }
            if let Some(deadline) = out.effects.front().map(|(_, e)| e.deadline()) {
                if let Some((id, effect)) = out.effects.pop_front() {
                    out.timer_jumped = false;
                    out.phase = Phase::Performing(id);
                    let result = driver.perform(id, effect);
                    let now = driver.now();
                    let late = Wait::Until(deadline).is_expired(now);
                    let turn = if late && !out.has(Flaw::AcceptsLate) {
                        Turn::Late(id, result)
                    } else {
                        Turn::Ready(result)
                    };
                    break (Source::Performed(id), now, turn);
                }
            }
            let Some(at) = out.wake else {
                return End::Idle;
            };
            let timer = wait(driver, out, at);
            break (Source::Timer(at), driver.now(), Turn::Ready(timer));
        };
        // One write: from here the wake-up, if reached, is this step's.
        if let Source::Timer(at) = source {
            if now >= at || out.has(Flaw::ForgetsEarly) {
                out.wake = None;
            }
        }
        let mark = out.last_id;
        out.phase = Phase::Handling { mark, source };
        let step = Unwinding(&mut *out);
        let input = match turn {
            Turn::First => first.take(),
            // The report stays owed while the caller's `lapsed` runs.
            Turn::Report => step.0.owed.front().map(|owed| {
                let id = EffectId(owed.first);
                M::lapsed(match owed.outcome {
                    Outcome::NotStarted => Lapsed::NotStarted { id },
                    Outcome::InDoubt => Lapsed::InDoubt { id, late: None },
                    Outcome::Abandoned => Lapsed::Abandoned { id },
                    Outcome::Cancelled => Lapsed::Cancelled { id },
                    Outcome::CommandLost => Lapsed::CommandLost,
                })
            }),
            Turn::Ready(input) => Some(input),
            Turn::Late(id, result) => Some(M::lapsed(Lapsed::InDoubt {
                id,
                late: Some(Box::new(result)),
            })),
        };
        if step.0.has(Flaw::PopOwedEarly) && matches!(source, Source::Owed) {
            step.0.settle_one();
        }
        if let Some(input) = input {
            machine.handle(input, now, &mut *step.0);
        }
        // It returned: nothing unwound.
        core::mem::forget(step);
        // The commit: field writes only.
        out.phase = Phase::Idle;
        if matches!(source, Source::Timer(_)) {
            out.retimer = None;
        }
        match source {
            Source::First if out.has(Flaw::AcceptAfterDeliver) => uncounted = 1,
            Source::First => out.accepted += 1,
            Source::Owed if !out.has(Flaw::PopOwedEarly) => out.settle_one(),
            _ => {}
        }
        if out.has(Flaw::CancelIgnored) {
            out.cancelling.clear();
        }
        // Writes first; the cancelled payloads are dropped last.
        drop(out.apply_cancels());
    }
    deliver(driver, out);
    out.accepted += uncounted;
    let settled = out.effects.is_empty() && out.owed.is_empty() && out.wake.is_none();
    let settled = settled && out.retimer.is_none();
    if settled && first.is_none() {
        End::Idle
    } else {
        End::OutOfSteps
    }
}

/// Marks the outbox if the step being handled unwinds, which only a `Drop`
/// can see.
struct Unwinding<'a, Effect, Event>(&'a mut Outbox<Effect, Event>);

impl<Effect, Event> Drop for Unwinding<'_, Effect, Event> {
    fn drop(&mut self) {
        self.0.unwound = true;
    }
}

/// [`Driver::wait_until`], with the wake-up left in place while it runs.
fn wait<M: Machine, D: Driver<M> + ?Sized>(
    driver: &mut D,
    out: &mut Outbox<M::Effect, M::Event>,
    until: Ticks,
) -> M::Input {
    if out.has(Flaw::ClearWakeBeforeWait) {
        out.wake = None;
    }
    driver.wait_until(until)
}

/// Delivers the waiting events in order, keeping each until the sink returns.
fn deliver<M: Machine, D: Driver<M> + ?Sized>(
    driver: &mut D,
    out: &mut Outbox<M::Effect, M::Event>,
) {
    while let Some(event) = out.events.front() {
        driver.event(event);
        out.events.pop_front();
    }
}

// --- TableMachine -----------------------------------------------------------
// Kept in this file on purpose: the effect certificate lists the `pub fn`s of
// `src/lib.rs` only, so anything public elsewhere would go uncertified.

/// What a crate supplies beside its table: the extended data and the functions
/// behind the event, guard and effect names.
pub trait TableData<T: TableSpec>: Sized {
    /// The machine's input.
    type Input;
    /// Work the host is asked to do.
    type Effect: Timed;
    /// Things the host is told.
    type Event;

    /// Called first with every input and its instant, so guards and effects
    /// can see the time without reading a clock.
    fn arrived(&mut self, _input: &Self::Input, _now: Ticks) {}

    /// The input that reports a lapsed effect (see [`Machine::lapsed`]).
    fn lapsed(lapsed: Lapsed<Self::Input>) -> Self::Input;

    /// The table event this input stands for.
    fn event(input: &Self::Input) -> T::Event;

    /// The function behind a guard name.
    fn guard(name: T::Guard) -> fn(&Self, &Self::Input) -> bool;

    /// The function behind an effect name.
    #[allow(clippy::type_complexity)]
    fn effect(
        name: T::Effect,
    ) -> fn(&mut Self, &Self::Input, &mut Outbox<Self::Effect, Self::Event>);

    /// The table did not move: say what that means here. There is no default,
    /// so an input is never dropped without a decision.
    fn rejected(
        &mut self,
        error: ErrorOf<T>,
        input: &Self::Input,
        out: &mut Outbox<Self::Effect, Self::Event>,
    );
}

/// A compiled table, its data, and nothing else, driven as a [`Machine`].
///
/// A control machine's states live in a definition (PRN32 section 6A), compiled
/// to a static table. What is left for a crate to write is small:
///
/// ```text
///   input ──► event()  ──► table: first row whose guard() holds
///                              │ new state
///                              ▼
///                          effect() of each name, writing into the Outbox
///                              │ all returned
///                              ▼
///                          the state moves
/// ```
///
/// **A torn step leaves the table in its old state**, so the input given again
/// (see [`Machine::handle`]) takes the same row and can cancel again. Changes
/// an effect function made to the data are *not* undone: change the data only
/// after queuing and cancelling.
///
/// **A caller of `handle` that is not [`run_blocking`]** (a shell) may catch a
/// panic and call again with the same machine and outbox: what the torn call
/// queued is then withdrawn first (owed as [`Lapsed::Abandoned`]), not queued
/// twice. Until that call those effects are still queued, so take none after a
/// panic before handling again. Events it queued stay, and what it cancelled
/// stays cancelled.
///
/// There is no hand-written `match` on states. Because `State`, `Guard` and
/// `Effect` are enums, one exhaustive `match` in `guard` and in `effect` gives
/// each name exactly one function, and the compiler says so if one is missing.
///
/// ```
/// use effect_machine::{Lapsed, Machine, Outbox, TableData, TableMachine, Timed};
/// use mono_clock::Ticks;
/// use state_machine::table::{ErrorOf, Row, Symbol, Table, TableSpec};
///
/// // Normally generated from a `.states.toml` by the source compiler.
/// #[derive(Clone, Copy, PartialEq, Eq, Debug)]
/// enum State { Off, On }
/// impl Symbol for State {
///     const ALL: &'static [Self] = &[State::Off, State::On];
///     fn name(self) -> &'static str { match self { State::Off => "off", State::On => "on" } }
/// }
/// #[derive(Clone, Copy, PartialEq, Eq, Debug)]
/// enum Name { Press }
/// impl Symbol for Name {
///     const ALL: &'static [Self] = &[Name::Press];
///     fn name(self) -> &'static str { "press" }
/// }
/// const TABLE: Table<State, Name, Name, Name> = Table {
///     name: "lamp",
///     initial: State::Off,
///     final_states: &[],
///     rows: &[Row { from: State::Off, on: Name::Press, guard: None, to: State::On,
///                   effects: &[Name::Press] }],
///     refusals: &[(State::On, Name::Press)],
/// };
/// struct Lamp;
/// impl TableSpec for Lamp {
///     type State = State; type Event = Name; type Guard = Name; type Effect = Name;
///     const TABLE: &'static Table<State, Name, Name, Name> = &TABLE;
/// }
///
/// struct Light(Ticks);
/// impl Timed for Light {
///     fn deadline(&self) -> Ticks { self.0 }
/// }
/// struct Count(u32);
/// impl TableData<Lamp> for Count {
///     type Input = ();
///     type Effect = Light;
///     type Event = ();
///     fn lapsed(_: Lapsed<()>) {}
///     fn event(_: &()) -> Name { Name::Press }
///     fn guard(_: Name) -> fn(&Self, &()) -> bool { |_, _| true }
///     fn effect(_: Name) -> fn(&mut Self, &(), &mut Outbox<Light, ()>) {
///         |count, _, out| { count.0 += 1; out.effect(Light(Ticks(1_000))); }
///     }
///     fn rejected(&mut self, _: ErrorOf<Lamp>, _: &(), _: &mut Outbox<Light, ()>) {}
/// }
///
/// let mut machine = TableMachine::<Lamp, _>::new(Count(0));
/// let mut out = Outbox::new();
/// machine.handle((), Ticks(0), &mut out);
/// assert_eq!((machine.state(), machine.data().0, out.take_effects().len()), (State::On, 1, 1));
/// ```
///
/// Leaving a name without a function does not compile (check 3, "closed"):
///
/// ```compile_fail
/// use effect_machine::{Lapsed, Machine, Outbox, TableData, TableMachine, Timed};
/// use mono_clock::Ticks;
/// use state_machine::table::{ErrorOf, Row, Symbol, Table, TableSpec};
///
/// // Normally generated from a `.states.toml` by the source compiler.
/// #[derive(Clone, Copy, PartialEq, Eq, Debug)]
/// enum State { Off, On }
/// impl Symbol for State {
///     const ALL: &'static [Self] = &[State::Off, State::On];
///     fn name(self) -> &'static str { match self { State::Off => "off", State::On => "on" } }
/// }
/// #[derive(Clone, Copy, PartialEq, Eq, Debug)]
/// enum Name { Press, Release }
/// impl Symbol for Name {
///     const ALL: &'static [Self] = &[Name::Press];
///     fn name(self) -> &'static str { "press" }
/// }
/// const TABLE: Table<State, Name, Name, Name> = Table {
///     name: "lamp",
///     initial: State::Off,
///     final_states: &[],
///     rows: &[Row { from: State::Off, on: Name::Press, guard: None, to: State::On,
///                   effects: &[Name::Press] }],
///     refusals: &[(State::On, Name::Press)],
/// };
/// struct Lamp;
/// impl TableSpec for Lamp {
///     type State = State; type Event = Name; type Guard = Name; type Effect = Name;
///     const TABLE: &'static Table<State, Name, Name, Name> = &TABLE;
/// }
///
/// struct Light(Ticks);
/// impl Timed for Light {
///     fn deadline(&self) -> Ticks { self.0 }
/// }
/// struct Count(u32);
/// impl TableData<Lamp> for Count {
///     type Input = ();
///     type Effect = Light;
///     type Event = ();
///     fn lapsed(_: Lapsed<()>) {}
///     fn event(_: &()) -> Name { Name::Press }
///     fn guard(_: Name) -> fn(&Self, &()) -> bool { |_, _| true }
///     fn effect(name: Name) -> fn(&mut Self, &(), &mut Outbox<Light, ()>) {
///         match name { Name::Press => |_, _, _| {} } // `Release` has no function
///     }
///     fn rejected(&mut self, _: ErrorOf<Lamp>, _: &(), _: &mut Outbox<Light, ()>) {}
/// }
///
/// let mut machine = TableMachine::<Lamp, _>::new(Count(0));
/// let mut out = Outbox::new();
/// machine.handle((), Ticks(0), &mut out);
/// assert_eq!((machine.state(), machine.data().0, out.take_effects().len()), (State::On, 1, 1));
/// ```
pub struct TableMachine<T: TableSpec, D> {
    run: TableRun<T>,
    data: D,
    /// Set while a step runs, and left set if it unwinds.
    handling: Option<Began>,
}

/// What the outbox held when a step began.
#[derive(Clone, Copy)]
struct Began {
    /// The last id issued before.
    mark: u64,
    /// [`Outbox::torn_steps`] then: if it has moved since, [`run_blocking`]
    /// has already sorted the torn step out.
    torn: u64,
}

impl<T: TableSpec, D: TableData<T>> TableMachine<T, D> {
    /// A machine in the table's initial state.
    pub fn new(data: D) -> Self {
        TableMachine {
            run: TableRun::new(),
            data,
            handling: None,
        }
    }

    /// A machine restored from a journal. No guard and no effect runs.
    pub fn resume(state: T::State, data: D) -> Self {
        TableMachine {
            run: TableRun::resume(state),
            data,
            handling: None,
        }
    }

    /// The current state.
    pub fn state(&self) -> T::State {
        self.run.state()
    }

    /// Whether the current state is terminal.
    pub fn is_final(&self) -> bool {
        self.run.is_final()
    }

    /// The extended data.
    pub fn data(&self) -> &D {
        &self.data
    }

    /// The table's running instance, for its trace.
    pub fn run(&self) -> &TableRun<T> {
        &self.run
    }

    /// Keeps the last `limit` steps; zero, the default, keeps none.
    pub fn set_trace_limit(&mut self, limit: usize) {
        self.run.set_trace_limit(limit);
    }
}

impl<T: TableSpec, D: TableData<T>> Machine for TableMachine<T, D> {
    type Input = D::Input;
    type Effect = D::Effect;
    type Event = D::Event;

    fn lapsed(lapsed: Lapsed<D::Input>) -> D::Input {
        D::lapsed(lapsed)
    }

    fn handle(&mut self, input: D::Input, now: Ticks, out: &mut Outbox<D::Effect, D::Event>) {
        // A step that did not return left its effects queued. `run_blocking`
        // withdraws them; a caller of `handle` does not, so do it here rather
        // than queue them twice.
        let began = Began {
            mark: out.last_id,
            torn: out.torn,
        };
        let torn = self.handling.replace(began);
        if let Some(torn) = torn.filter(|torn| torn.torn == out.torn) {
            drop(out.abandon_above(torn.mark));
        }
        // From here `mark` is above anything just withdrawn.
        self.data.arrived(&input, now);
        let data = &self.data;
        let event = D::event(&input);
        // The row is chosen on a copy of the state, so that the machine does
        // not move until every effect function has returned.
        let mut answers = Vec::new();
        let step = TableRun::<T>::resume(self.run.state()).step(event, |name| {
            let answer = D::guard(name)(data, &input);
            answers.push(answer);
            answer
        });
        match step {
            Ok(step) => {
                for &name in step.effects {
                    D::effect(name)(&mut self.data, &input, out);
                }
                // The same row again, from the same answers: guards are not
                // asked twice, since the effects may have changed the data.
                let mut answers = answers.into_iter();
                let taken = self.run.step(event, |_| answers.next() == Some(true));
                debug_assert_eq!(taken.ok(), Some(step));
            }
            Err(error) => self.data.rejected(error, &input, out),
        }
        self.handling = None;
    }
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
