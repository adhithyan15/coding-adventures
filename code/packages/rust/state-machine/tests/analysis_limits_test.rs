//! `analysis` reads definitions nobody has vetted, so its cost and its output
//! are bounded, and the diagram writers refuse what they cannot draw safely.

use std::panic::catch_unwind;

use state_machine::analysis::{self, Finding};
use state_machine::{
    MachineKind, RefusalDefinition, StateDefinition, StateMachineDefinition, TransitionDefinition,
};

fn state(id: &str) -> StateDefinition {
    StateDefinition {
        id: id.to_string(),
        initial: false,
        accepting: false,
        final_state: false,
        external_entry: false,
    }
}

/// `states` x `events` pairs, none of them handled.
fn grid(states: usize, events: usize) -> StateMachineDefinition {
    let mut definition = StateMachineDefinition::new("grid", MachineKind::Transducer);
    definition.profile = Some("control/v1".into());
    definition.initial = Some("s0".into());
    definition.states = (0..states).map(|i| state(&format!("s{i}"))).collect();
    definition.alphabet = (0..events).map(|i| format!("e{i}")).collect();
    definition
}

fn transition(from: &str, on: &str, to: &str) -> TransitionDefinition {
    TransitionDefinition {
        from: from.into(),
        on: Some(on.into()),
        matcher: None,
        to: vec![to.into()],
        guard: None,
        stack_pop: None,
        stack_push: Vec::new(),
        actions: Vec::new(),
        consume: true,
    }
}

#[test]
fn findings_are_capped_and_the_rest_counted() {
    let findings = analysis::check(&grid(100, 100));
    assert_eq!(findings.len(), 257, "256 findings and one count");
    assert!(findings[256].to_string().contains("more findings"));
}

#[test]
fn too_many_pairs_is_refused_before_any_pair_is_looked_at() {
    // 257 x 256 is one column past the 65,536 limit.
    let findings = analysis::check(&grid(257, 256));
    assert_eq!(findings.len(), 1);
    assert!(
        findings[0].to_string().contains("too large"),
        "{findings:?}"
    );
    // The limit itself is still checked in full.
    assert_eq!(analysis::check(&grid(256, 256)).len(), 257);
}

#[test]
fn matcher_rows_times_events_is_bounded() {
    let mut definition = grid(1, 4096);
    definition.profile = None;
    definition.transitions = (0..2000).map(|_| transition("s0", "$any", "s0")).collect();
    let findings = analysis::check(&definition);
    assert_eq!(findings.len(), 1);
    assert!(
        findings[0].to_string().contains("too large"),
        "{findings:?}"
    );
}

/// A complete two-state control machine.
fn lamp() -> StateMachineDefinition {
    let mut definition = StateMachineDefinition::new("lamp", MachineKind::Transducer);
    definition.profile = Some("control/v1".into());
    definition.initial = Some("off".into());
    definition.states = vec![state("off"), state("on")];
    definition.states[1].final_state = true;
    definition.alphabet = vec!["press".into()];
    definition.transitions = vec![transition("off", "press", "on")];
    definition.refusals = vec![RefusalDefinition {
        from: "on".into(),
        on: "press".into(),
    }];
    definition
}

#[test]
fn the_diagram_refuses_a_reference_to_anything_undeclared() {
    assert!(analysis::check(&lamp()).is_empty());
    analysis::to_mermaid(&lamp());
    let bad = "x\n```\n# forged";
    let edits: [fn(&mut StateMachineDefinition, &str); 7] = [
        |d, b| d.initial = Some(b.into()),
        |d, b| d.transitions[0].from = b.into(),
        |d, b| d.transitions[0].to = vec![b.into()],
        |d, b| d.transitions[0].on = Some(b.into()),
        |d, b| d.transitions[0].guard = Some(b.into()),
        |d, b| d.refusals[0].from = b.into(),
        |d, b| d.refusals[0].on = b.into(),
    ];
    for (index, edit) in edits.iter().enumerate() {
        let mut definition = lamp();
        edit(&mut definition, bad);
        assert!(!analysis::check(&definition).is_empty(), "check {index}");
        assert!(
            catch_unwind(|| analysis::to_mermaid(&definition)).is_err(),
            "drawn {index}"
        );
    }
}

#[test]
fn a_diagram_of_any_profile_refuses_hostile_ids_and_names() {
    let bad = "x -->\n```";
    let edits: [fn(&mut StateMachineDefinition, &str); 4] = [
        |d, b| d.states[0].id = b.into(),
        |d, b| d.initial = Some(b.into()),
        |d, b| d.transitions[0].from = b.into(),
        |d, b| d.transitions[0].to = vec![b.into()],
    ];
    for edit in edits {
        let mut definition = lamp();
        definition.profile = None;
        edit(&mut definition, bad);
        assert!(catch_unwind(|| analysis::to_mermaid(&definition)).is_err());
    }
    let mut definition = lamp();
    definition.profile = None;
    definition.name = "n --> <script>".into();
    assert!(catch_unwind(|| analysis::diagram_block(&definition)).is_err());
}

#[test]
fn an_undeclared_transition_event_is_a_finding() {
    let mut definition = lamp();
    definition.transitions.push(transition("off", "kick", "on"));
    assert!(
        analysis::check(&definition).contains(&Finding::UnknownSymbol {
            name: "kick".into()
        })
    );
}
