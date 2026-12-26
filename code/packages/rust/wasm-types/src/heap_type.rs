//! Heap types and their one binary encoding (issue #23661).
//!
//! # What a heap type is
//!
//! A reference type such as `(ref null $point)` or `(ref i31)` has two parts:
//! whether it may be null, and *what it points at*. The second part is the
//! **heap type**. It is either one of a small fixed set of **abstract** tiers
//! (`any`, `eq`, `func`, ...) or a **concrete** index into the module's type
//! section.
//!
//! # One number space for both: `s33`
//!
//! The WebAssembly binary format folds both cases into a single signed
//! 33-bit LEB128 number (`s33`). The sign says which case it is:
//!
//! ```text
//! value < 0   abstract heap type  (one byte, 0x69..=0x74)
//! value >= 0  type index          (0 ..= 2^32 - 1)
//! ```
//!
//! That is why the number is 33 bits wide: a type index is a `u32`, and one
//! more bit is needed for the sign.
//!
//! The trap is that signed LEB128 reads **bit 6** of the last byte as the
//! sign. `64` written as unsigned LEB128 is the single byte `0x40`, which as
//! `s33` means `-64`. So a type index of 64 needs a second byte:
//!
//! | index        | bytes                |
//! |--------------|----------------------|
//! | 0            | `00`                 |
//! | 63           | `3F`                 |
//! | 64           | `C0 00`              |
//! | 127          | `FF 00`              |
//! | 128          | `80 01`              |
//! | 2^32 - 1     | `FF FF FF FF 0F`     |
//!
//! # Source
//!
//! WebAssembly Core Specification 3.0, Binary Format, Types, "Heap Types" and
//! "Reference Types" (`WebAssembly/spec`,
//! `specification/wasm-3.0/5.2-binary.types.spectec`, grammars
//! `Babsheaptype`, `Bheaptype` and `Breftype`):
//!
//! ```text
//! Bheaptype ::= ht:Babsheaptype => ht
//!             | x:s33           => x      (if x >= 0)
//! Breftype  ::= 0x63 ht:Bheaptype => (ref null ht)
//!             | 0x64 ht:Bheaptype => (ref ht)
//!             | ht:Babsheaptype   => (ref null ht)
//! ```
//!
//! Every writer and every reader in this repository goes through this module,
//! so the two sides cannot drift apart.

use crate::ValueType;
use wasm_leb128::{decode_signed_bounded, encode_signed};

/// The prefix of a nullable reference type, `(ref null ht)`.
pub const REF_NULL_PREFIX: u8 = 0x63;

/// The prefix of a non-null reference type, `(ref ht)`.
pub const REF_PREFIX: u8 = 0x64;

/// The width of the signed number a heap type is written as.
const S33_BITS: u32 = 33;

/// The abstract heap types, `Babsheaptype`. Each is one byte on the wire.
///
/// ```text
/// byte  name        hierarchy       (bottom)
/// 0x6E  any         top of data     0x71 none
/// 0x6D  eq          under any
/// 0x6C  i31         under eq
/// 0x6B  struct      under eq
/// 0x6A  array       under eq
/// 0x70  func        functions       0x73 nofunc
/// 0x6F  extern      host values     0x72 noextern
/// 0x69  exn         exceptions      0x74 noexn
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AbstractHeapType {
    Any,
    Eq,
    I31,
    Struct,
    Array,
    Func,
    Extern,
    Exn,
    None,
    NoFunc,
    NoExtern,
    NoExn,
}

impl AbstractHeapType {
    /// Every abstract heap type, for exhaustive tests.
    pub const ALL: [AbstractHeapType; 12] = [
        Self::Any,
        Self::Eq,
        Self::I31,
        Self::Struct,
        Self::Array,
        Self::Func,
        Self::Extern,
        Self::Exn,
        Self::None,
        Self::NoFunc,
        Self::NoExtern,
        Self::NoExn,
    ];

    /// The single byte that stands for this heap type.
    pub const fn byte(self) -> u8 {
        match self {
            Self::NoExn => 0x74,
            Self::NoFunc => 0x73,
            Self::NoExtern => 0x72,
            Self::None => 0x71,
            Self::Func => 0x70,
            Self::Extern => 0x6F,
            Self::Any => 0x6E,
            Self::Eq => 0x6D,
            Self::I31 => 0x6C,
            Self::Struct => 0x6B,
            Self::Array => 0x6A,
            Self::Exn => 0x69,
        }
    }

