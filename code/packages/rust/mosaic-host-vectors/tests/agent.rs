//! The additions of UI96 brick 8 to the format and the runner: how a step
//! ends, removing an element, the agent's grant and its snapshot.

mod common;

use common::*;
use mosaic_host_vectors::corpus::AGENT;
use mosaic_host_vectors::parse::{parse, ErrorKind};
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;

const BASE: &str = r#"{"schema":1,"vector":"v","profiles":["all"],
"fixture":{"component":"C","props":{}},
"steps":[{"remove":{"role":"button","name":"Save"}},
         {"act":{"role":"button","name":"Save","action":"invoke","outcome":"stale"}}],
"expect":{"dispatched":[],"portCalls":[],"props":{},
  "snapshot":[{"role":"group"},{"role":"button","withheld":true,"states":["disabled"]}]},
"grant":{"text":["remote","user"],"actions":["focus"],"maxRisk":"mutating","acts":3},
"realizable":true,"origin":"profile"}"#;

#[test]
fn every_new_field_is_read() {
    let vector = parse(BASE.as_bytes()).unwrap();
    assert!(matches!(&vector.steps[0], Step::Remove { target } if target.name == "Save"));
    assert!(matches!(
        &vector.steps[1],
        Step::Act {
            outcome: StepOutcome::Stale,
            ..
        }
    ));
    assert_eq!(
        vector.grant,
        VectorGrant {
            text: vec![TextClass::Remote, TextClass::User],
            actions: vec![Action::Focus],
            max_risk: Risk::Mutating,
            acts: 3,
        }
    );
    let snapshot = vector.expect.snapshot.unwrap();
    assert_eq!(snapshot.len(), 2);
    assert!(snapshot[1].withheld && snapshot[1].name.is_none());
    assert_eq!(snapshot[1].states, [State::Disabled]);
}

#[test]
fn a_vector_that_says_nothing_grants_the_least() {
    let source = BASE.replace(
        r#""grant":{"text":["remote","user"],"actions":["focus"],"maxRisk":"mutating","acts":3},"#,
        "",
    );
    let grant = parse(source.as_bytes()).unwrap().grant;
    assert_eq!(grant, VectorGrant::default());
    assert!(grant.text.is_empty());
    assert_eq!(grant.max_risk, Risk::Safe);
    // An empty object changes nothing.
    let empty = BASE.replace(
        r#""grant":{"text":["remote","user"],"actions":["focus"],"maxRisk":"mutating","acts":3},"#,
        r#""grant":{},"#,
    );
    assert_eq!(parse(empty.as_bytes()).unwrap().grant, grant);
}

