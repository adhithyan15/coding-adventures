//! The table runtime: control machines compiled to static data (spec F01,
//! "Event-Driven Control Machines").
//!
//! ## The idea
//!
//! A tokenizer can afford to look its states up by name. A queue, a print job
//! or a pairing screen wants something stricter: the states, events, guards
//! and effects are **enums**, the transitions are a `static` slice, and a step
//! allocates nothing. The build-time compiler (F09) writes all of that from a
//! `.states.toml` definition.
//!
//! ```text
//!   (state, event) ──► rows for the pair, in declaration order
//!                          │  guard absent, or the resolver says true
//!                          ▼
//!                      new state + effect names (for the caller to run)
//! ```
//!
//! Think of a railway timetable pinned to a wall: nobody rewrites it while the
//! trains run, and "no train at this hour" is printed on it too (that is a
//! *refusal*).
//!
//! This module uses only `core` and `alloc`, so it builds without the `std`
//! feature.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A generated, field-less enum: one of State, Event, Guard or Effect.
pub trait Symbol: Copy + Eq + fmt::Debug + 'static {
    /// Every variant, sorted by name.
    const ALL: &'static [Self];

    /// The name the definition gives this variant.
    fn name(self) -> &'static str;

    /// The variant with this name, for reading a journal back.
    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|item| item.name() == name)
    }
}

/// One transition.
#[derive(Debug)]
pub struct Row<S: 'static, E: 'static, G: 'static, F: 'static> {
    /// Source state.
    pub from: S,
    /// Event.
    pub on: E,
    /// Named guard that must answer `true`, if any.
    pub guard: Option<G>,
    /// Target state.
    pub to: S,
    /// Effect names, in the order they are to run.
    pub effects: &'static [F],
}

/// A whole compiled definition.
#[derive(Debug)]
pub struct Table<S: 'static, E: 'static, G: 'static, F: 'static> {
    /// The definition's name.
    pub name: &'static str,
    /// Where a new machine starts.
    pub initial: S,
    /// Terminal states.
    pub final_states: &'static [S],
    /// Transitions; among rows of one (state, event), order is priority.
    pub rows: &'static [Row<S, E, G, F>],
    /// Pairs the definition refuses on purpose.
    pub refusals: &'static [(S, E)],
}

/// Ties a table to its four enums. The compiler generates one implementation.
pub trait TableSpec: 'static {
    /// The states.
    type State: Symbol;
    /// The events.
    type Event: Symbol;
    /// The guard names.
    type Guard: Symbol;
    /// The effect names.
    type Effect: Symbol;
    /// The compiled table.
    const TABLE: &'static Table<Self::State, Self::Event, Self::Guard, Self::Effect>;
}

/// Why a step did not move the machine. The state is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableError<S, E> {
    /// The definition refuses this pair.
    Refused {
        /// Current state.
        state: S,
        /// The event.
        event: E,
    },
    /// Every guard of the pair answered `false`. A table that passed the
    /// exhaustiveness check cannot produce this.
    Blocked {
        /// Current state.
        state: S,
        /// The event.
        event: E,
    },
    /// The definition says nothing about the pair. A checked table cannot
    /// produce this either.
    Unlisted {
        /// Current state.
        state: S,
        /// The event.
        event: E,
    },
}

impl<S: Symbol, E: Symbol> fmt::Display for TableError<S, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, state, event) = match *self {
            Self::Refused { state, event } => ("refused", state, event),
            Self::Blocked { state, event } => ("blocked", state, event),
            Self::Unlisted { state, event } => ("unlisted", state, event),
        };
        write!(f, "{kind}: {} on {}", state.name(), event.name())
    }
}

/// A transition that was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step<S, E, F: 'static> {
    /// State before.
    pub from: S,
    /// The event.
    pub event: E,
    /// State after.
    pub to: S,
    /// Effect names to run, in order.
    pub effects: &'static [F],
}

/// A step record typed by its table.
pub type StepOf<T> =
    Step<<T as TableSpec>::State, <T as TableSpec>::Event, <T as TableSpec>::Effect>;

/// A step failure typed by its table.
pub type ErrorOf<T> = TableError<<T as TableSpec>::State, <T as TableSpec>::Event>;

/// One running instance of a table: a state, and optionally a short trace.
pub struct TableRun<T: TableSpec> {
    current: T::State,
    limit: usize,
    trace: VecDeque<StepOf<T>>,
}

impl<T: TableSpec> Default for TableRun<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: TableSpec> TableRun<T> {
    /// A machine in the initial state.
    pub fn new() -> Self {
        Self::resume(T::TABLE.initial)
    }

    /// A machine already in `state`, as after a restart. No guard and no
    /// effect runs.
    pub fn resume(state: T::State) -> Self {
        TableRun {
            current: state,
            limit: 0,
            trace: VecDeque::new(),
        }
    }

    /// The current state.
    pub fn state(&self) -> T::State {
        self.current
    }

    /// Moves to `state` without running anything (replaying a journal).
    pub fn set_current_state(&mut self, state: T::State) {
        self.current = state;
    }

    /// Whether the current state is terminal.
    pub fn is_final(&self) -> bool {
        T::TABLE.final_states.contains(&self.current)
    }

    /// Keeps the last `limit` steps; zero, the default, keeps none.
    pub fn set_trace_limit(&mut self, limit: usize) {
        self.limit = limit;
        while self.trace.len() > limit {
            self.trace.pop_front();
        }
    }

