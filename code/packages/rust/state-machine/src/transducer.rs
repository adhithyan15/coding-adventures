//! Effectful state machines for tokenizer-style runtimes.
//!
//! DFAs, NFAs, and PDAs answer recognition questions: did this input belong to
//! a language?  Tokenizers need the same state/transition foundation, but each
//! transition can also emit portable effects such as "append this character" or
//! "emit the current tag token".  This module is that wider primitive: an
//! ordered, deterministic, effectful state machine.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use crate::definitions::{
    GuardDefinition, MachineKind, MatcherDefinition, StateDefinition, StateMachineDefinition,
    TransitionDefinition,
};
use crate::guard::{EffectfulError, GuardContext, GuardEvaluator, InjectedGuards};

/// Serialized transition event used for "match any non-EOF input".
pub const ANY_INPUT: &str = "$any";
/// Serialized transition event used for the end-of-input sentinel.
pub const END_INPUT: &str = "$end";

/// Input presented to an [`EffectfulStateMachine`] for one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectfulInput<'a> {
    /// A real input event or character class.
    Event(&'a str),
    /// End-of-input sentinel. This is not a byte and is not part of the
    /// machine alphabet.
    End,
}

impl<'a> EffectfulInput<'a> {
    /// Create an ordinary input event.
    pub fn event(value: &'a str) -> Self {
        Self::Event(value)
    }

    /// Create the end-of-input sentinel.
    pub fn end() -> Self {
        Self::End
    }
}

/// How an effectful transition matches the current input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectfulMatcher {
    /// Match one declared input event.
    Event(String),
    /// Match any one-code-point event contained in this set.
    OneOf(String),
    /// Match any one-code-point event in the inclusive scalar range.
    Range { start: char, end: char },
    /// Match any non-EOF input event. Ordered transitions make this useful as
    /// an `anything_else` fallback after specific cases.
    Any,
    /// Match the end-of-input sentinel.
    End,
}

impl EffectfulMatcher {
    /// Return the stable definition-layer event identifier for this matcher.
    pub fn as_definition_event(&self) -> String {
        match self {
            Self::Event(event) => event.clone(),
            Self::OneOf(_) | Self::Range { .. } => ANY_INPUT.to_string(),
            Self::Any => ANY_INPUT.to_string(),
            Self::End => END_INPUT.to_string(),
        }
    }

    fn matches(&self, input: EffectfulInput<'_>) -> bool {
        match (self, input) {
            (Self::Event(expected), EffectfulInput::Event(actual)) => expected == actual,
            (Self::OneOf(values), EffectfulInput::Event(actual)) => actual
                .chars()
                .next()
                .is_some_and(|ch| actual.len() == ch.len_utf8() && values.contains(ch)),
            (Self::Range { start, end }, EffectfulInput::Event(actual)) => actual
                .chars()
                .next()
                .is_some_and(|ch| actual.len() == ch.len_utf8() && *start <= ch && ch <= *end),
            (Self::Any, EffectfulInput::Event(_)) => true,
            (Self::End, EffectfulInput::End) => true,
            _ => false,
        }
    }
}

/// One ordered transition in an effectful machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectfulTransition {
    /// Source state.
    pub source: String,
    /// Input matcher.
    pub matcher: EffectfulMatcher,
    /// Target state.
    pub target: String,
    /// Portable effect/action names emitted by this transition.
    pub effects: Vec<String>,
    /// Whether the caller should advance the input cursor.
    pub consume: bool,
    /// Name of a guard that must also hold, decided by the machine's injected
    /// [`GuardEvaluator`]. See [`crate::guard`].
    pub guard: Option<String>,
}

impl EffectfulTransition {
    /// Create a transition with no effects that consumes ordinary input.
    pub fn new(
        source: impl Into<String>,
        matcher: EffectfulMatcher,
        target: impl Into<String>,
    ) -> Self {
        Self {
            source: source.into(),
            matcher,
            target: target.into(),
            effects: Vec::new(),
            consume: true,
            guard: None,
        }
    }

    /// Require the named guard to hold before this transition may fire.
    pub fn guarded_by(mut self, guard: impl Into<String>) -> Self {
        self.guard = Some(guard.into());
        self
    }

    /// Attach portable effect/action names to this transition.
    pub fn with_effects(mut self, effects: &[&str]) -> Self {
        self.effects = effects.iter().map(|effect| effect.to_string()).collect();
        self
    }

