//! # The shared vectors, against the real counter app (UI96 brick 1)
//!
//! The corpus in `mosaic-host-vectors` says what the counter must do. This
//! file supplies the **input driver** for it: it runs the steps against
//! [`ConformanceApp`] inside the real [`MosaicRuntime`], as a person's events.
//!
//! There is no agent surface yet (UI96 brick 8), so no agent driver is
//! supplied and every vector's overall verdict is `NotLive`. That is the
//! honest answer: the input half passed, the agent half did not run.

use mosaic_app_conformance::ConformanceApp;
use mosaic_app_runtime::{
    ColorScheme, Delivery, EnvironmentAxes, Event, MosaicRuntime, Platform, StartContext, Update,
};
use mosaic_host_vectors::corpus::COUNTER;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_host_vectors::{json, JsonValue};

const APP: &str = "mosaic-app-conformance/counter";

/// The only protocol these vectors use: effects need it.
const PROTOCOL: u32 = 2;

#[derive(Default)]
struct CounterDriver {
    runtime: Option<MosaicRuntime<ConformanceApp>>,
    seen: Observation,
    /// A seeded fault for the negative control: drop every other event.
    lossy: bool,
    events: u32,
}

/// Props, which the runtime speaks in `serde_json`, as the runner's JSON.
fn convert(update: &Update) -> Result<JsonValue, DriveError> {
    json::parse(&update.props.to_string()).map_err(|_| DriveError::Failed)
}

impl CounterDriver {
    fn record(&mut self, update: &Update) -> Result<(), DriveError> {
        for effect in &update.effects {
            let delivery = match effect.delivery {
                Delivery::Await => "await",
                Delivery::Notify => "notify",
            };
            self.seen.port_calls.push(PortCall {
                port: "effect".into(),
                operation: effect.kind.clone(),
                args: JsonValue::Object(vec![(
                    "delivery".into(),
                    JsonValue::String(delivery.into()),
                )]),
            });
        }
        self.seen.props = Some(convert(update)?);
        Ok(())
    }
}

impl Driver for CounterDriver {
    fn mode(&self) -> DriveMode {
        DriveMode::Input
    }

    fn start(&mut self, fixture: &Fixture, _: Profile) -> Result<Progress, DriveError> {
        self.runtime = None;
        self.seen = Observation::default();
        self.events = 0;
        let Fixture::App { app, state } = fixture else {
            return Err(DriveError::Unsupported);
        };
        if app != APP {
            return Err(DriveError::Unsupported);
        }
        // The start state is checked as strictly as the vector itself: a
        // misspelt key must not be silently ignored.
        let expected = json::parse(r#"{"platform":"linux","protocolVersion":2}"#)
            .map_err(|_| DriveError::Failed)?;
        if *state != expected {
            return Err(DriveError::Unsupported);
        }
        let mut runtime = MosaicRuntime::new(ConformanceApp::default());
        let started = runtime
            .start(StartContext {
                protocol_version: PROTOCOL,
                locale: "en-US".into(),
                color_scheme: ColorScheme::System,
                text_scale: 1.0,
                platform: Platform::Linux,
                restored_snapshot: None,
                utc_offset_minutes: None,
                environment: EnvironmentAxes::default(),
            })
            .map_err(|_| DriveError::Failed)?;
        self.record(&started)?;
        self.runtime = Some(runtime);
        Ok(Progress::Done)
    }

    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        // The counter UI is three texts: nothing to act on, no back, no
        // lifecycle or clock here. Only semantic events apply.
        let Step::Event { name, payload } = step else {
            return Err(DriveError::Unsupported);
        };
        self.events += 1;
        let payload_text = json::serialize(payload).map_err(|_| DriveError::Failed)?;
        let runtime = self.runtime.as_mut().ok_or(DriveError::Failed)?;
        let sequence = runtime.next_sequence().ok_or(DriveError::Failed)?;
        let mut event = Event::new(
            sequence,
            name.clone(),
            serde_json::from_str(&payload_text).map_err(|_| DriveError::Failed)?,
        );
        event.protocol_version = PROTOCOL;
        self.seen.dispatched.push(Dispatch {
            name: name.clone(),
            payload: payload.clone(),
            actor: Actor::Person,
        });
        if self.lossy && self.events.is_multiple_of(2) {
            return Ok(Progress::Done);
        }
        let update = runtime.dispatch(event).map_err(|_| DriveError::Refused)?;
        self.record(&update)?;
        Ok(Progress::Done)
    }

    fn poll(&mut self) -> Result<Progress, DriveError> {
        Ok(Progress::Done)
    }

    fn observe(&mut self) -> Result<Observation, DriveError> {
        Ok(self.seen.clone())
    }
}

/// Nothing here takes long; the runner still needs a clock handed to it.
struct Stopped;

impl Clock for Stopped {
    fn now_millis(&self) -> u64 {
        0
    }
}

fn run_input(vector: &Vector, driver: &mut CounterDriver) -> Report {
    let drivers = Drivers {
        input: Some(driver),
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

#[test]
fn the_counter_vectors_pass_by_input_and_are_not_live_for_agents() {
    let mut driver = CounterDriver::default();
    for (name, source) in COUNTER {
        let vector = parse(source.as_bytes()).unwrap();
        let report = run_input(&vector, &mut driver);
        assert_eq!(report.input, Some(Status::Pass), "{name}: {report}");
        assert_eq!(report.agent, Some(Status::NotLive(NotLive::NoDriver)));
        assert_eq!(report.status, Status::NotLive(NotLive::NoDriver));
    }
}

/// Negative control: the same vectors fail against a host that loses events.
#[test]
fn a_lossy_host_fails_the_increment_vector() {
    let mut driver = CounterDriver {
        lossy: true,
        ..CounterDriver::default()
    };
    let vector = parse(COUNTER[1].1.as_bytes()).unwrap();
    assert_eq!(
        run_input(&vector, &mut driver).status,
        Status::Fail(Failure {
            kind: FailureKind::Props,
            at: None
        })
    );
}

/// An event the app refuses, and a fixture this driver does not know, are a
/// failure and `NotLive` respectively. Neither is a pass.
#[test]
fn refused_and_unsupported_vectors_do_not_pass() {
    let mut driver = CounterDriver::default();
    let mut refused = parse(COUNTER[1].1.as_bytes()).unwrap();
    refused.steps = vec![Step::Event {
        name: "increment".into(),
        payload: JsonValue::Object(Vec::new()),
    }];
    assert_eq!(
        run_input(&refused, &mut driver).input,
        Some(Status::Fail(Failure {
            kind: FailureKind::Refused,
            at: Some(0)
        }))
    );
    let mut other = parse(COUNTER[0].1.as_bytes()).unwrap();
    other.fixture = Fixture::App {
        app: "someone-else".into(),
        state: JsonValue::Object(Vec::new()),
    };
    assert_eq!(
        run_input(&other, &mut driver).input,
        Some(Status::NotLive(NotLive::Unsupported))
    );
}
