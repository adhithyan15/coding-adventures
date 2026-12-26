//! `TableMachine` over the shared lease table (compiled by the source
//! compiler, whose own tests keep the file current).

use effect_machine::{Lapsed, Machine, Outbox, TableData, TableMachine, Timed};
use mono_clock::Ticks;
use state_machine::table::{ErrorOf, TableError};

#[path = "../../state-machine-source-compiler/tests/fixtures/lease_table.rs"]
#[rustfmt::skip]
mod lease;

use lease::{Effect, Event, Guard, Spec, State};

impl Timed for Effect {
    fn deadline(&self) -> Ticks {
        Ticks(u64::MAX)
    }
}

enum Input {
    Claim,
    Ack(u32),
    Expire,
    /// An effect may have happened: only a person may say what next.
    Doubt,
}

#[derive(Default)]
struct Data {
    token: u32,
    attempts: u32,
    now: u64,
    refused: u32,
    needs_person: bool,
}

impl TableData<Spec> for Data {
    type Input = Input;
    type Effect = Effect;
    type Event = State;

    fn arrived(&mut self, input: &Input, now: Ticks) {
        self.now = now.0;
        self.needs_person |= matches!(input, Input::Doubt);
    }

    /// Only an effect that certainly did not happen may run the lease out. One
    /// in doubt never does: a silent printer must not get the job a second
    /// time.
    fn lapsed(lapsed: Lapsed<Input>) -> Input {
        match lapsed {
            Lapsed::NotStarted { .. } => Input::Expire,
            Lapsed::InDoubt { .. } | Lapsed::Abandoned { .. } | Lapsed::Cancelled { .. } => {
                Input::Doubt
            }
            // What was lost may have been a cancel: a person decides.
            Lapsed::CommandLost => Input::Doubt,
        }
    }

    fn event(input: &Input) -> Event {
        match input {
            Input::Claim => Event::Claim,
            // The table has no doubt event: an acknowledgement without a
            // current token moves nothing.
            Input::Ack(_) | Input::Doubt => Event::Ack,
            Input::Expire => Event::Expire,
        }
    }

    fn guard(name: Guard) -> fn(&Self, &Input) -> bool {
        match name {
            // Once in doubt, running out dead-letters for a person instead.
            Guard::AttemptsLeft => |data, _| !data.needs_person && data.attempts < 2,
            Guard::TokenIsCurrent => {
                |data, input| matches!(input, Input::Ack(token) if *token == data.token)
            }
        }
    }

    fn effect(name: Effect) -> fn(&mut Self, &Input, &mut Outbox<Effect, State>) {
        match name {
            Effect::IssueToken => |data, _, out| {
                data.token += 1;
                data.attempts += 1;
                out.wake_at(Ticks(data.now + 30));
                out.effect(Effect::IssueToken);
            },
            Effect::ReportStale => |_, _, out| {
                out.effect(Effect::ReportStale);
            },
            Effect::Requeue => |_, _, out| out.event(State::Ready),
            Effect::DeadLetter => |_, _, out| out.event(State::DeadLettered),
        }
    }

    fn rejected(&mut self, error: ErrorOf<Spec>, _: &Input, _: &mut Outbox<Effect, State>) {
        assert!(matches!(error, TableError::Refused { .. }));
        self.refused += 1;
    }
}

#[test]
fn a_stale_token_is_reported_and_the_current_one_acknowledges() {
    let mut machine = TableMachine::<Spec, _>::new(Data::default());
    machine.set_trace_limit(8);
    let mut out = Outbox::new();
    machine.handle(Input::Claim, Ticks(5), &mut out);
    assert_eq!(out.take_wake(), Some(Ticks(35)));
    machine.handle(Input::Ack(0), Ticks(6), &mut out);
    assert_eq!(machine.state(), State::Leased);
    machine.handle(Input::Ack(1), Ticks(7), &mut out);
    assert!(machine.is_final());
    let effects: Vec<Effect> = out.take_effects().into_iter().map(|(_, e)| e).collect();
    assert_eq!(effects, [Effect::IssueToken, Effect::ReportStale]);
    machine.handle(Input::Claim, Ticks(8), &mut out);
    assert_eq!(machine.data().refused, 1);
    assert_eq!(machine.run().trace().count(), 3);
}

#[test]
fn guards_choose_requeue_or_dead_letter_and_resume_runs_nothing() {
    let data = Data {
        attempts: 1,
        ..Data::default()
    };
    let mut machine = TableMachine::resume(State::Leased, data);
    let mut out = Outbox::new();
    assert_eq!(out.take_effects().len(), 0);
    machine.handle(Input::Expire, Ticks(0), &mut out);
    machine.handle(Input::Claim, Ticks(0), &mut out);
    machine.handle(Input::Expire, Ticks(0), &mut out);
    assert_eq!(machine.state(), State::DeadLettered);
    assert_eq!(out.take_events(), [State::Ready, State::DeadLettered]);
}

/// Hands the table a lapse, then lets the lease run out, and returns what
/// was said on the way.
fn lapse_then_expire(lapsed: Lapsed<Input>) -> (State, bool, Vec<State>) {
    let mut machine = TableMachine::resume(State::Leased, Data::default());
    let mut out = Outbox::new();
    let input = TableMachine::<Spec, Data>::lapsed(lapsed);
    machine.handle(input, Ticks(0), &mut out);
    machine.handle(Input::Expire, Ticks(0), &mut out);
    (
        machine.state(),
        machine.data().needs_person,
        out.take_events(),
    )
}

#[test]
fn an_effect_that_never_started_may_be_requeued() {
    let id = Outbox::<Effect, State>::new().effect(Effect::IssueToken);
    let (state, needs_person, events) = lapse_then_expire(Lapsed::NotStarted { id });
    assert_eq!((state, needs_person), (State::Ready, false));
    assert_eq!(events, [State::Ready]);
}

#[test]
fn an_effect_in_doubt_goes_to_a_person_and_is_never_requeued() {
    let id = Outbox::<Effect, State>::new().effect(Effect::IssueToken);
    for late in [None, Some(Box::new(Input::Ack(0)))] {
        let (state, needs_person, events) = lapse_then_expire(Lapsed::InDoubt { id, late });
        assert_eq!((state, needs_person), (State::DeadLettered, true));
        assert_eq!(events, [State::DeadLettered], "never `Ready`");
    }
}
