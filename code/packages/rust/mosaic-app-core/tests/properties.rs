//! decode(encode(x)) = x for events and slots, over generated values.
//!
//! The generator is bounded on every axis (depth, width, string length), and
//! its bounds sit inside the default caps, so every generated value must
//! encode. It reaches the awkward corners on purpose: control characters,
//! quotes, multi-byte text, the ends of `i64` and `u64`, and floats from
//! subnormal to `f64::MAX`.

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use mosaic_app_core::{
    decode_event, decode_slots, encode_event, encode_slots, Event, JsonNumber, JsonValue, Limits,
    Slots,
};

const CASES: usize = 2_000;
const DEPTH: usize = 3;
const WIDTH: u64 = 4;

fn text(rng: &mut SplitMix64) -> String {
    const ALPHABET: [char; 12] = [
        'a', 'Z', '7', ' ', '"', '\\', '\n', '\u{0}', '\u{1f}', 'é', '\u{2028}', '𝄞',
    ];
    (0..rng.bounded(9))
        .map(|_| ALPHABET[rng.bounded(ALPHABET.len() as u64) as usize])
        .collect()
}

fn name(rng: &mut SplitMix64) -> String {
    const FIRST: &[u8] = b"aoZ";
    const REST: &[u8] = b"abz09-_";
    let mut name = String::from(FIRST[rng.bounded(3) as usize] as char);
    for _ in 0..rng.bounded(12) {
        name.push(REST[rng.bounded(REST.len() as u64) as usize] as char);
    }
    name
}

fn number(rng: &mut SplitMix64) -> JsonNumber {
    let float = f64::from_bits(rng.next_u64());
    match rng.bounded(6) {
        0 => JsonNumber::Integer(rng.next_u64() as i64),
        1 => JsonNumber::Integer(i64::MIN),
        // Past i64::MAX, the only range where UInteger is canonical.
        2 => JsonNumber::UInteger(rng.next_u64() | (1 << 63)),
        3 if float.is_finite() => JsonNumber::Float(float),
        4 => JsonNumber::Float(
            [0.0, -0.0, f64::MIN_POSITIVE, 5e-324, f64::MAX][rng.bounded(5) as usize],
        ),
        _ => JsonNumber::Float(rng.bounded(1000) as f64 / 8.0),
    }
}

fn value(rng: &mut SplitMix64, depth: usize) -> JsonValue {
    match rng.bounded(if depth == 0 { 4 } else { 6 }) {
        0 => JsonValue::Null,
        1 => JsonValue::Bool(rng.bounded(2) == 1),
        2 => JsonValue::Number(number(rng)),
        3 => JsonValue::String(text(rng)),
        4 => JsonValue::Array(
            (0..rng.bounded(WIDTH))
                .map(|_| value(rng, depth - 1))
                .collect(),
        ),
        _ => JsonValue::Object(
            (0..rng.bounded(WIDTH))
                // The index keeps member names distinct.
                .map(|index| (format!("{index}{}", text(rng)), value(rng, depth - 1)))
                .collect(),
        ),
    }
}

fn options() -> PbtOptions {
    PbtOptions {
        num_tests: CASES,
        max_retries: 1,
        max_shrink_steps: 0,
        is_ci: true,
    }
}

#[test]
fn decode_of_encode_is_identity_for_events() {
    let verdict = check_property(
        0x5ea1_0001,
        &options(),
        |rng| Event::new(&name(rng), value(rng, DEPTH)).map_err(|error| error.to_string()),
        |event| {
            encode_event(event, &Limits::EVENT)
                .and_then(|bytes| decode_event(&bytes, &Limits::EVENT))
                .as_ref()
                == Ok(event)
        },
        |event, _| (event, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn decode_of_encode_is_identity_for_slots() {
    let verdict = check_property(
        0x5ea1_0002,
        &options(),
        |rng| {
            let mut slots = Slots::new();
            for _ in 0..rng.bounded(6) {
                slots
                    .set(&name(rng), value(rng, DEPTH))
                    .map_err(|error| error.to_string())?;
            }
            Ok(slots)
        },
        |slots| {
            encode_slots(slots, &Limits::SLOTS)
                .and_then(|bytes| decode_slots(&bytes, &Limits::SLOTS))
                .as_ref()
                == Ok(slots)
        },
        |slots, _| (slots, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}
