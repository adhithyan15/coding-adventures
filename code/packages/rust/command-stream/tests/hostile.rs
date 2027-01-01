//! Inputs chosen to break a parser. The names give the weakness class.

mod common;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use command_stream::listing::{Listing, CUT};
use command_stream::record::{Check, Field, Len, Record, MAX_ITEMS};
use command_stream::stream::{Command, Limits, Mode, Payload, StreamParser, Table};
use command_stream::{Error, ErrorKind};
use common::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

fn strict(input: &[u8]) -> Result<(), ErrorKind> {
    run(&TOY, Mode::Strict, LIMITS, input, &[usize::MAX])
        .1
        .map_err(|e| e.kind)
}

/// CWE-400/770: a header claiming 4 GiB fails on the header, allocating next
/// to nothing.
#[test]
fn a_huge_declared_length_is_refused_at_the_header() {
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    let (result, stats) = measure(|| parser.push::<Error>(b"B\xff\xff\xff\xff", &mut |_| Ok(())));
    assert_eq!(
        result.unwrap_err().kind,
        ErrorKind::LengthTooLarge {
            declared: 0xFFFF_FFFF,
            max: 256
        }
    );
    assert!(stats.unwrap().bytes_allocated < 4096, "{stats:?}");
}

/// CWE-190: 65535 x 65535 overflows 32 bits; the product is checked in 64.
#[test]
fn a_huge_product_is_refused() {
    assert_eq!(
        strict(b"I\xff\xff\xff\xff"),
        Err(ErrorKind::LengthTooLarge {
            declared: 0xFFFE_0001,
            max: 256
        })
    );
}

/// CWE-835: a terminator that never comes is bounded.
#[test]
fn an_unterminated_run_of_text_is_bounded_at_every_chunk_size() {
    let input = [b"T".to_vec(), vec![b'a'; 10_000]].concat();
    for chunk in [1, 7, 10_001] {
        let (_, result) = run(&TOY, Mode::Strict, LIMITS, &input, &[chunk]);
        // The same figures whatever the chunking.
        assert!(matches!(
            result.unwrap_err().kind,
            ErrorKind::LengthTooLarge { declared: 33, .. }
        ));
    }
}

#[test]
fn node_and_byte_budgets_hold() {
    let limits = Limits {
        max_nodes: 3,
        ..LIMITS
    };
    let (events, result) = run(&TOY, Mode::Strict, limits, b"EEEEE", &[2]);
    assert_eq!(
        (events.len(), result.unwrap_err().kind),
        (3, ErrorKind::TooManyNodes)
    );
    let limits = Limits {
        max_total_bytes: 4,
        ..LIMITS
    };
    for chunk in [1, 3, 9] {
        let (events, result) = run(&TOY, Mode::Strict, limits, b"EEEEEEE", &[chunk]);
        assert_eq!(
            (events.len(), result),
            (4, Err(Error::new(4, ErrorKind::TooLong)))
        );
    }
}

#[test]
fn a_command_limit_smaller_than_a_header_refuses_it() {
    let limits = Limits {
        max_command_bytes: 2,
        ..LIMITS
    };
    let (_, result) = run(&TOY, Mode::Strict, limits, b"I\0\0\0\0", &[64]);
    assert!(matches!(
        result.unwrap_err().kind,
        ErrorKind::LengthTooLarge { .. }
    ));
}

/// CWE-20: every strict prefix of a valid job either ends between commands or
/// is reported as truncated.
#[test]
fn truncation_at_every_byte() {
    let job = b"H\x00\x01L\x03abcTxy;I\x01\x00\x02\x00pqE";
    let boundaries = [0, 3, 8, 12, 19, 20];
    for end in 0..=job.len() {
        let result = strict(&job[..end]);
        if boundaries.contains(&end) {
            assert_eq!(result, Ok(()), "{end}");
        } else {
            assert_eq!(result, Err(ErrorKind::Truncated), "{end}");
        }
    }
    for end in 0..TREE_BYTES.len() {
        assert!(TREE.parse(&TREE_BYTES[..end]).is_err(), "{end}");
    }
}