    /// Set whether this transition consumes input.
    pub fn consuming(mut self, consume: bool) -> Self {
        self.consume = consume;
        self
    }
}

/// Trace record returned for each effectful transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectfulStep {
    /// State before the transition.
    pub from: String,
    /// Input seen by the transition. `None` means EOF.
    pub input: Option<String>,
    /// State after the transition.
    pub to: String,
    /// Effects emitted by the transition.
    pub effects: Vec<String>,
    /// Whether the transition consumed the input.
    pub consume: bool,
}

/// Ordered deterministic state machine with transition effects.
#[derive(Debug, Clone)]
pub struct EffectfulStateMachine {
    states: HashSet<String>,
    alphabet: HashSet<String>,
    transitions: Vec<EffectfulTransition>,
    initial: String,
    final_states: HashSet<String>,
    current: String,
    trace: Vec<EffectfulStep>,
    /// Whether [`Self::process`] keeps a copy of each step in `trace`.
    record_trace: bool,
    /// Present exactly when the machine was built with an evaluator. A machine
    /// without one holds no guarded transition.
    guards: Option<InjectedGuards>,
}

impl EffectfulStateMachine {
    /// Create a validated effectful state machine with no guards.
    ///
    /// A guarded transition is refused with
    /// [`EffectfulError::UnevaluatedGuard`]; use [`Self::new_with_guards`].
    pub fn new(
        states: HashSet<String>,
        alphabet: HashSet<String>,
        transitions: Vec<EffectfulTransition>,
        initial: String,
        final_states: HashSet<String>,
    ) -> Result<Self, EffectfulError> {
        Self::build(states, alphabet, transitions, initial, final_states, None)
    }

    /// Create a validated effectful state machine whose guarded transitions
    /// are decided by `evaluator`.
    pub fn new_with_guards(
        states: HashSet<String>,
        alphabet: HashSet<String>,
        transitions: Vec<EffectfulTransition>,
        initial: String,
        final_states: HashSet<String>,
        evaluator: Arc<dyn GuardEvaluator>,
    ) -> Result<Self, EffectfulError> {
        let guards = Some(InjectedGuards(evaluator));
        Self::build(states, alphabet, transitions, initial, final_states, guards)
    }

    /// The one constructor both public ones go through, so that every machine
    /// passes the same checks.
    fn build(
        states: HashSet<String>,
        alphabet: HashSet<String>,
        transitions: Vec<EffectfulTransition>,
        initial: String,
        final_states: HashSet<String>,
        guards: Option<InjectedGuards>,
    ) -> Result<Self, EffectfulError> {
        if states.is_empty() {
            return Err(invalid("States set must be non-empty"));
        }
        if !states.contains(&initial) {
            return Err(invalid(format!(
                "Initial state '{initial}' is not in the states set"
            )));
        }
        for state in &final_states {
            if !states.contains(state) {
                return Err(invalid(format!(
                    "Final state '{state}' is not in the states set"
                )));
            }
        }
        for transition in &transitions {
            if !states.contains(&transition.source) {
                return Err(invalid(format!(
                    "Transition source '{}' is not in the states set",
                    transition.source
                )));
            }
            if !states.contains(&transition.target) {
                return Err(invalid(format!(
                    "Transition target '{}' is not in the states set",
                    transition.target
                )));
            }
            if let EffectfulMatcher::Event(event) = &transition.matcher {
                if !alphabet.contains(event) {
                    return Err(invalid(format!(
                        "Transition event '{event}' is not in the alphabet"
                    )));
                }
            }
            if matches!(transition.matcher, EffectfulMatcher::End) && transition.consume {
                return Err(invalid(format!(
                    "EOF transition from '{}' must not consume input",
                    transition.source
                )));
            }
            reject_dead_matcher(transition)?;
            if guards.is_none() {
                if let Some(guard) = &transition.guard {
                    return Err(unevaluated(transition, guard));
                }
            }
        }

        Ok(Self {
            states,
            alphabet,
            transitions,
            current: initial.clone(),
            initial,
            final_states,
            trace: Vec::new(),
            record_trace: true,
            guards,
        })
    }

    /// Import a typed transducer definition into an executable effectful
    /// machine.
    ///
    /// The definition layer remains file-format agnostic.  This import only
    /// interprets already-typed data: `$any` means any non-EOF input and `$end`
    /// means the EOF sentinel.
    ///
    /// A definition with any guarded transition is refused with
    /// [`EffectfulError::UnevaluatedGuard`]; use
    /// [`Self::from_definition_with_guards`].
    pub fn from_definition(definition: &StateMachineDefinition) -> Result<Self, EffectfulError> {
        Self::import(definition, None)
    }

