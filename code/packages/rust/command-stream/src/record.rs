//! Records: a layout written as data.
//!
//! ```text
//!   offset 0      1      2..4        4..4+n
//!          [type] [n]    [u16 le]    [n bytes]
//!           ^      ^                  ^
//!           |      +------------------+  Len::Field(1)
//!           Check::OneOf
//! ```
//!
//! Parsing has two steps kept apart on purpose: *layout* (which bytes are which
//! field) and *checks* (is each value allowed). A capture-analysis tool wants
//! the first without the second; a validator wants both.

use alloc::vec::Vec;
use core::fmt::Write;

use crate::listing::Listing;
use crate::{widen, Error, ErrorKind};

/// Byte order of a multi-byte integer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Endian {
    Little,
    Big,
}

/// How long a byte run is.
#[derive(Clone, Copy, Debug)]
pub enum Len {
    Fixed(u16),
    /// The value of an earlier integer field.
    Field(u8),
    /// Everything left in the record. Only as the last field.
    Rest,
}

/// The shape of one field.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// An unsigned integer of 1 to 8 bytes.
    Uint {
        width: u8,
        endian: Endian,
    },
    Bytes(Len),
    /// `count` (an earlier integer field) repetitions of a flat record.
    Array {
        count: u8,
        item: &'static Record,
    },
}

/// Which values an integer field may hold.
#[derive(Clone, Copy, Debug)]
pub enum Check {
    Any,
    /// Inclusive. A constant is `Range(c, c)`.
    Range(u64, u64),
    OneOf(&'static [u64]),
    /// Only the bits in `defined` may be set; if `nonzero` is not 0, at least
    /// one of its bits must be.
    Bits {
        defined: u64,
        nonzero: u64,
    },
    /// Reserved: must be zero.
    Zero,
    /// A closed enumeration: only the listed values.
    Enum(&'static [(u64, &'static str)]),
    /// An open enumeration: the names are for listings, any value parses.
    Named(&'static [(u64, &'static str)]),
}

/// A named run of bits inside an integer field.
#[derive(Clone, Copy, Debug)]
pub struct BitField {
    pub name: &'static str,
    pub shift: u8,
    pub width: u8,
}

impl BitField {
    /// The bit field's value. Out-of-range shifts give 0.
    pub fn get(self, value: u64) -> u64 {
        let mask = 1u64
            .checked_shl(u32::from(self.width))
            .map_or(u64::MAX, |bit| bit.saturating_sub(1));
        value.checked_shr(u32::from(self.shift)).unwrap_or(0) & mask
    }
}

/// One field of a record.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    /// Applies to integer fields only.
    pub check: Check,
    pub bits: &'static [BitField],
}

impl Field {
    pub const fn uint(name: &'static str, width: u8, endian: Endian, check: Check) -> Self {
        Field {
            name,
            kind: Kind::Uint { width, endian },
            check,
            bits: &[],
        }
    }
    pub const fn u8(name: &'static str, check: Check) -> Self {
        Self::uint(name, 1, Endian::Little, check)
    }
    pub const fn u16le(name: &'static str, check: Check) -> Self {
        Self::uint(name, 2, Endian::Little, check)
    }
    pub const fn u32le(name: &'static str, check: Check) -> Self {
        Self::uint(name, 4, Endian::Little, check)
    }
    pub const fn u16be(name: &'static str, check: Check) -> Self {
        Self::uint(name, 2, Endian::Big, check)
    }
    pub const fn bytes(name: &'static str, len: Len) -> Self {
        Field {
            name,
            kind: Kind::Bytes(len),
            check: Check::Any,
            bits: &[],
        }
    }
    pub const fn array(name: &'static str, count: u8, item: &'static Record) -> Self {
        Field {
            name,
            kind: Kind::Array { count, item },
            check: Check::Any,
            bits: &[],
        }
    }
    pub const fn with_bits(mut self, bits: &'static [BitField]) -> Self {
        self.bits = bits;
        self
    }
}

/// A rule between two integer fields of one record.
#[derive(Clone, Copy, Debug)]
pub enum Rule {
    Equal(u8, u8),
    /// `first <= second`.
    AtMost(u8, u8),
}

/// A parsed field. Byte runs borrow from the input.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Value<'a> {
    Uint(u64),
    Bytes(&'a [u8]),
    Array(Vec<Vec<Value<'a>>>),
}

/// The integer at `index`, if there is one.
pub fn uint_at(values: &[Value<'_>], index: u8) -> Option<u64> {
    match values.get(usize::from(index)) {
        Some(Value::Uint(v)) => Some(*v),
        _ => None,
    }
}

/// The byte run at `index`, if there is one.
pub fn bytes_at<'a>(values: &[Value<'a>], index: u8) -> Option<&'a [u8]> {
    match values.get(usize::from(index)) {
        Some(Value::Bytes(b)) => Some(b),
        _ => None,
    }
}