#[test]
fn each_malformed_addition_is_refused() {
    use ErrorKind::*;
    for (from, to, kind, path) in [
        (
            r#""stale""#,
            r#""gone""#,
            UnknownWord,
            "$.steps[1].act.outcome",
        ),
        (r#""stale""#, "1", WrongType, "$.steps[1].act.outcome"),
        (
            r#""name":"Save"}},"#,
            r#""name":"Save","action":"invoke"}},"#,
            UnknownField,
            "$.steps[0].remove.#2",
        ),
        (
            r#"["remote","user"]"#,
            r#"["authored"]"#,
            UnknownWord,
            "$.grant.text[0]",
        ),
        (
            r#"["remote","user"]"#,
            r#"["user","user"]"#,
            Repeated,
            "$.grant.text[1]",
        ),
        (
            r#"["focus"]"#,
            r#"["click"]"#,
            UnknownWord,
            "$.grant.actions[0]",
        ),
        (r#""mutating""#, r#""all""#, UnknownWord, "$.grant.maxRisk"),
        (r#""acts":3"#, r#""acts":-1"#, OutOfRange, "$.grant.acts"),
        (
            r#""acts":3"#,
            r#""acts":100000"#,
            OutOfRange,
            "$.grant.acts",
        ),
        (r#""acts":3"#, r#""acts":"3""#, WrongType, "$.grant.acts"),
        (r#""acts":3"#, r#""all":true"#, UnknownField, "$.grant.#3"),
        (
            r#""withheld":true"#,
            r#""withheld":false"#,
            Contradiction,
            "$.expect.snapshot[1].withheld",
        ),
        (
            r#""withheld":true"#,
            r#""withheld":true,"name":"x""#,
            Contradiction,
            "$.expect.snapshot[1].withheld",
        ),
        (
            r#""withheld":true"#,
            r#""withheld":1"#,
            WrongType,
            "$.expect.snapshot[1].withheld",
        ),
        // Without an agent run the grant and the snapshot would prove nothing.
        (
            r#""realizable""#,
            r#""drive":"input","realizable""#,
            Contradiction,
            "$.grant",
        ),
    ] {
        assert!(BASE.contains(from), "{from}");
        let source = BASE.replacen(from, to, 1);
        let error = parse(source.as_bytes()).expect_err(to);
        assert_eq!((error.kind, error.path.as_str()), (kind, path), "{to}");
    }
    let no_grant = BASE
        .replace(r#""grant":{"text":["remote","user"],"actions":["focus"],"maxRisk":"mutating","acts":3},"#, "")
        .replace(r#""realizable""#, r#""drive":"input","realizable""#);
    let error = parse(no_grant.as_bytes()).unwrap_err();
    assert_eq!(error.path, "$.expect.snapshot");
}

fn run_with(vector: &Vector, mode: DriveMode, change: impl FnOnce(&mut FakeDriver)) -> Status {
    let clock = FakeClock::default();
    let mut driver = FakeDriver::new(mode, faithful(vector, mode), &clock);
    change(&mut driver);
    let mut drivers = Drivers::default();
    match mode {
        DriveMode::Input => drivers.input = Some(&mut driver),
        _ => drivers.agent = Some(&mut driver),
    }
    let report = run(
        vector,
        Profile::WebDesktop,
        drivers,
        &clock,
        RunLimits::default(),
    );
    match mode {
        DriveMode::Input => report.input,
        _ => report.agent,
    }
    .expect("the vector asks for this mode")
}

/// The runner compares how every step ended, pending or not, and compares a
/// snapshot only for an agent.
#[test]
fn outcomes_and_snapshots_are_compared() {
    let vector = parse(BASE.as_bytes()).unwrap();
    for mode in [DriveMode::Input, DriveMode::Agent] {
        assert_eq!(run_with(&vector, mode, |_| {}), Status::Pass);
        assert_eq!(
            run_with(&vector, mode, |d| d.fault = Fault::Pending(2)),
            Status::Pass
        );
        // A driver that says every step was done.
        let status = run_with(&vector, mode, |d| {
            d.fault = Fault::Claims(StepOutcome::Done)
        });
        assert!(
            matches!(status, Status::Fail(f) if f.kind == FailureKind::Outcome && f.at == Some(1)),
            "{status:?}"
        );
    }
    let start = run_with(&vector, DriveMode::Agent, |d| {
        d.fault = Fault::StartClaims(StepOutcome::Stale)
    });
    assert!(matches!(start, Status::Fail(f) if f.kind == FailureKind::Outcome && f.at.is_none()));
    let wrong = |snapshot: Option<Vec<SnapshotNode>>| {
        let status = run_with(&vector, DriveMode::Agent, |d| {
            d.observation.snapshot = snapshot
        });
        matches!(status, Status::Fail(f) if f.kind == FailureKind::Snapshot)
    };
    let mut leaked = vector.expect.snapshot.clone().unwrap();
    leaked[1].withheld = false;
    leaked[1].name = Some("Secret".into());
    assert!(wrong(Some(leaked)));
    assert!(wrong(Some(Vec::new())));
    assert!(wrong(None));
    // The answers come from the audit record: missing, extra or different
    // ones fail even when every step was claimed right.
    let recorded = |outcomes: Option<Vec<StepOutcome>>| {
        let clock = FakeClock::default();
        let mut observation = faithful(&vector, DriveMode::Agent);
        observation.outcomes = outcomes;
        let mut driver = FakeDriver::new(DriveMode::Agent, observation.clone(), &clock);
        driver.claim = Some(StepOutcome::Stale);
        let mut drivers = Drivers::default();
        drivers.agent = Some(&mut driver);
        let limits = RunLimits::default();
        run(&vector, Profile::WebDesktop, drivers, &clock, limits).agent
    };
    assert_eq!(recorded(Some(vec![StepOutcome::Stale])), Some(Status::Pass));
    for bad in [
        None,
        Some(Vec::new()),
        Some(vec![StepOutcome::Done]),
        Some(vec![StepOutcome::Stale, StepOutcome::Stale]),
    ] {
        assert!(
            matches!(recorded(bad.clone()), Some(Status::Fail(f)) if f.kind == FailureKind::Outcome),
            "{bad:?}"
        );
    }
    // Input has none to give.
    let input = run_with(&vector, DriveMode::Input, |d| d.observation.snapshot = None);
    assert_eq!(input, Status::Pass);
}

#[test]
fn every_agent_vector_parses() {
    for (name, source) in AGENT {
        assert_eq!(parse(source.as_bytes()).unwrap().name, name);
    }
}

/// What a driver is handed never says how the step should end.
#[test]
fn a_driver_is_not_told_the_expected_outcome() {
    let vector = parse(BASE.as_bytes()).unwrap();
    for mode in [DriveMode::Input, DriveMode::Agent] {
        let clock = FakeClock::default();
        let mut driver = FakeDriver::new(mode, faithful(&vector, mode), &clock);
        let mut drivers = Drivers::default();
        match mode {
            DriveMode::Input => drivers.input = Some(&mut driver),
            _ => drivers.agent = Some(&mut driver),
        }
        let limits = RunLimits::default();
        run(&vector, Profile::WebDesktop, drivers, &clock, limits);
        assert_eq!(driver.performed.len(), vector.steps.len());
        assert_eq!(driver.performed[0], vector.steps[0]);
        assert!(matches!(
            driver.performed[1],
            Step::Act {
                outcome: StepOutcome::Done,
                ..
            }
        ));
    }
}
