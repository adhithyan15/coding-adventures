//! The recorder as a screen an agent is let into: a person's press and the
//! agent surface on the same screen, told apart only by the recorded actor.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use mosaic_agent::*;
use mosaic_host_vectors::run::{DriveError, Driver, Progress};
use mosaic_host_vectors::schema::{
    Action, Fixture, Profile, Risk, Role, Step, StepOutcome, Target, TextClass, VectorGrant,
};
use mosaic_kit::{authored_name, Actor, DispatchSink, EventName, SinkRefused};
use mosaic_kit_fake::{
    AgentDriver, ClockFault, InputDriver, Key, KitError, Mounted, Press, RecordKind, RecordedBy,
    MAX_RECORDS,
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
    // Focusing "Save" needs the authority to press it.
    let grant = VectorGrant {
        max_risk: Risk::Irreversible,
        ..VectorGrant::default()
    };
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
            // Focus aims a press, so it is judged like one.
            Action::Invoke | Action::Focus => StepOutcome::NeedsConfirmation,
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

/// Who a sink was told caused each event.
#[derive(Clone, Default)]
struct Actors(Rc<RefCell<Vec<(String, String)>>>);

impl DispatchSink<AgentStamp> for Actors {
    fn dispatch(&mut self, e: &EventName, a: &Actor<AgentStamp>) -> Result<(), SinkRefused> {
        let who = format!("{a:?}");
        let who = who.split(['(', ' ']).next().unwrap_or_default().to_owned();
        self.0.borrow_mut().push((e.as_str().to_owned(), who));
        Ok(())
    }
}

type TwoButtons = AgentSurface<Mounted<Clock, Actors>, Still, Audit>;

/// "Cancel" and "Delete everything", with the person's focus on "Cancel".
fn two_buttons() -> (TwoButtons, Actors, NodeId, NodeId) {
    let sink = Actors::default();
    let nodes = [
        button(authored_name!("Cancel"), false, "onCancel"),
        button(authored_name!("Delete everything"), false, "onDeleteAll"),
    ];
    let mut screen =
        Mounted::new(1, Limits::default(), nodes, Clock::default(), sink.clone()).unwrap();
    let (cancel, delete) = (screen.buttons()[0], screen.buttons()[1]);
    screen.key::<AgentStamp>(Key::Tab).unwrap();
    assert_eq!(screen.focused(), Some(cancel));
    let surface = AgentSurface::new(screen, Still, Audit::default());
    (surface, sink, cancel, delete)
}

fn narrow(actions: Vec<ActionKind>, max_risk: RiskClass) -> Grant {
    let budget = Budget {
        acts: 16,
        snapshots: 1,
        window_millis: 1,
        max_snapshot_nodes: 8,
        max_snapshot_text_bytes: 64,
    };
    let mut spec = GrantSpec::read_only(GrantId(9), 1, u64::MAX, budget);
    spec.actions = actions;
    spec.max_risk = max_risk;
    Grant::issue(spec).unwrap()
}

/// The reviewer's finding M1: a grant that may only move focus, at `Safe`,
/// aimed the person's next Enter at an irreversible button.
#[test]
fn a_focus_only_safe_grant_cannot_redirect_a_persons_enter() {
    let (mut ui, sink, cancel, delete) = two_buttons();
    let mut grant = narrow(vec![ActionKind::Focus], RiskClass::Safe);
    for action in [ActionKind::Invoke, ActionKind::Focus] {
        assert_eq!(
            ui.act(&mut grant, delete, action),
            Ok(ActOutcome::OutOfGrant)
        );
    }
    assert_eq!(ui.host().focused(), Some(cancel));
    ui.host_mut().key::<AgentStamp>(Key::Enter).unwrap();
    assert_eq!(
        *sink.0.borrow(),
        [("onCancel".to_owned(), "Person".to_owned())]
    );
}

/// Even with a grant that may aim focus, the press that follows is not a
/// plain `Person`: the person chose the key, not the target.
#[test]
fn a_key_on_agent_placed_focus_says_so_until_the_person_places_it() {
    let (mut ui, sink, cancel, delete) = two_buttons();
    let mut grant = narrow(
        vec![ActionKind::Invoke, ActionKind::Focus],
        RiskClass::Irreversible,
    );
    let mut focus = |ui: &mut TwoButtons, id| {
        assert_eq!(
            ui.act(&mut grant, id, ActionKind::Focus),
            Ok(ActOutcome::Done)
        );
    };
    let enter = |ui: &mut TwoButtons, key| {
        ui.host_mut().key::<AgentStamp>(key).unwrap();
        let by = ui.host().log().last().unwrap().by;
        (sink.0.borrow().last().unwrap().1.clone(), by)
    };
    let marked = (
        "PersonAtAgentFocus".to_owned(),
        RecordedBy::PersonAtAgentFocus(Some(GrantId(9))),
    );
    let person = ("Person".to_owned(), RecordedBy::Person);

    focus(&mut ui, delete);
    // A pointer press names its own target, and moves no focus.
    ui.host_mut().press::<AgentStamp>(cancel).unwrap();
    assert_eq!(ui.host().log().last().unwrap().by, RecordedBy::Person);
    assert_eq!(enter(&mut ui, Key::Space), marked);
    assert_eq!(enter(&mut ui, Key::Enter), marked);
    // The person places focus where it already is: now it is their choice.
    ui.host_mut().focus_by_person(delete).unwrap();
    assert_eq!(enter(&mut ui, Key::Enter), person);
    // Focus where the person already is was not placed by the agent.
    focus(&mut ui, delete);
    assert_eq!(enter(&mut ui, Key::Enter), person);
    // Losing the focused element and Tabbing again is still relative to what
    // happened before: the mark stays.
    focus(&mut ui, cancel);
    ui.host_mut().set_disabled(cancel, true).unwrap();
    // A placement that cannot happen changes nothing, the mark included.
    assert_eq!(
        ui.host_mut().focus_by_person(cancel),
        Err(KitError::NotFocusable)
    );
    ui.host_mut().set_disabled(cancel, false).unwrap();
    ui.host_mut().key::<AgentStamp>(Key::Tab).unwrap();
    assert_eq!(enter(&mut ui, Key::Enter), marked);
    // Placing focus elsewhere moves it, and Enter goes there unmarked.
    ui.host_mut().focus_by_person(delete).unwrap();
    assert_eq!(ui.host().focused(), Some(delete));
    assert_eq!(enter(&mut ui, Key::Enter), person);
}

#[derive(Clone, Default)]
struct Refusing(Rc<RefCell<(bool, Vec<String>)>>);

impl DispatchSink<AgentStamp> for Refusing {
    fn dispatch(&mut self, _: &EventName, a: &Actor<AgentStamp>) -> Result<(), SinkRefused> {
        let mut state = self.0.borrow_mut();
        state.1.push(format!("{a:?}"));
        if state.0 {
            Err(SinkRefused)
        } else {
            Ok(())
        }
    }
}

/// A refused activation is retried, and is still marked.
#[test]
fn a_refused_activation_keeps_the_mark() {
    let sink = Refusing::default();
    let nodes = [save(false)];
    let screen = Mounted::new(1, Limits::default(), nodes, Clock::default(), sink.clone()).unwrap();
    let id = screen.buttons()[0];
    let mut ui = AgentSurface::new(screen, Still, Audit::default());
    let mut grant = narrow(
        vec![ActionKind::Invoke, ActionKind::Focus],
        RiskClass::Irreversible,
    );
    ui.act(&mut grant, id, ActionKind::Focus).unwrap();
    sink.0.borrow_mut().0 = true;
    assert!(ui.host_mut().key::<AgentStamp>(Key::Enter).is_err());
    sink.0.borrow_mut().0 = false;
    ui.host_mut().key::<AgentStamp>(Key::Enter).unwrap();
    assert_eq!(sink.0.borrow().1, ["PersonAtAgentFocus"; 2]);
}

/// Re-review LOW-1: the agent focuses a button it may press, and the person's
/// Tab, meaning to leave from where **they** were, lands on another button.
#[test]
fn relative_navigation_after_agent_focus_is_still_marked() {
    for key in [Key::Tab, Key::ShiftTab] {
        let (mut ui, sink, cancel, delete) = two_buttons();
        let mut grant = narrow(
            vec![ActionKind::Invoke, ActionKind::Focus],
            RiskClass::Irreversible,
        );
        // The person is on "Cancel": move to the other button and let the
        // agent bring focus back, so that it is the one who placed it.
        ui.host_mut().key::<AgentStamp>(Key::Tab).unwrap();
        assert_eq!(
            ui.act(&mut grant, cancel, ActionKind::Focus),
            Ok(ActOutcome::Done)
        );
        ui.host_mut().key::<AgentStamp>(key).unwrap();
        assert_eq!(ui.host().focused(), Some(delete));
        ui.host_mut().key::<AgentStamp>(Key::Enter).unwrap();
        assert_eq!(
            sink.0.borrow().last().unwrap(),
            &("onDeleteAll".to_owned(), "PersonAtAgentFocus".to_owned()),
            "{key:?}"
        );
        // An activation does not spend the mark.
        ui.host_mut().key::<AgentStamp>(Key::Enter).unwrap();
        assert_eq!(sink.0.borrow().last().unwrap().1, "PersonAtAgentFocus");
    }
}

/// Re-review INFO-4: the host's own record says what it was told.
#[test]
fn a_dispatch_is_logged_as_the_actor_it_was_given() {
    let sink = Actors::default();
    let nodes = [save(false)];
    let mut screen = Mounted::new(1, Limits::default(), nodes, Clock::default(), sink).unwrap();
    let id = screen.buttons()[0];
    let event = screen.binding(id).unwrap();
    screen
        .dispatch(id, &event, &Actor::PersonAtAgentFocus)
        .unwrap();
    assert_eq!(
        screen.log().last().unwrap().by,
        RecordedBy::PersonAtAgentFocus(None)
    );
    screen.dispatch(id, &event, &Actor::Person).unwrap();
    assert_eq!(screen.log().last().unwrap().by, RecordedBy::Person);
}

/// Final review LOW-A: an accepted activation does not spend the mark. An app
/// may answer the first marked Enter with a prompt, and a second Enter (or a
/// key repeating) must not then pass for a person's choice.
#[test]
fn no_activation_clears_the_mark() {
    let (mut ui, sink, _, delete) = two_buttons();
    let mut grant = narrow(
        vec![ActionKind::Invoke, ActionKind::Focus],
        RiskClass::Irreversible,
    );
    assert_eq!(
        ui.act(&mut grant, delete, ActionKind::Focus),
        Ok(ActOutcome::Done)
    );
    let keys = [
        Key::Enter,
        Key::Enter,
        Key::Space,
        Key::Tab,
        Key::Enter,
        Key::Tab,
        Key::Enter,
    ];
    for key in keys {
        ui.host_mut().key::<AgentStamp>(key).unwrap();
    }
    let seen = sink.0.borrow();
    assert_eq!(seen.len(), 5);
    assert!(
        seen.iter().all(|(_, who)| who == "PersonAtAgentFocus"),
        "{seen:?}"
    );
}
