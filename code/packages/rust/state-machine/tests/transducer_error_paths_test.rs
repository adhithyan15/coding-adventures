//! How an effectful state machine says "no".
//!
//! A tokenizer runtime is often built from data it did not write: a definition
//! file is parsed by a sibling crate and handed to
//! [`EffectfulStateMachine::from_definition`].  Every check below is a place
//! where bad data must stop with an explanation instead of becoming a machine
//! that quietly does the wrong thing.
//!
//! There are three gates, and the tests walk through them in order:
//!
//! ```text
//!   typed definition ──► from_definition ──► new ──► process
//!                        (shape of data)     (graph  (one input
//!                                             is     at a time)
//!                                             closed)
//! ```
//!
//! Each test compares the *whole* error message.  `is_err()` alone would still
//! pass if the wrong check fired first.

use std::collections::HashSet;

use state_machine::{
    EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulTransition, MachineKind,
    MatcherDefinition, StateDefinition, StateMachineDefinition, TransitionDefinition, ANY_INPUT,
    END_INPUT,
};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

/// The smallest interesting valid definition: two states and one `a` edge.
///
/// Each rejection test starts from this and breaks exactly one thing, so the
/// error it sees can only be about that thing.
fn valid_definition() -> StateMachineDefinition {
    let mut definition = StateMachineDefinition::new("minimal", MachineKind::Transducer);
    definition.initial = Some("start".to_string());
    definition.alphabet = strings(&["a"]);
    definition.states = vec![
        StateDefinition {
            initial: true,
            ..StateDefinition::new("start")
        },
        StateDefinition {
            final_state: true,
            ..StateDefinition::new("done")
        },
    ];
    definition.transitions = vec![edge(Some("a"))];
    definition
}

/// A `start -> done` transition described only by its `on` string.
fn edge(on: Option<&str>) -> TransitionDefinition {
    TransitionDefinition::new("start", on.map(str::to_string), strings(&["done"]))
}

/// The message `from_definition` rejects `definition` with.
fn import_error(definition: &StateMachineDefinition) -> String {
    EffectfulStateMachine::from_definition(definition)
        .expect_err("the definition should have been rejected")
        .to_string()
}

/// Break the valid definition with `change` and return the rejection.
fn error_after(change: impl FnOnce(&mut StateMachineDefinition)) -> String {
    let mut definition = valid_definition();
    change(&mut definition);
    import_error(&definition)
}

/// Build a machine directly, bypassing the definition layer, over the states
/// `start` and `done` and the alphabet `{a}`.
fn build(transitions: Vec<EffectfulTransition>) -> Result<EffectfulStateMachine, String> {
    EffectfulStateMachine::new(
        set(&["start", "done"]),
        set(&["a"]),
        transitions,
        "start".to_string(),
        set(&["done"]),
    )
    .map_err(String::from)
}

fn event_matcher(event: &str) -> EffectfulMatcher {
    EffectfulMatcher::Event(event.to_string())
}

// ---------------------------------------------------------------------------
// The control: the fixture itself must import
// ---------------------------------------------------------------------------

#[test]
fn the_unbroken_fixture_imports() {
    let machine = EffectfulStateMachine::from_definition(&valid_definition()).unwrap();
    assert_eq!(machine.initial(), "start");
}

// ---------------------------------------------------------------------------
// Gate 1: the constructor requires a closed graph
// ---------------------------------------------------------------------------