    /// The inverse of [`Self::byte`]; `Option::None` for any other byte.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0x74 => Self::NoExn,
            0x73 => Self::NoFunc,
            0x72 => Self::NoExtern,
            0x71 => Self::None,
            0x70 => Self::Func,
            0x6F => Self::Extern,
            0x6E => Self::Any,
            0x6D => Self::Eq,
            0x6C => Self::I31,
            0x6B => Self::Struct,
            0x6A => Self::Array,
            0x69 => Self::Exn,
            _ => return Option::None,
        })
    }

    /// The [`ValueType`] for `(ref null <self>)`, which the binary format also
    /// lets a writer abbreviate to the single byte [`Self::byte`].
    pub const fn nullable_value_type(self) -> ValueType {
        match self {
            Self::Any => ValueType::Anyref,
            Self::Eq => ValueType::Eqref,
            Self::I31 => ValueType::I31ref,
            Self::Struct => ValueType::StructRefAny,
            Self::Array => ValueType::ArrayRefAny,
            Self::Func => ValueType::Funcref,
            Self::Extern => ValueType::Externref,
            Self::Exn => ValueType::Exnref,
            Self::None => ValueType::NullRef,
            Self::NoFunc => ValueType::NullFuncref,
            Self::NoExtern => ValueType::NullExternref,
            Self::NoExn => ValueType::NullExnref,
        }
    }

    /// The [`ValueType`] for `(ref <self>)`. This repository models only two
    /// non-null abstract reference types, so the rest are `Option::None` and a
    /// reader must reject them instead of guessing.
    pub const fn non_null_value_type(self) -> Option<ValueType> {
        match self {
            Self::Any => Some(ValueType::NonNullAnyref),
            Self::Array => Some(ValueType::NonNullArrayAny),
            _ => Option::None,
        }
    }
}

/// A decoded heap type, `Bheaptype`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeapType {
    /// One of the fixed tiers; a negative `s33` on the wire.
    Abstract(AbstractHeapType),
    /// An index into the type section; a non-negative `s33` on the wire.
    Concrete(u32),
}

/// Why bytes are not a heap type. `offset` is where the heap type starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeapTypeError {
    /// Not a valid `s33`: it ran out of bytes, used more than five, or the
    /// unused bits of the fifth byte do not repeat the sign bit.
    Malformed { offset: usize, cause: String },
    /// A single byte with the sign bit set that names no abstract heap type.
    UnknownAbstract { offset: usize, byte: u8 },
    /// A negative number spread over several bytes. Abstract heap types are
    /// literal single bytes in the grammar, and type indices are not negative.
    NegativeIndex { offset: usize, value: i64 },
}

impl std::fmt::Display for HeapTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed { offset, cause } => {
                write!(f, "malformed heap type at offset {offset}: {cause}")
            }
            Self::UnknownAbstract { offset, byte } => {
                write!(f, "unknown abstract heap type byte 0x{byte:02X} at offset {offset}")
            }
            Self::NegativeIndex { offset, value } => {
                write!(f, "negative heap type index {value} at offset {offset}")
            }
        }
    }
}

impl std::error::Error for HeapTypeError {}

impl HeapType {
    /// The bytes of this heap type: one literal byte for an abstract type,
    /// the shortest signed LEB128 for an index.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Abstract(a) => vec![a.byte()],
            Self::Concrete(index) => encode_signed(i64::from(*index)),
        }
    }

    /// Read a heap type starting at `data[offset]`, returning it with the
    /// number of bytes it occupied.
    ///
    /// ```
    /// use wasm_types::{AbstractHeapType, HeapType};
    /// assert_eq!(HeapType::decode(&[0xC0, 0x00], 0), Ok((HeapType::Concrete(64), 2)));
    /// assert_eq!(
    ///     HeapType::decode(&[0x6E], 0),
    ///     Ok((HeapType::Abstract(AbstractHeapType::Any), 1))
    /// );
    /// assert!(HeapType::decode(&[0x40], 0).is_err()); // s33 -64: no such type
    /// ```
    pub fn decode(data: &[u8], offset: usize) -> Result<(Self, usize), HeapTypeError> {
        // A last byte (bit 7 clear) with the sign bit (bit 6) set, at the very
        // start, is a one-byte negative number: an abstract heap type.
        if let Some(&byte) = data.get(offset) {
            if byte & 0xC0 == 0x40 {
                return AbstractHeapType::from_byte(byte)
                    .map(|a| (Self::Abstract(a), 1))
                    .ok_or(HeapTypeError::UnknownAbstract { offset, byte });
            }
        }
        let (value, size) = decode_signed_bounded(data, offset, S33_BITS)
            .map_err(|e| HeapTypeError::Malformed { offset, cause: e.message })?;
        // A non-negative s33 is at most 2^32 - 1, so `try_from` fails only for
        // negative values.
        u32::try_from(value)
            .map(|index| (Self::Concrete(index), size))
            .map_err(|_| HeapTypeError::NegativeIndex { offset, value })
    }

    /// The [`ValueType`] for a reference to this heap type.
    ///
    /// A concrete index alone does not say whether it names a function,
    /// struct or array type, so the caller supplies that through `concrete`
    /// (arguments: index, nullable). Returns `Option::None` for a non-null
    /// abstract type this repository has no `ValueType` for.
    pub fn to_value_type(
        self,
        nullable: bool,
        concrete: impl FnOnce(u32, bool) -> ValueType,
    ) -> Option<ValueType> {
        match self {
            Self::Concrete(index) => Some(concrete(index, nullable)),
            Self::Abstract(a) if nullable => Some(a.nullable_value_type()),
            Self::Abstract(a) => a.non_null_value_type(),
        }
    }
}
