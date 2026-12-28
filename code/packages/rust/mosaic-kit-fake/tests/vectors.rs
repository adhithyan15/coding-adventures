//! # The shared vectors, driven by input and by an agent (UI96 bricks 7, 8)
//!
//! Both drivers are live: a `HostButton` vector passes only when a person's
//! press and an agent's `invoke` give the same result.

mod common;

use common::*;
use mosaic_agent::{ActOutcome, GrantId, Recorded};
use mosaic_host_vectors::corpus::{AGENT, HOST_BUTTON};
use mosaic_host_vectors::json::parse as json;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_kit_fake::{AgentDriver, InputDriver};

struct Stopped;
impl mosaic_host_vectors::run::Clock for Stopped {
    fn now_millis(&self) -> u64 {
        0
    }
}

fn driver(sink: &Sink) -> InputDriver<common::Clock, Sink> {
    InputDriver::new(common::Clock::default(), sink.clone())
}

fn run_input(vector: &Vector, input: &mut dyn Driver) -> Report {
    let drivers = Drivers {
        core: None,
        input: Some(input),
        agent: None,
    };
    run(
        vector,
        Profile::NativeLinux,
        drivers,
        &Stopped,
        RunLimits::default(),
    )
}

fn vector(index: usize) -> Vector {
    parse(HOST_BUTTON[index].1.as_bytes()).unwrap()
}

const PRESS: usize = 0;
const DISABLED: usize = 1;
const TRANSCRIPT: usize = 2;

type Agent = AgentDriver<common::Clock, AgentSink, Still, Audit>;

fn agent_driver(sink: &Sink, audit: &Audit) -> Agent {
    AgentDriver::new(
        common::Clock::default(),
        AgentSink(sink.clone()),
        Still,
        audit.clone(),
    )
}

/// Run with both drivers in their slots.
fn run_both(vector: &Vector, input: &mut dyn Driver, agent: &mut dyn Driver) -> Report {
    let drivers = Drivers {
        core: None,
        input: Some(input),
        agent: Some(agent),
    };
    run(
        vector,
        Profile::NativeLinux,
        drivers,
        &Stopped,
        RunLimits::default(),
    )
}

/// The exit criterion of brick 8: every button vector passes agent-driven with
/// the same result as input-driven.
#[test]
fn every_button_vector_passes_with_input_and_agent_live() {
    let (by_hand, by_agent) = (Sink::default(), Sink::default());
    let audit = Audit::default();
    let mut input = driver(&by_hand);
    let mut agent = agent_driver(&by_agent, &audit);
    let mut summary = Summary::default();
    for (name, source) in HOST_BUTTON {
        let vector = parse(source.as_bytes()).unwrap();
        let report = run_both(&vector, &mut input, &mut agent);
        assert_eq!(report.input, Some(Status::Pass), "{name}: {report}");
        assert_eq!(report.agent, Some(Status::Pass), "{name}: {report}");
        assert_eq!(report.status, Status::Pass, "{name}: {report}");
        summary.add(&report);
    }
    assert_eq!((summary.ui.passed, summary.ui.not_live), (3, 0));
    assert_eq!(*by_hand.seen.borrow(), ["onSave"]);
    assert_eq!(*by_agent.seen.borrow(), ["onSave"]);
    // One record for each request to act and each snapshot, under the grant of
    // that vector's run.
    let records = audit.records.borrow();
    let acts: Vec<_> = records
        .iter()
        .filter(|r| matches!(r.outcome, Recorded::Outcome(_)))
        .map(|r| (r.grant, r.outcome))
        .collect();
    assert_eq!(
        acts,
        [
            (GrantId(1), Recorded::Outcome(ActOutcome::Done)),
            (GrantId(2), Recorded::Outcome(ActOutcome::RefusedDisabled)),
        ]
    );
}

