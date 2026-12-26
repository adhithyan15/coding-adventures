//! The runner: pass, fail and not-live, against fake drivers and a fake clock.

mod common;

use common::*;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_host_vectors::JsonValue;

fn full() -> Vector {
    parse(FULL.as_bytes()).unwrap()
}

const PROFILE: Profile = Profile::AndroidPhone;
const LIMITS: RunLimits = RunLimits {
    step_timeout_millis: 100,
    max_polls: 1_000,
};

fn fail(kind: FailureKind, at: Option<usize>) -> Status {
    Status::Fail(Failure { kind, at })
}

/// Run with a faithful driver in both slots, after `edit` changes one of them.
fn both(edit: impl FnOnce(&mut FakeDriver, &mut FakeDriver)) -> Report {
    let vector = full();
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    );
    let mut agent = FakeDriver::new(
        DriveMode::Agent,
        faithful(&vector, DriveMode::Agent),
        &clock,
    );
    edit(&mut input, &mut agent);
    run(
        &vector,
        PROFILE,
        Drivers {
            core: None,
            input: Some(&mut input),
            agent: Some(&mut agent),
        },
        &clock,
        LIMITS,
    )
}

/// The input status after `edit` changes the input driver.
fn input_status(edit: impl FnOnce(&mut FakeDriver)) -> Status {
    both(|input, _| edit(input)).input.unwrap()
}

#[test]
fn faithful_drivers_pass_both_ways_and_get_every_step() {
    let vector = full();
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    );
    let mut agent = FakeDriver::new(
        DriveMode::Agent,
        faithful(&vector, DriveMode::Agent),
        &clock,
    );
    let report = run(
        &vector,
        PROFILE,
        Drivers {
            core: None,
            input: Some(&mut input),
            agent: Some(&mut agent),
        },
        &clock,
        RunLimits::default(),
    );
    assert_eq!(report.status, Status::Pass);
    assert_eq!(report.input, Some(Status::Pass));
    assert_eq!(report.agent, Some(Status::Pass));
    assert_eq!(input.performed, vector.steps);
    assert_eq!(agent.performed, vector.steps);
}

#[test]
fn a_missing_driver_is_not_live_never_pass() {
    let vector = full();
    let clock = FakeClock::default();
    let nothing = run(&vector, PROFILE, Drivers::default(), &clock, LIMITS);
    assert_eq!(nothing.status, Status::NotLive(NotLive::NoDriver));

    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    );
    let half = run(
        &vector,
        PROFILE,
        Drivers {
            core: None,
            input: Some(&mut input),
            agent: None,
        },
        &clock,
        LIMITS,
    );
    assert_eq!(half.input, Some(Status::Pass));
    assert_eq!(half.agent, Some(Status::NotLive(NotLive::NoDriver)));
    assert_eq!(half.status, Status::NotLive(NotLive::NoDriver));
}

#[test]
fn a_mode_the_vector_does_not_ask_for_is_not_run() {
    let mut vector = full();
    let clock = FakeClock::default();
    for (drive, mode) in [
        (Drive::Input, DriveMode::Input),
        (Drive::Agent, DriveMode::Agent),
    ] {
        vector.drive = drive;
        let mut input = FakeDriver::new(
            DriveMode::Input,
            faithful(&vector, DriveMode::Input),
            &clock,
        );
        let mut agent = FakeDriver::new(
            DriveMode::Agent,
            faithful(&vector, DriveMode::Agent),
            &clock,
        );
        let report = run(
            &vector,
            PROFILE,
            Drivers {
                core: None,
                input: Some(&mut input),
                agent: Some(&mut agent),
            },
            &clock,
            LIMITS,
        );
        assert_eq!(report.status, Status::Pass);
        assert_eq!(report.input.is_some(), mode == DriveMode::Input);
        assert_eq!(report.agent.is_some(), mode == DriveMode::Agent);
        assert_eq!(input.starts + agent.starts, 1);
    }
}

