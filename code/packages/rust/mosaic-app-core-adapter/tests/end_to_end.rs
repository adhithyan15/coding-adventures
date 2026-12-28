//! A Serde-free counter, run by today's runtime and over today's JSON wire.

#[path = "../../mosaic-app-core/tests/support/counter.rs"]
mod counter;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_guarded, Budgets, FuzzOptions, FuzzOutcome,
};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use counter::Counter;
use mosaic_app_core::{dispatch_bytes, encode_slots, AppCore, Caps, Limits, SeamError, Slots};
use mosaic_app_core_adapter::CoreAdapter;
use mosaic_app_runtime::{
    Event, MosaicApp, MosaicRuntime, Platform, RuntimeError, Snapshot, StartContext,
    ENVIRONMENT_CHANGED,
};
use mosaic_app_wasm::Bridge;
use serde_json::{json, Value};

fn started<C: AppCore>(core: C) -> MosaicRuntime<CoreAdapter<C>>
where
    CoreAdapter<C>: MosaicApp<Error = SeamError>,
{
    let mut runtime = MosaicRuntime::new(CoreAdapter::new(core));
    runtime
        .start(StartContext::new("en-US", Platform::Web))
        .expect("the core starts");
    runtime
}

#[test]
fn the_counter_runs_end_to_end_through_the_runtime() {
    let mut runtime = MosaicRuntime::new(CoreAdapter::new(Counter::default()));
    let first = runtime
        .start(StartContext::new("en-US", Platform::Web))
        .unwrap();
    assert_eq!((first.revision, &first.props), (1, &json!({"count": 0})));

    let added = runtime
        .dispatch(Event::new(1, "onAdd", json!({"value": "5"})))
        .unwrap();
    assert_eq!((added.revision, added.props), (2, json!({"count": 5})));

    // A refusal consumes no sequence number and changes nothing.
    assert_eq!(
        runtime.dispatch(Event::new(2, "onNothing", json!({}))),
        Err(RuntimeError::Application(SeamError::UnknownEvent))
    );
    assert_eq!(runtime.next_sequence(), Some(2));
    assert_eq!(runtime.app().core().count, 5);

    let reset = runtime
        .dispatch(Event::new(2, "onReset", json!({})))
        .unwrap();
    assert_eq!(reset.props, json!({"count": 0}));

    let environment = runtime.environment().into_event(3);
    assert_eq!(environment.name, ENVIRONMENT_CHANGED);
    assert_eq!(runtime.dispatch(environment).unwrap().revision, 3);

    assert_eq!(runtime.snapshot(), Ok(None));
    let stale = Snapshot {
        schema: "x".into(),
        version: 1,
        bytes: vec![1],
    };
    assert_eq!(
        runtime.restore(stale),
        Err(RuntimeError::Application(SeamError::Unsupported))
    );
}

#[test]
fn a_stale_snapshot_does_not_stop_the_app_starting() {
    let mut context = StartContext::new("en", Platform::Web);
    context.restored_snapshot = Some(Snapshot {
        schema: "old".into(),
        version: 9,
        bytes: vec![0; 8],
    });
    let mut runtime = MosaicRuntime::new(CoreAdapter::new(Counter::default()));
    assert!(runtime.start(context).is_ok());
}

#[test]
fn the_counter_runs_over_the_webassembly_json_wire() {
    let mut bridge: Bridge<CoreAdapter<Counter>> = Bridge::default();
    let factory = || CoreAdapter::new(Counter::default());
    let mut call = |request: Value| bridge.request(request.to_string().as_bytes(), factory);

    let created = call(json!({"op": "create", "context": {
        "protocolVersion": 1, "locale": "en", "colorScheme": "system",
        "textScale": 1.0, "platform": "web", "restoredSnapshot": null,
    }}));
    assert_eq!(created["value"]["update"]["props"], json!({"count": 0}));

    let event = |sequence, name: &str, payload| {
        json!({"op": "dispatch", "handle": 1, "event": {
            "protocolVersion": 1, "sequence": sequence, "name": name, "payload": payload,
        }})
    };
    let added = call(event(1, "onAdd", json!({"value": "-3"})));
    assert_eq!(added["value"]["props"], json!({"count": -3}));
    let refused = call(event(2, "onAdd", json!({"value": "secret"})));
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(
        refused["error"],
        json!("Mosaic application error: amount is not a whole number")
    );
}

