//! `control/v1` end to end: one definition, its generated table, its vectors
//! and its diagram, plus a definition each check must reject (PRN32 6A).
//!
//! To regenerate the fixtures after a deliberate change, write the output of
//! the function each drift test calls over the committed file.

use state_machine::table::{vectors_json, Symbol, TableError, TableRun};
use state_machine::{analysis, analysis::Finding, StateMachineDefinition};
use state_machine_markup_deserializer::from_states_toml;
use state_machine_source_compiler::{to_rust_source, StateMachineSourceError};

#[path = "fixtures/lease_table.rs"]
#[rustfmt::skip]
mod lease;

const TOML: &str = include_str!("fixtures/lease.states.toml");
const TABLE: &str = include_str!("fixtures/lease_table.rs");
const JSON: &str = include_str!("fixtures/lease.states.json");
const VECTORS: &str = include_str!("fixtures/lease.vectors.json");
const DIAGRAM: &str = include_str!("fixtures/lease.diagram.md");

fn definition() -> StateMachineDefinition {
    from_states_toml(TOML).expect("fixture parses")
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The committed definition with one piece of text replaced.
fn altered(from: &str, to: &str) -> StateMachineDefinition {
    let source = lf(TOML);
    assert!(source.contains(from), "nothing to alter: {from}");
    from_states_toml(&source.replacen(from, to, 1)).expect("still parses")
}

fn rejected(definition: &StateMachineDefinition) -> Vec<Finding> {
    let findings = analysis::check(definition);
    assert!(matches!(
        to_rust_source(definition),
        Err(StateMachineSourceError::Rejected { .. })
    ));
    findings
}

#[test]
fn the_fixture_passes_and_the_generated_files_are_current() {
    assert_eq!(analysis::check(&definition()), []);
    assert_eq!(to_rust_source(&definition()).unwrap(), lf(TABLE));
    assert_eq!(
        state_machine_markup_json_serializer::to_states_json(&definition()),
        lf(JSON)
    );
}

#[test]
fn both_serializers_round_trip_a_control_definition() {
    let json = state_machine_markup_json_deserializer::from_states_json(JSON).unwrap();
    assert_eq!(to_rust_source(&json).unwrap(), lf(TABLE));
    let toml = state_machine_markup_serializer::to_states_toml(&definition());
    let again = from_states_toml(&toml).unwrap();
    assert_eq!(to_rust_source(&again).unwrap(), lf(TABLE));
}

#[test]
fn check_1_exhaustive_rejects_a_pair_left_out_and_a_guard_without_fallback() {
    let left_out = altered("[[refusals]]\nfrom = \"ready\"\non = \"ack\"\n", "");
    assert_eq!(
        rejected(&left_out),
        [Finding::UnhandledPair {
            state: "ready".into(),
            event: "ack".into()
        }]
    );
    let guarded = altered(
        "on = \"claim\"\nto = \"leased\"",
        "on = \"claim\"\nguard = \"attempts_left\"\nto = \"leased\"",
    );
    assert_eq!(
        rejected(&guarded),
        [Finding::GuardedWithoutFallback {
            state: "ready".into(),
            event: "claim".into()
        }]
    );
}

#[test]
fn check_2_reachable_rejects_a_state_nothing_enters_or_leaves() {
    let orphan = altered(
        "to = \"dead-lettered\"\nactions = [\"dead_letter\", \"report_stale\"]",
        "to = \"ready\"",
    );
    assert_eq!(
        rejected(&orphan),
        [Finding::Unreachable {
            state: "dead-lettered".into()
        }]
    );
    let trap = altered("id = \"acked\"\nfinal = true", "id = \"acked\"");
    assert_eq!(
        rejected(&trap),
        [Finding::NoPathToFinal {
            state: "acked".into()
        }]
    );
}

#[test]
fn check_3_closed_rejects_unknown_unused_and_parameterised_names() {
    // An unknown guard is refused as soon as the text is read.
    let unknown = lf(TOML).replacen("guard = \"attempts_left\"", "guard = \"nobody\"", 1);
    assert!(from_states_toml(&unknown).is_err());

    let unused = altered(
        "id = \"attempts_left\"\n",
        "id = \"attempts_left\"\n\n[[guards]]\nid = \"spare\"\n",
    );
    assert_eq!(
        rejected(&unused),
        [Finding::UnusedGuard {
            guard: "spare".into()
        }]
    );
    let text = lf(TOML).replacen("\"requeue\"", "\"requeue(1)\"", 1);
    assert!(from_states_toml(&text).is_err());
    // The check refuses it too, for a definition that no reader saw.
    let mut parameterised = definition();
    for action in parameterised
        .transitions
        .iter_mut()
        .flat_map(|t| &mut t.actions)
    {
        if action == "requeue" {
            *action = "requeue(1)".into();
        }
    }
    assert_eq!(
        analysis::check(&parameterised),
        [Finding::BadName {
            name: "requeue(1)".into()
        }]
    );
    assert!(matches!(
        to_rust_source(&parameterised),
        Err(StateMachineSourceError::Validation(_))
    ));
}

#[test]
fn check_4_drawn_rejects_a_stale_or_missing_diagram() {
    assert!(analysis::diagram_is_current(DIAGRAM, &definition()));
    let changed = altered("to = \"acked\"", "to = \"ready\"");
    assert!(!analysis::diagram_is_current(DIAGRAM, &changed));
    assert!(!analysis::diagram_is_current(
        "no diagram here",
        &definition()
    ));
}

#[test]
fn check_5_vectors_match_and_a_different_definition_does_not() {
    assert_eq!(vectors_json::<lease::Spec>(), lf(VECTORS));
    // The TypeScript tests hold the negative control that runs a second
    // definition; here, a tampered file must not compare equal.
    let tampered = lf(VECTORS).replacen("\"next\": \"acked\"", "\"next\": \"ready\"", 1);
    assert_ne!(vectors_json::<lease::Spec>(), tampered);
}

#[test]
fn the_generated_table_runs() {
    let mut run = TableRun::<lease::Spec>::new();
    run.set_trace_limit(2);
    run.step(lease::Event::Claim, |_| unreachable!()).unwrap();
    let stale = run.step(lease::Event::Ack, |_| false).unwrap();
    assert_eq!(stale.effects, [lease::Effect::ReportStale]);
    run.step(lease::Event::Ack, |_| true).unwrap();
    assert!(run.is_final());
    assert_eq!(run.trace().count(), 2);
    assert_eq!(
        run.step(lease::Event::Ack, |_| true),
        Err(TableError::Refused {
            state: lease::State::Acked,
            event: lease::Event::Ack
        })
    );
    assert_eq!(
        lease::State::from_name("dead-lettered"),
        Some(lease::State::DeadLettered)
    );
}
