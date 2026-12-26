//! The recorder as a screen an agent is let into: a person's press and the
//! agent surface on the same screen, told apart only by the recorded actor.

mod common;

use common::*;
use mosaic_agent::*;
use mosaic_host_vectors::run::{DriveError, Driver, Progress};
use mosaic_host_vectors::schema::{
    Action, Fixture, Profile, Risk, Role, Step, StepOutcome, Target, TextClass, VectorGrant,
};
use mosaic_kit_fake::{
    AgentDriver, ClockFault, InputDriver, Mounted, Press, RecordKind, RecordedBy, MAX_RECORDS,
};
use mosaic_semantics::{ActionKind, Limits, NodeId, RiskClass};

type Screen = Mounted<Clock, AgentSink>;

fn surface(sink: &AgentSink, clock: Clock) -> (AgentSurface<Screen, Still, Audit>, Grant, NodeId) {
    let screen = Mounted::new(1, Limits::default(), [save(false)], clock, sink.clone()).unwrap();
    let id = screen.buttons()[0];
    let budget = Budget {
        acts: MAX_BUDGET,
        snapshots: 8,
        window_millis: 1,
        max_snapshot_nodes: 8,
        max_snapshot_text_bytes: 64,
    };
    let mut spec = GrantSpec::read_only(GrantId(3), 1, u64::MAX, budget);
    spec.actions = vec![ActionKind::Invoke, ActionKind::Focus];
    spec.max_risk = RiskClass::Irreversible;
    let surface = AgentSurface::new(screen, Still, Audit::default());
    (surface, Grant::issue(spec).unwrap(), id)
}

#[test]
fn each_record_says_who() {
    let sink = AgentSink::default();
    let (mut ui, mut grant, id) = surface(&sink, Clock::default());
    assert_eq!(ui.host_mut().press::<AgentStamp>(id), Ok(Press::Dispatched));
    assert_eq!(
        ui.act(&mut grant, id, ActionKind::Invoke),
        Ok(ActOutcome::Done)
    );
    let by: Vec<RecordedBy> = ui.host().log().iter().map(|r| r.by).collect();
    assert_eq!(by, [RecordedBy::Person, RecordedBy::Agent(GrantId(3))]);
    assert_eq!(*sink.0.seen.borrow(), ["onSave", "onSave"]);
    assert_eq!(
        ui.act(&mut grant, id, ActionKind::Focus),
        Ok(ActOutcome::Done)
    );
    assert_eq!(ui.host().focused(), Some(id));
}

#[test]
fn a_failing_sink_or_clock_is_a_host_fault() {
    let sink = AgentSink::default();
    sink.0.refuse.set(true);
    let (mut ui, mut grant, id) = surface(&sink, Clock::default());
    assert_eq!(
        ui.act(&mut grant, id, ActionKind::Invoke),
        Err(ActFault::Host)
    );
    let record = &ui.host().log()[0];
    assert!(matches!(record.kind, RecordKind::DispatchFailed(_)));
    assert_eq!(record.by, RecordedBy::Agent(GrantId(3)));

    let clock = Clock::default();
    clock.script.borrow_mut().push(Err(ClockFault));
    let sink = AgentSink::default();
    let (mut ui, mut grant, id) = surface(&sink, clock);
    assert_eq!(
        ui.act(&mut grant, id, ActionKind::Invoke),
        Err(ActFault::Host)
    );
    assert!(sink.0.seen.borrow().is_empty() && ui.host().log().is_empty());
}

#[test]
fn a_full_log_takes_no_more_from_an_agent() {
    let sink = AgentSink::default();
    let (mut ui, mut grant, id) = surface(&sink, Clock::default());
    for _ in 0..MAX_RECORDS {
        ui.host_mut().press::<AgentStamp>(id).unwrap();
    }
    assert_eq!(
        ui.act(&mut grant, id, ActionKind::Invoke),
        Err(ActFault::Host)
    );
    assert_eq!(sink.0.seen.borrow().len(), MAX_RECORDS);
}

fn act(name: &str, action: Action) -> Step {
    Step::Act {
        target: Target {
            role: Role::Button,
            name: name.into(),
        },
        action,
        value: None,
        outcome: StepOutcome::Done,
    }
}