    /// [`Self::from_definition`], with `evaluator` deciding the guards.
    ///
    /// Every guard a transition names must be declared in the definition's
    /// `guards`, or the import fails with [`EffectfulError::UndeclaredGuard`].
    ///
    /// ```
    /// use std::sync::Arc;
    /// use state_machine::{
    ///     EffectfulInput, EffectfulStateMachine, GuardContext, GuardDefinition, GuardError,
    ///     GuardEvaluator, MachineKind, StateDefinition, StateMachineDefinition,
    ///     TransitionDefinition,
    /// };
    ///
    /// /// Knows one guard, and says "no" to it.
    /// struct Shut;
    /// impl GuardEvaluator for Shut {
    ///     fn evaluate(&self, guard: &str, _: &GuardContext<'_>) -> Result<bool, GuardError> {
    ///         match guard {
    ///             "open" => Ok(false),
    ///             other => Err(GuardError::new(format!("unknown guard {other}"))),
    ///         }
    ///     }
    /// }
    ///
    /// let mut definition = StateMachineDefinition::new("door", MachineKind::Transducer);
    /// definition.initial = Some("s".to_string());
    /// definition.alphabet = vec!["go".to_string()];
    /// definition.guards = vec![GuardDefinition { id: "open".to_string() }];
    /// definition.states = vec![StateDefinition { initial: true, ..StateDefinition::new("s") }];
    /// let mut edge = TransitionDefinition::new("s", Some("go".into()), vec!["s".into()]);
    /// edge.guard = Some("open".to_string());
    /// definition.transitions = vec![edge];
    ///
    /// assert!(EffectfulStateMachine::from_definition(&definition).is_err());
    ///
    /// let mut machine =
    ///     EffectfulStateMachine::from_definition_with_guards(&definition, Arc::new(Shut))?;
    /// assert!(machine.process(EffectfulInput::event("go")).is_err());
    /// # Ok::<(), String>(())
    /// ```
    pub fn from_definition_with_guards(
        definition: &StateMachineDefinition,
        evaluator: Arc<dyn GuardEvaluator>,
    ) -> Result<Self, EffectfulError> {
        Self::import(definition, Some(InjectedGuards(evaluator)))
    }

