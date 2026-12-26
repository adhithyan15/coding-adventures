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
fn an_effect_function_that_dies_leaves_the_table_where_it_was() {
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
    machine.set_trace_limit(8);
    let mut out = Outbox::new();
    // The same input takes the same row every time it is given: nothing moved,
    // nothing is traced and nothing is refused.
    for _ in 0..2 {
        let died = catch_unwind(AssertUnwindSafe(|| {
            machine.handle(claim, Ticks(0), &mut out)
        }));
        assert!(died.is_err());
        assert_eq!(machine.state(), State::Ready);
        // The row's only effect died before it queued anything.
        assert_eq!((out.queued_effects(), out.owed_reports()), (0, 0));
    }
    assert_eq!(machine.run().trace().count(), 0);
    assert_eq!(machine.data().rejected, 0);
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

/// The example table for a machine that waits on effects: from every such
/// state, an abandoned effect (if it is the current one) goes to a person, and
/// asks for nothing to be done. A stale id is rejected, with a note.
mod waiting {
    use super::*;
    use effect_machine::EffectId;

    macro_rules! symbols {
        ($kind:ident { $($variant:ident = $name:literal),+ }) => {
            #[derive(Clone, Copy, PartialEq, Eq, Debug)]
            pub enum $kind { $($variant),+ }
            impl Symbol for $kind {
                const ALL: &'static [Self] = &[$($kind::$variant),+];
                fn name(self) -> &'static str {
                    match self { $($kind::$variant => $name),+ }
                }
            }
        };
    }
    symbols!(Stage { Idle = "idle", Printing = "printing", Cutting = "cutting",
                     Done = "done", NeedsPerson = "needs-person" });
    symbols!(On { Start = "start", Finished = "finished", Abandoned = "abandoned" });
    symbols!(Check { Current = "current" });
    symbols!(Act { Print = "print", Cut = "cut", TellPerson = "tell_person" });

    const fn row(
        from: Stage,
        on: On,
        to: Stage,
        effects: &'static [Act],
    ) -> Row<Stage, On, Check, Act> {
        let guard = match on {
            On::Abandoned => Some(Check::Current),
            _ => None,
        };
        Row {
            from,
            on,
            guard,
            to,
            effects,
        }
    }

    const TABLE: Table<Stage, On, Check, Act> = Table {
        name: "waiting",
        initial: Stage::Idle,
        final_states: &[Stage::Done],
        rows: &[
            row(Stage::Idle, On::Start, Stage::Printing, &[Act::Print]),
            row(Stage::Printing, On::Finished, Stage::Cutting, &[Act::Cut]),
            row(Stage::Cutting, On::Finished, Stage::Done, &[]),
            row(
                Stage::Printing,
                On::Abandoned,
                Stage::NeedsPerson,
                &[Act::TellPerson],
            ),
            row(
                Stage::Cutting,
                On::Abandoned,
                Stage::NeedsPerson,
                &[Act::TellPerson],
            ),
        ],
        refusals: &[
            (Stage::Idle, On::Finished),
            (Stage::Idle, On::Abandoned),
            (Stage::Printing, On::Start),
            (Stage::Cutting, On::Start),
            (Stage::Done, On::Start),
            (Stage::Done, On::Finished),
            (Stage::Done, On::Abandoned),
            (Stage::NeedsPerson, On::Start),
            (Stage::NeedsPerson, On::Finished),
            (Stage::NeedsPerson, On::Abandoned),
        ],
    };

    pub struct Waiting;
    impl TableSpec for Waiting {
        type State = Stage;
        type Event = On;
        type Guard = Check;
        type Effect = Act;
        const TABLE: &'static Table<Stage, On, Check, Act> = &TABLE;
    }

    pub enum Heard {
        Start,
        Finished,
        Abandoned(EffectId),
        CommandLost,
    }

    #[derive(Default)]
    pub struct Job {
        pub current: Option<EffectId>,
        pub notes: Vec<&'static str>,
    }

    impl TableData<Waiting> for Job {
        type Input = Heard;
        type Effect = Named;
        type Event = &'static str;

        fn lapsed(lapsed: Lapsed<Heard>) -> Heard {
            match lapsed {
                Lapsed::NotStarted { id }
                | Lapsed::InDoubt { id, .. }
                | Lapsed::Abandoned { id }
                | Lapsed::Cancelled { id } => Heard::Abandoned(id),
                Lapsed::CommandLost => Heard::CommandLost,
            }
        }
        fn event(input: &Heard) -> On {
            match input {
                Heard::Start => On::Start,
                Heard::Finished => On::Finished,
                Heard::Abandoned(_) | Heard::CommandLost => On::Abandoned,
            }
        }
        fn guard(name: Check) -> fn(&Self, &Heard) -> bool {
            match name {
                Check::Current => {
                    |job, input| match input {
                        Heard::Abandoned(id) => job.current == Some(*id),
                        // Whatever is under way, a person looks.
                        Heard::CommandLost => true,
                        _ => false,
                    }
                }
            }
        }
        fn effect(name: Act) -> fn(&mut Self, &Heard, &mut Outbox<Named, &'static str>) {
            match name {
                Act::Print => |job, _, out| job.current = Some(out.effect(Named("print"))),
                Act::Cut => |job, _, out| job.current = Some(out.effect(Named("cut"))),
                Act::TellPerson => |_, _, out| out.event("needs a person"),
            }
        }
        fn rejected(
            &mut self,
            _: ErrorOf<Waiting>,
            input: &Heard,
            _: &mut Outbox<Named, &'static str>,
        ) {
            let stale = matches!(input, Heard::Abandoned(_) | Heard::CommandLost);
            self.notes.push(if stale {
                "stale or unexpected lapse"
            } else {
                "out of turn"
            });
        }
    }
}

#[test]
fn every_state_decides_an_abandoned_effect_and_queues_nothing() {
    use effect_machine::EffectId;
    use waiting::{Job, Stage, Waiting};
    for &state in Stage::ALL {
        for current in [true, false] {
            let job = Job {
                current: Some(EffectId(7)),
                ..Job::default()
            };
            let mut machine = TableMachine::<Waiting, _>::resume(state, job);
            let mut out = Outbox::new();
            let id = EffectId(if current { 7 } else { 6 });
            let input = TableMachine::<Waiting, Job>::lapsed(Lapsed::Abandoned { id });
            machine.handle(input, Ticks(0), &mut out);
            let waits = matches!(state, Stage::Printing | Stage::Cutting);
            if waits && current {
                assert_eq!(machine.state(), Stage::NeedsPerson, "{state:?}");
                assert_eq!(out.take_events(), ["needs a person"]);
                assert!(machine.data().notes.is_empty());
            } else {
                assert_eq!(machine.state(), state, "{state:?}");
                assert_eq!(machine.data().notes, ["stale or unexpected lapse"]);
                assert!(out.take_events().is_empty());
            }
            assert_eq!(out.queued_effects(), 0, "{state:?} current={current}");
        }
    }
}

#[test]
fn the_waiting_table_runs_its_job_in_order() {
    use waiting::{Heard, Job, Stage, Waiting};
    let mut machine = TableMachine::<Waiting, _>::new(Job::default());
    let mut out = Outbox::new();
    for input in [Heard::Start, Heard::Finished, Heard::Finished] {
        machine.handle(input, Ticks(0), &mut out);
    }
    assert_eq!(machine.state(), Stage::Done);
    assert_eq!(out.take_effects().len(), 2);
    machine.handle(Heard::Start, Ticks(0), &mut out);
    assert_eq!(machine.data().notes, ["out of turn"]);
}