#[test]
fn an_unlisted_profile_is_not_live() {
    let clock = FakeClock::default();
    let report = run(&full(), Profile::Macos, Drivers::default(), &clock, LIMITS);
    assert_eq!(report.status, Status::NotLive(NotLive::ProfileNotListed));
    assert!(Profiles::All.includes(Profile::Macos));
}

#[test]
fn unavailable_and_unsupported_are_not_live_at_every_call() {
    for (error, why) in [
        (DriveError::Unavailable, NotLive::Unavailable),
        (DriveError::Unsupported, NotLive::Unsupported),
    ] {
        for fault in [
            Fault::Start(error),
            Fault::Perform(error),
            Fault::Poll(error),
            Fault::Observe(error),
        ] {
            let report = both(|_, agent| agent.fault = fault);
            assert_eq!(report.agent, Some(Status::NotLive(why)));
            assert_eq!(report.status, Status::NotLive(why));
        }
    }
}

#[test]
fn a_failure_outranks_not_live() {
    let report = both(|input, agent| {
        input.fault = Fault::Start(DriveError::Unavailable);
        agent.fault = Fault::Perform(DriveError::Refused);
    });
    assert_eq!(report.status, fail(FailureKind::Refused, Some(0)));
}

#[test]
fn driver_errors_name_the_step() {
    assert_eq!(
        input_status(|d| d.fault = Fault::Perform(DriveError::Failed)),
        fail(FailureKind::Broke, Some(0))
    );
    assert_eq!(
        input_status(|d| d.fault = Fault::Start(DriveError::Refused)),
        fail(FailureKind::Refused, None)
    );
    assert_eq!(
        input_status(|d| d.fault = Fault::Observe(DriveError::Failed)),
        fail(FailureKind::Broke, None)
    );
}

#[test]
fn a_panicking_driver_is_a_failure_and_the_other_mode_still_runs() {
    let report = both(|input, _| input.fault = Fault::Panic);
    assert_eq!(report.input, Some(fail(FailureKind::Panicked, Some(0))));
    assert_eq!(report.agent, Some(Status::Pass));
}

#[test]
fn slow_hung_and_frozen_drivers_time_out_on_the_injected_clock() {
    use FailureKind::TimedOut;
    // The boundary: exactly the budget is fine, one more is not.
    assert_eq!(input_status(|d| d.fault = Fault::Slow(100)), Status::Pass);
    assert_eq!(
        input_status(|d| d.fault = Fault::Slow(101)),
        fail(TimedOut, Some(0))
    );
    assert_eq!(
        input_status(|d| d.fault = Fault::SlowStart(101)),
        fail(TimedOut, None)
    );
    assert_eq!(input_status(|d| d.fault = Fault::Pending(50)), Status::Pass);
    assert_eq!(
        input_status(|d| d.fault = Fault::Pending(101)),
        fail(TimedOut, Some(0))
    );
    // A clock that never moves, or runs backwards, cannot keep the loop going.
    assert_eq!(
        input_status(|d| d.fault = Fault::Frozen),
        fail(TimedOut, Some(0))
    );
    assert_eq!(
        input_status(|d| d.fault = Fault::Backwards),
        fail(TimedOut, Some(0))
    );
}

#[test]
fn a_driver_in_the_wrong_slot_is_refused_and_never_started() {
    let vector = full();
    let clock = FakeClock::default();
    let mut pretender = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Agent),
        &clock,
    );
    let report = run(
        &vector,
        PROFILE,
        Drivers {
            core: None,
            input: None,
            agent: Some(&mut pretender),
        },
        &clock,
        LIMITS,
    );
    assert_eq!(report.agent, Some(fail(FailureKind::WrongDriver, None)));
    assert_eq!(pretender.starts, 0);
}

