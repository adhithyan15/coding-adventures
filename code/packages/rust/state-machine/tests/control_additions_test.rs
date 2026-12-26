//! Additions for control machines that the older transducer must honour.

use state_machine::{
    EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulTransition, MachineKind,
    StateMachineDefinition,
};
use std::collections::HashSet;

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|v| v.to_string()).collect()
}

#[test]
fn the_trace_is_unbounded_unless_a_limit_is_set() {
    let mut machine = EffectfulStateMachine::new(
        set(&["a"]),
        set(&["x"]),
        vec![EffectfulTransition::new(
            "a",
            EffectfulMatcher::Event("x".into()),
            "a",
        )],
        "a".into(),
        set(&[]),
    )
    .unwrap();
    for _ in 0..5 {
        machine.process(EffectfulInput::event("x")).unwrap();
    }
    assert_eq!(machine.trace().len(), 5);
    machine.set_trace_limit(2);
    assert_eq!(machine.trace().len(), 2);
    machine.process(EffectfulInput::event("x")).unwrap();
    assert_eq!(machine.trace().len(), 2);
    machine.set_trace_limit(0);
    machine.process(EffectfulInput::event("x")).unwrap();
    assert!(machine.trace().is_empty());
}

#[test]
fn a_control_definition_is_not_run_with_its_guards_ignored() {
    let mut definition = StateMachineDefinition::new("m", MachineKind::Transducer);
    definition.profile = Some("control/v1".into());
    let error = EffectfulStateMachine::from_definition(&definition).unwrap_err();
    assert!(error.contains("table runtime"), "{error}");
}
