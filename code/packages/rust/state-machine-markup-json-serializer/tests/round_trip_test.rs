//! A round trip must not change what a machine accepts, or lose any part of
//! its definition. Writing only a transition's `on` would turn a `range` or
//! `one_of` matcher into `$any`.

use std::collections::HashSet;
use std::sync::Arc;

use state_machine::{
    EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulTransition,
    FixtureDefinition, GuardContext, GuardDefinition, GuardError, GuardEvaluator, InputDefinition,
    MachineKind, MatcherDefinition, RegisterDefinition, StateDefinition, StateMachineDefinition,
    TokenDefinition, TransitionDefinition,
};
use state_machine_markup_json_deserializer::from_states_json;
use state_machine_markup_json_serializer::to_states_json;

/// Says yes to every guard.
struct Yes;

impl GuardEvaluator for Yes {
    fn evaluate(&self, _: &str, _: &GuardContext<'_>) -> Result<bool, GuardError> {
        Ok(true)
    }
}

fn round_trip(definition: &StateMachineDefinition) -> StateMachineDefinition {
    from_states_json(&to_states_json(definition)).unwrap()
}

fn edge(matcher: EffectfulMatcher, target: &str) -> EffectfulTransition {
    EffectfulTransition::new("s", matcher, target)
}

fn digits() -> EffectfulMatcher {
    EffectfulMatcher::Range {
        start: '0',
        end: '9',
    }
}

/// Export a machine over `transitions`, write it, read it back, and return the
/// state each input leads to from `s` (`None` when it is refused).
fn re_imported(transitions: Vec<EffectfulTransition>, inputs: &[&str]) -> Vec<Option<String>> {
    let strings = |values: &[&str]| -> HashSet<String> {
        values.iter().map(|value| value.to_string()).collect()
    };
    let original = EffectfulStateMachine::new_with_guards(
        strings(&["s", "digit", "letter", "other"]),
        strings(&["5", "x", "a", "$any"]),
        transitions,
        "s".to_string(),
        HashSet::new(),
        Arc::new(Yes),
    )
    .unwrap();
    let parsed = round_trip(&original.to_definition("classes"));

    inputs
        .iter()
        .map(|input| {
            let mut machine =
                EffectfulStateMachine::from_definition_with_guards(&parsed, Arc::new(Yes)).unwrap();
            machine
                .process(EffectfulInput::event(input))
                .ok()
                .map(|_| machine.current_state().to_string())
        })
        .collect()
}

fn to(state: &str) -> Option<String> {
    Some(state.to_string())
}

#[test]
fn range_and_one_of_edges_still_refuse_other_input() {
    let seen = re_imported(
        vec![
            edge(digits(), "digit"),
            edge(EffectfulMatcher::OneOf("xy".to_string()), "letter"),
        ],
        &["5", "x", "a"],
    );

    assert_eq!(seen, [to("digit"), to("letter"), None]);
}

#[test]
fn a_guarded_range_edge_does_not_fire_outside_its_range() {
    let seen = re_imported(
        vec![edge(digits(), "digit").guarded_by("open")],
        &["5", "a"],
    );

    assert_eq!(seen, [to("digit"), None]);
}

#[test]
fn a_range_edge_does_not_swallow_its_fallback() {
    let seen = re_imported(
        vec![
            edge(digits(), "digit"),
            edge(EffectfulMatcher::Any, "other"),
        ],
        &["5", "a"],
    );

    assert_eq!(seen, [to("digit"), to("other")]);
}

#[test]
fn a_literal_event_spelled_like_the_wildcard_stays_literal() {
    let literal = EffectfulMatcher::Event("$any".to_string());

    let seen = re_imported(vec![edge(literal, "letter")], &["$any", "a"]);

    assert_eq!(seen, [to("letter"), None]);
}