/// CWE-129/125: every first byte, alone and followed by noise.
#[test]
fn all_first_bytes() {
    for b in 0..=255u8 {
        for tail in [&b""[..], &[0xFF; 9]] {
            let input = [&[b], tail].concat();
            let _ = strict(&input);
            let (events, result) = run(&TOY, Mode::Lenient, LIMITS, &input, &[1]);
            assert_eq!(result, Ok(()));
            // Spans are contiguous and cover the input.
            let mut at = 0;
            for e in events {
                assert_eq!(e.0, at);
                at += e.1;
            }
            assert_eq!(at, input.len() as u64);
        }
    }
}

/// CWE-409: one byte in, one listing line out, and the listing has a cap.
#[test]
fn listing_amplification_is_bounded() {
    let input = vec![b'E'; 100_000];
    let mut listing = Listing::new(1024);
    let mut parser = StreamParser::new(&TOY, Mode::Strict, LIMITS);
    let mut max_nodes = 0;
    let _ = parser.parse_all::<Error>(&input, &mut |e| {
        max_nodes += 1;
        TOY.describe(&e, &mut listing);
        Ok(())
    });
    assert_eq!(max_nodes, 10_000); // the node budget
    assert!(listing.is_cut() && listing.as_str().len() <= 1024 + CUT.len());
}

/// CWE-770: an array count is compared with the bytes present and with
/// `MAX_ITEMS` before anything is allocated.
#[test]
fn array_counts_are_not_trusted() {
    const WIDE: Record = Record {
        name: "wide",
        fields: &[
            Field::u32le("n", Check::Any),
            Field::array("items", 0, &ITEM),
        ],
        rules: &[],
    };
    assert!(WIDE.check());
    let (result, stats) = measure(|| WIDE.parse_exact(&[0xFF; 4]));
    assert_eq!(
        result.unwrap_err().kind,
        ErrorKind::LengthTooLarge {
            declared: 0xFFFF_FFFF,
            max: MAX_ITEMS as u64
        }
    );
    assert!(stats.unwrap().bytes_allocated < 4096);
    assert_eq!(
        WIDE.parse_exact(&[200, 0, 0, 0, 0]).unwrap_err().kind,
        ErrorKind::Truncated
    );
}

/// CWE-20 on the schema itself: unsound tables are refused by `check`, and
/// parsing with one gives `BadSchema`, not a panic.
#[test]
fn unsound_schemas_are_detected() {
    const INNER: Record = Record {
        name: "nested",
        fields: &[Field::u8("n", Check::Any), Field::array("a", 0, &ITEM)],
        rules: &[],
    };
    const NESTED: Record = Record {
        name: "outer",
        fields: &[Field::u8("n", Check::Any), Field::array("a", 0, &INNER)],
        rules: &[],
    };
    const FORWARD: Record = Record {
        name: "forward",
        fields: &[Field::bytes("d", Len::Field(1)), Field::u8("n", Check::Any)],
        rules: &[],
    };
    const REST: Record = Record {
        name: "rest",
        fields: &[Field::bytes("d", Len::Rest), Field::u8("n", Check::Any)],
        rules: &[],
    };
    assert!(!NESTED.check() && !FORWARD.check() && !REST.check());
    assert_eq!(
        FORWARD.parse_exact(b"x").unwrap_err().kind,
        ErrorKind::BadSchema
    );
    static VARIABLE: Table = Table {
        commands: &[Command {
            id: 1,
            name: "v",
            prefix: b"v",
            fields: &REST,
            payload: Payload::None,
        }],
    };
    assert!(!VARIABLE.check());
    for mode in [Mode::Strict, Mode::Lenient] {
        let (_, result) = run(&VARIABLE, mode, LIMITS, b"v", &[1]);
        assert_eq!(result.unwrap_err().kind, ErrorKind::BadSchema);
    }
}
