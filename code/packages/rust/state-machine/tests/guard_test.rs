//! Guards and dead matchers.
//!
//! Two promises are tested here:
//!
//! 1. A guarded transition fires **only** when an injected evaluator says
//!    `Ok(true)`. With no evaluator the machine is never built.
//! 2. A matcher that can never match is refused, both when a machine is
//!    constructed and when a definition is imported.
//!
//! The fixtures use one small machine:
//!
//! ```text
//!   start ──a [when "may"]──► guarded
//!   start ──a──────────────► fallback        (only in some tests)
//! ```

use std::collections::HashSet;
use std::error::Error as _;
use std::sync::{Arc, Mutex};

use state_machine::{
    EffectfulError, EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulTransition,
    GuardContext, GuardDefinition, GuardError, GuardEvaluator, MachineKind, MatcherDefinition,
    StateDefinition, StateMachineDefinition, TransitionDefinition, DFA, NFA,
};
use state_machine::{PDATransition, PushdownAutomaton};

// ---------------------------------------------------------------------------
// Fakes
// ---------------------------------------------------------------------------

/// One question put to the fake: guard, state, input, target.
type Question = (String, String, Option<String>, String);

/// The closure a [`Fake`] answers with.
type Answer = dyn Fn(&str) -> Result<bool, GuardError> + Send + Sync + std::panic::RefUnwindSafe;

/// A closure-backed evaluator that also writes down what it was asked.
struct Fake {
    answer: Box<Answer>,
    asked: Mutex<Vec<Question>>,
}

fn fake(
    answer: impl Fn(&str) -> Result<bool, GuardError>
        + Send
        + Sync
        + std::panic::RefUnwindSafe
        + 'static,
) -> Arc<Fake> {
    Arc::new(Fake {
        answer: Box::new(answer),
        asked: Mutex::new(Vec::new()),
    })
}

impl Fake {
    fn asked(&self) -> Vec<Question> {
        self.asked.lock().unwrap().clone()
    }
}

