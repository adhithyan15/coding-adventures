//! What each feature does, by example.

mod common;

use command_stream::listing::{Listing, CUT};
use command_stream::order::Machine;
use command_stream::record::{bytes_at, uint_at, Value};
use command_stream::stream::{Event, Limits, Mode, StreamParser};
use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use command_stream::{Error, ErrorKind};
use common::*;

#[test]
fn every_schema_table_is_sound() {
    assert!(TOY.check());
    assert!(TOY_ORDER.check());
    assert!(TREE.check());
    assert!(MIXED.check());
    assert!(ITEM.check());
}

#[test]
fn record_round_trip_and_listing() {
    let values = mixed_values(&[b"ab", b""], b"tail");
    let bytes = MIXED.encode(&values).unwrap();
    assert_eq!(MIXED.parse_exact(&bytes).unwrap(), values);
    assert_eq!(uint_at(&values, 5), Some(u64::MAX));
    assert_eq!(bytes_at(&values, 8), Some(&b"ok"[..]));
    assert_eq!(uint_at(&values, 8), None);
    assert_eq!(bytes_at(&values, 99), None);
    let mut out = Listing::new(1000);
    MIXED.describe(&values, &mut out);
    let text = out.into_string();
    assert!(
        text.contains("flags=0x81 flags.low=1 flags.top=1"),
        "{text}"
    );
    assert!(text.contains("kind=0x2(two)"), "{text}");
    assert!(text.contains("items=[2 items]"), "{text}");
    assert!(
        text.contains("tail=[4 bytes]") && !text.contains("tail=tail"),
        "{text}"
    );
}

#[test]
fn listing_is_capped() {
    let mut out = Listing::new(10);
    MIXED.describe(&mixed_values(&[], b""), &mut out);
    assert!(out.is_cut());
    assert!(out.as_str().len() <= 10 + CUT.len());
}

#[test]
fn every_field_check_rejects() {
    let good = mixed_values(&[], b"");
    // (field, bad value, expected kind)
    let cases = [
        (0, 0xA4, ErrorKind::BadValue { field: 0 }),
        (1, 0x80, ErrorKind::BadValue { field: 1 }), // no low bit
        (1, 0x09, ErrorKind::BadValue { field: 1 }), // undefined bit
        (2, 1, ErrorKind::Reserved { field: 2 }),
        (3, 3, ErrorKind::BadValue { field: 3 }),
        (6, 101, ErrorKind::Mismatch { field: 7 }),
        (7, 6, ErrorKind::BadValue { field: 7 }),
        (11, 4, ErrorKind::Mismatch { field: 12 }),
    ];
    for (field, value, kind) in cases {
        let mut values = good.clone();
        values[field] = Value::Uint(value);
        assert_eq!(
            MIXED.encode(&values).unwrap_err().kind,
            kind,
            "field {field}"
        );
    }
}

#[test]
fn encode_refuses_values_that_do_not_fit() {
    let good = mixed_values(&[b"a"], b"");
    let bad = |field: usize, v: Value<'static>| {
        let mut values = good.clone();
        values[field] = v;
        MIXED.encode(&values).unwrap_err().kind
    };
    assert_eq!(bad(4, Value::Uint(0x1_0000)), ErrorKind::BadInput); // too wide
    assert_eq!(bad(8, Value::Bytes(b"abc")), ErrorKind::BadInput); // fixed length
    assert_eq!(bad(9, Value::Uint(2)), ErrorKind::BadInput); // count != items
    assert_eq!(bad(8, Value::Uint(1)), ErrorKind::BadInput); // wrong type
    assert_eq!(bad(10, Value::Array(vec![vec![]])), ErrorKind::BadInput);
    let lie = vec![vec![Value::Uint(3), Value::Bytes(b"a")]];
    assert_eq!(bad(10, Value::Array(lie)), ErrorKind::BadInput);
    assert_eq!(
        MIXED.encode(&good[1..]).unwrap_err().kind,
        ErrorKind::BadInput
    );
}

fn toy_job() -> Vec<u8> {
    let mut v = vec![0u8; 5];
    v.extend_from_slice(b"H\x00\x02L\x03abcL\x00Thi;I\x02\x00\x02\x00wxyz\x1b\x07\x1bABE");
    v
}

#[test]
fn stream_reads_every_payload_kind_and_round_trips() {
    let job = toy_job();
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    let mut out = Vec::new();
    let mut ids = Vec::new();
    let mut listing = Listing::new(4000);
    parser
        .parse_all::<Error>(&job, &mut |e| {
            TOY.describe(&e, &mut listing);
            let Event::Command(n) = e else {
                panic!("opaque")
            };
            ids.push(n.id);
            TOY.encode(n.id, &n.values, n.payload, &LIMITS, &mut out)
        })
        .unwrap();
    assert_eq!(out, job);
    assert_eq!(
        ids,
        [ZEROS, HEADER, LINE, LINE, TEXT, IMAGE, SHORT, LONGER, END]
    );
    let text = listing.into_string();
    assert!(text.contains("00000000 Zeros x5"), "{text}");
    assert!(text.contains("Line n=0x3 payload=[3 bytes]"), "{text}");
    assert!(!text.contains("abc") && !text.contains("wxyz"));
}

