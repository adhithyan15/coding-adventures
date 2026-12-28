//! Guards and transition order must survive a round trip. Losing either one
//! makes the re-imported machine take an edge the original refused.

use std::collections::HashSet;
use std::sync::Arc;

use state_machine::{
    EffectfulError, EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulTransition,
    GuardContext, GuardError, GuardEvaluator, MachineKind, StateMachineDefinition, DFA,
};
use state_machine_markup_json_deserializer::from_states_json;
use state_machine_markup_json_serializer::to_states_json;

/// Answers every guard with the same verdict.
struct Verdict(bool);

impl GuardEvaluator for Verdict {
    fn evaluate(&self, _: &str, _: &GuardContext<'_>) -> Result<bool, GuardError> {
        Ok(self.0)
    }
}

/// `s --go[guard]--> secret`, with an unguarded `s --go--> public` fallback
/// after it when asked. `public` sorts before `secret`, so a sorting writer
/// would put the fallback first.
fn guarded(guard: &str, fallback: bool) -> StateMachineDefinition {
    let strings = |values: &[&str]| -> HashSet<String> {
        values.iter().map(|value| value.to_string()).collect()
    };
    let edge = |target: &str| {
        EffectfulTransition::new("s", EffectfulMatcher::Event("go".to_string()), target)
    };
    let mut transitions = vec![edge("secret").guarded_by(guard)];
    if fallback {
        transitions.push(edge("public"));
    }
    EffectfulStateMachine::new_with_guards(
        strings(&["s", "public", "secret"]),
        strings(&["go"]),
        transitions,
        "s".to_string(),
        HashSet::new(),
        Arc::new(Verdict(true)),
    )
    .unwrap()
    .to_definition("door")
}

fn round_trip(definition: &StateMachineDefinition) -> StateMachineDefinition {
    from_states_json(&to_states_json(definition)).unwrap()
}

fn go(definition: &StateMachineDefinition, verdict: bool) -> Result<String, String> {
    let mut machine =
        EffectfulStateMachine::from_definition_with_guards(definition, Arc::new(Verdict(verdict)))?;
    machine.process(EffectfulInput::event("go"))?;
    Ok(machine.current_state().to_string())
}

#[test]
fn a_re_imported_guard_is_still_refused_without_an_evaluator() {
    let parsed = round_trip(&guarded("never", false));

    assert!(matches!(
        EffectfulStateMachine::from_definition(&parsed),
        Err(EffectfulError::UnevaluatedGuard { state, guard })
            if state == "s" && guard == "never"
    ));
}

#[test]
fn a_re_imported_guard_is_honoured_by_the_evaluator() {
    let parsed = round_trip(&guarded("never", false));

    assert_eq!(go(&parsed, true).unwrap(), "secret");
    assert!(go(&parsed, false).is_err());
}

#[test]
fn a_transducer_keeps_its_transition_order() {
    let original = guarded("maybe", true);
    let parsed = round_trip(&original);

    assert_eq!(parsed.transitions[0].to, ["secret"]);
    assert_eq!(parsed.transitions[1].to, ["public"]);
    assert_eq!(go(&parsed, true).unwrap(), "secret");
    assert_eq!(go(&parsed, false).unwrap(), "public");
}

#[test]
fn odd_guard_ids_are_escaped() {
    let ids = [
        "quote\"d",
        "back\\slash",
        "trailing\\",
        "line\nbreak\r\t\u{08}\u{0C}",
        "nul\u{0}del\u{7f}c1\u{85}",
        "hash # not a comment",
        "] } , = [[guards]]",
        "\"\"\"",
        "unicode \u{e9}\u{1f512}\u{2028}",
    ];
    for id in ids {
        let parsed = round_trip(&guarded(id, false));
        assert_eq!(parsed.guards.len(), 1, "{id:?}");
        assert_eq!(parsed.guards[0].id, id);
        assert_eq!(parsed.transitions[0].guard.as_deref(), Some(id));
    }
}

#[test]
fn guard_declarations_are_written_in_a_canonical_order() {
    let mut definition = guarded("b", false);
    let mut second = definition.guards[0].clone();
    second.id = "a".to_string();
    definition.guards.push(second);

    let parsed = round_trip(&definition);

    let ids: Vec<&str> = parsed
        .guards
        .iter()
        .map(|guard| guard.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"]);
}

/// The kinds that are sorted for canonical output must keep their guards too.
#[test]
fn a_guarded_dfa_definition_is_still_refused_after_a_round_trip() {
    let mut definition = guarded("never", false);
    definition.kind = MachineKind::Dfa;
    definition.states.retain(|state| state.id != "public");
    // A DFA names its event and has no matcher; the export above set both.
    definition.transitions[0].matcher = None;

    let parsed = round_trip(&definition);

    assert_eq!(parsed.transitions[0].guard.as_deref(), Some("never"));
    let error = DFA::from_definition(&parsed).unwrap_err();
    assert!(error.contains("guard"), "{error}");
}