#[test]
fn every_agent_vector_passes_in_the_modes_it_asks_for() {
    let audit = Audit::default();
    let mut input = driver(&Sink::default());
    let mut agent = agent_driver(&Sink::default(), &audit);
    for (name, source) in AGENT {
        let vector = parse(source.as_bytes()).unwrap();
        let report = run_both(&vector, &mut input, &mut agent);
        assert_eq!(report.status, Status::Pass, "{name}: {report}");
        assert_eq!(report.agent, Some(Status::Pass), "{name}");
        assert_eq!(
            report.input.is_some(),
            vector.drive == Drive::Both,
            "{name}"
        );
    }
    // Each refusal the vectors name was really given.
    let records = audit.records.borrow();
    for want in [
        ActOutcome::Done,
        ActOutcome::RefusedDisabled,
        ActOutcome::Stale,
        ActOutcome::NeedsConfirmation,
        ActOutcome::OutOfGrant,
        ActOutcome::BudgetExceeded,
    ] {
        assert!(
            records.iter().any(|r| r.outcome == Recorded::Outcome(want)),
            "{want:?}"
        );
    }
}

/// The negative control of each refusal: the same vector with the one thing
/// that causes the refusal taken away must fail, at the step that expected it.
#[test]
fn each_refusal_vector_fails_without_its_cause() {
    let edits: [(&str, &str, &str, usize); 8] = [
        // With `invoke` granted at its risk, focus may aim the press.
        (
            "agent_focus_cannot_aim_a_press",
            r#""actions": ["focus"]"#,
            r#""actions": ["focus", "invoke"], "maxRisk": "irreversible""#,
            0,
        ),
        (
            "agent_focus",
            r#""grant": { "maxRisk": "irreversible" },"#,
            "",
            0,
        ),
        // An enabled button is not refused.
        (
            "agent_disabled_is_refused_by_either_path",
            r#", "disabled": true"#,
            "",
            0,
        ),
        // Without the removal the reference is good.
        (
            "agent_stale_after_remove",
            r#"{ "remove": { "role": "button", "name": "Save" } }"#,
            r#"{ "advance": { "millis": 0 } }"#,
            1,
        ),
        // With room in the budget there is no flood.
        (
            "agent_flood_is_refused_by_budget",
            r#""acts": 2"#,
            r#""acts": 3"#,
            2,
        ),
        // With `invoke` granted it is in the grant.
        (
            "agent_action_outside_the_grant",
            r#"["focus"]"#,
            r#"["focus", "invoke"]"#,
            0,
        ),
        // With the irreversible capability no confirmation is needed.
        (
            "agent_irreversible_needs_confirmation",
            r#""drive": "agent","#,
            r#""drive": "agent", "grant": { "maxRisk": "irreversible" },"#,
            0,
        ),
        // With `remote` granted the name is shown, and the snapshot differs.
        (
            "agent_default_snapshot_withholds_remote_name",
            r#""maxRisk": "irreversible""#,
            r#""maxRisk": "irreversible", "text": ["remote"]"#,
            usize::MAX,
        ),
    ];
    for (wanted, from, to, step) in edits {
        let (_, source) = AGENT.iter().find(|(name, _)| *name == wanted).unwrap();
        assert!(source.contains(from), "{wanted}: {from}");
        let changed = source.replacen(from, to, 1);
        // `advance` is not a step the recorder performs: drop it instead.
        let changed = changed.replace(r#"{ "advance": { "millis": 0 } },"#, "");
        let vector = parse(changed.as_bytes()).unwrap();
        let mut input = driver(&Sink::default());
        let mut agent = agent_driver(&Sink::default(), &Audit::default());
        let report = run_both(&vector, &mut input, &mut agent);
        let Some(Status::Fail(failure)) = report.agent else {
            panic!("{wanted}: {report}");
        };
        if step == usize::MAX {
            assert_eq!(failure.kind, FailureKind::Snapshot, "{wanted}");
        } else {
            let step = if wanted == "agent_stale_after_remove" {
                step - 1
            } else {
                step
            };
            assert_eq!(
                (failure.kind, failure.at),
                (FailureKind::Outcome, Some(step)),
                "{wanted}"
            );
        }
    }
}

/// A "driver for agents" that really presses the button, as a person would.
struct Impostor(InputDriver<common::Clock, Sink>);

impl Driver for Impostor {
    fn mode(&self) -> DriveMode {
        DriveMode::Agent
    }
    fn start(&mut self, f: &Fixture, p: Profile, g: &VectorGrant) -> Result<Progress, DriveError> {
        self.0.start(f, p, g)
    }
    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        self.0.perform(step)
    }
    fn poll(&mut self) -> Result<Progress, DriveError> {
        self.0.poll()
    }
    fn observe(&mut self) -> Result<Observation, DriveError> {
        self.0.observe()
    }
}