#[test]
fn a_machine_needs_at_least_one_state() {
    let error = EffectfulStateMachine::new(
        HashSet::new(),
        HashSet::new(),
        Vec::new(),
        "start".to_string(),
        HashSet::new(),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(error, "States set must be non-empty");
}

#[test]
fn the_initial_state_must_be_declared() {
    let error = EffectfulStateMachine::new(
        set(&["start"]),
        HashSet::new(),
        Vec::new(),
        "ghost".to_string(),
        HashSet::new(),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(error, "Initial state 'ghost' is not in the states set");
}

#[test]
fn every_final_state_must_be_declared() {
    let error = EffectfulStateMachine::new(
        set(&["start"]),
        HashSet::new(),
        Vec::new(),
        "start".to_string(),
        set(&["ghost"]),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(error, "Final state 'ghost' is not in the states set");
}

#[test]
fn a_transition_cannot_leave_an_undeclared_state() {
    let error = build(vec![EffectfulTransition::new(
        "ghost",
        event_matcher("a"),
        "done",
    )])
    .unwrap_err();
    assert_eq!(error, "Transition source 'ghost' is not in the states set");
}

#[test]
fn a_transition_cannot_enter_an_undeclared_state() {
    let error = build(vec![EffectfulTransition::new(
        "start",
        event_matcher("a"),
        "ghost",
    )])
    .unwrap_err();
    assert_eq!(error, "Transition target 'ghost' is not in the states set");
}

#[test]
fn a_literal_event_must_belong_to_the_alphabet() {
    let error = build(vec![EffectfulTransition::new(
        "start",
        event_matcher("z"),
        "done",
    )])
    .unwrap_err();
    assert_eq!(error, "Transition event 'z' is not in the alphabet");
}

/// End of input is not a character, so there is nothing to advance past.  A
/// consuming EOF edge would ask the caller to move its cursor off the end.
#[test]
fn an_end_of_input_edge_must_not_consume() {
    let error = build(vec![EffectfulTransition::new(
        "start",
        EffectfulMatcher::End,
        "done",
    )])
    .unwrap_err();
    assert_eq!(error, "EOF transition from 'start' must not consume input");
}

// ---------------------------------------------------------------------------
// Gate 2: the importer checks the shape of the typed data
// ---------------------------------------------------------------------------

#[test]
fn only_transducer_definitions_are_accepted() {
    let error = error_after(|d| d.kind = MachineKind::Dfa);
    assert_eq!(
        error,
        "Definition kind mismatch: expected transducer, found dfa"
    );
}

#[test]
fn state_identifiers_must_not_be_empty() {
    let error = error_after(|d| d.states.push(StateDefinition::new("")));
    assert_eq!(error, "State identifiers must not be empty");
}

#[test]
fn state_identifiers_must_be_unique() {
    let error = error_after(|d| d.states.push(StateDefinition::new("done")));
    assert_eq!(error, "Duplicate state 'done'");
}

/// The initial state is written down twice, at the root of the definition and
/// as a flag on the state.  The two must agree, and the four ways they can
/// disagree each have their own message:
///
/// | root `initial` | flagged states | message                        |
/// |----------------|----------------|--------------------------------|
/// | absent         | any            | must declare an initial state  |
/// | `start`        | none           | must flag exactly one          |
/// | `start`        | `done`         | mismatch                       |
/// | `start`        | `start`,`done` | must flag exactly one, found … |
#[test]
fn the_root_must_name_an_initial_state() {
    let error = error_after(|d| d.initial = None);
    assert_eq!(error, "Definition must declare an initial state");
}

#[test]
fn some_state_must_be_flagged_initial() {
    let error = error_after(|d| d.states[0].initial = false);
    assert_eq!(error, "Definition must flag exactly one initial state");
}

#[test]
fn the_flagged_state_must_match_the_root() {
    let error = error_after(|d| {
        d.states[0].initial = false;
        d.states[1].initial = true;
    });
    assert_eq!(
        error,
        "Initial state mismatch: root initial 'start' but state 'done' is flagged"
    );
}

#[test]
fn only_one_state_may_be_flagged_initial() {
    let error = error_after(|d| d.states[1].initial = true);
    assert_eq!(
        error,
        r#"Definition must flag exactly one initial state, found ["start", "done"]"#
    );
}

#[test]
fn alphabet_entries_must_not_be_empty() {
    let error = error_after(|d| d.alphabet.push(String::new()));
    assert_eq!(error, "alphabet entries must not be empty");
}

#[test]
fn alphabet_entries_must_be_unique() {
    let error = error_after(|d| d.alphabet.push("a".to_string()));
    assert_eq!(error, "Duplicate alphabet entry 'a'");
}

/// A transducer has no stack.  Silently ignoring one would turn a mislabelled
/// pushdown automaton into a different machine.
#[test]
fn stack_declarations_are_rejected() {
    const MESSAGE: &str = "Transducer definitions must not declare stack alphabet or initial stack";

    let with_alphabet = error_after(|d| d.stack_alphabet = strings(&["$"]));
    assert_eq!(with_alphabet, MESSAGE);

    let with_marker = error_after(|d| d.initial_stack = Some("$".to_string()));
    assert_eq!(with_marker, MESSAGE);
}

#[test]
fn a_transition_needs_exactly_one_target() {
    const MESSAGE: &str = "Transducer transition from 'start' must have exactly one target";

    let none = error_after(|d| d.transitions[0].to.clear());
    assert_eq!(none, MESSAGE);

    let two = error_after(|d| d.transitions[0].to.push("start".to_string()));
    assert_eq!(two, MESSAGE);
}

#[test]
fn stack_effects_on_a_transition_are_rejected() {
    const MESSAGE: &str = "Transducer transition from 'start' must not contain stack effects";

    let pop = error_after(|d| d.transitions[0].stack_pop = Some("$".to_string()));
    assert_eq!(pop, MESSAGE);

    let push = error_after(|d| d.transitions[0].stack_push = strings(&["$"]));
    assert_eq!(push, MESSAGE);
}

/// The definition layer can describe richer matchers than this runtime can
/// execute.  They are refused by name rather than approximated.
#[test]
fn unexecutable_matchers_are_refused() {
    let unsupported = [
        MatcherDefinition::Class("digit".to_string()),
        MatcherDefinition::AnyOfClasses(strings(&["digit"])),
        MatcherDefinition::Lookahead(Box::new(MatcherDefinition::Anything)),
    ];
    for matcher in unsupported {
        let expected = format!(
            "Transducer matcher {matcher:?} is not executable by EffectfulStateMachine yet"
        );
        let error = error_after(|d| d.transitions[0].matcher = Some(matcher));
        assert_eq!(error, expected);
    }
}

#[test]
fn a_range_bound_must_be_exactly_one_code_point() {
    let cases = [
        ("", "9", "range.start must contain exactly one code point"),
        ("01", "9", "range.start must contain exactly one code point"),
        ("0", "", "range.end must contain exactly one code point"),
        ("0", "89", "range.end must contain exactly one code point"),
    ];
    for (start, end, expected) in cases {
        let error = error_after(|d| {
            d.transitions[0].matcher = Some(MatcherDefinition::Range {
                start: start.to_string(),
                end: end.to_string(),
            });
        });
        assert_eq!(error, expected, "range {start:?}..={end:?}");
    }
}

/// With no typed matcher the `on` string is all there is.  `None` means
/// "epsilon" elsewhere in this crate, which a transducer does not have, so it
/// is refused with a pointer to the spelling that was probably intended.
#[test]
fn a_transition_with_no_matcher_and_no_event_is_refused() {
    let error = error_after(|d| d.transitions = vec![edge(None)]);
    assert_eq!(
        error,
        "Transducer transition from 'start' must use `$end` for EOF, not null"
    );
}

/// The three meanings an `on` string can have when there is no typed matcher.
#[test]
fn bare_event_strings_select_the_matcher() {
    let mut definition = valid_definition();
    let mut at_end = edge(Some(END_INPUT));
    at_end.consume = false;
    definition.transitions = vec![edge(Some("a")), edge(Some(ANY_INPUT)), at_end];

    let machine = EffectfulStateMachine::from_definition(&definition).unwrap();
    let matchers: Vec<&EffectfulMatcher> = machine
        .transitions()
        .iter()
        .map(|transition| &transition.matcher)
        .collect();
    assert_eq!(
        matchers,
        vec![
            &event_matcher("a"),
            &EffectfulMatcher::Any,
            &EffectfulMatcher::End
        ]
    );
}

// ---------------------------------------------------------------------------
// Gate 3: processing fails closed and leaves the machine where it was
// ---------------------------------------------------------------------------

/// A machine that reads one `a` and then has nowhere to go.
fn one_shot() -> EffectfulStateMachine {
    build(vec![EffectfulTransition::new(
        "start",
        event_matcher("a"),
        "done",
    )])
    .unwrap()
}

#[test]
fn an_unknown_event_is_reported_when_nothing_could_match_it() {
    let mut machine = one_shot();
    let error = machine.process(EffectfulInput::event("z")).unwrap_err();
    assert_eq!(error, "Event 'z' is not in the alphabet");
    assert_eq!(machine.current_state(), "start");
    assert!(machine.trace().is_empty());
}

#[test]
fn a_known_event_with_no_edge_names_the_state_and_the_event() {
    let mut machine = one_shot();
    machine.process(EffectfulInput::event("a")).unwrap();

    let error = machine.process(EffectfulInput::event("a")).unwrap_err();
    assert_eq!(error, "No transition from state 'done' on 'a'");
    assert_eq!(machine.current_state(), "done");
    assert_eq!(machine.trace().len(), 1);
}

#[test]
fn an_unexpected_end_of_input_is_reported_as_eof() {
    let mut machine = one_shot();
    let error = machine.process(EffectfulInput::end()).unwrap_err();
    assert_eq!(error, "No transition from state 'start' on EOF");
    assert_eq!(machine.current_state(), "start");
}

/// `OneOf` and `Range` look outside the declared alphabet, but only at single
/// code points.  A longer event passes the alphabet gate (the state has a broad
/// edge) and is then matched by neither.
#[test]
fn class_matchers_refuse_events_longer_than_one_code_point() {
    let mut machine = build(vec![
        EffectfulTransition::new("start", EffectfulMatcher::OneOf("xy".to_string()), "done"),
        EffectfulTransition::new(
            "start",
            EffectfulMatcher::Range {
                start: '0',
                end: '9',
            },
            "done",
        ),
    ])
    .unwrap();

    for event in ["xy", "12", ""] {
        let error = machine.process(EffectfulInput::event(event)).unwrap_err();
        assert_eq!(
            error,
            format!("No transition from state 'start' on '{event}'")
        );
    }
}

#[test]
fn forcing_an_undeclared_state_is_refused() {
    let mut machine = one_shot();
    let error = machine.set_current_state("ghost").unwrap_err();
    assert_eq!(error, "Unknown state 'ghost'");
    assert_eq!(machine.current_state(), "start");
}

// ---------------------------------------------------------------------------
// The read-only surface and the export direction
// ---------------------------------------------------------------------------

#[test]
fn accessors_report_the_declared_machine_and_reset_rewinds_it() {
    let mut machine = one_shot();
    assert_eq!(machine.states(), &set(&["start", "done"]));
    assert_eq!(machine.alphabet(), &set(&["a"]));
    assert_eq!(machine.initial(), "start");
    assert!(machine.has_state("done"));
    assert!(!machine.has_state("ghost"));

    machine.process(EffectfulInput::event("a")).unwrap();
    assert!(machine.is_final());

    machine.reset();
    assert_eq!(machine.current_state(), "start");
    assert!(machine.trace().is_empty());
    assert!(!machine.is_final());
}

/// `OneOf` and `Range` have no literal event of their own, so the definition
/// layer files them under `$any` and keeps the exact rule in `matcher`.  The
/// typed matcher is what survives a round trip.
#[test]
fn class_matchers_survive_export_and_import() {
    let one_of = EffectfulMatcher::OneOf("xy".to_string());
    let range = EffectfulMatcher::Range {
        start: '0',
        end: '9',
    };
    assert_eq!(one_of.as_definition_event(), ANY_INPUT);
    assert_eq!(range.as_definition_event(), ANY_INPUT);

    let machine = build(vec![
        EffectfulTransition::new("start", one_of.clone(), "done"),
        EffectfulTransition::new("start", range.clone(), "done"),
    ])
    .unwrap();
    let definition = machine.to_definition("classes");

    assert_eq!(
        definition.transitions[0].matcher,
        Some(MatcherDefinition::OneOf("xy".to_string()))
    );
    assert_eq!(
        definition.transitions[1].matcher,
        Some(MatcherDefinition::Range {
            start: "0".to_string(),
            end: "9".to_string(),
        })
    );

    let imported = EffectfulStateMachine::from_definition(&definition).unwrap();
    assert_eq!(imported.transitions(), machine.transitions());
}
