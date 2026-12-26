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
}

#[derive(Default)]
struct Data {
    token: u32,
    attempts: u32,
    now: u64,
    refused: u32,
}

impl TableData<Spec> for Data {
    type Input = Input;
    type Effect = Effect;
    type Event = State;

    fn arrived(&mut self, _: &Input, now: Ticks) {
        self.now = now.0;
    }

    /// A lapsed lease effect is treated as the lease running out.
    fn lapsed(_: Lapsed<Input>) -> Input {
        Input::Expire
    }

    fn event(input: &Input) -> Event {
        match input {
            Input::Claim => Event::Claim,
            Input::Ack(_) => Event::Ack,
            Input::Expire => Event::Expire,
        }
    }

    fn guard(name: Guard) -> fn(&Self, &Input) -> bool {
        match name {
            Guard::AttemptsLeft => |data, _| data.attempts < 2,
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

#[test]
fn a_lapsed_effect_reaches_the_table_as_the_data_says() {
    let mut machine = TableMachine::resume(State::Leased, Data::default());
    let id = Outbox::<Effect, State>::new().effect(Effect::IssueToken);
    let input = TableMachine::<Spec, Data>::lapsed(Lapsed::NotStarted { id });
    let mut out = Outbox::new();
    machine.handle(input, Ticks(0), &mut out);
    assert_eq!(out.take_events(), [State::Ready]);
}
