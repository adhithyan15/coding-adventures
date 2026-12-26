//! Faults found in review. Each test failed before its fix.

mod common;

use command_stream::order::{Action, Machine, Order, Transition};
use command_stream::record::{Check, Field, Record, Rule, Value};
use command_stream::stream::{Limits, Mode};
use command_stream::ErrorKind;
use common::*;

// ---- rules inside array items ----

const RANGE: Record = Record {
    name: "range",
    fields: &[
        Field::u8("low", Check::Any),
        Field::u8("high", Check::Any),
        Field::u8("copy", Check::Any),
    ],
    rules: &[Rule::AtMost(0, 1), Rule::Equal(1, 2)],
};
const RANGES: Record = Record {
    name: "ranges",
    fields: &[Field::u8("n", Check::Any), Field::array("r", 0, &RANGE)],
    rules: &[],
};

#[test]
fn rules_hold_for_every_array_item() {
    assert!(RANGES.check());
    assert!(RANGES.parse_exact(&[2, 1, 2, 2, 3, 3, 3]).is_ok());
    // The second item breaks `AtMost`, then `Equal`. The array is field 1.
    for bad in [[2, 1, 2, 2, 4, 3, 3], [2, 1, 2, 2, 3, 4, 5]] {
        let error = RANGES.parse_exact(&bad).unwrap_err();
        assert_eq!(
            (error.at, error.kind),
            (1, ErrorKind::Mismatch { field: 1 }),
            "{bad:?}"
        );
    }
    let item = |a, b, c| vec![Value::Uint(a), Value::Uint(b), Value::Uint(c)];
    let values = [Value::Uint(1), Value::Array(vec![item(4, 3, 3)])];
    assert_eq!(
        RANGES.encode(&values).unwrap_err().kind,
        ErrorKind::Mismatch { field: 1 }
    );
}

// ---- actions of one transition see each other's effect ----

macro_rules! one_step {
    ($($action:expr),+) => {
        Order {
            start: 0,
            accepting: &[1],
            transitions: &[Transition { from: 0, id: 1, to: 1, actions: &[$($action),+] }],
        }
    };
}
static CLEAR_COUNT: Order = one_step!(Action::Clear(1), Action::Count(1));
static COUNT_TWICE: Order = one_step!(Action::Count(1), Action::Count(1));
static LOAD_COUNT: Order = one_step!(Action::Load { reg: 1, field: 0 }, Action::Count(1));
static FIVE_THEN_CLEAR_COUNT: Order = Order {
    start: 0,
    accepting: &[1],
    transitions: &[
        Transition {
            from: 0,
            id: 1,
            to: 1,
            actions: &[Action::Load { reg: 1, field: 0 }],
        },
        Transition {
            from: 1,
            id: 2,
            to: 1,
            actions: &[Action::Clear(1), Action::Count(1)],
        },
    ],
};

#[test]
fn count_reads_what_earlier_actions_wrote() {
    for (order, expected) in [(&CLEAR_COUNT, 1), (&COUNT_TWICE, 2), (&LOAD_COUNT, 8)] {
        let mut machine = Machine::new(order);
        machine.step(1, &[Value::Uint(7)]).unwrap();
        assert_eq!(machine.register(1), expected);
    }
    let mut machine = Machine::new(&FIVE_THEN_CLEAR_COUNT);
    machine.step(1, &[Value::Uint(5)]).unwrap();
    machine.step(2, &[]).unwrap();
    assert_eq!(machine.register(1), 1);
}

// ---- the exact bounds of a terminated payload ----

/// Parses one `T` command and, separately, encodes it, under `limits`.
/// Returns whether each accepted a payload of `len` bytes.
fn text_accepted(limits: Limits, len: usize) -> (bool, bool) {
    let payload = vec![b'a'; len];
    let wire = [&b"T"[..], &payload, b";"].concat();
    let mut parsed = None;
    for mode in [Mode::Strict, Mode::Lenient] {
        for chunk in [1, 3, wire.len()] {
            let (events, result) = run(&TOY, mode, limits, &wire, &[chunk]);
            let ok = result.is_ok()
                && events.len() == 1
                && events[0].2 == Some(TEXT)
                && events[0].4 == payload;
            assert_eq!(*parsed.get_or_insert(ok), ok, "{mode:?} {chunk} {len}");
        }
    }
    let mut out = Vec::new();
    let encoded = TOY.encode(TEXT, &[], &payload, &limits, &mut out).is_ok();
    if encoded {
        assert_eq!(out, wire);
    }
    (parsed == Some(true), encoded)
}

#[test]
fn a_terminated_payload_may_reach_the_payload_limit() {
    let limits = Limits {
        max_payload_bytes: 4,
        ..LIMITS
    };
    assert_eq!(text_accepted(limits, 4), (true, true));
    assert_eq!(text_accepted(limits, 5), (false, false));
}

#[test]
fn a_terminated_payload_may_fill_the_command_limit() {
    // One prefix byte, four of payload, one terminator.
    let limits = Limits {
        max_command_bytes: 6,
        ..LIMITS
    };
    assert_eq!(text_accepted(limits, 4), (true, true));
    assert_eq!(text_accepted(limits, 5), (false, false));
    // No room even for the terminator.
    let none = Limits {
        max_command_bytes: 1,
        ..LIMITS
    };
    assert_eq!(text_accepted(none, 0), (false, false));
}

// ---- a refused encode leaves the buffer alone ----

#[test]
fn a_refused_encode_writes_nothing() {
    let good = mixed_values(&[b"ab"], b"zz");
    // Fail in the middle of writing, inside an array, and at the final checks.
    let lie = vec![vec![Value::Uint(3), Value::Bytes(b"a")]];
    for (field, value) in [
        (8, Value::Bytes(b"abc")),
        (10, Value::Array(lie)),
        (2, Value::Uint(1)),
    ] {
        let mut values = good.clone();
        values[field] = value;
        let mut out = vec![0xEE, 0xFF];
        assert!(MIXED.encode_into(&values, &mut out).is_err());
        assert_eq!(out, [0xEE, 0xFF], "field {field}");
        // The same buffer then takes a good record.
        MIXED.encode_into(&good, &mut out).unwrap();
        assert_eq!(out[2..], MIXED.encode(&good).unwrap()[..]);
    }
}