/// Neither driver guesses: a name never seen is refused, a name seen and then
/// removed means the element that is gone, and nothing carries over to the
/// next vector.
#[test]
fn a_held_reference_lasts_one_vector() {
    let vector =
        mosaic_host_vectors::parse::parse(mosaic_host_vectors::corpus::HOST_BUTTON[0].1.as_bytes())
            .unwrap();
    let grant = VectorGrant::default();
    let other = Fixture::Component {
        component: "HostButton".into(),
        props: mosaic_host_vectors::json::parse(r#"{"label":"Send","onClick":"onSend"}"#).unwrap(),
    };
    let mut input = InputDriver::new(Clock::default(), Sink::default());
    let mut agent = AgentDriver::new(
        Clock::default(),
        AgentSink::default(),
        Still,
        Audit::default(),
    );
    let remove = Step::Remove {
        target: Target {
            role: Role::Button,
            name: "Save".into(),
        },
    };
    let drivers: [&mut dyn Driver; 2] = [&mut input, &mut agent];
    for driver in drivers {
        let start = |driver: &mut dyn Driver| {
            driver
                .start(&vector.fixture, Profile::Macos, &grant)
                .unwrap()
        };
        start(driver);
        for action in [Action::Invoke, Action::Focus] {
            assert_eq!(
                driver.perform(&act("Sav", action)),
                Err(DriveError::Refused)
            );
        }
        driver.perform(&remove).unwrap();
        for action in [Action::Invoke, Action::Focus] {
            assert_eq!(
                driver.perform(&act("Save", action)),
                Ok(Progress::Done(StepOutcome::Stale))
            );
        }
        assert_eq!(driver.perform(&remove), Err(DriveError::Refused));
        start(driver);
        driver.perform(&remove).unwrap();
        start(driver);
        assert_eq!(
            driver.perform(&act("Save", Action::Focus)),
            Ok(Progress::Done(StepOutcome::Done))
        );
        // "Save" was found just now. On the next screen there is no such
        // name, and the old reference does not stand in for it.
        driver.start(&other, Profile::Macos, &grant).unwrap();
        assert_eq!(
            driver.perform(&act("Save", Action::Invoke)),
            Err(DriveError::Refused)
        );
    }
}

/// What the agent driver cannot do it says, and every action of the format
/// reaches the surface, which answers for the ones it does not perform.
#[test]
fn the_agent_driver_says_what_it_cannot_do() {
    let mut agent = AgentDriver::new(
        Clock::default(),
        AgentSink::default(),
        Still,
        Audit::default(),
    );
    let press = act("Save", Action::Invoke);
    assert_eq!(agent.perform(&press), Err(DriveError::Failed));
    assert_eq!(agent.observe(), Err(DriveError::Failed));
    let grant = VectorGrant {
        text: vec![TextClass::User, TextClass::Remote],
        actions: Action::ALL.to_vec(),
        max_risk: Risk::Mutating,
        acts: 64,
    };
    let app = Fixture::App {
        app: "a".into(),
        state: mosaic_host_vectors::json::parse("{}").unwrap(),
    };
    assert_eq!(
        agent.start(&app, Profile::Macos, &grant),
        Err(DriveError::Unsupported)
    );
    let vector =
        mosaic_host_vectors::parse::parse(mosaic_host_vectors::corpus::HOST_BUTTON[0].1.as_bytes())
            .unwrap();
    agent
        .start(&vector.fixture, Profile::Macos, &grant)
        .unwrap();
    assert_eq!(agent.poll(), Ok(Progress::Done(StepOutcome::Done)));
    for step in [Step::Back, Step::Advance { millis: 1 }] {
        assert_eq!(agent.perform(&step), Err(DriveError::Unsupported));
    }
    for &action in Action::ALL {
        let want = match action {
            // A button's invoke is irreversible: above this ceiling.
            Action::Invoke => StepOutcome::NeedsConfirmation,
            Action::Focus => StepOutcome::Done,
            _ => StepOutcome::OutOfGrant,
        };
        assert_eq!(
            agent.perform(&act("Save", action)),
            Ok(Progress::Done(want)),
            "{action:?}"
        );
    }
    let seen = agent.observe().unwrap().snapshot.unwrap();
    assert_eq!(seen[1].name.as_deref(), Some("Save"));
}