/// The largest number of items any array may hold.
pub const MAX_ITEMS: usize = 4096;

/// A layout.
#[derive(Clone, Copy, Debug)]
pub struct Record {
    pub name: &'static str,
    pub fields: &'static [Field],
    pub rules: &'static [Rule],
}

/// Takes `n` bytes from the front of `input[*pos..]`.
fn take<'a>(input: &'a [u8], pos: &mut usize, n: usize, base: u64) -> Result<&'a [u8], Error> {
    let short = Error::new(
        base.saturating_add(widen(input.len())),
        ErrorKind::Truncated,
    );
    let end = pos.checked_add(n).ok_or(short)?;
    let taken = input.get(*pos..end).ok_or(short)?;
    *pos = end;
    Ok(taken)
}

fn read_uint(bytes: &[u8], endian: Endian) -> u64 {
    let fold = |acc: u64, &b: &u8| (acc << 8) | u64::from(b);
    match endian {
        Endian::Big => bytes.iter().fold(0, fold),
        Endian::Little => bytes.iter().rev().fold(0, fold),
    }
}

fn write_uint(out: &mut Vec<u8>, v: u64, width: u8, endian: Endian) -> Result<(), Error> {
    let bad = Error::new(widen(out.len()), ErrorKind::BadInput);
    let width = usize::from(width);
    let all = v.to_le_bytes();
    let (low, high) = (all.get(..width).ok_or(bad)?, all.get(width..).ok_or(bad)?);
    if high.iter().any(|&b| b != 0) {
        return Err(bad); // the value does not fit the field
    }
    match endian {
        Endian::Little => out.extend_from_slice(low),
        Endian::Big => out.extend(low.iter().rev()),
    }
    Ok(())
}

impl Check {
    /// `Ok` if `v` is allowed, else the kind of failure for field `field`.
    fn test(self, v: u64, field: u8) -> Result<(), ErrorKind> {
        let ok = match self {
            Check::Any | Check::Named(_) => true,
            Check::Range(lo, hi) => lo <= v && v <= hi,
            Check::OneOf(list) => list.contains(&v),
            Check::Bits { defined, nonzero } => {
                v & !defined == 0 && (nonzero == 0 || v & nonzero != 0)
            }
            Check::Zero if v != 0 => return Err(ErrorKind::Reserved { field }),
            Check::Zero => true,
            Check::Enum(list) => list.iter().any(|&(x, _)| x == v),
        };
        if ok {
            Ok(())
        } else {
            Err(ErrorKind::BadValue { field })
        }
    }

    fn name_of(self, v: u64) -> Option<&'static str> {
        match self {
            Check::Enum(list) | Check::Named(list) => {
                list.iter().find(|&&(x, _)| x == v).map(|&(_, n)| n)
            }
            _ => None,
        }
    }
}

impl Record {
    /// The record's size when it does not depend on its contents.
    pub fn fixed_len(&self) -> Option<usize> {
        self.fields.iter().try_fold(0usize, |sum, f| match f.kind {
            Kind::Uint { width, .. } => sum.checked_add(usize::from(width)),
            Kind::Bytes(Len::Fixed(n)) => sum.checked_add(usize::from(n)),
            _ => None,
        })
    }

    /// Is the table itself sound? Tests call this for every schema.
    pub fn check(&self) -> bool {
        self.check_as(false)
    }

    fn check_as(&self, item: bool) -> bool {
        let is_uint = |index: u8, before: usize| {
            usize::from(index) < before
                && matches!(
                    self.fields.get(usize::from(index)).map(|f| f.kind),
                    Some(Kind::Uint { .. })
                )
        };
        let n = self.fields.len();
        n <= 64
            && self.fields.iter().enumerate().all(|(i, f)| match f.kind {
                Kind::Uint { width, .. } => (1..=8).contains(&width),
                Kind::Bytes(Len::Fixed(_)) => true,
                Kind::Bytes(Len::Field(x)) => is_uint(x, i),
                // Only the last field of a top-level record can take the rest.
                Kind::Bytes(Len::Rest) => !item && i.saturating_add(1) == n,
                Kind::Array {
                    count,
                    item: record,
                } => {
                    // Flat items only, so the parser never recurses, and each
                    // item must take at least one byte.
                    !item
                        && is_uint(count, i)
                        && record.is_flat()
                        && record.min_len() > 0
                        && record.check_as(true)
                }
            })
            && self.rules.iter().all(|r| match *r {
                Rule::Equal(a, b) | Rule::AtMost(a, b) => is_uint(a, n) && is_uint(b, n),
            })
    }

    fn is_flat(&self) -> bool {
        !self
            .fields
            .iter()
            .any(|f| matches!(f.kind, Kind::Array { .. }))
    }

