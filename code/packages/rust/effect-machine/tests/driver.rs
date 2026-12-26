//! The outbox contract and the blocking driver's order of work, including what
//! happens when the host misbehaves: a stopped clock and a spinning machine.

use std::time::Duration;

use effect_machine::{
    run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox, Timed, MAX_EFFECT_ID,
};
use mono_clock::{MonoClock, SimClock, Ticks, Wait};

#[derive(Debug, Clone, PartialEq)]
enum Input {
    Go(Vec<u32>),
    Done(EffectId, u32),
    Timer,
    Lapsed(Lapsed<Input>),
}

/// An effect of these tests never runs out of time; deadlines are tested in
/// `deadlines.rs`.
struct Ask(u32);
impl Timed for Ask {
    fn deadline(&self) -> Ticks {
        Ticks(u64::MAX)
    }
}

/// Emits the requested effects, optionally a wake-up, and logs what it hears.
#[derive(Default)]
struct Recorder {
    heard: Vec<(Input, Ticks)>,
    wake: Option<Ticks>,
    spin: bool,
    /// Asks to be woken at once, every time the timer arrives (and re-arms).
    spin_now: bool,
}

impl Machine for Recorder {
    type Input = Input;
    type Effect = Ask;
    type Event = usize;
    fn lapsed(lapsed: Lapsed<Input>) -> Input {
        Input::Lapsed(lapsed)
    }
    fn handle(&mut self, input: Input, now: Ticks, out: &mut Outbox<Ask, usize>) {
        self.heard.push((input.clone(), now));
        match input {
            Input::Go(effects) => {
                for e in effects {
                    out.effect(Ask(e));
                }
                if let Some(at) = self.wake.take() {
                    out.wake_at(at);
                }
            }
            Input::Timer if self.spin => out.wake_at(now.saturating_add(Duration::from_secs(1))),
            Input::Timer if self.spin_now => out.wake_at(now),
            _ => {}
        }
        out.event(self.heard.len());
    }
}

struct Host {
    clock: SimClock,
    /// A stopped clock: waiting does not move time.
    stalled: bool,
    /// How many times `wait_until` gives up before the instant asked for.
    gives_up: u32,
    takes: Duration,
    performed: Vec<u32>,
    events: Vec<usize>,
}

