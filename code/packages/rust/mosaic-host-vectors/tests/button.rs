//! Scripted checks for what the runner demands of Button drivers.
//! No platform UI or agent surface runs in this test binary.

mod common;

use common::{FakeClock, FakeDriver, Fault};
use mosaic_host_vectors::corpus::{BUTTON, BUTTON_DISABLED_INVOKE};
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::{
    run, Actor, Dispatch, DriveError, Driver, Drivers, Failure, FailureKind, NotLive, Observation,
    Report, RunLimits, Status,
};
use mosaic_host_vectors::schema::{
    Action, Class, DriveMode, Fixture, Node, Profile, Role, State, Step, Target, TreeAssertion,
    Vector,
};
use mosaic_host_vectors::JsonValue;

fn click(actor: Actor) -> Dispatch {
    Dispatch {
        name: "onClick".into(),
        payload: JsonValue::Object(Vec::new()),
        actor,
    }
}

/// Build an observation independently of the vector's expectations.
fn button(label: &str, disabled: bool, dispatched: Vec<Dispatch>) -> Observation {
    Observation {
        dispatched,
        tree: vec![Node {
            role: Role::Button,
            name: Some(label.into()),
            value: None,
            states: if disabled {
                vec![State::Disabled]
            } else {
                vec![]
            },
        }],
        ..Observation::default()
    }
}

fn invoke(label: &str) -> Step {
    Step::Act {
        target: Target {
            role: Role::Button,
            name: label.into(),
        },
        action: Action::Invoke,
        value: None,
    }
}

fn drive<'a>(
    vector: &Vector,
    input: &'a mut FakeDriver,
    agent: Option<&'a mut dyn Driver>,
    clock: &FakeClock,
) -> Report {
    run(
        vector,
        Profile::WebDesktop,
        Drivers {
            input: Some(input),
            agent,
            ..Drivers::default()
        },
        clock,
        RunLimits::default(),
    )
}

#[test]
fn primary_requires_one_invoke_and_one_click_from_each_driver() {
    let vector = parse(BUTTON[0].1.as_bytes()).unwrap();
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(
        DriveMode::Input,
        button("Primary", false, vec![click(Actor::Person)]),
        &clock,
    );
    let mut agent = FakeDriver::new(
        DriveMode::Agent,
        button("Primary", false, vec![click(Actor::Agent)]),
        &clock,
    );

    let partial = drive(&vector, &mut input, None, &clock);
    assert_eq!(partial.input, Some(Status::Pass));
    assert_eq!(partial.agent, Some(Status::NotLive(NotLive::NoDriver)));
    assert_eq!(partial.status, Status::NotLive(NotLive::NoDriver));

    input.performed.clear();
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(report.class, Class::Ui);
    assert_eq!(report.core, None);
    assert_eq!(report.input, Some(Status::Pass));
    assert_eq!(report.agent, Some(Status::Pass));
    assert_eq!(report.status, Status::Pass);
    assert_eq!(input.performed, [invoke("Primary")]);
    assert_eq!(agent.performed, [invoke("Primary")]);
}

#[test]
fn disabled_mount_requires_both_drivers_and_positive_accessibility_evidence() {
    let vector = parse(BUTTON[1].1.as_bytes()).unwrap();
    let clock = FakeClock::default();
    let observed = button("Disabled", true, vec![]);
    let mut input = FakeDriver::new(DriveMode::Input, observed.clone(), &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, observed, &clock);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(report.class, Class::Ui);
    assert_eq!(report.core, None);
    assert_eq!(report.input, Some(Status::Pass));
    assert_eq!(report.agent, Some(Status::Pass));
    assert_eq!(report.status, Status::Pass);
    assert!(input.performed.is_empty());
    assert!(agent.performed.is_empty());

    for (observation, kind) in [
        (Observation::default(), FailureKind::NodeMissing),
        (button("Disabled", false, vec![]), FailureKind::NodeMissing),
        (
            button("Disabled", true, vec![click(Actor::Person)]),
            FailureKind::Dispatched,
        ),
    ] {
        input.observation = observation;
        let report = drive(&vector, &mut input, Some(&mut agent), &clock);
        assert_eq!(report.status, Status::Fail(Failure { kind, at: Some(0) }));
        assert_eq!(report.agent, Some(Status::Pass));
    }
}

