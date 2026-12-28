//! A round trip must not change what a machine accepts, or lose any part of
//! its definition. Writing only a transition's `on` would turn a `range` or
//! `one_of` matcher into `$any`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use state_machine::{
    EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulTransition,
    FixtureDefinition, GuardContext, GuardDefinition, GuardError, GuardEvaluator, InputDefinition,
    MachineKind, MatcherDefinition, PDATransition, PushdownAutomaton, RegisterDefinition,
    StateDefinition, StateMachineDefinition, TokenDefinition, TransitionDefinition, DFA, EPSILON,
    NFA,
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

/// An NFA where `a` is reached only by consuming the event named "epsilon",
/// and `b` only by an epsilon move.
fn epsilon_both_ways() -> StateMachineDefinition {
    let mut definition = StateMachineDefinition::new("epsilons", MachineKind::Nfa);
    definition.initial = Some("s".to_string());
    definition.alphabet = vec!["epsilon".to_string(), "x".to_string()];
    definition.states = ["s", "a", "b", "done"]
        .iter()
        .map(|id| StateDefinition {
            initial: *id == "s",
            accepting: *id == "done",
            ..StateDefinition::new(*id)
        })
        .collect();
    let edge = |from: &str, on: Option<&str>, to: &str| {
        TransitionDefinition::new(from, on.map(str::to_string), vec![to.to_string()])
    };
    definition.transitions = vec![
        edge("a", Some("x"), "done"),
        edge("b", Some("epsilon"), "done"),
        edge("s", None, "b"),
        edge("s", Some("epsilon"), "a"),
    ];
    definition
}

#[test]
fn a_round_trip_keeps_epsilon_moves_and_the_event_named_epsilon_apart() {
    let original = epsilon_both_ways();
    let parsed = round_trip(&original);

    let events = |definition: &StateMachineDefinition| {
        let mut edges: Vec<_> = definition
            .transitions
            .iter()
            .map(|t| (t.from.clone(), t.on.clone(), t.to.clone()))
            .collect();
        edges.sort();
        edges
    };
    assert_eq!(events(&parsed), events(&original));

    let nfa = NFA::from_definition(&parsed).unwrap();
    // Through the epsilon move to `b`, then the literal event.
    assert!(nfa.accepts(&["epsilon"]));
    // Through the literal event to `a`, then `x`.
    assert!(nfa.accepts(&["epsilon", "x"]));
    // Had the literal edge become an epsilon move, this would be accepted.
    assert!(!nfa.accepts(&["x"]));
    // And the literal event is not free.
    assert!(!nfa.accepts(&[]));
}

/// The `(from, on, to)` of every edge, in a stable order.
fn edges(definition: &StateMachineDefinition) -> Vec<(String, Option<String>, Vec<String>)> {
    let mut edges: Vec<_> = definition
        .transitions
        .iter()
        .map(|t| (t.from.clone(), t.on.clone(), t.to.clone()))
        .collect();
    edges.sort();
    edges
}

/// Recognition machines spell their edges with `on`. An edge that came back
/// without it would be a free epsilon move, so compare edges exactly and check
/// that the empty input is still refused.
#[test]
fn literal_edges_of_dfa_nfa_and_pda_survive_a_round_trip() {
    let set =
        |values: &[&str]| -> HashSet<String> { values.iter().map(|v| v.to_string()).collect() };
    let text = |value: &str| value.to_string();

    let dfa = DFA::new(
        set(&["s", "t"]),
        set(&["a"]),
        HashMap::from([((text("s"), text("a")), text("t"))]),
        text("s"),
        set(&["t"]),
    )
    .unwrap()
    .to_definition("dfa");

    // One literal edge `s -a-> t` and one epsilon move `t -> u`.
    let nfa = NFA::new(
        set(&["s", "t", "u"]),
        set(&["a"]),
        HashMap::from([
            ((text("s"), text("a")), set(&["t"])),
            ((text("t"), text(EPSILON)), set(&["u"])),
        ]),
        text("s"),
        set(&["u"]),
    )
    .unwrap()
    .to_definition("nfa");

    let step = |source: &str, event: Option<&str>, target: &str| PDATransition {
        source: text(source),
        event: event.map(str::to_string),
        stack_read: text("$"),
        target: text(target),
        stack_push: vec![text("$")],
    };
    let pda = PushdownAutomaton::new(
        set(&["s", "t", "u"]),
        set(&["a"]),
        set(&["$"]),
        vec![step("s", Some("a"), "t"), step("t", None, "u")],
        text("s"),
        text("$"),
        set(&["u"]),
    )
    .unwrap()
    .to_definition("pda");

    for original in [&dfa, &nfa, &pda] {
        let parsed = round_trip(original);
        assert_eq!(edges(&parsed), edges(original), "{}", original.name);
        assert!(parsed.transitions.iter().all(|t| t.matcher.is_none()));
    }

    let dfa = DFA::from_definition(&round_trip(&dfa)).unwrap();
    assert!(dfa.accepts(&["a"]) && !dfa.accepts(&[]));
    let nfa = NFA::from_definition(&round_trip(&nfa)).unwrap();
    assert!(nfa.accepts(&["a"]) && !nfa.accepts(&[]));
    let pda = PushdownAutomaton::from_definition(&round_trip(&pda)).unwrap();
    assert!(pda.accepts(&["a"]) && !pda.accepts(&[]));
}

/// A recognition machine has no matchers. A hand-built one that carries a
/// matcher must not be written as something that reads back: without its
/// matcher the edge would be a free epsilon move.
#[test]
fn a_matcher_on_a_dfa_nfa_or_pda_is_never_written() {
    for kind in [MachineKind::Dfa, MachineKind::Nfa, MachineKind::Pda] {
        for on in [None, Some("a")] {
            let mut definition = StateMachineDefinition::new("m", kind.clone());
            definition.initial = Some("s".to_string());
            definition.alphabet = vec!["a".to_string()];
            definition.states = vec![StateDefinition {
                initial: true,
                ..StateDefinition::new("s")
            }];
            let mut edge =
                TransitionDefinition::new("s", on.map(str::to_string), vec!["s".to_string()]);
            edge.matcher = Some(MatcherDefinition::Literal("a".to_string()));
            if kind == MachineKind::Pda {
                definition.stack_alphabet = vec!["$".to_string()];
                definition.initial_stack = Some("$".to_string());
                edge.stack_pop = Some("$".to_string());
            }
            definition.transitions = vec![edge];

            let written = to_states_json(&definition);

            assert!(!written.contains("matcher"), "{written}");
            assert!(from_states_json(&written).is_err(), "{written}");
        }
    }
}