#[test]
fn a_prefix_at_end_of_input_falls_back_to_the_shorter_command() {
    // "1b 41" could still become "1b 41 42"; at the end it is Short n=0x41.
    let (events, result) = run(&TOY, Mode::Strict, LIMITS, b"\x1bA", &[1]);
    assert_eq!(result, Ok(()));
    assert_eq!(events[0].2, Some(SHORT));
}

#[test]
fn encode_refuses_payloads_that_disagree() {
    let mut out = Vec::new();
    let cases: [(u16, Vec<Value>, &[u8]); 8] = [
        (LINE, vec![Value::Uint(2)], b"abc"),
        (IMAGE, vec![Value::Uint(2), Value::Uint(2)], b"abc"),
        (TEXT, vec![], b"a;b"),
        (END, vec![], b"x"),
        (ZEROS, vec![Value::Uint(0)], b""),
        (ZEROS, vec![Value::Uint(1)], b"x"),
        (99, vec![], b""),
        (BIG, vec![Value::Uint(257)], &[0u8; 257]),
    ];
    for (id, values, payload) in cases {
        let r = TOY.encode(id, &values, payload, &LIMITS, &mut out);
        assert_eq!(r.unwrap_err().kind, ErrorKind::BadInput, "id {id}");
    }
    assert!(out.is_empty(), "a refused command writes nothing");
}

#[test]
fn lenient_mode_resynchronises_and_says_so() {
    let (events, result) = run(&TOY, Mode::Lenient, LIMITS, b"EzzzEEEEE", &[2]);
    assert_eq!(result, Ok(()));
    assert_eq!(events[1], (1, 3, None, String::new(), vec![], false, false));
    let doubt: Vec<bool> = events[2..].iter().map(|e| e.6).collect();
    assert_eq!(doubt, [true, true, true, false, false]);
    // A bad value is noted, not fatal.
    let (events, result) = run(&TOY, Mode::Lenient, LIMITS, b"H\xff\xff", &[64]);
    assert_eq!(result, Ok(()));
    assert!(events[0].5);
}

#[test]
fn a_failed_parser_stays_failed_until_reset() {
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    let mut sink = |_: Event<'_>| -> Result<(), Error> { Ok(()) };
    assert_eq!(
        parser.push(b"z", &mut sink).unwrap_err().kind,
        ErrorKind::UnknownCommand
    );
    assert_eq!(
        parser.push(b"E", &mut sink).unwrap_err().kind,
        ErrorKind::Failed
    );
    assert_eq!(
        parser.finish(&mut sink).unwrap_err().kind,
        ErrorKind::Failed
    );
    parser.reset();
    assert!(parser.is_idle());
    assert_eq!(parser.parse_all(b"E", &mut sink), Ok(()));
    assert_eq!(
        parser.push(b"E", &mut sink).unwrap_err().kind,
        ErrorKind::Failed
    );
}

#[test]
fn a_sink_error_stops_the_parser() {
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    let stop = Error::new(7, ErrorKind::BadInput);
    let mut calls = 0;
    let r = parser.push(b"EEE", &mut |_| {
        calls += 1;
        Err::<(), _>(stop)
    });
    assert_eq!((r, calls), (Err(stop), 1));
}

#[test]
fn order_counts_lines() {
    let mut machine = Machine::new(&TOY_ORDER);
    let step = |m: &mut Machine, id, n: u64| m.step(id, &[Value::Uint(n)]);
    assert_eq!(
        step(&mut machine, LINE, 0),
        Err(ErrorKind::WrongOrder { id: LINE })
    );
    step(&mut machine, HEADER, 2).unwrap();
    step(&mut machine, LINE, 0).unwrap();
    assert_eq!(
        step(&mut machine, END, 0),
        Err(ErrorKind::CountMismatch {
            expected: 2,
            got: 1
        })
    );
    assert_eq!(
        (machine.state(), machine.register(1), machine.is_complete()),
        (1, 1, false)
    );
    step(&mut machine, LINE, 0).unwrap();
    step(&mut machine, END, 0).unwrap();
    assert!(machine.is_complete());
    machine.reset();
    assert_eq!((machine.state(), machine.register(0)), (0, 0));
    assert_eq!(machine.step(HEADER, &[]), Err(ErrorKind::BadSchema));
}