    /// The fewest bytes a value of this record can take.
    fn min_len(&self) -> usize {
        self.fields.iter().fold(0usize, |sum, f| {
            sum.saturating_add(match f.kind {
                Kind::Uint { width, .. } => usize::from(width),
                Kind::Bytes(Len::Fixed(n)) => usize::from(n),
                _ => 0,
            })
        })
    }

    /// One field that is not an array.
    fn scalar<'a>(
        field: &Field,
        values: &[Value<'a>],
        input: &'a [u8],
        pos: &mut usize,
        base: u64,
    ) -> Result<Value<'a>, Error> {
        let bad = Error::new(base, ErrorKind::BadSchema);
        match field.kind {
            Kind::Uint { width, endian } => {
                let bytes = take(input, pos, usize::from(width), base)?;
                Ok(Value::Uint(read_uint(bytes, endian)))
            }
            Kind::Bytes(len) => {
                let n = match len {
                    Len::Fixed(n) => usize::from(n),
                    Len::Field(x) => {
                        let declared = uint_at(values, x).ok_or(bad)?;
                        usize::try_from(declared).map_err(|_| {
                            Error::new(base.saturating_add(widen(*pos)), ErrorKind::Truncated)
                        })?
                    }
                    Len::Rest => input.len().saturating_sub(*pos),
                };
                Ok(Value::Bytes(take(input, pos, n, base)?))
            }
            Kind::Array { .. } => Err(bad),
        }
    }

    /// Layout only: splits the front of `input` into fields and returns how
    /// many bytes they took. `base` is added to error offsets. No values are
    /// checked, so follow with [`Record::validate`] for untrusted input.
    pub fn split<'a>(&self, input: &'a [u8], base: u64) -> Result<(Vec<Value<'a>>, usize), Error> {
        let mut pos = 0usize;
        let mut values = Vec::new();
        for field in self.fields {
            let value = if let Kind::Array { count, item } = field.kind {
                let declared =
                    uint_at(&values, count).ok_or(Error::new(base, ErrorKind::BadSchema))?;
                let at = base.saturating_add(widen(pos));
                // Never trust a count: it must fit both the item limit and the
                // bytes actually present before anything is allocated.
                let room = input
                    .len()
                    .saturating_sub(pos)
                    .checked_div(item.min_len())
                    .ok_or(Error::new(base, ErrorKind::BadSchema))?;
                let count = usize::try_from(declared)
                    .ok()
                    .filter(|&n| n <= MAX_ITEMS)
                    .ok_or(Error::new(
                        at,
                        ErrorKind::LengthTooLarge {
                            declared,
                            max: widen(MAX_ITEMS),
                        },
                    ))?;
                if count > room {
                    return Err(Error::new(
                        base.saturating_add(widen(input.len())),
                        ErrorKind::Truncated,
                    ));
                }
                let mut items = Vec::new();
                for _ in 0..count {
                    let mut one = Vec::new();
                    for f in item.fields {
                        one.push(Self::scalar(f, &one, input, &mut pos, base)?);
                    }
                    items.push(one);
                }
                Value::Array(items)
            } else {
                Self::scalar(field, &values, input, &mut pos, base)?
            };
            values.push(value);
        }
        Ok((values, pos))
    }

    /// Offset of field `index` within a record holding `values`.
    fn offset_of(&self, values: &[Value<'_>], index: u8) -> u64 {
        self.fields
            .iter()
            .zip(values)
            .take(usize::from(index))
            .fold(0u64, |sum, (f, v)| {
                sum.saturating_add(match (f.kind, v) {
                    (Kind::Uint { width, .. }, _) => u64::from(width),
                    (_, Value::Bytes(b)) => widen(b.len()),
                    (Kind::Array { item, .. }, Value::Array(items)) => items
                        .iter()
                        .flat_map(|one| item.fields.iter().zip(one))
                        .fold(0u64, |s, (f, v)| {
                            s.saturating_add(match (f.kind, v) {
                                (Kind::Uint { width, .. }, _) => u64::from(width),
                                (_, Value::Bytes(b)) => widen(b.len()),
                                _ => 0,
                            })
                        }),
                    _ => 0,
                })
            })
    }

    /// Checks every value and rule.
    pub fn validate(&self, values: &[Value<'_>], base: u64) -> Result<(), Error> {
        let fail =
            |index: u8, kind| Error::new(base.saturating_add(self.offset_of(values, index)), kind);
        for (index, (field, value)) in (0u8..).zip(self.fields.iter().zip(values)) {
            match (field.kind, value) {
                (Kind::Uint { .. }, Value::Uint(v)) => {
                    field.check.test(*v, index).map_err(|k| fail(index, k))?;
                }
                (Kind::Array { item, .. }, Value::Array(items)) => {
                    for one in items {
                        for (f, v) in item.fields.iter().zip(one) {
                            if let Value::Uint(v) = v {
                                // Inside an array, report the array's index.
                                f.check.test(*v, index).map_err(|k| fail(index, k))?;
                            }
                        }
                        if item.broken_rule(one).is_some() {
                            // As above: the array's index, not the item's.
                            return Err(fail(index, ErrorKind::Mismatch { field: index }));
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(b) = self.broken_rule(values) {
            return Err(fail(b, ErrorKind::Mismatch { field: b }));
        }
        Ok(())
    }

    /// The second field of the first rule that `values` breaks. Used for a
    /// record and for each item of an array.
    fn broken_rule(&self, values: &[Value<'_>]) -> Option<u8> {
        self.rules.iter().find_map(|rule| {
            let (a, b, ok): (u8, u8, fn(u64, u64) -> bool) = match *rule {
                Rule::Equal(a, b) => (a, b, |x, y| x == y),
                Rule::AtMost(a, b) => (a, b, |x, y| x <= y),
            };
            let holds =
                matches!((uint_at(values, a), uint_at(values, b)), (Some(x), Some(y)) if ok(x, y));
            (!holds).then_some(b)
        })
    }

    /// Splits and checks a record that must use the whole of `input`.
    pub fn parse_exact<'a>(&self, input: &'a [u8]) -> Result<Vec<Value<'a>>, Error> {
        let (values, used) = self.split(input, 0)?;
        if used != input.len() {
            return Err(Error::new(widen(used), ErrorKind::Trailing));
        }
        self.validate(&values, 0)?;
        Ok(values)
    }

    /// Writes `values` in this layout. Refuses anything the parser would
    /// refuse, so encode followed by parse gives the same values back. On
    /// error `out` is left as it was.
    pub fn encode_into(&self, values: &[Value<'_>], out: &mut Vec<u8>) -> Result<(), Error> {
        let start = out.len();
        let result = self.write(values, out);
        if result.is_err() {
            out.truncate(start);
        }
        result
    }

    fn write(&self, values: &[Value<'_>], out: &mut Vec<u8>) -> Result<(), Error> {
        let bad = Error::new(widen(out.len()), ErrorKind::BadInput);
        if values.len() != self.fields.len() {
            return Err(bad);
        }
        for (field, value) in self.fields.iter().zip(values) {
            if let (Kind::Array { count, item }, Value::Array(items)) = (field.kind, value) {
                if uint_at(values, count) != Some(widen(items.len())) || items.len() > MAX_ITEMS {
                    return Err(bad);
                }
                for one in items {
                    if one.len() != item.fields.len() {
                        return Err(bad);
                    }
                    for (f, v) in item.fields.iter().zip(one) {
                        Self::put(f, v, one, out)?;
                    }
                }
            } else {
                Self::put(field, value, values, out)?;
            }
        }
        self.validate(values, 0)
    }

    fn put(
        field: &Field,
        value: &Value<'_>,
        siblings: &[Value<'_>],
        out: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let bad = Error::new(widen(out.len()), ErrorKind::BadInput);
        match (field.kind, value) {
            (Kind::Uint { width, endian }, Value::Uint(v)) => write_uint(out, *v, width, endian),
            (Kind::Bytes(len), Value::Bytes(b)) => {
                let agrees = match len {
                    Len::Fixed(n) => b.len() == usize::from(n),
                    Len::Field(x) => uint_at(siblings, x) == Some(widen(b.len())),
                    Len::Rest => true,
                };
                if !agrees {
                    return Err(bad);
                }
                out.extend_from_slice(b);
                Ok(())
            }
            _ => Err(bad),
        }
    }

    pub fn encode(&self, values: &[Value<'_>]) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        self.encode_into(values, &mut out)?;
        Ok(out)
    }

    /// `name=value` pairs on one line. Byte runs show only their length: they
    /// are payloads, text or identifiers, none of which belong in a log.
    pub fn describe(&self, values: &[Value<'_>], out: &mut Listing) {
        for (field, value) in self.fields.iter().zip(values) {
            // Writing to a `Listing` cannot fail.
            let _ = match value {
                Value::Uint(v) => {
                    let _ = write!(out, " {}={v:#x}", field.name);
                    for bit in field.bits {
                        let _ = write!(out, " {}.{}={}", field.name, bit.name, bit.get(*v));
                    }
                    match field.check.name_of(*v) {
                        Some(name) => write!(out, "({name})"),
                        None => Ok(()),
                    }
                }
                Value::Bytes(b) => write!(out, " {}=[{} bytes]", field.name, b.len()),
                Value::Array(a) => write!(out, " {}=[{} items]", field.name, a.len()),
            };
        }
    }
}