#[test]
fn disabled_invoke_accepts_only_typed_agent_refusal_and_still_compares_observations() {
    let vector = parse(BUTTON_DISABLED_INVOKE.1.as_bytes()).unwrap();
    let clock = FakeClock::default();
    let observed = button("Disabled", true, vec![]);
    let mut input = FakeDriver::new(DriveMode::Input, observed.clone(), &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, observed.clone(), &clock)
        .with(Fault::Perform(DriveError::RefusedDisabled));
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(report.input, Some(Status::Pass));
    assert_eq!(report.agent, Some(Status::Pass));
    assert_eq!(report.status, Status::Pass);
    assert_eq!(input.performed, [invoke("Disabled")]);
    assert_eq!(agent.performed, [invoke("Disabled")]);

    agent.fault = Fault::None;
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::MissingExpectedRefusal,
            at: Some(0),
        }))
    );

    input.fault = Fault::Perform(DriveError::RefusedDisabled);
    agent.fault = Fault::Perform(DriveError::RefusedDisabled);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.input,
        Some(Status::Fail(Failure {
            kind: FailureKind::RefusedDisabled,
            at: Some(0),
        }))
    );
    input.fault = Fault::None;

    // A refusal from a pending poll is the same typed outcome, and still
    // requires observation and exact comparison after the refusal.
    agent.performed.clear();
    agent.fault = Fault::Poll(DriveError::RefusedDisabled);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(report.status, Status::Pass);

    agent.fault = Fault::Perform(DriveError::Refused);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::Refused,
            at: Some(0),
        }))
    );

    agent.fault = Fault::Perform(DriveError::RefusedDisabled);
    agent.observation = button("Other", true, vec![]);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::NodeUnexpected,
            at: None,
        }))
    );

    agent.observation = Observation {
        tree: vec![
            Node {
                role: Role::Button,
                name: Some("Disabled".into()),
                value: None,
                states: vec![State::Disabled],
            },
            Node {
                role: Role::Button,
                name: Some("Disabled".into()),
                value: None,
                states: vec![State::Disabled],
            },
        ],
        ..Observation::default()
    };
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::NodeUnexpected,
            at: None,
        }))
    );

    agent.observation = button("Disabled", true, vec![click(Actor::Agent)]);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::Dispatched,
            at: Some(0),
        }))
    );

    agent.observation = Observation {
        port_calls: vec![mosaic_host_vectors::schema::PortCall {
            port: "storage".into(),
            operation: "write".into(),
            args: JsonValue::Null,
        }],
        ..button("Disabled", true, vec![])
    };
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::PortCalls,
            at: Some(0),
        }))
    );
}

#[test]
fn runner_rejects_hand_built_disabled_refusal_with_wrong_drive() {
    let mut vector = parse(BUTTON_DISABLED_INVOKE.1.as_bytes()).unwrap();
    vector.drive = mosaic_host_vectors::schema::Drive::Agent;
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(DriveMode::Input, button("Disabled", true, vec![]), &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, button("Disabled", true, vec![]), &clock);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::InvalidVector,
            at: None
        })
    );
    assert_eq!(agent.starts, 0);
    assert_eq!(input.starts, 0);
}

#[test]
fn runner_rejects_hand_built_duplicate_fixture_keys() {
    let mut vector = parse(BUTTON_DISABLED_INVOKE.1.as_bytes()).unwrap();
    let mosaic_host_vectors::schema::Fixture::Component { props, .. } = &mut vector.fixture else {
        panic!("Button vector must use a component fixture");
    };
    let JsonValue::Object(fields) = props else {
        panic!("component props must be an object");
    };
    fields.push(("disabled".into(), JsonValue::Bool(false)));

    let clock = FakeClock::default();
    let mut input = FakeDriver::new(DriveMode::Input, button("Disabled", true, vec![]), &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, button("Disabled", true, vec![]), &clock);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::InvalidVector,
            at: None,
        })
    );
    assert_eq!(input.starts, 0);
    assert_eq!(agent.starts, 0);

    let mut vector = parse(BUTTON_DISABLED_INVOKE.1.as_bytes()).unwrap();
    let duplicate = vector.expect.tree[0].clone();
    vector.expect.tree.push(duplicate);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::InvalidVector,
            at: None,
        })
    );
}

#[test]
fn runner_rejects_hand_built_disabled_refusal_with_invalid_target_name() {
    let mut vector = parse(BUTTON_DISABLED_INVOKE.1.as_bytes()).unwrap();
    let invalid = "\u{200b}".to_string();
    let Step::InvokeDisabled { target } = &mut vector.steps[0] else {
        panic!("expected disabled invoke marker");
    };
    target.name = invalid.clone();
    let Fixture::Component { props, .. } = &mut vector.fixture else {
        panic!("expected Button component fixture");
    };
    let JsonValue::Object(fields) = props else {
        panic!("expected object props");
    };
    fields.iter_mut().find(|(key, _)| key == "label").unwrap().1 =
        JsonValue::String(invalid.clone());
    let TreeAssertion::Present(node) = &mut vector.expect.tree[0] else {
        panic!("expected positive tree assertion");
    };
    node.name = Some(invalid);

    let clock = FakeClock::default();
    let mut input = FakeDriver::new(DriveMode::Input, button("Disabled", true, vec![]), &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, button("Disabled", true, vec![]), &clock);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::InvalidVector,
            at: None,
        })
    );
    assert_eq!(input.starts, 0);
    assert_eq!(agent.starts, 0);
}

#[test]
fn a_failed_mount_or_refused_activation_cannot_pass_as_zero_dispatch() {
    let mut vector = parse(BUTTON[1].1.as_bytes()).unwrap();
    let clock = FakeClock::default();
    let observed = button("Disabled", true, vec![]);
    let mut input = FakeDriver::new(DriveMode::Input, observed.clone(), &clock)
        .with(Fault::Start(DriveError::Failed));
    let mut agent = FakeDriver::new(DriveMode::Agent, observed, &clock);
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::Broke,
            at: None
        })
    );
    assert_eq!(report.agent, Some(Status::Pass));

    // Deliberately extend the mount vector in this test. V1 has no way to
    // declare an expected refusal, even when the eventual dispatch is empty.
    vector.steps.push(invoke("Disabled"));
    agent.fault = Fault::Perform(DriveError::Refused);
    input.fault = Fault::None;
    let report = drive(&vector, &mut input, Some(&mut agent), &clock);
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::Refused,
            at: Some(0)
        })
    );
    assert_eq!(report.input, Some(Status::Pass));
}