/// The actor is read from the recorder's log, so calling a person's path an
/// agent's is found out.
#[test]
fn a_persons_press_cannot_pass_as_an_agents() {
    let mut input = driver(&Sink::default());
    let mut impostor = Impostor(driver(&Sink::default()));
    let report = run_both(&vector(PRESS), &mut input, &mut impostor);
    assert!(
        matches!(report.agent, Some(Status::Fail(f)) if f.kind == FailureKind::WrongActor),
        "{report}"
    );
}

#[test]
fn an_audit_that_cannot_write_fails_the_vector_before_anything_happens() {
    let sink = Sink::default();
    let audit = Audit::default();
    audit.fail.set(true);
    let mut input = driver(&Sink::default());
    let mut agent = agent_driver(&sink, &audit);
    let report = run_both(&vector(PRESS), &mut input, &mut agent);
    assert_eq!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::Broke,
            at: Some(0)
        }))
    );
    assert!(sink.seen.borrow().is_empty());
}

#[test]
fn a_refusing_sink_fails_the_agent_at_its_step_too() {
    let sink = Sink::default();
    sink.refuse.set(true);
    let audit = Audit::default();
    let report = run_both(
        &vector(PRESS),
        &mut driver(&Sink::default()),
        &mut agent_driver(&sink, &audit),
    );
    assert!(
        matches!(report.agent, Some(Status::Fail(f)) if f.kind == FailureKind::Broke),
        "{report}"
    );
    assert_eq!(audit.records.borrow()[0].outcome, Recorded::HostFailed);
}

/// This driver cannot be passed off as an agent.
#[test]
fn the_input_driver_in_the_agent_slot_is_refused() {
    let mut input = driver(&Sink::default());
    let mut pretend = driver(&Sink::default());
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: Some(&mut pretend),
    };
    let report = run(
        &vector(PRESS),
        Profile::NativeLinux,
        drivers,
        &Stopped,
        RunLimits::default(),
    );
    assert!(matches!(
        report.agent,
        Some(Status::Fail(Failure {
            kind: FailureKind::WrongDriver,
            ..
        }))
    ));
}

/// A wrapper that misreports, standing for a broken kit: each vector's
/// expectations must notice.
struct Mutant<'a> {
    inner: &'a mut InputDriver<common::Clock, Sink>,
    edit: fn(&mut Observation),
}

impl Driver for Mutant<'_> {
    fn mode(&self) -> DriveMode {
        self.inner.mode()
    }
    fn start(&mut self, f: &Fixture, p: Profile, g: &VectorGrant) -> Result<Progress, DriveError> {
        self.inner.start(f, p, g)
    }
    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        self.inner.perform(step)
    }
    fn poll(&mut self) -> Result<Progress, DriveError> {
        self.inner.poll()
    }
    fn observe(&mut self) -> Result<Observation, DriveError> {
        let mut seen = self.inner.observe()?;
        (self.edit)(&mut seen);
        Ok(seen)
    }
}

#[test]
fn each_expectation_can_fail() {
    let extra = |seen: &mut Observation| {
        seen.dispatched.push(Dispatch {
            name: "onSave".into(),
            payload: json("{}").unwrap(),
            actor: Actor::Person,
        })
    };
    type Edit = fn(&mut Observation);
    let cases: [(usize, Edit, FailureKind); 7] = [
        (PRESS, |s| s.dispatched.clear(), FailureKind::Dispatched),
        (DISABLED, extra, FailureKind::Dispatched),
        (
            DISABLED,
            |s| s.tree.iter_mut().for_each(|n| n.states.clear()),
            FailureKind::NodeMissing,
        ),
        (
            DISABLED,
            |s| s.transcript = vec!["Save, button".into()],
            FailureKind::Transcript,
        ),
        (
            TRANSCRIPT,
            |s| s.transcript.clear(),
            FailureKind::Transcript,
        ),
        // Heard the same, and not a button: the transcript cannot tell.
        (
            TRANSCRIPT,
            |s| s.tree.iter_mut().for_each(|n| n.role = Role::Text),
            FailureKind::NodeMissing,
        ),
        (
            PRESS,
            |s| s.tree.iter_mut().for_each(|n| n.role = Role::Text),
            FailureKind::NodeMissing,
        ),
    ];
    for (index, edit, kind) in cases {
        let mut inner = driver(&Sink::default());
        let report = run_input(
            &vector(index),
            &mut Mutant {
                inner: &mut inner,
                edit,
            },
        );
        assert!(
            matches!(report.input, Some(Status::Fail(f)) if f.kind == kind),
            "{index} {kind:?}: {report}"
        );
    }
}

