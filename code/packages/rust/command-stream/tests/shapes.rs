//! Schema features the toy language in `common` does not reach: other TLV
//! framings and limits, fixed byte runs in commands and array items, and the
//! listing marks that only lenient mode produces.

mod common;

use command_stream::listing::Listing;
use command_stream::record::{Check, Endian, Field, Len, Record};
use command_stream::stream::{Event, Mode, StreamParser};
use command_stream::tlv::{Framing, TagSpec, TlvSchema, TreeRule};
use command_stream::{Error, ErrorKind};
use common::*;

#[test]
fn field_constructors_say_what_they_do() {
    // They are `const fn`, so calling them here is what runs them at run time.
    let widths = [
        Field::u8("a", Check::Any),
        Field::u16le("b", Check::Any),
        Field::u16be("c", Check::Any),
        Field::u32le("d", Check::Any),
        Field::uint("e", 3, Endian::Big, Check::Any),
        Field::bytes("f", Len::Fixed(2)),
    ];
    static FIELDS: [Field; 1] = [Field::u8("x", Check::Any)];
    const ITEM: Record = Record {
        name: "item",
        fields: &FIELDS,
        rules: &[],
    };
    let array = Field::array("g", 0, &ITEM).with_bits(&[]);
    assert_eq!(array.name, "g");
    let record = Record {
        name: "r",
        fields: Box::leak(Box::new(widths)),
        rules: &[],
    };
    assert!(record.check());
    assert_eq!(record.fixed_len(), Some(1 + 2 + 2 + 4 + 3 + 2));
}

const PAIR: Record = Record {
    name: "pair",
    fields: &[Field::bytes("k", Len::Fixed(2))],
    rules: &[],
};
const PAIRS: Record = Record {
    name: "pairs",
    fields: &[Field::u8("n", Check::Any), Field::array("p", 0, &PAIR)],
    rules: &[],
};

#[test]
fn array_items_made_of_fixed_byte_runs() {
    assert!(PAIRS.check());
    let values = PAIRS.parse_exact(b"\x02abcd").unwrap();
    assert_eq!(PAIRS.encode(&values).unwrap(), b"\x02abcd");
    assert_eq!(
        PAIRS.parse_exact(b"\x02abc").unwrap_err().kind,
        ErrorKind::Truncated
    );
}

// Records are [tag][length, two bytes big endian, body only][body].
const GROUP: Record = Record {
    name: "group",
    fields: &[
        Field::u8("tag", Check::Any),
        Field::u16be("len", Check::Any),
        Field::u8("distinct", Check::Any),
    ],
    rules: &[],
};
const MEMBER: Record = Record {
    name: "member",
    fields: &[
        Field::u8("tag", Check::Any),
        Field::u16be("len", Check::Any),
        Field::u8("id", Check::Any),
    ],
    rules: &[],
};
const BIG_ENDIAN: TlvSchema = TlvSchema {
    framing: Framing {
        tag_at: 0,
        len_at: 1,
        len_width: 2,
        len_endian: Endian::Big,
        header: 3,
        len_includes_header: false,
    },
    tags: &[
        TagSpec {
            tag: 1,
            record: &GROUP,
            parents: &[],
            allow_extra: false,
            container: None,
        },
        TagSpec {
            tag: 2,
            record: &MEMBER,
            parents: &[1],
            allow_extra: false,
            container: None,
        },
    ],
    keep_unknown: false,
    rules: &[TreeRule::ChildCount {
        tag: 1,
        field: 2,
        child: 2,
        distinct_by: Some(2),
    }],
    max_nodes: 4,
    max_depth: 2,
};

#[test]
fn big_endian_body_lengths_and_distinct_child_counts() {
    assert!(BIG_ENDIAN.check());
    // Two distinct ids among three members.
    let good = [
        1, 0, 1, 2, //
        2, 0, 1, 7, //
        2, 0, 1, 7, //
        2, 0, 1, 9,
    ];
    let nodes = BIG_ENDIAN.parse(&good).unwrap();
    assert_eq!(nodes.len(), 4);
    assert_eq!(BIG_ENDIAN.encode(&nodes).unwrap(), good);
    let mut wrong = good;
    wrong[3] = 3;
    assert_eq!(
        BIG_ENDIAN.parse(&wrong).unwrap_err().kind,
        ErrorKind::CountMismatch {
            expected: 3,
            got: 2
        }
    );
    // One node over the limit.
    let many = [&good[..], &[2, 0, 1, 9]].concat();
    assert_eq!(
        BIG_ENDIAN.parse(&many).unwrap_err().kind,
        ErrorKind::TooManyNodes
    );
    // An unknown tag is refused when the schema does not keep them.
    assert_eq!(
        BIG_ENDIAN.parse(&[9, 0, 0]).unwrap_err().kind,
        ErrorKind::WrongType { tag: 9 }
    );
}

#[test]
fn a_listing_marks_opaque_bytes_bad_values_and_doubt() {
    // Unknown bytes, then a header whose line count is out of range.
    let input = b"E!!H\xff\xff";
    let mut listing = Listing::new(1000);
    let mut parser = StreamParser::new(&TOY, Mode::Lenient, LIMITS);
    parser
        .parse_all::<Error>(input, &mut |e| {
            if let Event::Command(n) = &e {
                assert_eq!(n.low_confidence, n.offset > 0);
            }
            TOY.describe(&e, &mut listing);
            Ok(())
        })
        .unwrap();
    let text = listing.into_string();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(lines[1], "00000001 opaque [2 bytes]");
    assert!(lines[2].contains("!BadValue { field: 0 } ?"), "{text}");
}
