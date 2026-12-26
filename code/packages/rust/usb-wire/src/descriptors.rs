//! Standard descriptors, each a `Record`, and the trees they form.
//!
//! Read bytes from a device with [`parse_configuration`],
//! [`parse_configuration_tolerant`] or [`parse_other_speed`]. The schema
//! constants below describe the layouts (for listing and encoding); they want
//! exactly `wTotalLength` bytes and do not apply [`MAX_INTERFACES`].

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use command_stream::listing::Listing;

use command_stream::record::Endian;
use command_stream::record::{bytes_at, uint_at, BitField, Check, Field, Len, Record};
use command_stream::tlv::{Framing, TagSpec, TlvNode, TlvSchema, TreeRule};
use command_stream::{Error, ErrorKind};

pub const DEVICE_TYPE: u8 = 1;
pub const CONFIGURATION_TYPE: u8 = 2;
pub const STRING_TYPE: u8 = 3;
pub const INTERFACE_TYPE: u8 = 4;
pub const ENDPOINT_TYPE: u8 = 5;
pub const QUALIFIER_TYPE: u8 = 6;
pub const OTHER_SPEED_TYPE: u8 = 7;
pub const ASSOCIATION_TYPE: u8 = 11;
pub const BOS_TYPE: u8 = 15;
pub const CAPABILITY_TYPE: u8 = 16;

/// USB00's limits.
pub const MAX_CONFIGURATION: u64 = 4096;
/// Most interface descriptors (interfaces times alternate settings) in one
/// configuration.
pub const MAX_INTERFACES: usize = 64;

const fn len(n: u64) -> Field {
    Field::u8("bLength", Check::Range(n, n))
}

/// A longer record than the standard one is allowed; its length is at least this.
const fn at_least(n: u64) -> Field {
    Field::u8("bLength", Check::Range(n, 255))
}

const fn kind(t: &'static [u64]) -> Field {
    Field::u8("bDescriptorType", Check::OneOf(t))
}

const fn packet_size() -> Field {
    // 9 is USB 3's "two to the ninth".
    Field::u8("bMaxPacketSize0", Check::OneOf(&[8, 9, 16, 32, 64]))
}

pub const DEVICE: Record = Record {
    name: "device",
    fields: &[
        len(18),
        kind(&[1]),
        Field::u16le("bcdUSB", Check::Any),
        Field::u8("bDeviceClass", Check::Any),
        Field::u8("bDeviceSubClass", Check::Any),
        Field::u8("bDeviceProtocol", Check::Any),
        packet_size(),
        Field::u16le("idVendor", Check::Any),
        Field::u16le("idProduct", Check::Any),
        Field::u16le("bcdDevice", Check::Any),
        Field::u8("iManufacturer", Check::Any),
        Field::u8("iProduct", Check::Any),
        Field::u8("iSerialNumber", Check::Any),
        Field::u8("bNumConfigurations", Check::Range(1, 255)),
    ],
    rules: &[],
};

pub const QUALIFIER: Record = Record {
    name: "device-qualifier",
    fields: &[
        len(10),
        kind(&[6]),
        Field::u16le("bcdUSB", Check::Any),
        Field::u8("bDeviceClass", Check::Any),
        Field::u8("bDeviceSubClass", Check::Any),
        Field::u8("bDeviceProtocol", Check::Any),
        packet_size(),
        Field::u8("bNumConfigurations", Check::Any),
        Field::u8("bReserved", Check::Zero),
    ],
    rules: &[],
};

pub const CONFIG_HEADER: Record = Record {
    name: "configuration",
    fields: &[
        len(9),
        kind(&[2, 7]),
        Field::u16le("wTotalLength", Check::Range(9, MAX_CONFIGURATION)),
        Field::u8("bNumInterfaces", Check::Any),
        Field::u8("bConfigurationValue", Check::Any),
        Field::u8("iConfiguration", Check::Any),
        // Bit 7 is reserved and set; bits 4..0 are reserved and clear.
        Field::u8("bmAttributes", Check::OneOf(&[0x80, 0xA0, 0xC0, 0xE0])),
        Field::u8("bMaxPower", Check::Any),
    ],
    rules: &[],
};

pub const INTERFACE: Record = Record {
    name: "interface",
    fields: &[
        at_least(9),
        kind(&[4]),
        Field::u8("bInterfaceNumber", Check::Any),
        Field::u8("bAlternateSetting", Check::Any),
        Field::u8("bNumEndpoints", Check::Range(0, 30)),
        Field::u8(
            "bInterfaceClass",
            Check::Named(&[
                (3, "HID"),
                (7, "printer"),
                (8, "mass storage"),
                (255, "vendor"),
            ]),
        ),
        Field::u8("bInterfaceSubClass", Check::Any),
        Field::u8("bInterfaceProtocol", Check::Any),
        Field::u8("iInterface", Check::Any),
    ],
    rules: &[],
};