impl Host {
    fn new() -> Self {
        Host {
            clock: SimClock::new(),
            stalled: false,
            gives_up: 0,
            takes: Duration::ZERO,
            performed: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl Driver<Recorder> for Host {
    fn now(&mut self) -> Ticks {
        self.clock.now()
    }
    fn perform(&mut self, id: EffectId, Ask(effect): Ask) -> Input {
        self.performed.push(effect);
        self.clock.advance(self.takes);
        Input::Done(id, effect)
    }
    fn wait_until(&mut self, at: Ticks) -> Input {
        if self.gives_up > 0 {
            self.gives_up -= 1;
        } else if !self.stalled {
            self.clock.advance(at.saturating_since(self.clock.now()));
        }
        Input::Timer
    }
    fn event(&mut self, &event: &usize) {
        self.events.push(event);
    }
}

#[test]
fn ids_count_up_and_effects_and_events_keep_their_order() {
    let mut out: Outbox<&str, u8> = Outbox::default();
    assert_eq!(out.effect("a"), EffectId(1));
    assert_eq!(out.effect("b"), EffectId(2));
    out.event(7);
    out.event(8);
    assert_eq!(out.next_effect(), Some((EffectId(1), "a")));
    assert_eq!(out.take_effects(), vec![(EffectId(2), "b")]);
    assert_eq!(out.take_events(), vec![7, 8]);
    assert!(out.take_events().is_empty());
    assert_eq!(out.effect("c"), EffectId(3), "ids are never reused");
}

#[test]
fn the_earliest_wake_up_wins() {
    let mut out: Outbox<(), ()> = Outbox::new();
    out.wake_at(Ticks(9));
    out.wake_at(Ticks(4));
    out.wake_at(Ticks(6));
    assert_eq!(out.wake(), Some(Ticks(4)));
    assert_eq!(out.take_wake(), Some(Ticks(4)));
    assert_eq!(out.take_wake(), None);
}

#[test]
#[should_panic(expected = "effect ids exhausted")]
fn an_outbox_stops_rather_than_reuse_an_id() {
    let mut out: Outbox<(), ()> = Outbox::starting_after(MAX_EFFECT_ID - 1);
    assert_eq!(out.effect(()), EffectId(MAX_EFFECT_ID));
    out.effect(());
}

#[test]
fn effects_are_performed_oldest_first_then_the_wake_up() {
    let mut m = Recorder {
        wake: Some(Ticks(50)),
        ..Recorder::default()
    };
    let mut host = Host::new();
    let end = run_blocking(
        &mut m,
        &mut host,
        &mut Outbox::new(),
        &mut Some(Input::Go(vec![3, 4])),
        100,
    );
    assert_eq!(end, End::Idle);
    assert_eq!(host.performed, vec![3, 4]);
    let inputs: Vec<Input> = m.heard.iter().map(|(i, _)| i.clone()).collect();
    assert_eq!(
        inputs[1..],
        [
            Input::Done(EffectId(1), 3),
            Input::Done(EffectId(2), 4),
            Input::Timer
        ]
    );
    assert_eq!(m.heard[3].1, Ticks(50));
    assert_eq!(host.events, vec![1, 2, 3, 4]);
}

#[test]
fn a_due_wake_up_goes_before_the_next_effect() {
    let mut m = Recorder {
        wake: Some(Ticks(10)),
        ..Recorder::default()
    };
    let mut host = Host::new();
    host.takes = Duration::from_micros(20);
    run_blocking(
        &mut m,
        &mut host,
        &mut Outbox::new(),
        &mut Some(Input::Go(vec![1, 2])),
        100,
    );
    let inputs: Vec<Input> = m.heard.iter().map(|(i, _)| i.clone()).collect();
    assert_eq!(inputs[2], Input::Timer);
    assert_eq!(host.performed, vec![1, 2]);
}

#[test]
fn a_stopped_clock_ends_in_out_of_steps_not_a_hang_and_recovers() {
    let mut m = Recorder {
        wake: Some(Ticks(10)),
        spin: true,
        ..Recorder::default()
    };
    let mut host = Host::new();
    let mut out = Outbox::new();
    // Inject.
    host.stalled = true;
    let end = run_blocking(
        &mut m,
        &mut host,
        &mut out,
        &mut Some(Input::Go(vec![])),
        20,
    );
    // Handle.
    assert_eq!(end, End::OutOfSteps);
    assert_eq!(m.heard.len(), 20);
    // Recover: time moves again and the same machine carries on.
    host.stalled = false;
    m.spin = false;
    assert_eq!(
        run_blocking(&mut m, &mut host, &mut out, &mut Some(Input::Timer), 20),
        End::Idle
    );
}

#[test]
fn the_budget_never_performs_an_effect_whose_result_would_be_dropped() {
    let mut m = Recorder::default();
    let mut host = Host::new();
    let mut out = Outbox::new();
    let end = run_blocking(
        &mut m,
        &mut host,
        &mut out,
        &mut Some(Input::Go(vec![1, 2, 3])),
        2,
    );
    assert_eq!(end, End::OutOfSteps);
    assert_eq!(host.performed, vec![1]);
    assert_eq!(out.take_effects().len(), 2);
}

#[test]
fn a_zero_budget_does_nothing() {
    let mut m = Recorder::default();
    let mut host = Host::new();
    let end = run_blocking(
        &mut m,
        &mut host,
        &mut Outbox::new(),
        &mut Some(Input::Timer),
        0,
    );
    assert_eq!(end, End::OutOfSteps);
    assert!(m.heard.is_empty());
}

/// A machine that always wants to be woken "now" must not keep the effects it
/// has already asked for waiting for ever (PRN32 section 6: nothing waits
/// forever). Due timers and effects take turns.
#[test]
fn a_due_wake_up_on_every_turn_cannot_starve_effects() {
    let mut m = Recorder {
        wake: Some(Ticks(0)),
        spin_now: true,
        ..Recorder::default()
    };
    let mut host = Host::new();
    let end = run_blocking(
        &mut m,
        &mut host,
        &mut Outbox::new(),
        &mut Some(Input::Go(vec![1, 2])),
        20,
    );
    assert_eq!(end, End::OutOfSteps, "the timer storm is still bounded");
    assert_eq!(host.performed, vec![1, 2]);
}

/// The same across calls: a host that lends two steps at a time still gets
/// its effects performed, because whose turn it is lives in the outbox.
#[test]
fn a_small_budget_cannot_starve_effects_either() {
    let mut m = Recorder {
        wake: Some(Ticks(0)),
        spin_now: true,
        ..Recorder::default()
    };
    let mut host = Host::new();
    let mut out = Outbox::new();
    let mut input = Input::Go(vec![1, 2]);
    for _ in 0..10 {
        run_blocking(&mut m, &mut host, &mut out, &mut Some(input), 2);
        input = Input::Timer;
    }
    assert_eq!(host.performed, vec![1, 2]);
}

/// A wait that gives up early must not lose the deadline: the machine asked for
/// a timer input no later than `at`, and it asked once. The driver keeps asking
/// until the clock really gets there, and the deadline (from
/// [`Wait::after`], never early) is then seen as expired.
#[test]
fn a_wait_that_gives_up_early_does_not_lose_the_wake_up() {
    let mut host = Host::new();
    let deadline = Wait::after(&host.clock, Duration::from_micros(30));
    let Wait::Until(at) = deadline else {
        unreachable!()
    };
    let mut m = Recorder {
        wake: Some(at),
        ..Recorder::default()
    };
    // Inject.
    host.gives_up = 2;
    let end = run_blocking(
        &mut m,
        &mut host,
        &mut Outbox::new(),
        &mut Some(Input::Go(vec![])),
        20,
    );
    // Handle: the early timers arrive, and nothing is taken to be expired.
    let early: Vec<Ticks> = m.heard[1..3].iter().map(|(_, now)| *now).collect();
    assert!(early.iter().all(|&now| !deadline.is_expired(now)));
    // Recover: the same run reaches the deadline.
    assert_eq!(end, End::Idle);
    assert_eq!(m.heard.len(), 4);
    assert!(deadline.is_expired(m.heard[3].1));
}
