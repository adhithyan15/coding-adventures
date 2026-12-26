//! The 8-byte SETUP packet that starts every control transfer.
//!
//! ```text
//!   byte 0         byte 1     bytes 2..4   bytes 4..6   bytes 6..8
//!   bmRequestType  bRequest   wValue le    wIndex le    wLength le
//!   |dir|type|recipient|
//!     7   6 5    4..0
//! ```

use command_stream::record::{BitField, Check, Field, Record, Value};
use command_stream::{Error, ErrorKind};

pub const SETUP: Record = Record {
    name: "setup",
    fields: &[
        Field::u8("bmRequestType", Check::Any).with_bits(&[
            BitField {
                name: "recipient",
                shift: 0,
                width: 5,
            },
            BitField {
                name: "type",
                shift: 5,
                width: 2,
            },
            BitField {
                name: "in",
                shift: 7,
                width: 1,
            },
        ]),
        Field::u8(
            "bRequest",
            Check::Named(&[
                (0, "GET_STATUS"),
                (1, "CLEAR_FEATURE"),
                (3, "SET_FEATURE"),
                (5, "SET_ADDRESS"),
                (6, "GET_DESCRIPTOR"),
                (8, "GET_CONFIGURATION"),
                (9, "SET_CONFIGURATION"),
                (10, "GET_INTERFACE"),
                (11, "SET_INTERFACE"),
            ]),
        ),
        Field::u16le("wValue", Check::Any),
        Field::u16le("wIndex", Check::Any),
        Field::u16le("wLength", Check::Any),
    ],
    rules: &[],
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SetupPacket {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

impl SetupPacket {
    /// Every 8-byte string is a SETUP packet, so this cannot fail.
    pub fn from_bytes(b: [u8; 8]) -> Self {
        let [t, r, v0, v1, i0, i1, l0, l1] = b;
        SetupPacket {
            bm_request_type: t,
            b_request: r,
            w_value: u16::from_le_bytes([v0, v1]),
            w_index: u16::from_le_bytes([i0, i1]),
            w_length: u16::from_le_bytes([l0, l1]),
        }
    }

    pub fn to_bytes(self) -> [u8; 8] {
        let [v0, v1] = self.w_value.to_le_bytes();
        let [i0, i1] = self.w_index.to_le_bytes();
        let [l0, l1] = self.w_length.to_le_bytes();
        [self.bm_request_type, self.b_request, v0, v1, i0, i1, l0, l1]
    }

    /// Parses through the schema; exactly 8 bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        SETUP.parse_exact(bytes)?;
        // The schema accepts exactly 8 bytes, so this always converts.
        let eight = bytes
            .first_chunk()
            .ok_or(Error::new(0, ErrorKind::BadSchema));
        eight.map(|&b| Self::from_bytes(b))
    }

    pub fn values(self) -> [Value<'static>; 5] {
        [
            Value::Uint(self.bm_request_type.into()),
            Value::Uint(self.b_request.into()),
            Value::Uint(self.w_value.into()),
            Value::Uint(self.w_index.into()),
            Value::Uint(self.w_length.into()),
        ]
    }

    /// Data flows from the device to the host.
    pub fn is_in(self) -> bool {
        self.bm_request_type & 0x80 != 0
    }

    /// `GET_DESCRIPTOR`: the descriptor type in the high byte of `wValue`.
    pub fn get_descriptor(kind: u8, index: u8, language: u16, length: u16) -> Self {
        SetupPacket {
            bm_request_type: 0x80,
            b_request: 6,
            w_value: u16::from_be_bytes([kind, index]),
            w_index: language,
            w_length: length,
        }
    }

    /// The printer class's `GET_DEVICE_ID` (USB03).
    pub fn get_device_id(configuration: u8, interface: u8, alternate: u8, length: u16) -> Self {
        SetupPacket {
            bm_request_type: 0xA1,
            b_request: 0,
            w_value: configuration.into(),
            w_index: u16::from_be_bytes([interface, alternate]),
            w_length: length,
        }
    }
}