pub const ENDPOINT: Record = Record {
    name: "endpoint",
    fields: &[
        at_least(7),
        kind(&[5]),
        // Endpoint number 0 is the control pipe and is never described.
        Field::u8(
            "bEndpointAddress",
            Check::Bits {
                defined: 0x8F,
                nonzero: 0x0F,
            },
        )
        .with_bits(&[
            BitField {
                name: "number",
                shift: 0,
                width: 4,
            },
            BitField {
                name: "in",
                shift: 7,
                width: 1,
            },
        ]),
        Field::u8(
            "bmAttributes",
            Check::Bits {
                defined: 0x3F,
                nonzero: 0,
            },
        )
        .with_bits(&[BitField {
            name: "transfer",
            shift: 0,
            width: 2,
        }]),
        Field::u16le("wMaxPacketSize", Check::Range(1, 0x1FFF)),
        Field::u8("bInterval", Check::Any),
    ],
    rules: &[],
};

pub const ASSOCIATION: Record = Record {
    name: "interface-association",
    fields: &[
        len(8),
        kind(&[11]),
        Field::u8("bFirstInterface", Check::Any),
        Field::u8("bInterfaceCount", Check::Any),
        Field::u8("bFunctionClass", Check::Any),
        Field::u8("bFunctionSubClass", Check::Any),
        Field::u8("bFunctionProtocol", Check::Any),
        Field::u8("iFunction", Check::Any),
    ],
    rules: &[],
};

/// String descriptors are UTF-16LE; string 0 is a list of language ids.
///
/// Private: a serial number arrives as one of these, and the parsed values of
/// a record print their bytes. [`parse_string`] is the way in.
const STRING: Record = Record {
    name: "string",
    fields: &[at_least(2), kind(&[3]), Field::bytes("bString", Len::Rest)],
    rules: &[],
};

pub const BOS_HEADER: Record = Record {
    name: "bos",
    fields: &[
        len(5),
        kind(&[15]),
        Field::u16le("wTotalLength", Check::Range(5, MAX_CONFIGURATION)),
        Field::u8("bNumDeviceCaps", Check::Any),
    ],
    rules: &[],
};

const CAPABILITY: Record = Record {
    name: "device-capability",
    fields: &[
        at_least(3),
        kind(&[16]),
        Field::u8(
            "bDevCapabilityType",
            Check::Named(&[(2, "USB 2.0 extension"), (3, "SuperSpeed"), (5, "platform")]),
        ),
        Field::bytes("data", Len::Rest),
    ],
    rules: &[],
};

const FRAMING: Framing = Framing {
    tag_at: 1,
    len_at: 0,
    len_width: 1,
    len_endian: Endian::Little,
    header: 2,
    len_includes_header: true,
};

const fn tag(
    tag: u8,
    record: &'static Record,
    parents: &'static [u8],
    allow_extra: bool,
) -> TagSpec {
    TagSpec {
        tag,
        record,
        parents,
        allow_extra,
        container: None,
    }
}

const fn tags(root: u8) -> [TagSpec; 4] {
    [
        tag(root, &CONFIG_HEADER, &[], false),
        tag(
            INTERFACE_TYPE,
            &INTERFACE,
            &[CONFIGURATION_TYPE, OTHER_SPEED_TYPE],
            true,
        ),
        tag(ENDPOINT_TYPE, &ENDPOINT, &[INTERFACE_TYPE], true),
        tag(
            ASSOCIATION_TYPE,
            &ASSOCIATION,
            &[CONFIGURATION_TYPE, OTHER_SPEED_TYPE],
            false,
        ),
    ]
}

macro_rules! configuration {
    ($name:ident, $root:ident, $tags:ident, $rules:expr) => {
        pub const $name: Schema = Schema(&TlvSchema {
            framing: FRAMING,
            tags: &$tags,
            keep_unknown: true,
            rules: $rules,
            max_nodes: 256,
            max_depth: 3,
        });
    };
}

const CONFIG_TAGS: [TagSpec; 4] = tags(CONFIGURATION_TYPE);
const OTHER_TAGS: [TagSpec; 4] = tags(OTHER_SPEED_TYPE);

macro_rules! sound_rules {
    ($root:ident) => {
        &[
            TreeRule::Root($root),
            TreeRule::TotalLength {
                tag: $root,
                field: 2,
            },
            TreeRule::ChildCount {
                tag: $root,
                field: 3,
                child: INTERFACE_TYPE,
                distinct_by: Some(2),
            },
            TreeRule::ChildCount {
                tag: INTERFACE_TYPE,
                field: 4,
                child: ENDPOINT_TYPE,
                distinct_by: None,
            },
            TreeRule::Unique {
                tag: ENDPOINT_TYPE,
                field: 2,
            },
        ]
    };
}

