//! # The `HostButton` vectors in input mode (UI96 brick 7)
//!
//! Input runs and passes. The agent mode is **not live**: there is no agent
//! surface until brick 8, so no vector here passes overall, and these tests
//! say exactly that.

mod common;

use common::*;
use mosaic_host_vectors::corpus::HOST_BUTTON;
use mosaic_host_vectors::json::parse as json;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_kit_fake::InputDriver;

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

#[test]
fn every_button_vector_passes_input_and_has_no_agent() {
    let sink = Sink::default();
    let mut input = driver(&sink);
    let mut summary = Summary::default();
    for (name, source) in HOST_BUTTON {
        let vector = parse(source.as_bytes()).unwrap();
        let report = run_input(&vector, &mut input);
        assert_eq!(report.input, Some(Status::Pass), "{name}: {report}");
        assert_eq!(
            report.agent,
            Some(Status::NotLive(NotLive::NoDriver)),
            "{name}"
        );
        assert_eq!(report.status, Status::NotLive(NotLive::NoDriver), "{name}");
        summary.add(&report);
    }
    assert_eq!(summary.ui.passed, 0);
    assert_eq!(summary.ui.not_live, 3);
    // Exactly the one press of the enabled button reached the sink.
    assert_eq!(*sink.seen.borrow(), ["onSave"]);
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
    fn start(&mut self, f: &Fixture, p: Profile) -> Result<Progress, DriveError> {
        self.inner.start(f, p)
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
            input.start(&component("HostButton", props), profile),
            Err(DriveError::Failed),
            "{props}"
        );
        // Nothing of an earlier vector is left to observe.
        assert_eq!(input.observe(), Err(DriveError::Failed));
    }
    assert_eq!(
        input.start(&component("Dialog", "{}"), profile),
        Err(DriveError::Unsupported)
    );
    let app = Fixture::App {
        app: "a".into(),
        state: json("{}").unwrap(),
    };
    assert_eq!(input.start(&app, profile), Err(DriveError::Unsupported));
}

fn act(role: Role, name: &str, action: Action) -> Step {
    Step::Act {
        target: Target {
            role,
            name: name.into(),
        },
        action,
        value: None,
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
    input.start(&good, Profile::NativeLinux).unwrap();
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
    input.start(&good, Profile::NativeLinux).unwrap();
    assert_eq!(input.perform(&focus), Ok(Progress::Done));
    assert_eq!(input.poll(), Ok(Progress::Done));
    let seen = input.observe().unwrap();
    assert_eq!(seen.tree[1].states, [State::Focused]);
    let off = component(
        "HostButton",
        r#"{"label":"Save","onClick":"onSave","disabled":true}"#,
    );
    input.start(&off, Profile::NativeLinux).unwrap();
    assert_eq!(input.perform(&focus), Err(DriveError::Refused));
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
        "steps":[{{"act":{{"role":"button","name":"{name}","action":"invoke"}}}}],
        "expect":{{"dispatched":[],"portCalls":[],
          "tree":[{{"present":{{"role":"button","name":"{name}","states":["disabled"]}}}}],
          "transcript":["{name}, button, dimmed"]}},
        "realizable":true,"origin":"profile"}}"#
    );
    let vector = parse(source.as_bytes()).unwrap();
    let report = run_input(&vector, &mut driver(&Sink::default()));
    assert_eq!(report.input, Some(Status::Pass), "{report}");
}