#[test]
fn payload_caps_are_typed_refusals() {
    let mut runtime = started(Counter { count: 3 });
    let mut deep = json!(1);
    for _ in 0..Limits::EVENT.max_depth {
        deep = json!([deep]);
    }
    for (payload, expected) in [
        (deep, SeamError::TooDeep),
        (
            json!(vec![0; Limits::EVENT.max_values]),
            SeamError::TooManyValues,
        ),
        (
            json!({"value": "1".repeat(Limits::EVENT.max_text_bytes + 1)}),
            SeamError::TooMuchText,
        ),
        (json!(5), SeamError::NotAnObject),
        (json!({"value": 5}), SeamError::WrongType),
    ] {
        assert_eq!(
            runtime.dispatch(Event::new(1, "onAdd", payload)),
            Err(RuntimeError::Application(expected))
        );
    }
    assert_eq!(
        runtime.dispatch(Event::new(1, "no such name", json!({}))),
        Err(RuntimeError::Application(SeamError::BadName))
    );
    assert_eq!(runtime.app().core().count, 3);
}

/// Answers every event with `count` copies of `number`, and counts its steps.
#[derive(Clone)]
struct Numbers {
    number: f64,
    count: usize,
    steps: usize,
}

impl AppCore for Numbers {
    fn start(&mut self) -> Result<Slots, SeamError> {
        self.steps += 1;
        let mut slots = Slots::new();
        slots.set("n", vec![self.number; self.count])?;
        Ok(slots)
    }

    fn dispatch(&mut self, _: &mosaic_app_core::Event) -> Result<Slots, SeamError> {
        self.start()
    }
}

#[test]
fn slots_over_the_byte_cap_are_refused_as_on_the_byte_path() {
    // Within the depth, value and text caps, and far over the byte cap.
    let mut core = Numbers {
        number: f64::MAX,
        count: 16_000,
        steps: 0,
    };
    let event = br#"{"name":"go","payload":null}"#;
    assert_eq!(
        dispatch_bytes(&mut core, event, &Caps::default()),
        Err(SeamError::TooLarge)
    );
    let mut adapter = CoreAdapter::new(core);
    assert_eq!(
        adapter.dispatch(Event::new(1, "go", Value::Null)),
        Err(SeamError::TooLarge)
    );
    assert_eq!(
        adapter.start(StartContext::new("en", Platform::Web)),
        Err(SeamError::TooLarge)
    );
    assert_eq!(adapter.core().steps, 0, "a refused step is rolled back");
}

#[test]
fn the_props_as_serde_writes_them_are_capped_too() {
    // Serde spells this float in exponent form, longer than the digits.
    let number = 1.234_567_890_123_456_8e16;
    let core = Numbers {
        number,
        count: 8,
        steps: 0,
    };
    let encoded = encode_slots(&core.clone().start().unwrap(), &Limits::SLOTS)
        .unwrap()
        .len();
    let sent = serde_json::to_vec(&json!({"n": vec![number; 8]}))
        .unwrap()
        .len();
    assert!(sent > encoded, "{sent} {encoded}");
    let capped = |max_bytes| {
        let caps = Caps {
            slots: Limits {
                max_bytes,
                ..Limits::SLOTS
            },
            ..Caps::default()
        };
        CoreAdapter::with_caps(core.clone(), caps).dispatch(Event::new(1, "go", Value::Null))
    };
    assert_eq!(capped(sent - 1), Err(SeamError::TooLarge));
    assert!(capped(sent).is_ok());
}

#[test]
fn events_over_the_byte_cap_are_refused_at_the_exact_size() {
    // Control characters: within the text cap, six bytes each on the wire.
    let payload = json!({"value": "\u{0}".repeat(4_000)});
    let mut adapter = CoreAdapter::new(Echo);
    assert_eq!(
        adapter.dispatch(Event::new(1, "onEcho", payload)),
        Err(SeamError::TooLarge)
    );

    let payload = json!("abc");
    let size = serde_json::to_vec(&json!({"name": "onEcho", "payload": payload}))
        .unwrap()
        .len();
    let capped = |max_bytes| {
        let caps = Caps {
            event: Limits {
                max_bytes,
                ..Limits::EVENT
            },
            ..Caps::default()
        };
        CoreAdapter::with_caps(Echo, caps).dispatch(Event::new(1, "onEcho", payload.clone()))
    };
    assert!(capped(size).is_ok());
    assert_eq!(capped(size - 1), Err(SeamError::TooLarge));
    assert_eq!(capped(0), Err(SeamError::TooLarge));
}