#[test]
fn a_refusing_sink_fails_the_vector_at_its_step() {
    let sink = Sink::default();
    sink.refuse.set(true);
    let report = run_input(&vector(PRESS), &mut driver(&sink));
    assert_eq!(
        report.input,
        Some(Status::Fail(Failure {
            kind: FailureKind::Broke,
            at: Some(0)
        }))
    );
}

#[test]
fn a_failed_clock_fails_the_vector() {
    let clock = common::Clock::default();
    clock
        .script
        .borrow_mut()
        .push(Err(mosaic_kit_fake::ClockFault));
    let mut input = InputDriver::new(clock, Sink::default());
    let report = run_input(&vector(PRESS), &mut input);
    assert!(matches!(
        report.input,
        Some(Status::Fail(Failure {
            kind: FailureKind::Broke,
            ..
        }))
    ));
}

fn component(component: &str, props: &str) -> Fixture {
    Fixture::Component {
        component: component.into(),
        props: json(props).unwrap(),
    }
}

#[test]
fn a_misspelt_or_hostile_fixture_is_never_mounted() {
    let mut input = driver(&Sink::default());
    let profile = Profile::NativeLinux;
    for props in [
        r#"{}"#,
        r#"{"label":"Save"}"#,
        r#"{"onClick":"onSave"}"#,
        r#"{"label":"Save","onClick":"onSave","disbled":true}"#,
        r#"{"label":"Save","onClick":"onSave","disabled":"true"}"#,
        r#"{"label":"Save","label":"x","onClick":"onSave"}"#,
        r#"{"label":"","onClick":"onSave"}"#,
        r#"{"label":"  ","onClick":"onSave"}"#,
        r#"{"label":"a\u202eb","onClick":"onSave"}"#,
        r#"{"label":"Save","onClick":"on save"}"#,
    ] {
        assert_eq!(
            input.start(
                &component("HostButton", props),
                profile,
                &VectorGrant::default()
            ),
            Err(DriveError::Failed),
            "{props}"
        );
        // Nothing of an earlier vector is left to observe.
        assert_eq!(input.observe(), Err(DriveError::Failed));
    }
    assert_eq!(
        input.start(&component("Dialog", "{}"), profile, &VectorGrant::default()),
        Err(DriveError::Unsupported)
    );
    let app = Fixture::App {
        app: "a".into(),
        state: json("{}").unwrap(),
    };
    assert_eq!(
        input.start(&app, profile, &VectorGrant::default()),
        Err(DriveError::Unsupported)
    );
}

fn act(role: Role, name: &str, action: Action) -> Step {
    Step::Act {
        target: Target {
            role,
            name: name.into(),
        },
        action,
        value: None,
        outcome: StepOutcome::Done,
    }
}