impl GuardEvaluator for Fake {
    fn evaluate(&self, guard: &str, context: &GuardContext<'_>) -> Result<bool, GuardError> {
        let input = match context.input {
            EffectfulInput::Event(event) => Some(event.to_string()),
            EffectfulInput::End => None,
        };
        self.asked.lock().unwrap().push((
            guard.to_string(),
            context.state.to_string(),
            input,
            context.target.to_string(),
        ));
        (self.answer)(guard)
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn edge(matcher: EffectfulMatcher, target: &str) -> EffectfulTransition {
    EffectfulTransition::new("start", matcher, target)
}

fn on_a() -> EffectfulMatcher {
    EffectfulMatcher::Event("a".to_string())
}

fn build(
    transitions: Vec<EffectfulTransition>,
    evaluator: Arc<Fake>,
) -> Result<EffectfulStateMachine, EffectfulError> {
    EffectfulStateMachine::new_with_guards(
        set(&["start", "guarded", "fallback"]),
        set(&["a", "b"]),
        transitions,
        "start".to_string(),
        set(&["guarded"]),
        evaluator,
    )
}

fn build_unguarded(
    transitions: Vec<EffectfulTransition>,
) -> Result<EffectfulStateMachine, EffectfulError> {
    EffectfulStateMachine::new(
        set(&["start", "guarded", "fallback"]),
        set(&["a", "b"]),
        transitions,
        "start".to_string(),
        set(&["guarded"]),
    )
}

/// A transducer definition with one edge guarded by the declared guard `may`.
fn guarded_definition() -> StateMachineDefinition {
    let mut definition = StateMachineDefinition::new("guarded", MachineKind::Transducer);
    definition.initial = Some("start".to_string());
    definition.alphabet = strings(&["a"]);
    definition.guards = vec![GuardDefinition {
        id: "may".to_string(),
    }];
    definition.states = vec![
        StateDefinition {
            initial: true,
            ..StateDefinition::new("start")
        },
        StateDefinition::new("guarded"),
    ];
    let mut edge = TransitionDefinition::new("start", Some("a".to_string()), strings(&["guarded"]));
    edge.guard = Some("may".to_string());
    definition.transitions = vec![edge];
    definition
}

fn unevaluated() -> EffectfulError {
    EffectfulError::UnevaluatedGuard {
        state: "start".to_string(),
        guard: "may".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Fail closed: no evaluator, no machine
// ---------------------------------------------------------------------------

#[test]
fn importing_a_guard_without_an_evaluator_is_refused() {
    let error = EffectfulStateMachine::from_definition(&guarded_definition()).unwrap_err();
    assert_eq!(error, unevaluated());
    assert_eq!(
        error.to_string(),
        "Transition from 'start' is guarded by 'may' but no guard evaluator was supplied"
    );
}

#[test]
fn constructing_a_guard_without_an_evaluator_is_refused() {
    let error = build_unguarded(vec![edge(on_a(), "guarded").guarded_by("may")]).unwrap_err();
    assert_eq!(error, unevaluated());
}

/// The control: the same fixtures minus the guard are fine without one.
#[test]
fn the_same_machine_without_the_guard_needs_no_evaluator() {
    let mut definition = guarded_definition();
    definition.transitions[0].guard = None;
    assert!(EffectfulStateMachine::from_definition(&definition).is_ok());
    assert!(build_unguarded(vec![edge(on_a(), "guarded")]).is_ok());
}

#[test]
fn a_definition_must_declare_the_guards_it_uses() {
    let mut definition = guarded_definition();
    definition.guards.clear();
    let error = EffectfulStateMachine::from_definition_with_guards(&definition, fake(|_| Ok(true)))
        .unwrap_err();
    assert_eq!(
        error,
        EffectfulError::UndeclaredGuard {
            state: "start".to_string(),
            guard: "may".to_string(),
        }
    );
    assert_eq!(
        error.to_string(),
        "Transition from 'start' is guarded by undeclared guard 'may'"
    );
}

/// DFAs, NFAs and PDAs have nowhere to put an evaluator, so their importers
/// refuse a guard instead of dropping it.
#[test]
fn recognisers_refuse_guarded_definitions() {
    let guard = |mut definition: StateMachineDefinition| {
        definition.transitions[0].guard = Some("may".to_string());
        definition
    };
    let states = set(&["start"]);
    let alphabet = set(&["a"]);
    let dfa = DFA::new(
        states.clone(),
        alphabet.clone(),
        [(("start".into(), "a".into()), "start".into())].into(),
        "start".into(),
        HashSet::new(),
    )
    .unwrap()
    .to_definition("d");
    let nfa = NFA::new(
        states.clone(),
        alphabet.clone(),
        [(("start".into(), "a".into()), set(&["start"]))].into(),
        "start".into(),
        HashSet::new(),
    )
    .unwrap()
    .to_definition("n");
    let pda = PushdownAutomaton::new(
        states,
        alphabet,
        set(&["$"]),
        vec![PDATransition {
            source: "start".into(),
            event: Some("a".into()),
            stack_read: "$".into(),
            target: "start".into(),
            stack_push: strings(&["$"]),
        }],
        "start".into(),
        "$".into(),
        HashSet::new(),
    )
    .unwrap()
    .to_definition("p");

    // Each imports before the guard is added, so the guard is what is refused.
    assert!(DFA::from_definition(&dfa).is_ok());
    assert!(NFA::from_definition(&nfa).is_ok());
    assert!(PushdownAutomaton::from_definition(&pda).is_ok());

    let expected = unevaluated().to_string();
    assert_eq!(DFA::from_definition(&guard(dfa)).unwrap_err(), expected);
    assert_eq!(NFA::from_definition(&guard(nfa)).unwrap_err(), expected);
    assert_eq!(
        PushdownAutomaton::from_definition(&guard(pda)).unwrap_err(),
        expected
    );
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

#[test]
fn a_true_guard_fires_and_is_told_about_the_step() {
    let guards = fake(|_| Ok(true));
    let mut machine =
        EffectfulStateMachine::from_definition_with_guards(&guarded_definition(), guards.clone())
            .unwrap();

    let step = machine.process(EffectfulInput::event("a")).unwrap();
    assert_eq!(step.to, "guarded");
    assert_eq!(
        guards.asked(),
        vec![(
            "may".to_string(),
            "start".to_string(),
            Some("a".to_string()),
            "guarded".to_string()
        )]
    );
}

#[test]
fn a_false_guard_falls_through_to_the_next_transition() {
    let mut machine = build(
        vec![
            edge(on_a(), "guarded").guarded_by("may"),
            edge(on_a(), "fallback"),
        ],
        fake(|_| Ok(false)),
    )
    .unwrap();
    assert_eq!(
        machine.process(EffectfulInput::event("a")).unwrap().to,
        "fallback"
    );
}

#[test]
fn a_false_guard_with_no_fallback_is_an_ordinary_miss() {
    let mut machine = build(
        vec![edge(on_a(), "guarded").guarded_by("may")],
        fake(|_| Ok(false)),
    )
    .unwrap();
    let error = machine.process(EffectfulInput::event("a")).unwrap_err();
    assert_eq!(error, "No transition from state 'start' on 'a'");
    assert_eq!(machine.current_state(), "start");
    assert!(machine.trace().is_empty());
}

/// An evaluator that cannot answer must not select the fallback.
#[test]
fn a_failing_guard_fails_the_step_and_nothing_fires() {
    let mut machine = build(
        vec![
            edge(on_a(), "guarded").guarded_by("may"),
            edge(on_a(), "fallback"),
        ],
        fake(|_| Err(GuardError::new("no idea"))),
    )
    .unwrap();
    let error = machine.process(EffectfulInput::event("a")).unwrap_err();
    assert_eq!(
        error,
        "Guard 'may' on transition from 'start' failed: no idea"
    );
    assert_eq!(machine.current_state(), "start");
    assert!(machine.trace().is_empty());
}

/// A guard is asked only about an edge that the state and the matcher already
/// accept, and nothing past the edge that fires is asked at all.
#[test]
fn guards_are_asked_lazily_in_declaration_order() {
    let guards = fake(|guard| Ok(guard != "no"));
    let mut machine = build(
        vec![
            EffectfulTransition::new("fallback", on_a(), "start").guarded_by("other-state"),
            edge(EffectfulMatcher::Event("b".to_string()), "fallback").guarded_by("other-input"),
            edge(on_a(), "guarded").guarded_by("no"),
            edge(on_a(), "guarded").guarded_by("yes"),
            edge(on_a(), "fallback").guarded_by("never-reached"),
        ],
        guards.clone(),
    )
    .unwrap();
    machine.process(EffectfulInput::event("a")).unwrap();
    let names: Vec<String> = guards
        .asked()
        .into_iter()
        .map(|question| question.0)
        .collect();
    assert_eq!(names, strings(&["no", "yes"]));
}

#[test]
fn end_of_input_edges_are_guarded_too() {
    let guards = fake(|_| Ok(false));
    let mut machine = build(
        vec![edge(EffectfulMatcher::End, "guarded")
            .consuming(false)
            .guarded_by("may")],
        guards.clone(),
    )
    .unwrap();
    assert!(machine.process(EffectfulInput::end()).is_err());
    assert_eq!(guards.asked()[0].2, None);
}

#[test]
fn a_clone_and_a_traceless_machine_keep_their_guards() {
    let guards = fake(|_| Ok(false));
    let machine = build(
        vec![edge(on_a(), "guarded").guarded_by("may")],
        guards.clone(),
    )
    .unwrap()
    .without_trace();
    assert!(format!("{machine:?}").contains("GuardEvaluator"));
    assert!(machine.clone().process(EffectfulInput::event("a")).is_err());
    assert_eq!(guards.asked().len(), 1);
}

#[test]
fn export_keeps_guards_and_declares_each_once() {
    let guards = fake(|_| Ok(true));
    let machine = build(
        vec![
            edge(on_a(), "guarded").guarded_by("may"),
            edge(EffectfulMatcher::Any, "fallback").guarded_by("may"),
        ],
        guards.clone(),
    )
    .unwrap();
    let definition = machine.to_definition("exported");
    assert_eq!(
        definition.guards,
        vec![GuardDefinition {
            id: "may".to_string()
        }]
    );
    // A round trip cannot quietly shed the guard.
    assert!(EffectfulStateMachine::from_definition(&definition).is_err());
    let imported = EffectfulStateMachine::from_definition_with_guards(&definition, guards).unwrap();
    assert_eq!(imported.transitions(), machine.transitions());
}

/// Property: whatever the table looks like, if the evaluator says "false" then
/// no guarded transition ever fires.
///
/// Rather than sample, every table of up to four edges is tried. Each edge is
/// one of `3 matchers x guarded-or-not`, so there are 6 + 36 + 216 + 1296
/// tables. A guarded edge targets `guarded`, an unguarded one `fallback`,
/// which makes "did a guarded edge fire?" visible in the step.
#[test]
fn property_a_false_guard_never_fires() {
    let matchers = [on_a(), EffectfulMatcher::Any, EffectfulMatcher::End];
    let kinds = matchers.len() * 2;
    let mut fired_unguarded = 0;
    for length in 1..=4u32 {
        for code in 0..kinds.pow(length) {
            let mut digits = code;
            let table: Vec<EffectfulTransition> = (0..length)
                .map(|_| {
                    let kind = digits % kinds;
                    digits /= kinds;
                    let matcher = matchers[kind / 2].clone();
                    let consume = matcher != EffectfulMatcher::End;
                    let guarded = kind % 2 == 1;
                    let target = if guarded { "guarded" } else { "fallback" };
                    let transition = edge(matcher, target).consuming(consume);
                    if guarded {
                        transition.guarded_by("may")
                    } else {
                        transition
                    }
                })
                .collect();
            let mut machine = build(table, fake(|_| Ok(false))).unwrap();
            for input in [
                EffectfulInput::event("a"),
                EffectfulInput::event("b"),
                EffectfulInput::end(),
            ] {
                machine.reset();
                if let Ok(step) = machine.process(input) {
                    assert_eq!(step.to, "fallback", "table {code} of length {length}");
                    fired_unguarded += 1;
                }
            }
        }
    }
    // Negative control: the property is not holding because nothing ever fires.
    assert!(fired_unguarded > 0);
}

#[test]
fn errors_expose_their_cause() {
    let cause = GuardError::new("boom");
    assert_eq!(cause.to_string(), "boom");
    let failed = EffectfulError::GuardFailed {
        state: "start".to_string(),
        guard: "may".to_string(),
        error: cause,
    };
    assert_eq!(failed.source().unwrap().to_string(), "boom");
    assert!(unevaluated().source().is_none());
}

// ---------------------------------------------------------------------------
// Matchers that can never match
// ---------------------------------------------------------------------------

fn range(start: char, end: char) -> EffectfulMatcher {
    EffectfulMatcher::Range { start, end }
}

#[test]
fn construction_rejects_a_reversed_range() {
    let error = build_unguarded(vec![edge(range('9', '0'), "guarded")]).unwrap_err();
    assert_eq!(
        error,
        EffectfulError::ReversedRange {
            state: "start".to_string(),
            start: '9',
            end: '0',
        }
    );
    assert_eq!(
        error.to_string(),
        "Transition from 'start' has reversed range '9'..='0', which matches nothing"
    );
}

#[test]
fn construction_rejects_an_empty_one_of() {
    let error = build_unguarded(vec![edge(
        EffectfulMatcher::OneOf(String::new()),
        "guarded",
    )])
    .unwrap_err();
    assert_eq!(
        error,
        EffectfulError::EmptyOneOf {
            state: "start".to_string()
        }
    );
    assert_eq!(
        error.to_string(),
        "Transition from 'start' has an empty one-of set, which matches nothing"
    );
}

/// The boundary: the smallest matchers that can match are accepted.
#[test]
fn a_single_code_point_range_or_set_is_fine() {
    assert!(build_unguarded(vec![
        edge(range('5', '5'), "guarded"),
        edge(EffectfulMatcher::OneOf("x".to_string()), "guarded"),
    ])
    .is_ok());
}

#[test]
fn import_rejects_dead_matchers() {
    let import = |matcher: MatcherDefinition| {
        let mut definition = guarded_definition();
        definition.transitions[0].guard = None;
        definition.transitions[0].matcher = Some(matcher);
        EffectfulStateMachine::from_definition(&definition)
    };
    let reversed = import(MatcherDefinition::Range {
        start: "9".to_string(),
        end: "0".to_string(),
    });
    assert!(matches!(
        reversed,
        Err(EffectfulError::ReversedRange { .. })
    ));
    let empty = import(MatcherDefinition::OneOf(String::new()));
    assert!(matches!(empty, Err(EffectfulError::EmptyOneOf { .. })));
}

/// Forcing a declared state is allowed; guards are unaffected by how the
/// machine got there.
#[test]
fn a_forced_state_is_reported_to_the_guard() {
    let guards = fake(|_| Ok(true));
    let mut machine = build(
        vec![EffectfulTransition::new("fallback", on_a(), "guarded").guarded_by("may")],
        guards.clone(),
    )
    .unwrap();
    machine.set_current_state("fallback").unwrap();
    machine.process(EffectfulInput::event("a")).unwrap();
    assert_eq!(guards.asked()[0].1, "fallback");
}