    fn import(
        definition: &StateMachineDefinition,
        guards: Option<InjectedGuards>,
    ) -> Result<Self, EffectfulError> {
        if definition.kind != MachineKind::Transducer {
            return Err(invalid(format!(
                "Definition kind mismatch: expected transducer, found {}",
                definition.kind.as_str()
            )));
        }
        let mut states = HashSet::new();
        let mut final_states = HashSet::new();
        let mut flagged_initials = Vec::new();
        for state in &definition.states {
            if state.id.is_empty() {
                return Err(invalid("State identifiers must not be empty"));
            }
            if !states.insert(state.id.clone()) {
                return Err(invalid(format!("Duplicate state '{}'", state.id)));
            }
            if state.initial {
                flagged_initials.push(state.id.clone());
            }
            if state.final_state || state.accepting {
                final_states.insert(state.id.clone());
            }
        }
        let initial = definition
            .initial
            .clone()
            .ok_or_else(|| invalid("Definition must declare an initial state"))?;
        match flagged_initials.as_slice() {
            [flagged] if flagged == &initial => {}
            [] => return Err(invalid("Definition must flag exactly one initial state")),
            [flagged] => {
                let message = format!(
                    "Initial state mismatch: root initial '{initial}' but state '{flagged}' is flagged"
                );
                return Err(invalid(message));
            }
            many => {
                return Err(invalid(format!(
                    "Definition must flag exactly one initial state, found {many:?}"
                )))
            }
        }

        let alphabet = unique_string_set("alphabet", &definition.alphabet)?;
        if !definition.stack_alphabet.is_empty() || definition.initial_stack.is_some() {
            return Err(invalid(
                "Transducer definitions must not declare stack alphabet or initial stack",
            ));
        }
        let mut transitions = Vec::new();
        for transition in &definition.transitions {
            if transition.to.len() != 1 {
                return Err(invalid(format!(
                    "Transducer transition from '{}' must have exactly one target",
                    transition.from
                )));
            }
            if transition.stack_pop.is_some() || !transition.stack_push.is_empty() {
                return Err(invalid(format!(
                    "Transducer transition from '{}' must not contain stack effects",
                    transition.from
                )));
            }
            let matcher = match transition.matcher.as_ref() {
                Some(MatcherDefinition::Literal(event)) => EffectfulMatcher::Event(event.clone()),
                Some(MatcherDefinition::OneOf(values)) => EffectfulMatcher::OneOf(values.clone()),
                Some(MatcherDefinition::Range { start, end }) => EffectfulMatcher::Range {
                    start: single_char_matcher_bound("range.start", start)?,
                    end: single_char_matcher_bound("range.end", end)?,
                },
                Some(MatcherDefinition::Anything) => EffectfulMatcher::Any,
                Some(MatcherDefinition::Eof) => EffectfulMatcher::End,
                Some(other) => {
                    return Err(invalid(format!(
                        "Transducer matcher {:?} is not executable by EffectfulStateMachine yet",
                        other
                    )))
                }
                None => match transition.on.as_deref() {
                    Some(ANY_INPUT) => EffectfulMatcher::Any,
                    Some(END_INPUT) => EffectfulMatcher::End,
                    Some(event) => EffectfulMatcher::Event(event.to_string()),
                    None => {
                        return Err(invalid(format!(
                            "Transducer transition from '{}' must use `$end` for EOF, not null",
                            transition.from
                        )))
                    }
                },
            };
            // Without an evaluator, `build` reports the guard as unevaluated.
            if let (Some(_), Some(guard)) = (&guards, &transition.guard) {
                if !definition
                    .guards
                    .iter()
                    .any(|declared| declared.id == *guard)
                {
                    return Err(EffectfulError::UndeclaredGuard {
                        state: transition.from.clone(),
                        guard: guard.clone(),
                    });
                }
            }
            transitions.push(EffectfulTransition {
                source: transition.from.clone(),
                matcher,
                target: transition.to[0].clone(),
                effects: transition.actions.clone(),
                consume: transition.consume,
                guard: transition.guard.clone(),
            });
        }

        Self::build(states, alphabet, transitions, initial, final_states, guards)
    }

    /// Export this machine into the shared typed definition model.
    pub fn to_definition(&self, name: &str) -> StateMachineDefinition {
        let mut definition = StateMachineDefinition::new(name, MachineKind::Transducer);
        definition.initial = Some(self.initial.clone());
        definition.alphabet = sorted_strings(&self.alphabet);
        definition.states = sorted_strings(&self.states)
            .into_iter()
            .map(|id| StateDefinition {
                initial: id == self.initial,
                final_state: self.final_states.contains(&id),
                ..StateDefinition::new(id)
            })
            .collect();
        // Sorted and unique: two edges may share a guard.
        definition.guards = self
            .transitions
            .iter()
            .filter_map(|transition| transition.guard.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| GuardDefinition { id })
            .collect();
        definition.transitions = self
            .transitions
            .iter()
            .map(|transition| {
                let mut entry = TransitionDefinition::new(
                    transition.source.clone(),
                    Some(transition.matcher.as_definition_event()),
                    vec![transition.target.clone()],
                );
                entry.matcher = Some(match &transition.matcher {
                    EffectfulMatcher::Event(event) => MatcherDefinition::Literal(event.clone()),
                    EffectfulMatcher::OneOf(values) => MatcherDefinition::OneOf(values.clone()),
                    EffectfulMatcher::Range { start, end } => MatcherDefinition::Range {
                        start: start.to_string(),
                        end: end.to_string(),
                    },
                    EffectfulMatcher::Any => MatcherDefinition::Anything,
                    EffectfulMatcher::End => MatcherDefinition::Eof,
                });
                entry.actions = transition.effects.clone();
                entry.consume = transition.consume;
                entry.guard = transition.guard.clone();
                entry
            })
            .collect();
        definition
    }

    /// The finite set of states.
    pub fn states(&self) -> &HashSet<String> {
        &self.states
    }

    /// The finite set of ordinary input events.
    pub fn alphabet(&self) -> &HashSet<String> {
        &self.alphabet
    }

    /// Ordered transition table.
    pub fn transitions(&self) -> &[EffectfulTransition] {
        &self.transitions
    }

    /// The initial state.
    pub fn initial(&self) -> &str {
        &self.initial
    }