#[test]
fn a_wrong_actor_is_caught() {
    assert_eq!(
        both(|_, agent| agent.observation.dispatched[1].actor = Actor::Person).agent,
        Some(fail(FailureKind::WrongActor, Some(1)))
    );
    assert_eq!(
        input_status(|d| d.observation.dispatched[0].actor = Actor::Agent),
        fail(FailureKind::WrongActor, Some(0))
    );
}

#[test]
fn every_part_of_the_expectation_is_compared() {
    use FailureKind::*;
    type Edit = fn(&mut Observation);
    let cases: [(Edit, FailureKind, Option<usize>); 17] = [
        (
            |o| o.dispatched[0].name = "other".into(),
            Dispatched,
            Some(0),
        ),
        (
            |o| o.dispatched[1].payload = json(r#"{"a":1,"b":[3]}"#),
            Dispatched,
            Some(1),
        ),
        (
            |o| o.dispatched[1].payload = json(r#"{"a":1,"a":1}"#),
            Dispatched,
            Some(1),
        ),
        (|o| o.dispatched.truncate(1), Dispatched, Some(1)),
        (
            |o| o.dispatched.push(o.dispatched[0].clone()),
            Dispatched,
            Some(2),
        ),
        (|o| o.dispatched.swap(0, 1), Dispatched, Some(0)),
        (|o| o.port_calls[0].port = "x".into(), PortCalls, Some(0)),
        (
            |o| o.port_calls[0].operation = "x".into(),
            PortCalls,
            Some(0),
        ),
        (|o| o.port_calls[0].args = json("2"), PortCalls, Some(0)),
        (|o| o.port_calls.clear(), PortCalls, Some(0)),
        (
            |o| o.props = Some(json(r#"{"open":false,"x":1}"#)),
            Props,
            None,
        ),
        (|o| o.props = None, Props, None),
        (|o| o.tree[0].states.clear(), NodeMissing, Some(0)),
        (|o| o.tree[0].name = None, NodeMissing, Some(0)),
        (|o| o.tree[1].value = None, NodeMissing, Some(1)),
        (|o| o.tree[1].value = Some(json("4")), NodeMissing, Some(1)),
        (|o| o.tree[1].role = Role::Dialog, NodeMissing, Some(1)),
    ];
    for (index, (edit, kind, at)) in cases.into_iter().enumerate() {
        assert_eq!(
            input_status(|d| edit(&mut d.observation)),
            fail(kind, at),
            "case {index}"
        );
    }
}

#[test]
fn a_node_that_should_be_absent_is_found_by_role_and_by_name() {
    let extra = |role, name: &str| Node {
        role,
        name: Some(name.into()),
        value: None,
        states: vec![],
    };
    assert_eq!(
        input_status(|d| d.observation.tree.push(extra(Role::Dialog, "Any"))),
        fail(FailureKind::NodeUnexpected, Some(2))
    );
    assert_eq!(
        input_status(|d| d.observation.tree.push(extra(Role::Alert, "Oops"))),
        fail(FailureKind::NodeUnexpected, Some(3))
    );
    // A different name does not match: the input run passes on its own, and
    // the disagreement with the agent run is what fails the vector.
    let report = both(|input, _| input.observation.tree.push(extra(Role::Alert, "Fine")));
    assert_eq!(report.input, Some(Status::Pass));
    assert_eq!(report.status, fail(FailureKind::ModesDisagree, None));
}

#[test]
fn key_order_and_state_order_do_not_matter() {
    assert_eq!(
        input_status(|d| {
            d.observation.dispatched[1].payload = json(r#"{"b":[2],"a":1}"#);
            d.observation.tree[0].states.reverse();
        }),
        Status::Pass
    );
}

#[test]
fn two_drivers_may_list_states_in_different_orders() {
    for swap_input in [true, false] {
        let report = both(|input, agent| {
            let driver = if swap_input { input } else { agent };
            driver.observation.tree[0].states.reverse();
        });
        assert_eq!(report.status, Status::Pass);
    }
}

#[test]
fn modes_that_both_pass_but_differ_still_fail() {
    // `props` is not listed, so each run passes alone.
    let mut vector = full();
    vector.expect.props = None;
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    );
    let mut agent = FakeDriver::new(
        DriveMode::Agent,
        faithful(&vector, DriveMode::Agent),
        &clock,
    );
    agent.observation.props = Some(json("{}"));
    let report = run(
        &vector,
        PROFILE,
        Drivers {
            core: None,
            input: Some(&mut input),
            agent: Some(&mut agent),
        },
        &clock,
        LIMITS,
    );
    assert_eq!(report.input, Some(Status::Pass));
    assert_eq!(report.agent, Some(Status::Pass));
    assert_eq!(report.status, fail(FailureKind::ModesDisagree, None));
}

/// One way of reporting too much.
type Overflow = Box<dyn Fn(&mut Observation)>;

#[test]
fn an_oversized_observation_is_refused_before_it_is_compared() {
    let big = || "x".repeat(MAX_OBSERVED_STRING + 1);
    let deep =
        || (0..=MAX_OBSERVED_DEPTH + 1).fold(JsonValue::Null, |v, _| JsonValue::Array(vec![v]));
    let wide = || JsonValue::Array(vec![JsonValue::Null; MAX_OBSERVED_VALUES + 1]);
    let cases: Vec<Overflow> = vec![
        Box::new(|o| o.dispatched = vec![o.dispatched[0].clone(); MAX_RECORDS + 1]),
        Box::new(|o| o.port_calls = vec![o.port_calls[0].clone(); MAX_RECORDS + 1]),
        Box::new(|o| o.tree = vec![o.tree[0].clone(); MAX_NODES + 1]),
        Box::new(move |o| o.dispatched[0].name = big()),
        Box::new(move |o| o.port_calls[0].port = big()),
        Box::new(move |o| o.port_calls[0].operation = big()),
        Box::new(move |o| o.tree[0].name = Some(big())),
        Box::new(move |o| o.tree[0].states = vec![State::Busy; State::ALL.len() + 1]),
        Box::new(move |o| o.tree[0].value = Some(JsonValue::String(big()))),
        Box::new(move |o| o.props = Some(JsonValue::Object(vec![(big(), JsonValue::Null)]))),
        Box::new(move |o| o.props = Some(deep())),
        Box::new(move |o| o.dispatched[0].payload = wide()),
        Box::new(move |o| o.port_calls[0].args = wide()),
    ];
    for (index, edit) in cases.iter().enumerate() {
        assert_eq!(
            input_status(|d| edit(&mut d.observation)),
            fail(FailureKind::ObservationTooLarge, None),
            "case {index}"
        );
    }
}

#[test]
fn reports_are_bounded_and_escaped() {
    let clock = FakeClock::default();
    let mut vector = full();
    vector.name = "a\u{1b}[2J\nb".into(); // built by hand, past the parser
    let text = run(&vector, PROFILE, Drivers::default(), &clock, LIMITS).to_string();
    assert!(text.bytes().all(|b| (0x20..0x7f).contains(&b)), "{text}");
}

/// A vector about an app core: one event, then props.
const APP: &str = r#"{"schema":1,"vector":"app","profiles":["all"],
"fixture":{"app":"a","state":{}},
"steps":[{"event":{"name":"e"}}],
"expect":{"dispatched":[{"name":"e"}],"portCalls":[],"props":{"n":1}},
"realizable":true,"origin":"profile"}"#;

/// Run `vector` with a faithful driver in all three slots, after `edit`.
fn three(vector: &Vector, edit: impl FnOnce(&mut FakeDriver)) -> (Report, [u32; 3]) {
    let clock = FakeClock::default();
    let driver = |mode| FakeDriver::new(mode, faithful(vector, mode), &clock);
    let mut core = driver(DriveMode::Core);
    let mut input = driver(DriveMode::Input);
    let mut agent = driver(DriveMode::Agent);
    edit(&mut core);
    let report = run(
        vector,
        PROFILE,
        Drivers {
            core: Some(&mut core),
            input: Some(&mut input),
            agent: Some(&mut agent),
        },
        &clock,
        LIMITS,
    );
    (report, [core.starts, input.starts, agent.starts])
}

#[test]
fn a_ui_vector_about_an_app_needs_input_and_agent_and_not_the_core() {
    let mut vector = parse(APP.as_bytes()).unwrap();
    vector.steps = vec![Step::Back];
    vector.expect.dispatched.clear();
    let (report, starts) = three(&vector, |_| {});
    assert_eq!(report.status, Status::Pass);
    assert_eq!(report.core, None);
    assert_eq!(starts, [0, 1, 1]);
}

#[test]
fn a_core_vector_needs_the_core_only_and_says_it_is_core() {
    let vector = parse(APP.as_bytes()).unwrap();
    // Input and agent drivers are there, and are not asked.
    let (report, starts) = three(&vector, |_| {});
    assert_eq!(report.status, Status::Pass);
    assert_eq!(report.class, Class::Core);
    assert_eq!((report.input, report.agent), (None, None));
    assert_eq!(starts, [1, 0, 0]);
    assert!(
        report.to_string().starts_with("app [Core]: Pass"),
        "{report}"
    );
}

#[test]
fn a_hand_built_mixture_is_refused_by_name_and_no_driver_is_started() {
    // The parser refuses this file, so only code can build it.
    let event = parse(APP.as_bytes()).unwrap().steps[0].clone();
    let act = full()
        .steps
        .into_iter()
        .find(|s| matches!(s, Step::Act { .. }))
        .unwrap();
    for steps in [
        vec![event.clone(), Step::Back],
        vec![Step::Back, event.clone()],
        vec![event.clone(), act],
    ] {
        let mut vector = parse(APP.as_bytes()).unwrap();
        vector.steps = steps;
        let (report, starts) = three(&vector, |_| {});
        let mixed = Status::NotLive(NotLive::MixedClasses);
        assert_eq!(report.status, mixed);
        assert_eq!((report.input, report.agent), (Some(mixed), Some(mixed)));
        assert_eq!(report.standing(), Standing::NotLive);
        assert_eq!(starts, [0, 0, 0]);
        // A profile the vector does not name does not hide the mistake.
        vector.profiles = Profiles::Only(vec![Profile::Macos]);
        assert_eq!(three(&vector, |_| {}).0.status, mixed);
    }
}

#[test]
fn the_core_driver_answers_as_itself() {
    let vector = parse(APP.as_bytes()).unwrap();
    let (report, _) = three(&vector, |core| {
        core.observation.dispatched[0].actor = Actor::Person;
    });
    assert_eq!(report.core, Some(fail(FailureKind::WrongActor, Some(0))));
    assert_eq!(report.status, fail(FailureKind::WrongActor, Some(0)));

    // A UI vector has no core run.
    let (report, _) = three(&full(), |_| {});
    assert_eq!((report.class, report.core), (Class::Ui, None));
}

#[test]
fn reports_rank_on_status_and_classes_are_counted_apart() {
    let core = parse(APP.as_bytes()).unwrap();
    let (passed, _) = three(&core, |_| {});
    let (failed, _) = three(&core, |driver| driver.observation.props = None);
    let clock = FakeClock::default();
    let not_live = run(&full(), PROFILE, Drivers::default(), &clock, LIMITS);
    let off = run(&full(), Profile::Macos, Drivers::default(), &clock, LIMITS);
    // A core field saying `Pass` does not rank a report as passed.
    let mut odd = passed.clone();
    odd.status = Status::NotLive(NotLive::NoDriver);
    assert_eq!(odd.standing(), Standing::NotLive);

    let mut summary = Summary::default();
    for report in [&passed, &failed, &not_live, &off] {
        summary.add(report);
    }
    assert_eq!(
        [&passed, &failed, &not_live, &off].map(Report::standing),
        [
            Standing::Passed,
            Standing::Failed,
            Standing::NotLive,
            Standing::OffProfile
        ]
    );
    assert_eq!(
        summary.to_string(),
        "ui: 0 passed, 0 failed, 1 not live, 1 off profile; \
         core: 1 passed, 1 failed, 0 not live, 0 off profile"
    );
}

/// Arrays and objects nested far past any stack this thread has.
fn abyss() -> JsonValue {
    (0..200_000).fold(JsonValue::Null, |inner, level| {
        if level % 2 == 0 {
            JsonValue::Array(vec![inner])
        } else {
            JsonValue::Object(vec![(String::new(), inner)])
        }
    })
}

#[test]
fn a_very_deep_value_is_refused_and_dropped_on_a_small_stack() {
    let thread = std::thread::Builder::new().stack_size(128 * 1024);
    let body = || {
        type Edit = fn(&mut Observation);
        let places: [Edit; 4] = [
            |o| o.props = Some(abyss()),
            |o| o.dispatched[0].payload = abyss(),
            |o| o.port_calls[0].args = abyss(),
            |o| o.tree[0].value = Some(abyss()),
        ];
        for place in places {
            // On time, and too late: both paths have to drop it safely.
            for (fault, kind) in [
                (Fault::None, FailureKind::ObservationTooLarge),
                (Fault::SlowObserve(101), FailureKind::TimedOut),
            ] {
                let status = input_status(|driver| {
                    place(&mut driver.observation);
                    driver.fault = fault;
                    driver.surrender = true;
                });
                assert_eq!(status, fail(kind, None));
            }
        }
    };
    thread.spawn(body).unwrap().join().unwrap();
}

/// A driver that panics with a payload of its choosing.
struct Panicker(fn() -> Box<dyn std::any::Any + Send>);

impl Driver for Panicker {
    fn mode(&self) -> DriveMode {
        DriveMode::Input
    }
    fn start(&mut self, _: &Fixture, _: Profile, _: &VectorGrant) -> Result<Progress, DriveError> {
        std::panic::resume_unwind((self.0)())
    }
    fn perform(&mut self, _: &Step) -> Result<Progress, DriveError> {
        Ok(Progress::Done(StepOutcome::Done))
    }
    fn poll(&mut self) -> Result<Progress, DriveError> {
        Ok(Progress::Done(StepOutcome::Done))
    }
    fn observe(&mut self) -> Result<Observation, DriveError> {
        Ok(Observation::default())
    }
}

/// The input status of a run against `Panicker`, on a 128 KiB stack.
fn panic_status(payload: fn() -> Box<dyn std::any::Any + Send>) -> Option<Status> {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            let mut driver = Panicker(payload);
            let drivers = Drivers {
                core: None,
                input: Some(&mut driver),
                agent: None,
            };
            run(&full(), PROFILE, drivers, &FakeClock::default(), LIMITS).input
        })
        .unwrap()
        .join()
        .expect("nothing may unwind out of run")
}

/// Panics again when dropped.
struct Bomb;

impl Drop for Bomb {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            panic!("dropping the payload");
        }
    }
}

