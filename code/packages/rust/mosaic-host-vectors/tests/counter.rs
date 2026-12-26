//! # The shared vectors, against the real counter app (UI96 brick 1)
//!
//! The corpus says what the counter must do. This file supplies its **core
//! driver**: it hands each event straight to [`ConformanceApp`] inside the
//! real [`MosaicRuntime`].
//!
//! That is neither input nor an agent. There is no kit to press anything with
//! (UI96 brick 7) and no agent surface (brick 8), so both are reported
//! `NotLive` and no vector's overall verdict is a pass. Only the app core's
//! behaviour is shown to be right.

use mosaic_app_conformance::ConformanceApp;
use mosaic_app_runtime::{
    ColorScheme, Delivery, EnvironmentAxes, Event, MosaicRuntime, Platform, StartContext, Update,
};
use mosaic_host_vectors::corpus::COUNTER;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_host_vectors::{json, JsonNumber, JsonValue};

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

/// The vector's payload as the runtime's JSON value.
///
/// The runtime speaks `serde_json`, which this crate does not name: the target
/// type is inferred from where the result goes, and only standard conversions
/// are asked of it. Recursion is bounded by the parser's depth limit.
fn payload<V>(value: &JsonValue) -> Result<V, DriveError>
where
    V: Default + From<bool> + From<i64> + From<u64> + From<f64> + From<String>,
    V: FromIterator<V> + FromIterator<(String, V)>,
{
    Ok(match value {
        JsonValue::Null => V::default(),
        JsonValue::Bool(flag) => V::from(*flag),
        JsonValue::String(text) => V::from(text.clone()),
        JsonValue::Number(JsonNumber::Integer(n)) => V::from(*n),
        JsonValue::Number(JsonNumber::UInteger(n)) => V::from(*n),
        JsonValue::Number(JsonNumber::Float(n)) => V::from(*n),
        JsonValue::Array(items) => items.iter().map(payload::<V>).collect::<Result<V, _>>()?,
        JsonValue::Object(members) => members
            .iter()
            .map(|(key, member)| Ok((key.clone(), payload::<V>(member)?)))
            .collect::<Result<V, DriveError>>()?,
    })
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
        DriveMode::Core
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
        // Only events are modelled: no clock or lifecycle here yet.
        let Step::Event {
            name,
            payload: body,
        } = step
        else {
            return Err(DriveError::Unsupported);
        };
        self.events += 1;
        let runtime = self.runtime.as_mut().ok_or(DriveError::Failed)?;
        let sequence = runtime.next_sequence().ok_or(DriveError::Failed)?;
        let mut event = Event::new(sequence, name.clone(), payload(body)?);
        event.protocol_version = PROTOCOL;
        self.seen.dispatched.push(Dispatch {
            name: name.clone(),
            payload: body.clone(),
            actor: Actor::Core,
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

fn run_core(vector: &Vector, driver: &mut CounterDriver) -> Report {
    let drivers = Drivers {
        core: Some(driver),
        input: None,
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
fn the_counter_vectors_pass_at_the_core_and_are_not_live_for_input_and_agents() {
    let mut driver = CounterDriver::default();
    for (name, source) in COUNTER {
        let vector = parse(source.as_bytes()).unwrap();
        let report = run_core(&vector, &mut driver);
        assert_eq!(report.core, Some(Status::Pass), "{name}: {report}");
        // A vector with events cannot be pressed; one without steps could,
        // once something exists to press it with.
        let why = if vector.steps.is_empty() {
            NotLive::NoDriver
        } else {
            NotLive::StepNotInMode
        };
        assert_eq!(report.input, Some(Status::NotLive(why)), "{name}");
        assert_eq!(report.agent, Some(Status::NotLive(why)), "{name}");
        assert_eq!(report.status, Status::NotLive(why), "{name}");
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
        run_core(&vector, &mut driver).status,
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
        run_core(&refused, &mut driver).core,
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
        run_core(&other, &mut driver).core,
        Some(Status::NotLive(NotLive::Unsupported))
    );
}