// A whole configuration, as `GET_DESCRIPTOR(configuration)` returns it.
configuration!(
    CONFIGURATION,
    CONFIGURATION_TYPE,
    CONFIG_TAGS,
    sound_rules!(CONFIGURATION_TYPE)
);
// The same for the other speed.
configuration!(
    OTHER_SPEED,
    OTHER_SPEED_TYPE,
    OTHER_TAGS,
    sound_rules!(OTHER_SPEED_TYPE)
);
// For devices that miscount their interfaces or endpoints: the lengths are
// still enforced, the counts are not.
configuration!(
    TOLERANT,
    CONFIGURATION_TYPE,
    CONFIG_TAGS,
    &[
        TreeRule::Root(CONFIGURATION_TYPE),
        TreeRule::TotalLength {
            tag: CONFIGURATION_TYPE,
            field: 2
        },
        TreeRule::Unique {
            tag: ENDPOINT_TYPE,
            field: 2
        },
    ]
);

/// A binary device object store: a header and its capabilities.
pub const BOS: Schema = Schema(&TlvSchema {
    framing: FRAMING,
    tags: &[
        tag(BOS_TYPE, &BOS_HEADER, &[], false),
        tag(CAPABILITY_TYPE, &CAPABILITY, &[BOS_TYPE], false),
    ],
    // A BOS holds device capabilities and nothing else.
    keep_unknown: false,
    rules: &[
        TreeRule::Root(BOS_TYPE),
        TreeRule::TotalLength {
            tag: BOS_TYPE,
            field: 2,
        },
        TreeRule::ChildCount {
            tag: BOS_TYPE,
            field: 3,
            child: CAPABILITY_TYPE,
            distinct_by: None,
        },
    ],
    max_nodes: 64,
    max_depth: 1,
});

/// The records of a configuration or BOS, in input order.
///
/// Their bytes can identify one unit (a BOS container ID, a vendor's own
/// record), so `Debug` is the schema's listing, which shows byte runs by
/// length only. [`expose`](Tree::expose) is the only way to the records.
#[derive(Clone)]
pub struct Tree<'a> {
    nodes: Vec<TlvNode<'a>>,
    schema: &'static TlvSchema,
}

impl<'a> Tree<'a> {
    /// The records with their bytes. Think before logging them.
    pub fn expose(&self) -> &[TlvNode<'a>] {
        &self.nodes
    }

    /// How many records there are.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl PartialEq for Tree<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes
    }
}

impl Eq for Tree<'_> {}

impl fmt::Debug for Tree<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut listing = Listing::new(1 << 16);
        self.schema.describe(&self.nodes, &mut listing);
        f.write_str(listing.as_str())
    }
}

/// A tree layout. It wraps [`TlvSchema`] so that what is parsed is always a
/// [`Tree`].
#[derive(Clone, Copy)]
pub struct Schema(&'static TlvSchema);

impl Schema {
    /// Parses exactly `input`.
    pub fn parse<'a>(&self, input: &'a [u8]) -> Result<Tree<'a>, Error> {
        let nodes = self.0.parse(input)?;
        Ok(Tree {
            nodes,
            schema: self.0,
        })
    }

    pub fn encode(&self, tree: &Tree<'_>) -> Result<Vec<u8>, Error> {
        self.0.encode(&tree.nodes)
    }

    pub fn describe(&self, tree: &Tree<'_>, out: &mut Listing) {
        self.0.describe(&tree.nodes, out);
    }

    /// Is the table itself sound?
    pub fn check(&self) -> bool {
        self.0.check()
    }
}

/// `wTotalLength` from the first 9 bytes, to size the second request. Never
/// above [`MAX_CONFIGURATION`].
pub fn configuration_total_length(header: &[u8; 9]) -> Result<u16, Error> {
    let values = CONFIG_HEADER.parse_exact(header)?;
    uint_at(&values, 2)
        .and_then(|v| u16::try_from(v).ok())
        .ok_or(Error::new(2, ErrorKind::BadSchema))
}

/// The first `wTotalLength` bytes of `buffer`: a device, or a caller's larger
/// buffer, may hold more, and that is ignored. Fewer is [`ErrorKind::Truncated`].
fn configuration_prefix(buffer: &[u8]) -> Result<&[u8], Error> {
    let short = Error::new(command_stream::widen(buffer.len()), ErrorKind::Truncated);
    let header = buffer.first_chunk::<9>().ok_or(short)?;
    let total = usize::from(configuration_total_length(header)?);
    buffer.get(..total).ok_or(short)
}