    /// The kept steps, oldest first.
    pub fn trace(&self) -> impl Iterator<Item = &StepOf<T>> {
        self.trace.iter()
    }

    /// Takes the first row for (current state, `event`) whose guard holds.
    ///
    /// `guard` is asked about each named guard in declaration order until one
    /// answers `true` or an unguarded row is reached.
    pub fn step(
        &mut self,
        event: T::Event,
        mut guard: impl FnMut(T::Guard) -> bool,
    ) -> Result<StepOf<T>, ErrorOf<T>> {
        let state = self.current;
        let mut listed = false;
        for row in T::TABLE.rows {
            if row.from != state || row.on != event {
                continue;
            }
            listed = true;
            if row.guard.is_none_or(&mut guard) {
                let step = Step {
                    from: state,
                    event,
                    to: row.to,
                    effects: row.effects,
                };
                self.current = row.to;
                if self.limit > 0 {
                    if self.trace.len() == self.limit {
                        self.trace.pop_front();
                    }
                    self.trace.push_back(step);
                }
                return Ok(step);
            }
        }
        Err(if listed {
            TableError::Blocked { state, event }
        } else if T::TABLE.refusals.contains(&(state, event)) {
            TableError::Refused { state, event }
        } else {
            TableError::Unlisted { state, event }
        })
    }
}

/// One line of the shared vector suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vector {
    /// State name.
    pub state: &'static str,
    /// Event name.
    pub event: &'static str,
    /// The answer of every guard the pair uses, in row order.
    pub guards: Vec<(&'static str, bool)>,
    /// Next state, or `refused`, `blocked` or `unlisted`.
    pub outcome: Result<&'static str, &'static str>,
    /// Effect names, empty on an error.
    pub effects: Vec<&'static str>,
}

/// The most guards one (state, event) pair may use: the walk below tries all
/// their combinations.
pub const MAX_GUARDS_PER_PAIR: usize = 8;

/// Walks a table: every state, every event, every combination of answers.
///
/// # Panics
///
/// If one pair uses more than [`MAX_GUARDS_PER_PAIR`] distinct guards. This is
/// a build and test tool; silently skipping combinations would read as a pass.
pub fn vectors<T: TableSpec>() -> Vec<Vector> {
    let mut out = Vec::new();
    for &state in <T::State as Symbol>::ALL {
        for &event in <T::Event as Symbol>::ALL {
            let mut guards: Vec<T::Guard> = Vec::new();
            for row in T::TABLE.rows {
                if let Some(name) = row.guard {
                    if row.from == state && row.on == event && !guards.contains(&name) {
                        guards.push(name);
                    }
                }
            }
            assert!(guards.len() <= MAX_GUARDS_PER_PAIR, "too many guards");
            for answers in 0u32..(1 << guards.len()) {
                let holds = |i: usize| answers & (1 << i) != 0;
                let mut run = TableRun::<T>::resume(state);
                let result = run.step(event, |name| {
                    guards.iter().position(|g| *g == name).is_some_and(holds)
                });
                out.push(Vector {
                    state: state.name(),
                    event: event.name(),
                    guards: guards
                        .iter()
                        .enumerate()
                        .map(|(i, g)| (g.name(), holds(i)))
                        .collect(),
                    outcome: match &result {
                        Ok(step) => Ok(step.to.name()),
                        Err(TableError::Refused { .. }) => Err("refused"),
                        Err(TableError::Blocked { .. }) => Err("blocked"),
                        Err(TableError::Unlisted { .. }) => Err("unlisted"),
                    },
                    effects: result
                        .map(|step| step.effects.iter().map(|f| f.name()).collect())
                        .unwrap_or_default(),
                });
            }
        }
    }
    out
}

/// The committed form of the vectors: JSON with one vector per line. Names are
/// identifiers, so no escaping is needed.
///
/// # Panics
///
/// If a name is outside [`crate::names`] (a hand-written table; the compiler
/// refuses such a definition), or on too many guards (see [`vectors`]).
pub fn vectors_json<T: TableSpec>() -> String {
    let quote = |out: &mut String, text: &str| {
        assert!(
            crate::names::is_identifier(text),
            "not an identifier: {text:?}"
        );
        out.push('"');
        out.push_str(text);
        out.push('"');
    };
    let mut out = String::from("{\"machine\": ");
    quote(&mut out, T::TABLE.name);
    out.push_str(", \"vectors\": [\n");
    let all = vectors::<T>();
    for (index, vector) in all.iter().enumerate() {
        out.push_str("  {\"state\": ");
        quote(&mut out, vector.state);
        out.push_str(", \"event\": ");
        quote(&mut out, vector.event);
        out.push_str(", \"guards\": {");
        for (i, (name, value)) in vector.guards.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            quote(&mut out, name);
            out.push_str(if *value { ": true" } else { ": false" });
        }
        out.push('}');
        match vector.outcome {
            Ok(next) => {
                out.push_str(", \"next\": ");
                quote(&mut out, next);
            }
            Err(error) => {
                out.push_str(", \"error\": ");
                quote(&mut out, error);
            }
        }
        out.push_str(", \"effects\": [");
        for (i, name) in vector.effects.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            quote(&mut out, name);
        }
        out.push_str(if index + 1 == all.len() {
            "]}\n"
        } else {
            "]},\n"
        });
    }
    out.push_str("]}\n");
    out
}