/// The two documented differences between the paths: what the bridge's parser
/// has already done to a request cannot be judged behind it.
#[test]
fn the_adapter_sees_what_the_bridge_parsed_not_what_was_sent() {
    let mut bridge: Bridge<CoreAdapter<Echo>> = Bridge::default();
    let mut call = |request: String| bridge.request(request.as_bytes(), || CoreAdapter::new(Echo));
    call(
        r#"{"op":"create","context":{"protocolVersion":1,"locale":"en","colorScheme":"system",
           "textScale":1.0,"platform":"web","restoredSnapshot":null}}"#
            .to_owned(),
    );
    let digits = "1".repeat(30);
    let padding = " ".repeat(1024 * 1024);
    let answer = call(format!(
        r#"{{"op":"dispatch","handle":1,"event":{{"protocolVersion":1,"sequence":1,
           "name":"onEcho",{padding}"payload":{digits}}}}}"#
    ));
    // A float, and only approximately the digits sent.
    assert!(answer["value"]["props"]["echo"].is_f64(), "{answer}");
    let bytes = format!(r#"{{"name":"onEcho","payload":{digits}}}"#);
    assert_eq!(
        dispatch_bytes(&mut Echo, bytes.as_bytes(), &Caps::default()),
        Err(SeamError::Malformed)
    );
}

#[test]
fn slots_over_the_cap_are_refused_and_the_core_is_unchanged() {
    let caps = Caps {
        slots: Limits {
            max_text_bytes: 6,
            ..Limits::SLOTS
        },
        ..Caps::default()
    };
    let mut adapter = CoreAdapter::with_caps(Echo, caps);
    let big = Event::new(1, "onEcho", json!("far too long"));
    assert_eq!(adapter.dispatch(big), Err(SeamError::TooMuchText));
}

/// Sends its payload back, to check what conversion does to a value.
#[derive(Clone)]
struct Echo;

impl AppCore for Echo {
    fn start(&mut self) -> Result<Slots, SeamError> {
        Ok(Slots::new())
    }

    fn dispatch(&mut self, event: &mosaic_app_core::Event) -> Result<Slots, SeamError> {
        let mut slots = Slots::new();
        slots.set("echo", event.payload().clone())?;
        Ok(slots)
    }
}

fn payload(rng: &mut SplitMix64, depth: usize) -> Value {
    match rng.bounded(if depth == 0 { 6 } else { 8 }) {
        0 => Value::Null,
        1 => json!(rng.bounded(2) == 1),
        2 => json!(rng.next_u64() as i64),
        3 => json!(rng.next_u64()),
        4 => json!(f64::from_bits(rng.next_u64())), // non-finite becomes null
        5 => json!(["", "a", "\"\\\n\u{0}é𝄞"][rng.bounded(3) as usize]),
        6 => Value::Array(
            (0..rng.bounded(4))
                .map(|_| payload(rng, depth - 1))
                .collect(),
        ),
        _ => Value::Object(
            (0..rng.bounded(4))
                .map(|index| (index.to_string(), payload(rng, depth - 1)))
                .collect(),
        ),
    }
}

#[test]
fn a_payload_survives_both_conversions_unchanged() {
    let options = PbtOptions {
        num_tests: 1_000,
        max_retries: 1,
        max_shrink_steps: 0,
        is_ci: true,
    };
    let verdict = check_property(
        0x5ea1_0003,
        &options,
        |rng| Ok(payload(rng, 3)),
        |sent| {
            let mut adapter = CoreAdapter::new(Echo);
            adapter
                .dispatch(Event::new(1, "onEcho", sent.clone()))
                .is_ok_and(|update| update.props["echo"] == *sent)
        },
        |sent, _| (sent, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn hostile_payloads_never_panic_the_adapter() {
    let seeds: Vec<Vec<u8>> = [
        r#"{"value":"41"}"#,
        "[[[[[[[[[[]]]]]]]]]]",
        r#"{"value":1e308,"b":[18446744073709551615,-9223372036854775808]}"#,
    ]
    .iter()
    .map(|seed| seed.as_bytes().to_vec())
    .collect();
    let found = fuzz_target_guarded(
        &seeds,
        &FuzzOptions {
            max_iterations: 50_000,
            seed: 3,
            max_input_len: 1024,
            ..FuzzOptions::default()
        },
        &Budgets::default(),
        |input, coverage, _steps| {
            let Ok(value) = serde_json::from_slice::<Value>(input) else {
                return FuzzOutcome::Pass;
            };
            coverage.record_edge(1);
            let mut adapter = CoreAdapter::new(Counter { count: 1 });
            let result = adapter.dispatch(Event::new(1, "onAdd", value));
            if result.is_ok() {
                coverage.record_edge(2);
            } else {
                assert_eq!(adapter.core().count, 1);
            }
            FuzzOutcome::Pass
        },
    )
    .expect("no allocation budget, so nothing to refuse");
    assert!(
        found.is_clean(),
        "{:?}",
        found.failure_lines("mosaic-app-core-adapter")
    );
}
