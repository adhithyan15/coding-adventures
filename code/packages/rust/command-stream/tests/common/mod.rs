//! A toy language that uses every engine feature.
#![allow(dead_code)]

use command_stream::order::{Action, Order, Transition};
use command_stream::record::{BitField, Check, Endian, Field, Len, Record, Rule, Value};
use command_stream::stream::{Command, Event, Limits, Mode, Payload, StreamParser, Table};
use command_stream::tlv::{Framing, TagSpec, TlvSchema, TreeRule};
use command_stream::Error;

pub const ITEM: Record = Record {
    name: "item",
    fields: &[
        Field::u8("len", Check::Any),
        Field::bytes("data", Len::Field(0)),
    ],
    rules: &[],
};

pub const KIND_NAMES: &[(u64, &str)] = &[(1, "one"), (2, "two")];

/// Every field kind and check.
pub const MIXED: Record = Record {
    name: "mixed",
    fields: &[
        Field::u8("magic", Check::Range(0xA5, 0xA5)),
        Field::u8(
            "flags",
            Check::Bits {
                defined: 0x87,
                nonzero: 0x07,
            },
        )
        .with_bits(&[
            BitField {
                name: "low",
                shift: 0,
                width: 3,
            },
            BitField {
                name: "top",
                shift: 7,
                width: 1,
            },
        ]),
        Field::u8("reserved", Check::Zero),
        Field::u8("kind", Check::Enum(KIND_NAMES)),
        Field::u16be("open", Check::Named(KIND_NAMES)),
        Field::uint("wide", 8, Endian::Little, Check::Any),
        Field::u32le("low_bound", Check::Any),
        Field::u32le("high_bound", Check::OneOf(&[5, 100, 0x0102_0304])),
        Field::bytes("tag", Len::Fixed(2)),
        Field::u8("count", Check::Range(0, 9)),
        Field::array("items", 9, &ITEM),
        Field::u8("same", Check::Any),
        Field::u8("same2", Check::Any),
        Field::bytes("tail", Len::Rest),
    ],
    rules: &[Rule::AtMost(6, 7), Rule::Equal(11, 12)],
};

pub fn mixed_values(items: &[&'static [u8]], tail: &'static [u8]) -> Vec<Value<'static>> {
    use Value::{Array, Bytes, Uint};
    vec![
        Uint(0xA5),
        Uint(0x81),
        Uint(0),
        Uint(2),
        Uint(7),
        Uint(u64::MAX),
        Uint(5),
        Uint(100),
        Bytes(b"ok"),
        Uint(items.len() as u64),
        Array(
            items
                .iter()
                .map(|d| vec![Uint(d.len() as u64), Bytes(d)])
                .collect(),
        ),
        Uint(3),
        Uint(3),
        Bytes(tail),
    ]
}

// ---- the toy command table ----

const NONE: Record = Record {
    name: "none",
    fields: &[],
    rules: &[],
};
const N8: Record = Record {
    name: "n8",
    fields: &[Field::u8("n", Check::Any)],
    rules: &[],
};
const N32: Record = Record {
    name: "n32",
    fields: &[Field::u32le("n", Check::Any)],
    rules: &[],
};
const WH: Record = Record {
    name: "wh",
    fields: &[Field::u16le("w", Check::Any), Field::u16le("h", Check::Any)],
    rules: &[],
};
const LINES: Record = Record {
    name: "lines",
    fields: &[Field::u16be("lines", Check::Range(0, 1000))],
    rules: &[],
};

pub const ZEROS: u16 = 1;
pub const HEADER: u16 = 2;
pub const LINE: u16 = 3;
pub const END: u16 = 4;
pub const BIG: u16 = 5;
pub const IMAGE: u16 = 6;
pub const TEXT: u16 = 7;
pub const SHORT: u16 = 8;
pub const LONGER: u16 = 9;

pub const TOY: Table = Table {
    commands: &[
        Command {
            id: ZEROS,
            name: "Zeros",
            prefix: &[0x00],
            fields: &NONE,
            payload: Payload::Repeat,
        },
        Command {
            id: HEADER,
            name: "Header",
            prefix: b"H",
            fields: &LINES,
            payload: Payload::None,
        },
        Command {
            id: LINE,
            name: "Line",
            prefix: b"L",
            fields: &N8,
            payload: Payload::FromField(0),
        },
        Command {
            id: END,
            name: "End",
            prefix: b"E",
            fields: &NONE,
            payload: Payload::None,
        },
        Command {
            id: BIG,
            name: "Big",
            prefix: b"B",
            fields: &N32,
            payload: Payload::FromField(0),
        },
        Command {
            id: IMAGE,
            name: "Image",
            prefix: b"I",
            fields: &WH,
            payload: Payload::Product(0, 1),
        },
        Command {
            id: TEXT,
            name: "Text",
            prefix: b"T",
            fields: &NONE,
            payload: Payload::Until {
                terminator: b';',
                max: 32,
            },
        },
        // One prefix is the start of another: the longest must win.
        Command {
            id: SHORT,
            name: "Short",
            prefix: b"\x1b",
            fields: &N8,
            payload: Payload::None,
        },
        Command {
            id: LONGER,
            name: "Longer",
            prefix: b"\x1bAB",
            fields: &NONE,
            payload: Payload::None,
        },
    ],
};

