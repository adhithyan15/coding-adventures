//! The field encoding of section 5.3.
//!
//! ```text
//!   +-----+----------------+------------------+
//!   | tag | length (u16 BE)| value            |   repeated, tags ascending
//!   +-----+----------------+------------------+
//! ```
//!
//! [`parse`] takes a body apart into the fields its caller knows. [`Writer`]
//! puts one together into a buffer the caller owns. Neither allocates.

use crate::CodecError;

/// The most fields in one body, unknown optional ones included.
pub const MAX_FIELDS: usize = 32;

/// Tags from here up are optional: an unknown one is skipped.
const FIRST_OPTIONAL_TAG: u8 = 0x80;

/// A value read from bytes, and how many unknown optional fields were passed
/// over. Only when `skipped` is zero is re-encoding `value` promised to give
/// the bytes that were read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decoded<T> {
    /// The value.
    pub value: T,
    /// Unknown optional fields that were skipped.
    pub skipped: u8,
}

/// The known fields of a body, in the order of `known`, `None` where absent.
///
/// Every length is checked against what remains before a byte of the value is
/// looked at, and nothing is allocated.
pub(crate) fn parse<const N: usize>(
    body: &[u8],
    known: [u8; N],
) -> Result<Decoded<[Option<&[u8]>; N]>, CodecError> {
    let mut found = [None; N];
    let mut skipped = 0u8;
    let mut rest = body;
    let mut previous: Option<u8> = None;
    let mut fields = 0;
    while !rest.is_empty() {
        fields += 1;
        if (fields > MAX_FIELDS) & !flawed!(values_unchecked) {
            return Err(CodecError::Malformed);
        }
        let [tag, high, low, after @ ..] = rest else {
            return Err(CodecError::Malformed);
        };
        let ascending = previous.is_none_or(|p| *tag > p);
        if (!ascending) & !flawed!(accepts_unordered_tags) {
            return Err(CodecError::Malformed);
        }
        previous = Some(*tag);
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let fits = length <= after.len();
        if (!fits) & !flawed!(trusts_a_length) {
            return Err(CodecError::Malformed);
        }
        let (value, next) = after.split_at(length);
        rest = next;
        match known.iter().position(|k| k == tag) {
            Some(at) => found[at] = Some(value),
            None => {
                let optional = (*tag >= FIRST_OPTIONAL_TAG) | flawed!(unknown_is_optional);
                if !optional {
                    return Err(CodecError::Malformed);
                }
                skipped = skipped.saturating_add(1);
            }
        }
    }
    Ok(Decoded {
        value: found,
        skipped,
    })
}

/// A field that must be there (rule 8).
pub(crate) fn required(field: Option<&[u8]>) -> Result<&[u8], CodecError> {
    field.ok_or(CodecError::Malformed)
}

/// A field of exactly `N` bytes.
pub(crate) fn fixed<const N: usize>(field: Option<&[u8]>) -> Result<&[u8; N], CodecError> {
    required(field)?
        .try_into()
        .map_err(|_| CodecError::Malformed)
}

/// A one-byte integer.
pub(crate) fn byte(field: Option<&[u8]>) -> Result<u8, CodecError> {
    fixed::<1>(field).map(|b| b[0])
}

/// A two-byte big-endian integer.
pub(crate) fn short(field: Option<&[u8]>) -> Result<u16, CodecError> {
    fixed::<2>(field).map(|b| u16::from_be_bytes(*b))
}

/// A four-byte big-endian integer.
pub(crate) fn word(field: Option<&[u8]>) -> Result<u32, CodecError> {
    fixed::<4>(field).map(|b| u32::from_be_bytes(*b))
}

/// Writes a message into the caller's buffer, never past its end.
pub(crate) struct Writer<'b> {
    out: &'b mut [u8],
    at: usize,
}

impl<'b> Writer<'b> {
    pub(crate) fn new(out: &'b mut [u8]) -> Self {
        Self { out, at: 0 }
    }

    /// Append bytes as they are.
    pub(crate) fn raw(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        let end = self.at + bytes.len();
        self.out
            .get_mut(self.at..end)
            .ok_or(CodecError::BufferTooSmall)?
            .copy_from_slice(bytes);
        self.at = end;
        Ok(())
    }

    /// Append one field. Values here are bounded well below `u16::MAX` by the
    /// checks of the record that holds them.
    pub(crate) fn field(&mut self, tag: u8, value: &[u8]) -> Result<(), CodecError> {
        let length = u16::try_from(value.len()).map_err(|_| CodecError::TooLarge)?;
        self.raw(&[tag])?;
        self.raw(&length.to_be_bytes())?;
        self.raw(value)
    }

    /// How many bytes have been written.
    pub(crate) fn len(&self) -> usize {
        self.at
    }
}
