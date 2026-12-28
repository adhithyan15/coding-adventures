//! Every way a hostile or confused host can be refused, each with its typed
//! error, and none of them quoting what was sent.

#[path = "support/counter.rs"]
mod counter;

use counter::Counter;
use mosaic_app_core::{
    check_value, decode_event, decode_slots, decode_value, dispatch, dispatch_bytes, encode_event,
    encode_slots, encode_value, start, start_bytes, AppCore, Caps, Event, JsonNumber, JsonValue,
    Limits, SeamError, Slots, DEPTH_CEILING,
};

const ADD: &[u8] = br#"{"name":"onAdd","payload":{"value":"41"}}"#;

fn refusal(bytes: &[u8]) -> SeamError {
    let mut core = Counter { count: 7 };
    let error =
        dispatch_bytes(&mut core, bytes, &Caps::default()).expect_err("the input must be refused");
    assert_eq!(core.count, 7, "a refused step must not change the core");
    error
}

#[test]
fn the_counter_runs_through_the_seam_in_bytes() {
    let mut core = Counter::default();
    let caps = Caps::default();
    assert_eq!(
        start(&mut core, &caps).unwrap().get("count"),
        Some(&0.into())
    );
    assert_eq!(start_bytes(&mut core, &caps).unwrap(), br#"{"count":0}"#);
    assert_eq!(
        dispatch_bytes(&mut core, ADD, &caps).unwrap(),
        br#"{"count":41}"#
    );
    assert_eq!(
        dispatch_bytes(&mut core, ADD, &caps).unwrap(),
        br#"{"count":82}"#
    );
    for reset in [
        br#"{"name":"onReset","payload":{}}"#.as_slice(),
        br#" {"payload":null,"name":"onReset"} "#.as_slice(),
    ] {
        assert_eq!(
            dispatch_bytes(&mut core, reset, &caps).unwrap(),
            br#"{"count":0}"#
        );
    }
}

#[test]
fn every_proper_prefix_of_an_event_is_truncated() {
    for end in 0..ADD.len() {
        assert_eq!(refusal(&ADD[..end]), SeamError::Truncated, "prefix {end}");
    }
}

#[test]
fn the_byte_cap_is_exact_and_judged_before_parsing() {
    let limits = Limits::EVENT;
    let mut at_cap = ADD.to_vec();
    at_cap.resize(limits.max_bytes, b' ');
    assert!(decode_event(&at_cap, &limits).is_ok());
    at_cap.push(b' ');
    assert_eq!(refusal(&at_cap), SeamError::TooLarge);
    // Not JSON at all, and still "too large": nothing was parsed.
    assert_eq!(
        refusal(&vec![0xff; limits.max_bytes + 1]),
        SeamError::TooLarge
    );
}

#[test]
fn nesting_past_the_cap_is_too_deep() {
    let nested = |depth: usize| [b"[".repeat(depth), b"]".repeat(depth)].concat();
    let limits = Limits::EVENT;
    assert!(decode_value(&nested(limits.max_depth), &limits).is_ok());
    assert_eq!(
        decode_value(&nested(limits.max_depth + 1), &limits),
        Err(SeamError::TooDeep)
    );
    // The envelope is one level, so a payload has one level fewer.
    let event = |depth| {
        [
            br#"{"name":"onReset","payload":"#.to_vec(),
            nested(depth),
            b"}".to_vec(),
        ]
        .concat()
    };
    assert!(decode_event(&event(limits.max_depth - 1), &limits).is_ok());
    assert_eq!(
        decode_event(&event(limits.max_depth), &limits),
        Err(SeamError::TooDeep)
    );
    // A caller cannot ask for more depth than the stack can take.
    let generous = Limits {
        max_depth: usize::MAX,
        max_bytes: usize::MAX,
        max_values: usize::MAX,
        max_text_bytes: usize::MAX,
    };
    assert_eq!(
        decode_value(&nested(DEPTH_CEILING + 1), &generous),
        Err(SeamError::TooDeep)
    );
    assert_eq!(
        decode_value(&b"[".repeat(1_000_000), &generous),
        Err(SeamError::TooDeep)
    );
}

#[test]
fn value_and_text_caps_are_exact() {
    let limits = Limits {
        max_values: 3,
        max_text_bytes: 4,
        ..Limits::EVENT
    };
    assert!(decode_value(b"[1,2]", &limits).is_ok());
    assert_eq!(
        decode_value(b"[1,2,3]", &limits),
        Err(SeamError::TooManyValues)
    );
    assert!(decode_value(br#"{"ab":"cd"}"#, &limits).is_ok());
    assert_eq!(
        decode_value(br#"{"ab":"cde"}"#, &limits),
        Err(SeamError::TooMuchText)
    );
    assert_eq!(
        decode_value(br#"{"abcde":1}"#, &limits),
        Err(SeamError::TooMuchText)
    );
}

#[test]
fn shapes_names_types_and_duplicates_are_refused() {
    use SeamError::*;
    let cases: &[(&str, SeamError)] = &[
        ("", Truncated),
        ("nope", Malformed),
        ("{} {}", Malformed),
        (r#"{"name":"onAdd","payload":1e999}"#, Malformed),
        ("[]", NotAnObject),
        ("{}", MissingMember),
        (r#"{"name":"onReset"}"#, MissingMember),
        (r#"{"payload":{}}"#, MissingMember),
        (r#"{"name":"onReset","payload":{},"x":1}"#, UnknownMember),
        (r#"{"name":1,"payload":{}}"#, WrongType),
        (r#"{"name":"","payload":{}}"#, BadName),
        (r#"{"name":"__proto__","payload":{}}"#, BadName),
        (r#"{"name":"on Reset","payload":{}}"#, BadName),
        (r#"{"name":"onNothing","payload":{}}"#, UnknownEvent),
        (
            r#"{"name":"onReset","name":"onReset","payload":{}}"#,
            DuplicateKey,
        ),
        (
            r#"{"name":"onAdd","payload":{"value":"1","value":"2"}}"#,
            DuplicateKey,
        ),
        (r#"{"name":"onAdd","payload":"1"}"#, NotAnObject),
        (r#"{"name":"onAdd","payload":{}}"#, MissingMember),
        (
            r#"{"name":"onAdd","payload":{"value":"1","extra":2}}"#,
            UnknownMember,
        ),
        (r#"{"name":"onAdd","payload":{"value":1}}"#, WrongType),
        (
            r#"{"name":"onAdd","payload":{"value":"123456789"}}"#,
            TooMuchText,
        ),
        (
            r#"{"name":"onAdd","payload":{"value":"seven"}}"#,
            Rejected("amount is not a whole number"),
        ),
        (r#"{"name":"onReset","payload":[]}"#, WrongType),
        (r#"{"name":"onReset","payload":{"a":1}}"#, UnknownMember),
    ];
    for (input, expected) in cases {
        assert_eq!(refusal(input.as_bytes()), *expected, "{input}");
    }
    assert_eq!(refusal(b"\"\xff\""), NotUtf8);
}

#[test]
fn a_hand_built_event_with_a_repeated_field_is_refused() {
    let twice = JsonValue::Object(vec![("value".into(), "1".into()); 2]);
    let event = Event::new("onAdd", twice).unwrap();
    assert_eq!(event.text_field("value", 8), Err(SeamError::DuplicateKey));
    assert_eq!(
        dispatch(&mut Counter::default(), &event, &Caps::default()),
        Err(SeamError::DuplicateKey)
    );
}

#[test]
fn errors_never_quote_the_input() {
    let secret = "hunter2";
    for input in [
        format!(r#"{{"name":"{secret}","payload":{{}}}}"#),
        format!(r#"{{"name":"onAdd","payload":{{"value":"{secret}"}}}}"#),
        format!(r#"{{"name":"onReset","payload":{{}},"{secret}":1}}"#),
        format!(r#"{{"{secret}":1,"{secret}":1}}"#),
        secret.to_owned(),
    ] {
        let error = refusal(input.as_bytes());
        assert!(!format!("{error} {error:?}").contains(secret), "{error:?}");
    }
}

#[test]
fn numbers_without_a_canonical_form_cannot_be_sent() {
    for number in [
        JsonNumber::Float(f64::NAN),
        JsonNumber::Float(f64::INFINITY),
        JsonNumber::UInteger(1),
    ] {
        let value = JsonValue::Number(number);
        assert_eq!(
            check_value(&value, &Limits::SLOTS),
            Err(SeamError::BadNumber)
        );
        assert_eq!(
            encode_value(&value, &Limits::SLOTS),
            Err(SeamError::BadNumber)
        );
    }
    assert_eq!(Slots::new().set("not a name", 1), Err(SeamError::BadName));
    assert_eq!(
        decode_slots(br#"{"a b":1}"#, &Limits::SLOTS),
        Err(SeamError::BadName)
    );
    assert_eq!(
        decode_slots(b"1", &Limits::SLOTS),
        Err(SeamError::NotAnObject)
    );
}

/// A value nested far past any cap, built in memory. Anything that recursed
/// through it before judging its depth (a clone, say) would overflow the
/// test thread's stack and abort the run.
fn very_deep() -> JsonValue {
    (0..1_000_000).fold(JsonValue::Null, |inner, _| JsonValue::Array(vec![inner]))
}

#[test]
fn a_very_deep_value_built_in_memory_is_too_deep_not_a_crash() {
    let event = Event::new("onReset", very_deep()).unwrap();
    assert_eq!(event.check(&Limits::EVENT), Err(SeamError::TooDeep));
    assert_eq!(
        encode_event(&event, &Limits::EVENT),
        Err(SeamError::TooDeep)
    );
    assert_eq!(
        dispatch(&mut Counter::default(), &event, &Caps::default()),
        Err(SeamError::TooDeep)
    );
    let mut slots = Slots::new();
    slots.set("deep", very_deep()).unwrap();
    assert_eq!(slots.check(&Limits::SLOTS), Err(SeamError::TooDeep));
    assert_eq!(
        encode_slots(&slots, &Limits::SLOTS),
        Err(SeamError::TooDeep)
    );
    // `JsonValue` drops recursively, so these two are leaked on purpose.
    std::mem::forget(event);
    std::mem::forget(slots);
}

#[test]
fn encoding_an_object_by_reference_matches_encoding_it_as_a_value() {
    let mut slots = Slots::new();
    slots.set("b", vec!["\"\n", "é"]).unwrap();
    slots.set("a", 1.5).unwrap();
    let as_value = JsonValue::Object(vec![
        ("a".into(), 1.5.into()),
        ("b".into(), vec!["\"\n", "é"].into()),
    ]);
    for max_bytes in 0..64 {
        for max_depth in 0..4 {
            let limits = Limits {
                max_bytes,
                max_depth,
                ..Limits::SLOTS
            };
            assert_eq!(
                encode_slots(&slots, &limits),
                encode_value(&as_value, &limits),
                "{limits:?}"
            );
        }
    }
    assert_eq!(encode_slots(&Slots::new(), &Limits::SLOTS).unwrap(), b"{}");
}

/// A core that mutates first and fails afterwards, or answers with more than
/// a host can take. The seam must undo both.
#[derive(Clone, Default)]
struct Careless {
    steps: usize,
}

impl AppCore for Careless {
    fn start(&mut self) -> Result<Slots, SeamError> {
        self.steps += 1;
        let mut slots = Slots::new();
        slots.set("big", "x".repeat(64))?;
        Ok(slots)
    }

    fn dispatch(&mut self, event: &Event) -> Result<Slots, SeamError> {
        let slots = self.start()?;
        match event.name() {
            "fail" => Err(SeamError::Rejected("no")),
            _ => Ok(slots),
        }
    }
}

#[test]
fn a_refused_step_leaves_the_core_unchanged() {
    let mut core = Careless::default();
    let small_text = Caps {
        slots: Limits {
            max_text_bytes: 8,
            ..Limits::SLOTS
        },
        ..Caps::default()
    };
    let grow = Event::new("grow", JsonValue::Null).unwrap();
    let fail = Event::new("fail", JsonValue::Null).unwrap();
    assert_eq!(start(&mut core, &small_text), Err(SeamError::TooMuchText));
    assert_eq!(
        dispatch(&mut core, &grow, &small_text),
        Err(SeamError::TooMuchText)
    );
    assert_eq!(
        dispatch(&mut core, &fail, &Caps::default()),
        Err(SeamError::Rejected("no"))
    );
    let small_wire = Caps {
        slots: Limits {
            max_bytes: 8,
            ..Limits::SLOTS
        },
        ..Caps::default()
    };
    assert_eq!(
        dispatch_bytes(&mut core, br#"{"name":"grow","payload":null}"#, &small_wire),
        Err(SeamError::TooLarge)
    );
    assert_eq!(
        start_bytes(&mut core, &small_wire),
        Err(SeamError::TooLarge)
    );
    assert_eq!(core.steps, 0);
    let slots = dispatch(&mut core, &grow, &Caps::default()).unwrap();
    assert_eq!(core.steps, 1);
    assert_eq!(slots.iter().count(), 1);
    assert!(encode_slots(&slots, &Limits::SLOTS).is_ok());
}