    /// The current state.
    pub fn current_state(&self) -> &str {
        &self.current
    }

    /// Whether the machine declares the given state identifier.
    pub fn has_state(&self, state: &str) -> bool {
        self.states.contains(state)
    }

    /// Force the current state to one of the declared machine states.
    ///
    /// Wrapper runtimes use this for controlled state changes such as HTML
    /// tokenizer return-state hops. Unknown targets are rejected so callers
    /// still fail closed.
    pub fn set_current_state(&mut self, state: impl Into<String>) -> Result<(), String> {
        let state = state.into();
        if !self.states.contains(&state) {
            return Err(format!("Unknown state '{state}'"));
        }
        self.current = state;
        Ok(())
    }

    /// Whether the current state is final.
    pub fn is_final(&self) -> bool {
        self.final_states.contains(&self.current)
    }

    /// Stop recording an execution trace, and free any entries already held.
    ///
    /// A machine records every step by default:
    ///
    /// | built with          | `process` returns the step | `trace()` after n steps | retained memory |
    /// |---------------------|----------------------------|-------------------------|-----------------|
    /// | (default)           | yes                        | n entries               | grows with n    |
    /// | `.without_trace()`  | yes                        | empty                   | constant        |
    ///
    /// A wrapper that feeds the machine unbounded or hostile input and never
    /// reads [`Self::trace`] (a lexer takes one step per code point) should
    /// build it with this, or it retains memory for every input (CWE-770).
    /// The choice survives [`Self::reset`] and `clone`.
    ///
    /// ```
    /// use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};
    /// use state_machine::EffectfulInput;
    /// use std::collections::HashSet;
    ///
    /// let mut machine = EffectfulStateMachine::new(
    ///     HashSet::from(["s".to_string()]),
    ///     HashSet::new(),
    ///     vec![EffectfulTransition::new("s", EffectfulMatcher::Any, "s")],
    ///     "s".to_string(),
    ///     HashSet::new(),
    /// )?
    /// .without_trace();
    ///
    /// let step = machine.process(EffectfulInput::event("a"))?;
    /// assert_eq!(step.to, "s");
    /// assert!(machine.trace().is_empty());
    /// # Ok::<(), String>(())
    /// ```
    pub fn without_trace(mut self) -> Self {
        self.record_trace = false;
        // A new `Vec`, not `clear`, so the old buffer is released.
        self.trace = Vec::new();
        self
    }

    /// Execution trace. Empty on a machine built with [`Self::without_trace`].
    pub fn trace(&self) -> &[EffectfulStep] {
        &self.trace
    }

    /// Reset the machine to its initial state and clear its trace.
    pub fn reset(&mut self) {
        self.current = self.initial.clone();
        self.trace.clear();
    }

    /// Process one input event or EOF sentinel and return the emitted effects.
    ///
    /// The first transition, in declaration order, whose source, matcher and
    /// guard all accept is taken. A guard that cannot be decided fails the
    /// step; the state and trace are then unchanged.
    pub fn process(&mut self, input: EffectfulInput<'_>) -> Result<EffectfulStep, String> {
        if let EffectfulInput::Event(event) = input {
            if !self.alphabet.contains(event) && !self.current_state_has_broad_transition() {
                return Err(format!("Event '{event}' is not in the alphabet"));
            }
        }

        let mut enabled = None;
        for transition in &self.transitions {
            // Source and matcher first: a guard is only asked about an edge
            // that could otherwise fire.
            if transition.source == self.current
                && transition.matcher.matches(input)
                && self.guard_holds(transition, input)?
            {
                enabled = Some(transition);
                break;
            }
        }
        let transition = enabled
            .ok_or_else(|| {
                format!(
                    "No transition from state '{}' on {}",
                    self.current,
                    input_label(input)
                )
            })?
            .clone();

        let step = EffectfulStep {
            from: self.current.clone(),
            input: match input {
                EffectfulInput::Event(event) => Some(event.to_string()),
                EffectfulInput::End => None,
            },
            to: transition.target.clone(),
            effects: transition.effects.clone(),
            consume: transition.consume,
        };
        self.current = transition.target;
        // The copy is made only when it will be kept: with recording off a
        // step costs no allocation beyond the value handed back.
        if self.record_trace {
            self.trace.push(step.clone());
        }
        Ok(step)
    }