#[test]
fn tree_shape_round_trip_and_listing() {
    let nodes = TREE.parse(TREE_BYTES).unwrap();
    let shape: Vec<_> = nodes
        .iter()
        .map(|n| (n.tag, n.depth, n.parent, n.extra.len()))
        .collect();
    assert_eq!(
        shape,
        [
            (1, 0, None, 0),
            (2, 1, Some(0), 0),
            (2, 1, Some(0), 1),
            (0x24, 2, Some(2), 4)
        ]
    );
    assert_eq!(TREE.encode(&nodes).unwrap(), TREE_BYTES);
    let mut out = Listing::new(1000);
    TREE.describe(&nodes, &mut out);
    let text = out.into_string();
    assert!(text.contains("  leaf"), "{text}");
    assert!(text.contains("unknown type=0x24 [4 bytes]"), "{text}");
    assert!(text.contains("extra=[1 bytes]"), "{text}");
}

#[test]
fn containers_nest_without_recursion_and_have_a_depth_limit() {
    // head(total, 0 leaves) then box{ box{ leaf } }
    let bytes = [5, 1, 12, 0, 0, 7, 3, 5, 3, 3, 2, 9];
    let nodes = TREE.parse(&bytes).unwrap();
    let shape: Vec<_> = nodes.iter().map(|n| (n.tag, n.depth, n.parent)).collect();
    assert_eq!(
        shape,
        [(1, 0, None), (3, 0, None), (3, 1, Some(1)), (2, 2, Some(2))]
    );
    assert_eq!(TREE.encode(&nodes).unwrap(), bytes);
    // Seven boxes inside one another is one more than the schema allows.
    let mut deep = vec![5, 1, 19, 0, 0];
    for k in (1..=7u8).rev() {
        deep.extend_from_slice(&[2 * k, 3]);
    }
    assert_eq!(TREE.parse(&deep).unwrap_err().kind, ErrorKind::TooDeep);
}

#[test]
fn each_tree_rule_rejects() {
    let edit = |i: usize, v: u8| {
        let mut b = TREE_BYTES.to_vec();
        b[i] = v;
        TREE.parse(&b).unwrap_err().kind
    };
    assert_eq!(edit(2, 17), ErrorKind::Mismatch { field: 2 });
    assert_eq!(
        edit(4, 3),
        ErrorKind::CountMismatch {
            expected: 3,
            got: 2
        }
    );
    assert_eq!(edit(10, 10), ErrorKind::Duplicate { field: 2 });
    assert_eq!(edit(5, 0), ErrorKind::BadLength);
    assert_eq!(edit(5, 1), ErrorKind::BadLength);
    assert_eq!(edit(5, 2), ErrorKind::BadLength); // shorter than the layout
    assert_eq!(edit(12, 200), ErrorKind::Truncated);
    assert_eq!(
        TREE.parse(&[]).unwrap_err().kind,
        ErrorKind::WrongType { tag: 1 }
    );
    assert_eq!(
        TREE.parse(&[3, 2, 1]).unwrap_err().kind,
        ErrorKind::Orphan { tag: 2 }
    );
    let twice = [5, 1, 10, 0, 0, 5, 1, 10, 0, 0];
    assert_eq!(
        TREE.parse(&twice).unwrap_err().kind,
        ErrorKind::Duplicate { field: 0 }
    );
}

#[test]
fn a_tree_encoder_refuses_inconsistent_nodes() {
    let mut nodes = TREE.parse(TREE_BYTES).unwrap();
    nodes.pop(); // the total length is now wrong
    assert_eq!(
        TREE.encode(&nodes).unwrap_err().kind,
        ErrorKind::Mismatch { field: 2 }
    );
    let mut nodes = TREE.parse(TREE_BYTES).unwrap();
    nodes[2].depth = 5;
    assert_eq!(TREE.encode(&nodes).unwrap_err().kind, ErrorKind::BadInput);
}

#[test]
fn errors_print_and_validators_are_object_safe() {
    let e = Error::new(3, ErrorKind::Truncated);
    assert_eq!(e.to_string(), "at byte 3: Truncated");
    let v: ValidationError = e.into();
    assert_eq!(
        (v.rule, v.cause, v.at),
        (RuleId::PARSE, Some(ErrorKind::Truncated), 3)
    );
    struct Yes;
    impl JobValidator for Yes {
        fn push(&mut self, _: &[u8]) -> Result<(), ValidationError> {
            Ok(())
        }
        fn finish(&mut self) -> Result<JobSummary, ValidationError> {
            Ok(JobSummary::default())
        }
        fn reset(&mut self) {}
    }
    let mut boxed: Box<dyn JobValidator> = Box::new(Yes);
    assert!(boxed.push(b"x").is_ok() && boxed.finish().is_ok());
    boxed.reset();
    let _ = Limits::DEFAULT;
}