pub static TOY_ORDER: Order = Order {
    start: 0,
    accepting: &[2],
    transitions: &[
        Transition {
            from: 0,
            id: HEADER,
            to: 1,
            actions: &[Action::Load { reg: 0, field: 0 }, Action::Clear(1)],
        },
        Transition {
            from: 1,
            id: LINE,
            to: 1,
            actions: &[Action::Count(1)],
        },
        Transition {
            from: 1,
            id: END,
            to: 2,
            actions: &[Action::Require(0, 1)],
        },
    ],
};

pub const LIMITS: Limits = Limits {
    max_command_bytes: 300,
    max_payload_bytes: 256,
    max_nodes: 10_000,
    max_total_bytes: 1 << 20,
};

/// An owned copy of an event, so that runs can be compared.
pub type Owned = (u64, u64, Option<u16>, String, Vec<u8>, bool, bool);

pub fn owned(e: &Event<'_>) -> Owned {
    match e {
        Event::Opaque { offset, len } => (*offset, *len, None, String::new(), vec![], false, false),
        Event::Command(n) => (
            n.offset,
            n.len,
            Some(n.id),
            format!("{:?}", n.values),
            n.payload.to_vec(),
            n.problem.is_some(),
            n.low_confidence,
        ),
    }
}

/// Parses `input` split into the given chunk sizes (cycled), then finishes.
pub fn run(
    table: &'static Table,
    mode: Mode,
    limits: Limits,
    input: &[u8],
    chunks: &[usize],
) -> (Vec<Owned>, Result<(), Error>) {
    let mut parser = StreamParser::new(table, mode, limits);
    let mut events = Vec::new();
    let mut sink = |e: Event<'_>| -> Result<(), Error> {
        events.push(owned(&e));
        Ok(())
    };
    let mut rest = input;
    let mut i = 0;
    let mut result = Ok(());
    while !rest.is_empty() && result.is_ok() {
        let n = chunks[i % chunks.len()].max(1).min(rest.len());
        i += 1;
        result = parser.push(&rest[..n], &mut sink);
        assert!(
            parser.buffered() <= limits.max_command_bytes + 1,
            "held too much"
        );
        rest = &rest[n..];
    }
    if result.is_ok() {
        result = parser.finish(&mut sink);
    }
    assert!(
        parser.steps() <= 3 * input.len() as u64 + 8,
        "steps {} for {}",
        parser.steps(),
        input.len()
    );
    (events, result)
}

// ---- a toy tree: fixed head (tag 1), leaves (tag 2), container (tag 3) ----

const HEAD: Record = Record {
    name: "head",
    fields: &[
        Field::u8("len", Check::Any),
        Field::u8("tag", Check::Any),
        Field::u16le("total", Check::Any),
        Field::u8("leaves", Check::Any),
    ],
    rules: &[],
};
const LEAF: Record = Record {
    name: "leaf",
    fields: &[
        Field::u8("len", Check::Any),
        Field::u8("tag", Check::Any),
        Field::u8("id", Check::Any),
    ],
    rules: &[],
};
const BOX: Record = Record {
    name: "box",
    fields: &[Field::u8("len", Check::Any), Field::u8("tag", Check::Any)],
    rules: &[],
};

pub const TREE: TlvSchema = TlvSchema {
    framing: Framing {
        tag_at: 1,
        len_at: 0,
        len_width: 1,
        len_endian: Endian::Little,
        header: 2,
        len_includes_header: true,
    },
    tags: &[
        TagSpec {
            tag: 1,
            record: &HEAD,
            parents: &[],
            allow_extra: false,
            container: None,
        },
        TagSpec {
            tag: 2,
            record: &LEAF,
            parents: &[1, 3],
            allow_extra: true,
            container: None,
        },
        TagSpec {
            tag: 3,
            record: &BOX,
            parents: &[],
            allow_extra: false,
            container: Some(2),
        },
    ],
    keep_unknown: true,
    rules: &[
        TreeRule::Root(1),
        TreeRule::TotalLength { tag: 1, field: 2 },
        TreeRule::ChildCount {
            tag: 1,
            field: 3,
            child: 2,
            distinct_by: None,
        },
        TreeRule::Unique { tag: 2, field: 2 },
    ],
    max_nodes: 64,
    max_depth: 6,
};

/// head, two leaves (one longer than its layout), one unknown record.
pub const TREE_BYTES: &[u8] = &[
    5, 1, 16, 0, 2, //
    3, 2, 10, //
    4, 2, 11, 0xEE, //
    4, 0x24, 1, 2,
];