    /// Whether `transition` is allowed to fire as far as its guard goes.
    fn guard_holds(
        &self,
        transition: &EffectfulTransition,
        input: EffectfulInput<'_>,
    ) -> Result<bool, EffectfulError> {
        let Some(guard) = &transition.guard else {
            return Ok(true);
        };
        // `build` admits no guard without an evaluator. Should that ever
        // change, a guard nobody can decide is an error, never a "yes".
        let slot = self.guards.as_ref();
        let InjectedGuards(evaluator) = slot.ok_or_else(|| unevaluated(transition, guard))?;
        let context = GuardContext {
            state: &transition.source,
            input,
            target: &transition.target,
        };
        evaluator
            .evaluate(guard, &context)
            .map_err(|error| EffectfulError::GuardFailed {
                state: transition.source.clone(),
                guard: guard.clone(),
                error,
            })
    }

    fn current_state_has_broad_transition(&self) -> bool {
        self.transitions.iter().any(|transition| {
            transition.source == self.current
                && matches!(
                    transition.matcher,
                    EffectfulMatcher::Any
                        | EffectfulMatcher::OneOf(_)
                        | EffectfulMatcher::Range { .. }
                )
        })
    }
}

fn invalid(message: impl Into<String>) -> EffectfulError {
    EffectfulError::Invalid(message.into())
}

fn unevaluated(transition: &EffectfulTransition, guard: &str) -> EffectfulError {
    EffectfulError::UnevaluatedGuard {
        state: transition.source.clone(),
        guard: guard.to_string(),
    }
}

/// Refuse a matcher no input can satisfy: it would leave the transition dead
/// with nothing to say why.
///
/// | matcher      | verdict                        |
/// |--------------|--------------------------------|
/// | `'0'..='9'`  | fine                           |
/// | `'5'..='5'`  | fine, one code point           |
/// | `'9'..='0'`  | [`EffectfulError::ReversedRange`] |
/// | one of `""`  | [`EffectfulError::EmptyOneOf`]    |
fn reject_dead_matcher(transition: &EffectfulTransition) -> Result<(), EffectfulError> {
    match &transition.matcher {
        EffectfulMatcher::Range { start, end } if start > end => {
            Err(EffectfulError::ReversedRange {
                state: transition.source.clone(),
                start: *start,
                end: *end,
            })
        }
        EffectfulMatcher::OneOf(values) if values.is_empty() => Err(EffectfulError::EmptyOneOf {
            state: transition.source.clone(),
        }),
        _ => Ok(()),
    }
}

fn input_label(input: EffectfulInput<'_>) -> String {
    match input {
        EffectfulInput::Event(event) => format!("'{event}'"),
        EffectfulInput::End => "EOF".to_string(),
    }
}

fn unique_string_set(field: &str, values: &[String]) -> Result<HashSet<String>, EffectfulError> {
    let mut set = HashSet::new();
    for value in values {
        if value.is_empty() {
            return Err(invalid(format!("{field} entries must not be empty")));
        }
        if !set.insert(value.clone()) {
            return Err(invalid(format!("Duplicate {field} entry '{value}'")));
        }
    }
    Ok(set)
}

fn single_char_matcher_bound(field: &str, value: &str) -> Result<char, EffectfulError> {
    let mut chars = value.chars();
    let ch = chars
        .next()
        .ok_or_else(|| invalid(format!("{field} must contain exactly one code point")))?;
    if chars.next().is_some() {
        return Err(invalid(format!(
            "{field} must contain exactly one code point"
        )));
    }
    Ok(ch)
}

fn sorted_strings(values: &HashSet<String>) -> Vec<String> {
    let mut sorted: Vec<String> = values.iter().cloned().collect();
    sorted.sort();
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `build` makes "guarded, but no evaluator" impossible, so this test
    /// breaks that invariant by hand. The second line of defence must still
    /// hold: the transition does not fire.
    #[test]
    fn a_guard_nobody_can_decide_never_fires() {
        let states = HashSet::from(["s".to_string()]);
        let edge = EffectfulTransition::new("s", EffectfulMatcher::Any, "s");
        let mut machine = EffectfulStateMachine::new(
            states.clone(),
            HashSet::new(),
            vec![edge],
            "s".to_string(),
            states,
        )
        .unwrap();
        machine.transitions[0].guard = Some("may".to_string());

        let error = machine.process(EffectfulInput::event("a")).unwrap_err();
        assert!(error.contains("no guard evaluator was supplied"), "{error}");
        assert!(machine.trace().is_empty());
    }
}
