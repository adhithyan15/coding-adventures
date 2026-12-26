//! `TableMachine` is total: every state, every event and every answer of the
//! guards ends in the step the table lists or in one call of `rejected`, and
//! never in a panic (EM-P6). A crash inside an effect function cannot make it
//! run again.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::verdict::Verdict;
use effect_machine::{Lapsed, Machine, Outbox, TableData, TableMachine, Timed};
use mono_clock::Ticks;
use state_machine::table::{vectors, ErrorOf, Row, Symbol, Table, TableError, TableSpec};

#[path = "../../state-machine-source-compiler/tests/fixtures/lease_table.rs"]
#[rustfmt::skip]
mod lease;

use lease::{Effect, Event, Guard, Spec, State};

#[derive(Clone, Copy)]
struct Input {
    event: Event,
    attempts_left: bool,
    token_is_current: bool,
}

/// An effect by name, with no hurry.
pub struct Named(&'static str);
impl Timed for Named {
    fn deadline(&self) -> Ticks {
        Ticks(u64::MAX)
    }
}

#[derive(Default)]
struct Data {
    rejected: u32,
    /// An effect function that dies, to see what happens next.
    dies_in: Option<Effect>,
}

impl TableData<Spec> for Data {
    type Input = Input;
    type Effect = Named;
    type Event = ();

    fn lapsed(_: Lapsed<Input>) -> Input {
        unreachable!("no effect here has a deadline to miss")
    }
    fn event(input: &Input) -> Event {
        input.event
    }
    fn guard(name: Guard) -> fn(&Self, &Input) -> bool {
        match name {
            Guard::AttemptsLeft => |_, input| input.attempts_left,
            Guard::TokenIsCurrent => |_, input| input.token_is_current,
        }
    }
    fn effect(name: Effect) -> fn(&mut Self, &Input, &mut Outbox<Named, ()>) {
        fn run(data: &mut Data, name: Effect, out: &mut Outbox<Named, ()>) {
            assert!(data.dies_in != Some(name), "injected: effect function died");
            out.effect(Named(name.name()));
        }
        match name {
            Effect::IssueToken => |d, _, o| run(d, Effect::IssueToken, o),
            Effect::ReportStale => |d, _, o| run(d, Effect::ReportStale, o),
            Effect::Requeue => |d, _, o| run(d, Effect::Requeue, o),
            Effect::DeadLetter => |d, _, o| run(d, Effect::DeadLetter, o),
        }
    }
    fn rejected(&mut self, _: ErrorOf<Spec>, _: &Input, _: &mut Outbox<Named, ()>) {
        self.rejected += 1;
    }
}

/// What one input did: the state after, the effects asked for, the refusals.
type Handle = fn(State, Input) -> (State, Vec<&'static str>, u32);

fn real(state: State, input: Input) -> (State, Vec<&'static str>, u32) {
    let mut machine = TableMachine::<Spec, _>::resume(state, Data::default());
    let mut out = Outbox::new();
    machine.handle(input, Ticks(0), &mut out);
    let effects = out.take_effects().into_iter().map(|(_, e)| e.0).collect();
    (machine.state(), effects, machine.data().rejected)
}

/// EM-P6 over the whole table. The space is small, so it is walked, not
/// sampled.
fn em_p6(handle: Handle) -> Verdict {
    let listed = vectors::<Spec>();
    for &state in State::ALL {
        for &event in Event::ALL {
            for mask in 0..4u8 {
                let input = Input {
                    event,
                    attempts_left: mask & 1 != 0,
                    token_is_current: mask & 2 != 0,
                };
                let answer = |name: &str| match name {
                    "attempts_left" => input.attempts_left,
                    _ => input.token_is_current,
                };
                let vector = listed
                    .iter()
                    .find(|v| {
                        v.state == state.name()
                            && v.event == event.name()
                            && v.guards.iter().all(|&(n, value)| answer(n) == value)
                    })
                    .expect("the walk covers every pair");
                let (after, effects, rejected) = handle(state, input);
                let ok = match vector.outcome {
                    Ok(next) => after.name() == next && effects == vector.effects && rejected == 0,
                    Err(_) => after == state && effects.is_empty() && rejected == 1,
                };
                if !ok {
                    return Verdict::fail("property-counterexample", "table and machine differ");
                }
            }
        }
    }
    Verdict::Pass
}

#[test]
fn em_p6_every_state_and_event_is_handled_or_refused() {
    assert_eq!(em_p6(real), Verdict::Pass);
    // Mutant: a refusal is dropped without a decision.
    assert_ne!(
        em_p6(|state, input| {
            let (after, effects, _) = real(state, input);
            (after, effects, 0)
        }),
        Verdict::Pass
    );
}

#[test]
fn an_effect_function_that_dies_does_not_run_again() {
    let claim = Input {
        event: Event::Claim,
        attempts_left: true,
        token_is_current: true,
    };
    let data = Data {
        dies_in: Some(Effect::IssueToken),
        ..Data::default()
    };
    let mut machine = TableMachine::<Spec, _>::new(data);
    let mut out = Outbox::new();
    let died = catch_unwind(AssertUnwindSafe(|| {
        machine.handle(claim, Ticks(0), &mut out)
    }));
    assert!(died.is_err());
    // The step was taken before its effects ran, so the same input is now
    // refused instead of running them a second time.
    assert_eq!(machine.state(), State::Leased);
    machine.handle(claim, Ticks(1), &mut out);
    assert_eq!(machine.data().rejected, 1);
    assert!(out.take_effects().is_empty());
}

/// A table that never passed the checker: one pair is blocked (its only guard
/// says no) and one is unlisted. Both reach `rejected`.
mod broken {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Name {
        Only,
        Other,
    }
    impl Symbol for Name {
        const ALL: &'static [Self] = &[Name::Only, Name::Other];
        fn name(self) -> &'static str {
            match self {
                Name::Only => "only",
                Name::Other => "other",
            }
        }
    }
    const TABLE: Table<Name, Name, Name, Name> = Table {
        name: "broken",
        initial: Name::Only,
        final_states: &[],
        rows: &[Row {
            from: Name::Only,
            on: Name::Only,
            guard: Some(Name::Only),
            to: Name::Other,
            effects: &[Name::Only],
        }],
        refusals: &[],
    };
    pub struct Broken;
    impl TableSpec for Broken {
        type State = Name;
        type Event = Name;
        type Guard = Name;
        type Effect = Name;
        const TABLE: &'static Table<Name, Name, Name, Name> = &TABLE;
    }

    #[derive(Default)]
    pub struct Log(pub Vec<ErrorOf<Broken>>);
    impl TableData<Broken> for Log {
        type Input = Name;
        type Effect = Named;
        type Event = ();
        fn lapsed(_: Lapsed<Name>) -> Name {
            Name::Only
        }
        fn event(input: &Name) -> Name {
            *input
        }
        fn guard(_: Name) -> fn(&Self, &Name) -> bool {
            |_, _| false
        }
        fn effect(_: Name) -> fn(&mut Self, &Name, &mut Outbox<Named, ()>) {
            |_, _, out| {
                out.effect(Named("only"));
            }
        }
        fn rejected(&mut self, error: ErrorOf<Broken>, _: &Name, _: &mut Outbox<Named, ()>) {
            self.0.push(error);
        }
    }
}

#[test]
fn blocked_and_unlisted_pairs_are_reported_not_dropped() {
    use broken::{Broken, Log, Name};
    let mut machine = TableMachine::<Broken, _>::new(Log::default());
    let mut out = Outbox::new();
    machine.handle(Name::Only, Ticks(0), &mut out);
    machine.handle(Name::Other, Ticks(0), &mut out);
    assert_eq!(
        machine.data().0,
        [
            TableError::Blocked {
                state: Name::Only,
                event: Name::Only
            },
            TableError::Unlisted {
                state: Name::Only,
                event: Name::Other
            },
        ]
    );
    assert_eq!(machine.state(), Name::Only);
    assert!(out.take_effects().is_empty());
}