/// Parses with `schema`, then applies the limit a schema cannot state.
fn parse_tree<'a>(schema: Schema, buffer: &'a [u8]) -> Result<Tree<'a>, Error> {
    let tree = schema.parse(configuration_prefix(buffer)?)?;
    let over = tree
        .nodes
        .iter()
        .filter(|n| n.tag == INTERFACE_TYPE)
        .nth(MAX_INTERFACES);
    match over {
        Some(n) => Err(Error::new(n.offset, ErrorKind::TooManyNodes)),
        None => Ok(tree),
    }
}

/// Two interface descriptors with one number and alternate setting would make
/// "the interface" ambiguous.
fn unambiguous(tree: Tree<'_>) -> Result<Tree<'_>, Error> {
    let mut seen = Vec::new();
    for node in tree.nodes.iter().filter(|n| n.tag == INTERFACE_TYPE) {
        let key = (uint_at(&node.values, 2), uint_at(&node.values, 3));
        if seen.contains(&key) {
            return Err(Error::new(node.offset, ErrorKind::Duplicate { field: 3 }));
        }
        seen.push(key);
    }
    Ok(tree)
}

/// A configuration as `GET_DESCRIPTOR(configuration)` returns it, with every
/// count checked.
pub fn parse_configuration(buffer: &[u8]) -> Result<Tree<'_>, Error> {
    parse_tree(CONFIGURATION, buffer).and_then(unambiguous)
}

/// [`parse_configuration`] for the other-speed descriptor.
pub fn parse_other_speed(buffer: &[u8]) -> Result<Tree<'_>, Error> {
    parse_tree(OTHER_SPEED, buffer).and_then(unambiguous)
}

/// For devices that miscount or repeat interfaces: lengths, field checks,
/// unique endpoint addresses and the size limits still hold.
pub fn parse_configuration_tolerant(buffer: &[u8]) -> Result<Tree<'_>, Error> {
    parse_tree(TOLERANT, buffer)
}

/// A binary device object store, exactly `wTotalLength` bytes.
pub fn parse_bos(bytes: &[u8]) -> Result<Tree<'_>, Error> {
    BOS.parse(bytes)
}

/// The text of a string descriptor. It may be the serial number, so `Debug`
/// shows only its length and there is no `Display`;
/// [`expose`](DescriptorString::expose) is the only way to read it.
#[derive(Clone, PartialEq, Eq)]
pub struct DescriptorString(String);

impl DescriptorString {
    /// The text itself. Think before logging the result.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DescriptorString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DescriptorString([{} bytes of text])", self.0.len())
    }
}

/// Parses a string descriptor. `bytes` must be exactly the descriptor.
/// Lone surrogates become U+FFFD.
pub fn parse_string(bytes: &[u8]) -> Result<DescriptorString, Error> {
    let values = STRING.parse_exact(bytes)?;
    let bad = Error::new(0, ErrorKind::BadLength);
    let declared = uint_at(&values, 0).ok_or(bad)?;
    let text = bytes_at(&values, 2).ok_or(bad)?;
    if declared != command_stream::widen(bytes.len()) || text.len() % 2 != 0 {
        return Err(bad);
    }
    let (pairs, _) = text.as_chunks::<2>();
    let units = pairs.iter().map(|&pair| u16::from_le_bytes(pair));
    Ok(DescriptorString(
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_string_record_is_sound() {
        assert!(super::STRING.check());
    }

    /// The tables are built by `const fn`s, which the compiler runs. Running
    /// them again here shows what they build.
    #[test]
    fn the_table_builders_make_the_tables() {
        use super::*;
        let ranges = |f: Field| match f.check {
            Check::Range(lo, hi) => (f.name, lo, hi),
            _ => (f.name, 0, 0),
        };
        assert_eq!(ranges(len(18)), ("bLength", 18, 18));
        assert_eq!(ranges(at_least(7)), ("bLength", 7, 255));
        assert!(matches!(kind(&[2, 7]).check, Check::OneOf([2, 7])));
        assert!(matches!(
            packet_size().check,
            Check::OneOf([8, 9, 16, 32, 64])
        ));
        for root in [CONFIGURATION_TYPE, OTHER_SPEED_TYPE] {
            let built = tags(root);
            assert_eq!(built.map(|t| t.tag), [root, 4, 5, 11]);
            assert_eq!(built.map(|t| t.allow_extra), [false, true, true, false]);
            assert!(built
                .iter()
                .all(|t| t.container.is_none() && t.record.check()));
        }
    }
}
