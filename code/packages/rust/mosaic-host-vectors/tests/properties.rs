//! Properties (VER05), with fixed seeds.
//!
//! 1. Writing a generated vector as JSON and parsing it gives back what was
//!    generated.
//! 2. A faithful driver passes every generated vector both ways, and removing
//!    or changing any one record makes it fail.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use common::*;
use mosaic_host_vectors::json::serialize;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_host_vectors::{JsonNumber, JsonValue};

fn pick<T: Copy>(rng: &mut SplitMix64, items: &[T]) -> T {
    items[rng.bounded(items.len() as u64) as usize]
}

fn object(members: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(
        members
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn text(s: &str) -> JsonValue {
    JsonValue::String(s.to_string())
}

fn number(n: u64) -> JsonValue {
    JsonValue::Number(JsonNumber::Integer(n as i64))
}

/// A string with the awkward characters in it.
fn awkward(rng: &mut SplitMix64) -> String {
    let pieces = ["a", "Z", " ", "\"", "\\", "/", "é", "\u{202e}", "\u{1f600}"];
    let mut out = "n".to_string();
    for _ in 0..rng.bounded(6) {
        out.push_str(pick(rng, &pieces));
    }
    out
}

/// An awkward string that is still an acceptable accessible name: what the
/// name rule refuses is taken out (a bidi override, and since brick 7 a space
/// at the end or two in a row). Payloads keep all of it.
fn label(rng: &mut SplitMix64) -> String {
    awkward(rng)
        .replace('\u{202e}', "_")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The JSON of a random vector, with the model it should parse to.
#[derive(Clone, Debug)]
struct Case {
    json: String,
    name: String,
    steps: Vec<Step>,
    events: Vec<ExpectedEvent>,
    nodes: Vec<Node>,
}

fn generate(rng: &mut SplitMix64) -> Result<Case, String> {
    let name = format!("v{}", rng.bounded(1000));
    let mut steps = Vec::new();
    let mut step_json = Vec::new();
    for _ in 0..rng.bounded(5) {
        let (step, value) = match rng.bounded(4) {
            0 => (Step::Back, object(vec![("back", object(vec![]))])),
            1 => {
                let millis = rng.bounded(10_000);
                (
                    Step::Advance { millis },
                    object(vec![("advance", object(vec![("millis", number(millis))]))]),
                )
            }
            2 => {
                let transition = pick(rng, Lifecycle::ALL);
                (
                    Step::Lifecycle(transition),
                    object(vec![("lifecycle", text(transition.text()))]),
                )
            }
            _ => {
                let target = Target {
                    role: pick(rng, Role::ALL),
                    name: label(rng),
                };
                let action = pick(rng, Action::ALL);
                let value = (action == Action::SetValue).then(|| text(&awkward(rng)));
                let mut members = vec![
                    ("role", text(target.role.text())),
                    ("name", text(&target.name)),
                    ("action", text(action.text())),
                ];
                members.extend(value.clone().map(|v| ("value", v)));
                // Left out, it is `done`.
                let outcome = pick(rng, StepOutcome::ALL);
                if outcome != StepOutcome::Done || rng.bounded(2) == 0 {
                    members.push(("outcome", text(outcome.text())));
                }
                let json = object(vec![("act", object(members))]);
                (
                    Step::Act {
                        target,
                        action,
                        value,
                        outcome,
                    },
                    json,
                )
            }
        };
        steps.push(step);
        step_json.push(value);
    }
    // The agent runs every case, so each must have it act (INFO-5).
    if !steps.iter().any(|s| matches!(s, Step::Act { .. })) {
        let target = Target {
            role: Role::Button,
            name: "go".to_string(),
        };
        let act = vec![
            ("role", text("button")),
            ("name", text("go")),
            ("action", text("invoke")),
        ];
        step_json.push(object(vec![("act", object(act))]));
        steps.push(Step::Act {
            target,
            action: Action::Invoke,
            value: None,
            outcome: StepOutcome::Done,
        });
    }
    let events: Vec<ExpectedEvent> = (0..rng.bounded(4))
        .map(|i| ExpectedEvent {
            name: format!("e{i}"),
            payload: object(vec![
                ("s", text(&awkward(rng))),
                ("n", number(rng.bounded(99))),
            ]),
        })
        .collect();
    let nodes: Vec<Node> = (0..1 + rng.bounded(3))
        .map(|_| Node {
            role: pick(rng, Role::ALL),
            name: Some(label(rng)),
            value: None,
            states: vec![pick(rng, State::ALL)],
        })
        .collect();
    let event_json = events
        .iter()
        .map(|e| {
            object(vec![
                ("name", text(&e.name)),
                ("payload", e.payload.clone()),
            ])
        })
        .collect();
    let tree_json = nodes
        .iter()
        .map(|n| {
            let states = n.states.iter().map(|s| text(s.text())).collect();
            let node = object(vec![
                ("role", text(n.role.text())),
                ("name", text(n.name.as_deref().unwrap_or_default())),
                ("states", JsonValue::Array(states)),
            ]);
            object(vec![("present", node)])
        })
        .collect();
    let document = object(vec![
        ("schema", number(1)),
        ("vector", text(&name)),
        ("profiles", JsonValue::Array(vec![text("all")])),
        (
            "fixture",
            object(vec![("component", text("C")), ("props", object(vec![]))]),
        ),
        ("steps", JsonValue::Array(step_json)),
        (
            "expect",
            object(vec![
                ("dispatched", JsonValue::Array(event_json)),
                ("portCalls", JsonValue::Array(vec![])),
                ("tree", JsonValue::Array(tree_json)),
            ]),
        ),
        ("realizable", JsonValue::Bool(rng.bounded(2) == 0)),
        ("origin", text("profile")),
    ]);
    Ok(Case {
        json: serialize(&document).map_err(|e| format!("{e:?}"))?,
        name,
        steps,
        events,
        nodes,
    })
}

fn round_trips(case: &Case) -> bool {
    let Ok(vector) = parse(case.json.as_bytes()) else {
        return false;
    };
    let nodes: Vec<Node> = vector
        .expect
        .tree
        .iter()
        .filter_map(|a| match a {
            TreeAssertion::Present(node) => Some(node.clone()),
            TreeAssertion::Absent { .. } => None,
        })
        .collect();
    vector.name == case.name
        && vector.steps == case.steps
        && vector.expect.dispatched == case.events
        && nodes == case.nodes
}

fn status(vector: &Vector, input: Observation, agent: Observation) -> Status {
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(DriveMode::Input, input, &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, agent, &clock);
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: Some(&mut agent),
    };
    run(
        vector,
        Profile::Macos,
        drivers,
        &clock,
        RunLimits::default(),
    )
    .status
}

fn faithful_passes_and_mutants_fail(case: &Case) -> bool {
    let Ok(vector) = parse(case.json.as_bytes()) else {
        return false;
    };
    let input = faithful(&vector, DriveMode::Input);
    let agent = faithful(&vector, DriveMode::Agent);
    if status(&vector, input.clone(), agent.clone()) != Status::Pass {
        return false;
    }
    let mut mutants = Vec::new();
    for index in 0..input.dispatched.len() {
        let mut less = input.clone();
        less.dispatched.remove(index);
        mutants.push(less);
        let mut other = input.clone();
        other.dispatched[index].name.push('x');
        mutants.push(other);
    }
    let mut no_tree = input.clone();
    no_tree.tree.clear();
    mutants.push(no_tree);
    mutants
        .into_iter()
        .all(|mutant| matches!(status(&vector, mutant, agent.clone()), Status::Fail(_)))
}

fn holds(seed: u64, property: fn(&Case) -> bool) {
    let options = PbtOptions {
        num_tests: 500,
        max_retries: 100,
        max_shrink_steps: 0,
        is_ci: true,
    };
    let verdict = check_property(seed, &options, generate, property, |case, _| (case, 0));
    assert!(matches!(verdict, Verdict::Pass), "{verdict:?}");
}

#[test]
fn a_written_vector_parses_back() {
    holds(0x5eed_0001, round_trips);
}

#[test]
fn a_faithful_driver_passes_and_every_mutant_fails() {
    holds(0x5eed_0002, faithful_passes_and_mutants_fail);
}
