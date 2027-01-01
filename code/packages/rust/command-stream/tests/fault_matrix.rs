//! Every fault: inject it, check it is handled with the typed error, then
//! reset and parse a clean job on the same parser.

mod common;

use command_stream::stream::{Event, Mode, StreamParser};
use command_stream::{Error, ErrorKind};
use common::*;

const CLEAN: &[u8] = b"H\x00\x02L\x02abL\x01cE";

fn count(parser: &mut StreamParser, chunks: &[&[u8]]) -> (usize, Result<(), Error>) {
    let mut n = 0;
    let mut sink = |_: Event<'_>| -> Result<(), Error> {
        n += 1;
        Ok(())
    };
    let mut result = chunks.iter().try_for_each(|c| parser.push(c, &mut sink));
    if result.is_ok() {
        result = parser.finish(&mut sink);
    }
    (n, result)
}

/// Name, faulty input, and whether the error is the expected one.
type Fault = (&'static str, Vec<u8>, fn(ErrorKind) -> bool);

#[test]
fn matrix() {
    let splice = |at: usize, bytes: &[u8]| [&CLEAN[..at], bytes, &CLEAN[at..]].concat();
    let mut oversized = b"B".to_vec();
    oversized.extend_from_slice(&u32::MAX.to_le_bytes());
    let faults: Vec<Fault> = vec![
        ("truncated", CLEAN[..6].to_vec(), |k| {
            k == ErrorKind::Truncated
        }),
        ("oversized length", splice(3, &oversized), |k| {
            matches!(k, ErrorKind::LengthTooLarge { .. })
        }),
        ("unknown command", splice(3, b"z"), |k| {
            k == ErrorKind::UnknownCommand
        }),
        ("bad value", b"H\xff\xff".to_vec(), |k| {
            k == ErrorKind::BadValue { field: 0 }
        }),
        ("unterminated text", splice(3, &[b'T'; 40]), |k| {
            matches!(k, ErrorKind::LengthTooLarge { .. })
        }),
        (
            "binary noise",
            (0..200).map(|i| (i * 37 + 1) as u8).collect(),
            |_| true,
        ),
    ];
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    for (name, bytes, expected) in faults {
        for split in [1, 3, bytes.len()] {
            let chunks: Vec<&[u8]> = bytes.chunks(split).collect();
            parser.reset();
            let error = count(&mut parser, &chunks).1.expect_err(name);
            assert!(expected(error.kind), "{name}: {error:?}");
            parser.reset();
            assert_eq!(
                count(&mut parser, &[CLEAN]),
                (4, Ok(())),
                "recovery after {name}"
            );
        }
        // Lenient mode carries on to the end and reports the rest.
        let mut lenient = StreamParser::new(&TOY, Mode::Lenient, LIMITS);
        assert_eq!(count(&mut lenient, &[&bytes]).1, Ok(()), "{name}");
    }
}

/// Payload bytes that look like commands are consumed by length.
#[test]
fn payload_containing_command_bytes() {
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    assert_eq!(count(&mut parser, &[b"L\x03EH\0E"]), (2, Ok(())));
}

/// A consumer that fails mid-stream: no later event is delivered.
#[test]
fn failing_consumer() {
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    for fail_at in 0..4 {
        parser.reset();
        let mut seen = 0;
        let result = parser.parse_all(CLEAN, &mut |_| {
            if seen == fail_at {
                return Err(Error::new(0, ErrorKind::BadInput));
            }
            seen += 1;
            Ok(())
        });
        assert_eq!(
            (seen, result.unwrap_err().kind),
            (fail_at, ErrorKind::BadInput)
        );
        parser.reset();
        assert_eq!(count(&mut parser, &[CLEAN]), (4, Ok(())));
    }
}
