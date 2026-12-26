//! # `TableMachine`: a compiled table driven as a [`Machine`]
//!
//! A control machine's states live in a definition (PRN32 section 6A), compiled
//! to a static table. What is left for a crate to write is small:
//!
//! ```text
//!   input ──► event()  ──► table: first row whose guard() holds
//!                              │ new state
//!                              ▼
//!                          effect() of each name, writing into the Outbox
//! ```
//!
//! There is no hand-written `match` on states. Because `State`, `Guard` and
//! `Effect` are enums, one exhaustive `match` in `guard` and in `effect` gives
//! each name exactly one function, and the compiler says so if one is missing.
//!
//! ```
//! use effect_machine::{Lapsed, Machine, Outbox, TableData, TableMachine, Timed};
//! use mono_clock::Ticks;
//! use state_machine::table::{ErrorOf, Row, Symbol, Table, TableSpec};
//!
//! // Normally generated from a `.states.toml` by the source compiler.
//! #[derive(Clone, Copy, PartialEq, Eq, Debug)]
//! enum State { Off, On }
//! impl Symbol for State {
//!     const ALL: &'static [Self] = &[State::Off, State::On];
//!     fn name(self) -> &'static str { match self { State::Off => "off", State::On => "on" } }
//! }
//! #[derive(Clone, Copy, PartialEq, Eq, Debug)]
//! enum Name { Press }
//! impl Symbol for Name {
//!     const ALL: &'static [Self] = &[Name::Press];
//!     fn name(self) -> &'static str { "press" }
//! }
//! const TABLE: Table<State, Name, Name, Name> = Table {
//!     name: "lamp",
//!     initial: State::Off,
//!     final_states: &[],
//!     rows: &[Row { from: State::Off, on: Name::Press, guard: None, to: State::On,
//!                   effects: &[Name::Press] }],
//!     refusals: &[(State::On, Name::Press)],
//! };
//! struct Lamp;
//! impl TableSpec for Lamp {
//!     type State = State; type Event = Name; type Guard = Name; type Effect = Name;
//!     const TABLE: &'static Table<State, Name, Name, Name> = &TABLE;
//! }
//!
//! struct Light(Ticks);
//! impl Timed for Light {
//!     fn deadline(&self) -> Ticks { self.0 }
//! }
//! struct Count(u32);
//! impl TableData<Lamp> for Count {
//!     type Input = ();
//!     type Effect = Light;
//!     type Event = ();
//!     fn lapsed(_: Lapsed<()>) {}
//!     fn event(_: &()) -> Name { Name::Press }
//!     fn guard(_: Name) -> fn(&Self, &()) -> bool { |_, _| true }
//!     fn effect(_: Name) -> fn(&mut Self, &(), &mut Outbox<Light, ()>) {
//!         |count, _, out| { count.0 += 1; out.effect(Light(Ticks(1_000))); }
//!     }
//!     fn rejected(&mut self, _: ErrorOf<Lamp>, _: &(), _: &mut Outbox<Light, ()>) {}
//! }
//!
//! let mut machine = TableMachine::<Lamp, _>::new(Count(0));
//! let mut out = Outbox::new();
//! machine.handle((), Ticks(0), &mut out);
//! assert_eq!((machine.state(), machine.data().0, out.take_effects().len()), (State::On, 1, 1));
//! ```
//!
//! Leaving a name without a function does not compile (check 3, "closed"):
//!
//! ```compile_fail
//! use effect_machine::{Lapsed, Machine, Outbox, TableData, TableMachine, Timed};
//! use mono_clock::Ticks;
//! use state_machine::table::{ErrorOf, Row, Symbol, Table, TableSpec};
//!
//! // Normally generated from a `.states.toml` by the source compiler.
//! #[derive(Clone, Copy, PartialEq, Eq, Debug)]
//! enum State { Off, On }
//! impl Symbol for State {
//!     const ALL: &'static [Self] = &[State::Off, State::On];
//!     fn name(self) -> &'static str { match self { State::Off => "off", State::On => "on" } }
//! }
//! #[derive(Clone, Copy, PartialEq, Eq, Debug)]
//! enum Name { Press, Release }
//! impl Symbol for Name {
//!     const ALL: &'static [Self] = &[Name::Press];
//!     fn name(self) -> &'static str { "press" }
//! }
//! const TABLE: Table<State, Name, Name, Name> = Table {
//!     name: "lamp",
//!     initial: State::Off,
//!     final_states: &[],
//!     rows: &[Row { from: State::Off, on: Name::Press, guard: None, to: State::On,
//!                   effects: &[Name::Press] }],
//!     refusals: &[(State::On, Name::Press)],
//! };
//! struct Lamp;
//! impl TableSpec for Lamp {
//!     type State = State; type Event = Name; type Guard = Name; type Effect = Name;
//!     const TABLE: &'static Table<State, Name, Name, Name> = &TABLE;
//! }
//!
//! struct Light(Ticks);
//! impl Timed for Light {
//!     fn deadline(&self) -> Ticks { self.0 }
//! }
//! struct Count(u32);
//! impl TableData<Lamp> for Count {
//!     type Input = ();
//!     type Effect = Light;
//!     type Event = ();
//!     fn lapsed(_: Lapsed<()>) {}
//!     fn event(_: &()) -> Name { Name::Press }
//!     fn guard(_: Name) -> fn(&Self, &()) -> bool { |_, _| true }
//!     fn effect(name: Name) -> fn(&mut Self, &(), &mut Outbox<Light, ()>) {
//!         match name { Name::Press => |_, _, _| {} } // `Release` has no function
//!     }
//!     fn rejected(&mut self, _: ErrorOf<Lamp>, _: &(), _: &mut Outbox<Light, ()>) {}
//! }
//!
//! let mut machine = TableMachine::<Lamp, _>::new(Count(0));
//! let mut out = Outbox::new();
//! machine.handle((), Ticks(0), &mut out);
//! assert_eq!((machine.state(), machine.data().0, out.take_effects().len()), (State::On, 1, 1));
//! ```

use mono_clock::Ticks;
use state_machine::table::{ErrorOf, TableRun, TableSpec};

use crate::{Lapsed, Machine, Outbox, Timed};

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

/// A compiled table, its data, and nothing else.
pub struct TableMachine<T: TableSpec, D> {
    run: TableRun<T>,
    data: D,
}

impl<T: TableSpec, D: TableData<T>> TableMachine<T, D> {
    /// A machine in the table's initial state.
    pub fn new(data: D) -> Self {
        TableMachine {
            run: TableRun::new(),
            data,
        }
    }

    /// A machine restored from a journal. No guard and no effect runs.
    pub fn resume(state: T::State, data: D) -> Self {
        TableMachine {
            run: TableRun::resume(state),
            data,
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
        self.data.arrived(&input, now);
        let data = &self.data;
        let step = self
            .run
            .step(D::event(&input), |name| D::guard(name)(data, &input));
        match step {
            Ok(step) => {
                for &name in step.effects {
                    D::effect(name)(&mut self.data, &input, out);
                }
            }
            Err(error) => self.data.rejected(error, &input, out),
        }
    }
}