#[test]
fn steps_the_recorder_cannot_do_are_said_to_be_so() {
    let mut input = driver(&Sink::default());
    let good = component("HostButton", r#"{"label":"Save","onClick":"onSave"}"#);
    let press = act(Role::Button, "Save", Action::Invoke);
    assert_eq!(
        input.perform(&press),
        Err(DriveError::Failed),
        "not started"
    );
    input
        .start(&good, Profile::NativeLinux, &VectorGrant::default())
        .unwrap();
    for step in [
        Step::Back,
        Step::Advance { millis: 1 },
        Step::Lifecycle(Lifecycle::Opened),
        act(Role::Button, "Save", Action::Toggle),
        Step::Event {
            name: "x".into(),
            payload: json("{}").unwrap(),
        },
    ] {
        assert_eq!(input.perform(&step), Err(DriveError::Unsupported));
    }
    // No such element: never guessed at.
    for (role, name) in [(Role::Button, "Send"), (Role::Link, "Save")] {
        assert_eq!(
            input.perform(&act(role, name, Action::Invoke)),
            Err(DriveError::Refused)
        );
    }
    assert_eq!(input.observe().unwrap().dispatched, []);
}

#[test]
fn focus_is_reached_with_tab_and_not_on_a_disabled_button() {
    let mut input = driver(&Sink::default());
    let focus = act(Role::Button, "Save", Action::Focus);
    let good = component("HostButton", r#"{"label":" Save ","onClick":"onSave"}"#);
    input
        .start(&good, Profile::NativeLinux, &VectorGrant::default())
        .unwrap();
    let done = Ok(Progress::Done(StepOutcome::Done));
    assert_eq!(input.perform(&focus), done);
    assert_eq!(input.poll(), done);
    let seen = input.observe().unwrap();
    assert_eq!(seen.tree[1].states, [State::Focused]);
    let off = component(
        "HostButton",
        r#"{"label":"Save","onClick":"onSave","disabled":true}"#,
    );
    input
        .start(&off, Profile::NativeLinux, &VectorGrant::default())
        .unwrap();
    // Said in the words an agent is told it in, and focus has not moved.
    assert_eq!(
        input.perform(&focus),
        Ok(Progress::Done(StepOutcome::RefusedDisabled))
    );
    assert_eq!(input.observe().unwrap().tree[1].states, [State::Disabled]);
}

/// The reader and the vector parser agree on how long a line may be.
#[test]
fn the_two_suffix_limits_are_one_number() {
    assert_eq!(
        mosaic_host_vectors::parse::TRANSCRIPT_SUFFIX_BYTES,
        mosaic_a11y_check::MAX_SUFFIX_BYTES
    );
}

/// The longest name there is, pressed while disabled: its line is longer than
/// any name, and the vector still says it.
#[test]
fn a_near_limit_name_runs_as_a_vector() {
    let name = "a".repeat(mosaic_semantics::NAME_MAX_BYTES);
    let source = format!(
        r#"{{"schema":1,"vector":"long_name","profiles":["all"],
        "fixture":{{"component":"HostButton",
          "props":{{"label":"{name}","onClick":"onSave","disabled":true}}}},
        "steps":[{{"act":{{"role":"button","name":"{name}","action":"invoke",
          "outcome":"refused-disabled"}}}}],
        "expect":{{"dispatched":[],"portCalls":[],
          "tree":[{{"present":{{"role":"button","name":"{name}","states":["disabled"]}}}}],
          "transcript":["{name}, button, dimmed"]}},
        "realizable":true,"origin":"profile"}}"#
    );
    let vector = parse(source.as_bytes()).unwrap();
    let report = run_input(&vector, &mut driver(&Sink::default()));
    assert_eq!(report.input, Some(Status::Pass), "{report}");
}

/// No agent surface anywhere in here: it claims whatever it was handed and
/// shows the screen.
struct Echo(InputDriver<common::Clock, Sink>);

impl Driver for Echo {
    fn mode(&self) -> DriveMode {
        DriveMode::Agent
    }
    fn start(&mut self, f: &Fixture, p: Profile, g: &VectorGrant) -> Result<Progress, DriveError> {
        self.0.start(f, p, g)
    }
    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        match step {
            Step::Act { outcome, .. } => Ok(Progress::Done(*outcome)),
            other => self.0.perform(other),
        }
    }
    fn poll(&mut self) -> Result<Progress, DriveError> {
        self.0.poll()
    }
    fn observe(&mut self) -> Result<Observation, DriveError> {
        self.0.observe()
    }
}

/// The reviewer's finding L1: a driver that never asked the surface passed
/// every refusal-only step.
#[test]
fn a_driver_that_never_acts_passes_no_agent_vector() {
    for (name, source) in HOST_BUTTON.iter().chain(&AGENT) {
        let vector = parse(source.as_bytes()).unwrap();
        let mut input = driver(&Sink::default());
        let mut echo = Echo(driver(&Sink::default()));
        let report = run_both(&vector, &mut input, &mut echo);
        assert!(
            matches!(report.agent, Some(Status::Fail(_))),
            "{name}: {report}"
        );
    }
}
