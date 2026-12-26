//! The command table, the order of a job, and the media table. All data.

use command_stream::order::{Action, Order, Transition};
use command_stream::record::{Check, Field, Record};
use command_stream::stream::{Command, Limits, Payload, Table};

pub const INVALIDATE: u16 = 1;
pub const INITIALIZE: u16 = 2;
pub const STATUS_REQUEST: u16 = 3;
pub const SWITCH_MODE: u16 = 4;
pub const NOTIFY_MODE: u16 = 5;
pub const PRINT_INFO: u16 = 6;
pub const VARIOUS_MODE: u16 = 7;
pub const CUT_EVERY: u16 = 8;
pub const EXPANDED_MODE: u16 = 9;
pub const MARGIN: u16 = 10;
pub const COMPRESSION: u16 = 11;
pub const ZERO_LINE: u16 = 12;
pub const RASTER_LINE: u16 = 13;
pub const PRINT: u16 = 14;
pub const PRINT_FEED: u16 = 15;

/// Bytes in one raster line of a 720-pin head.
pub const LINE_BYTES: usize = 90;

const NONE: Record = Record {
    name: "none",
    fields: &[],
    rules: &[],
};

macro_rules! one {
    ($name:ident, $field:expr) => {
        const $name: Record = Record {
            name: stringify!($name),
            fields: &[$field],
            rules: &[],
        };
    };
}

one!(MODE, Field::u8("mode", Check::Range(1, 1)));
one!(NOTIFY, Field::u8("notify", Check::Range(0, 1)));
one!(
    VARIOUS,
    Field::u8(
        "flags",
        Check::Bits {
            defined: 0x40,
            nonzero: 0
        }
    )
);
one!(EVERY, Field::u8("pages", Check::Range(1, 255)));
one!(
    EXPANDED,
    Field::u8(
        "flags",
        Check::Bits {
            defined: 0x49,
            nonzero: 0
        }
    )
);
one!(DOTS, Field::u16le("dots", Check::Any));
one!(COMPRESS, Field::u8("mode", Check::Any));
one!(COUNT, Field::u8("length", Check::Any));

/// The ten bytes of print information. Field indices are used by the rules.
pub const INFO: Record = Record {
    name: "print-info",
    fields: &[
        Field::u8(
            "valid",
            Check::Bits {
                defined: 0xCE,
                nonzero: 0,
            },
        ),
        Field::u8(
            "media",
            Check::Enum(&[
                (0x00, "none"),
                (0x0A, "continuous"),
                (0x0B, "die-cut"),
                (0x4A, "continuous"),
                (0x4B, "die-cut"),
            ]),
        ),
        Field::u8("width_mm", Check::Any),
        Field::u8("length_mm", Check::Any),
        Field::u32le("lines", Check::Any),
        Field::u8("page", Check::Range(0, 1)),
        Field::u8("zero", Check::Zero),
    ],
    rules: &[],
};

macro_rules! command {
    ($id:ident, $name:literal, $prefix:expr, $fields:ident, $payload:expr) => {
        Command {
            id: $id,
            name: $name,
            prefix: $prefix,
            fields: &$fields,
            payload: $payload,
        }
    };
}

/// The language.
pub const TABLE: Table = Table {
    commands: &[
        command!(INVALIDATE, "Invalidate", b"\x00", NONE, Payload::Repeat),
        command!(INITIALIZE, "Initialize", b"\x1b@", NONE, Payload::None),
        command!(
            STATUS_REQUEST,
            "StatusRequest",
            b"\x1biS",
            NONE,
            Payload::None
        ),
        command!(SWITCH_MODE, "SwitchMode", b"\x1bia", MODE, Payload::None),
        command!(NOTIFY_MODE, "NotifyMode", b"\x1bi!", NOTIFY, Payload::None),
        command!(PRINT_INFO, "PrintInfo", b"\x1biz", INFO, Payload::None),
        command!(
            VARIOUS_MODE,
            "VariousMode",
            b"\x1biM",
            VARIOUS,
            Payload::None
        ),
        command!(CUT_EVERY, "CutEvery", b"\x1biA", EVERY, Payload::None),
        command!(
            EXPANDED_MODE,
            "ExpandedMode",
            b"\x1biK",
            EXPANDED,
            Payload::None
        ),
        command!(MARGIN, "Margin", b"\x1bid", DOTS, Payload::None),
        command!(COMPRESSION, "Compression", b"M", COMPRESS, Payload::None),
        command!(ZERO_LINE, "ZeroLine", b"Z", NONE, Payload::None),
        command!(
            RASTER_LINE,
            "RasterLine",
            b"g\x00",
            COUNT,
            Payload::FromField(0)
        ),
        command!(PRINT, "Print", b"\x0c", NONE, Payload::None),
        command!(PRINT_FEED, "PrintFeed", b"\x1a", NONE, Payload::None),
    ],
};

/// No QL command is longer than a raster line with a 255-byte count.
pub const LIMITS: Limits = Limits {
    max_command_bytes: 272,
    max_payload_bytes: 255,
    max_nodes: 2_000_000,
    max_total_bytes: 256 * 1024 * 1024,
};

// States of the job order. Registers: 0 = declared lines, 1 = lines seen.
const START: u8 = 0;
const CLEARED: u8 = 1;
const READY: u8 = 2;
const RASTER: u8 = 3;
const INFOED: u8 = 4;
const VARIED: u8 = 5;
const CUTTING: u8 = 6;
const EXPANDED_SET: u8 = 7;
const MARGINED: u8 = 8;
const LINES: u8 = 9;
const DONE: u8 = 10;
const NEXT_PAGE: u8 = 11;

macro_rules! step {
    ($from:ident, $id:ident, $to:ident) => {
        step!($from, $id, $to, [])
    };
    ($from:ident, $id:ident, $to:ident, $actions:tt) => {
        Transition {
            from: $from,
            id: $id,
            to: $to,
            actions: &$actions,
        }
    };
}

pub static ORDER: Order = Order {
    start: START,
    accepting: &[DONE],
    transitions: &[
        step!(START, INVALIDATE, CLEARED),
        step!(CLEARED, INITIALIZE, READY),
        step!(READY, SWITCH_MODE, RASTER),
        step!(NEXT_PAGE, SWITCH_MODE, RASTER),
        step!(
            RASTER,
            PRINT_INFO,
            INFOED,
            [Action::Load { reg: 0, field: 4 }, Action::Clear(1)]
        ),
        step!(INFOED, VARIOUS_MODE, VARIED),
        step!(VARIED, CUT_EVERY, CUTTING),
        step!(VARIED, EXPANDED_MODE, EXPANDED_SET),
        step!(CUTTING, EXPANDED_MODE, EXPANDED_SET),
        step!(EXPANDED_SET, MARGIN, MARGINED),
        step!(MARGINED, RASTER_LINE, LINES, [Action::Count(1)]),
        step!(LINES, RASTER_LINE, LINES, [Action::Count(1)]),
        step!(LINES, PRINT, NEXT_PAGE, [Action::Require(0, 1)]),
        step!(LINES, PRINT_FEED, DONE, [Action::Require(0, 1)]),
    ],
};

/// `(right pins, print pins)` for a continuous tape width in millimetres.
/// Stream bit 0 is the most significant bit of the first byte of a line.
pub const fn media_pins(width_mm: u8) -> Option<(u16, u16)> {
    match width_mm {
        12 => Some((29, 106)),
        29 => Some((6, 306)),
        38 => Some((12, 413)),
        50 => Some((12, 554)),
        54 => Some((0, 590)),
        62 => Some((12, 696)),
        _ => None,
    }
}