#[test]
fn an_exported_end_of_input_edge_still_reads_back() {
    let mut end = edge(EffectfulMatcher::End, "other");
    end.consume = false;
    let original = EffectfulStateMachine::new(
        HashSet::from(["s".to_string(), "other".to_string()]),
        HashSet::new(),
        vec![end],
        "s".to_string(),
        HashSet::new(),
    )
    .unwrap();

    let parsed = round_trip(&original.to_definition("eof"));

    assert_eq!(parsed.transitions[0].matcher, Some(MatcherDefinition::Eof));
    assert_eq!(parsed.transitions[0].on, None);
}

/// A lexer-profile definition that fills every field. The struct literals have
/// no `..` on purpose: a new field stops this compiling until the writer has
/// been taught about it.
fn every_field() -> StateMachineDefinition {
    // Characters that could end a string, a table or a line early.
    let odd = "\"\\ # } ] { [ , =\n\t\u{0}\u{e9}".to_string();
    let matchers = [
        MatcherDefinition::Literal(odd.clone()),
        MatcherDefinition::Anything,
        MatcherDefinition::Class("digit".to_string()),
        MatcherDefinition::OneOf(odd.clone()),
        MatcherDefinition::Range {
            start: "\"".to_string(),
            end: "}".to_string(),
        },
        MatcherDefinition::AnyOfClasses(vec!["digit".to_string(), "odd".to_string()]),
        MatcherDefinition::Lookahead(Box::new(MatcherDefinition::Lookahead(Box::new(
            MatcherDefinition::Literal("}".to_string()),
        )))),
        MatcherDefinition::Eof,
    ];
    let transitions = matchers
        .into_iter()
        .map(|matcher| TransitionDefinition {
            from: "data".to_string(),
            on: None,
            consume: matcher != MatcherDefinition::Eof,
            matcher: Some(matcher),
            to: vec!["done".to_string()],
            guard: Some("open".to_string()),
            stack_pop: None,
            stack_push: Vec::new(),
            actions: vec!["emit(Text)".to_string()],
        })
        .collect();

    StateMachineDefinition {
        name: "every-field".to_string(),
        version: Some(odd.clone()),
        profile: Some("lexer/v1".to_string()),
        kind: MachineKind::Transducer,
        runtime_min: Some("state-machine-tokenizer/0.1".to_string()),
        alphabet: Vec::new(),
        stack_alphabet: Vec::new(),
        initial: Some("data".to_string()),
        done: Some("done".to_string()),
        initial_stack: None,
        includes: vec!["common.states.toml".to_string(), odd.clone()],
        tokens: vec![
            TokenDefinition {
                name: "Text".to_string(),
                fields: vec!["data".to_string(), odd.clone()],
            },
            TokenDefinition {
                name: "EOF".to_string(),
                fields: Vec::new(),
            },
        ],
        inputs: vec![
            InputDefinition {
                id: "odd".to_string(),
                matcher: MatcherDefinition::OneOf(odd.clone()),
            },
            InputDefinition {
                id: "digit".to_string(),
                matcher: MatcherDefinition::Range {
                    start: "0".to_string(),
                    end: "9".to_string(),
                },
            },
        ],
        registers: vec![RegisterDefinition {
            id: "text".to_string(),
            type_name: odd.clone(),
        }],
        guards: vec![GuardDefinition {
            id: "open".to_string(),
        }],
        fixtures: vec![
            FixtureDefinition {
                name: "odd".to_string(),
                input: odd.clone(),
                tokens: vec![odd],
            },
            FixtureDefinition {
                name: "empty".to_string(),
                input: String::new(),
                tokens: Vec::new(),
            },
        ],
        states: vec![
            StateDefinition {
                id: "data".to_string(),
                initial: true,
                accepting: false,
                final_state: false,
                external_entry: false,
            },
            StateDefinition {
                id: "done".to_string(),
                initial: false,
                accepting: true,
                final_state: true,
                external_entry: true,
            },
        ],
        transitions,
    }
}

#[test]
fn every_field_of_a_definition_survives() {
    let definition = every_field();

    assert_eq!(round_trip(&definition), definition);
}

#[test]
fn an_event_that_contradicts_its_matcher_is_refused_on_re_import() {
    let mut definition = every_field();
    definition.transitions[1].on = Some("a".to_string());

    assert!(from_states_json(&to_states_json(&definition)).is_err());
}