#[test]
fn a_panic_payload_that_panics_on_drop_does_not_escape() {
    assert_eq!(
        panic_status(|| Box::new(Bomb)),
        Some(fail(FailureKind::Panicked, None))
    );
}

#[test]
fn a_very_deep_panic_payload_does_not_overflow_the_stack() {
    let status = panic_status(|| {
        Box::new((0..2_000_000).fold(JsonValue::Null, |v, _| JsonValue::Array(vec![v])))
    });
    assert_eq!(status, Some(fail(FailureKind::Panicked, None)));
}

/// The documented limit of a clock that is not moving forwards: it cannot show
/// that an answer was late.
#[test]
fn a_still_clock_cannot_show_a_late_answer() {
    let vector = full();
    let clock = FakeClock::default();
    struct Still;
    impl Clock for Still {
        fn now_millis(&self) -> u64 {
            0
        }
    }
    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    )
    .with(Fault::Slow(1_000_000));
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: None,
    };
    let report = run(&vector, PROFILE, drivers, &Still, LIMITS);
    assert_eq!(report.input, Some(Status::Pass));
}

/// The clock is trusted: its panic is not caught.
#[test]
fn a_panicking_clock_unwinds() {
    struct Broken;
    impl Clock for Broken {
        fn now_millis(&self) -> u64 {
            std::panic::resume_unwind(Box::new("clock"))
        }
    }
    let vector = full();
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    );
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let drivers = Drivers {
            core: None,
            input: Some(&mut input),
            agent: None,
        };
        run(&vector, PROFILE, drivers, &Broken, LIMITS)
    }));
    assert!(outcome.is_err());
}

/// A transcript is compared exactly and in order, bounded, and input and agent
/// must agree on it even where the vector says nothing.
#[test]
fn transcripts_are_compared_bounded_and_must_agree() {
    let mut vector = parse(FULL.as_bytes()).expect("FULL parses");
    vector.expect.transcript = Some(vec!["Save, button".into(), "Title".into()]);
    let right = faithful(&vector, DriveMode::Input);
    assert_eq!(statuses(&vector, right.clone()), Status::Pass);
    for (lines, at) in [
        (vec!["Save, button"], 1),
        (vec!["Title", "Save, button"], 0),
        (vec!["Save, button", "Title", "x"], 2),
    ] {
        let mut wrong = right.clone();
        wrong.transcript = lines.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            statuses(&vector, wrong),
            Status::Fail(Failure {
                kind: FailureKind::Transcript,
                at: Some(at)
            })
        );
    }
    let mut huge = right.clone();
    huge.transcript = vec![String::new(); MAX_NODES + 1];
    let mut long = right.clone();
    long.transcript = vec!["x".repeat(MAX_OBSERVED_STRING + 1)];
    for over in [huge, long] {
        assert_eq!(
            statuses(&vector, over),
            Status::Fail(Failure {
                kind: FailureKind::ObservationTooLarge,
                at: None
            })
        );
    }
    vector.expect.transcript = None;
    let mut differs = faithful(&vector, DriveMode::Agent);
    differs.transcript.push("extra".into());
    let clock = FakeClock::default();
    let mut input = FakeDriver::new(
        DriveMode::Input,
        faithful(&vector, DriveMode::Input),
        &clock,
    );
    let mut agent = FakeDriver::new(DriveMode::Agent, differs, &clock);
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: Some(&mut agent),
    };
    let report = run(
        &vector,
        Profile::AndroidPhone,
        drivers,
        &clock,
        RunLimits::default(),
    );
    assert_eq!(
        report.status,
        Status::Fail(Failure {
            kind: FailureKind::ModesDisagree,
            at: None
        })
    );
}

/// The verdict when both user-facing drivers report `input` (the agent one as
/// itself).
fn statuses(vector: &Vector, seen: Observation) -> Status {
    let clock = FakeClock::default();
    let mut agent = seen.clone();
    for dispatch in &mut agent.dispatched {
        dispatch.actor = Actor::Agent;
    }
    let mut input = FakeDriver::new(DriveMode::Input, seen, &clock);
    let mut agent = FakeDriver::new(DriveMode::Agent, agent, &clock);
    let drivers = Drivers {
        core: None,
        input: Some(&mut input),
        agent: Some(&mut agent),
    };
    run(
        vector,
        Profile::AndroidPhone,
        drivers,
        &clock,
        RunLimits::default(),
    )
    .status
}
