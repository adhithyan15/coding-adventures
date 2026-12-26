//! The byte form of an [`Op`].
//!
//! ```text
//!  version u8 = 1 | tag u8 | key_len u8 | key | body
//!    tag 1 Begin    : fingerprint[32] | note_len u8 | note
//!    tag 2 Complete : fingerprint[32] | has_at u8 | [at u64] | outcome_len u16 | outcome
//!    tag 3 Abandon  : (empty)
//!    tag 4 Expire   : (empty)
//!    tag 5 Commit   : (empty)
//!    tag 6 Hold     : cause u8 (1 torn, 2 salvaged) | set u8   (key_len is 0)
//! ```
//!
//! Integers are little-endian. Decoding is **strict**: every length is bounds
//! checked, `has_at` is 0 or 1, and not one byte may be left over. A decoder
//! that is forgiving turns a damaged record into a different, plausible one.

use alloc::vec::Vec;

use crate::table::Op;
use crate::types::{Fingerprint, HoldCause, Key, Note, Outcome};

const VERSION: u8 = 1;
const BEGIN: u8 = 1;
const COMPLETE: u8 = 2;
const ABANDON: u8 = 3;
const EXPIRE: u8 = 4;
const COMMIT: u8 = 5;
const HOLD: u8 = 6;

/// Length of the encoding of a `Hold`.
pub(crate) const HOLD_LEN: usize = 5;

/// The longest encoding of any op: a `Complete` with everything at maximum.
pub const MAX_OP_LEN: usize = 3 + Key::MAX + 32 + 1 + 8 + 2 + Outcome::MAX;

/// Why bytes are not an op.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpError {
    /// The bytes end early.
    Truncated,
    /// Bytes are left over.
    TrailingBytes,
    /// Not a tag (or flag) this version knows.
    UnknownTag,
    /// Written by another version of the format.
    UnknownVersion,
    /// A length outside its bounds.
    BadLength,
}

/// Length of the encoding of a `Complete`.
pub(crate) fn complete_len(key: &Key, outcome: usize, has_at: bool) -> usize {
    3 + key.as_bytes().len() + 32 + 1 + if has_at { 8 } else { 0 } + 2 + outcome
}

/// Appends the encoding of `op` to `out`.
pub fn encode_op(op: &Op, out: &mut Vec<u8>) {
    let (tag, key) = match op {
        Op::Hold { cause, set } => {
            let cause = match cause {
                HoldCause::Torn => 1,
                HoldCause::Salvaged => 2,
            };
            out.extend_from_slice(&[VERSION, HOLD, 0, cause, u8::from(*set)]);
            return;
        }
        Op::Begin { key, .. } => (BEGIN, key),
        Op::Complete { key, .. } => (COMPLETE, key),
        Op::Abandon { key } => (ABANDON, key),
        Op::Expire { key } => (EXPIRE, key),
        Op::Commit { key } => (COMMIT, key),
    };
    out.extend_from_slice(&[VERSION, tag, key.as_bytes().len() as u8]);
    out.extend_from_slice(key.as_bytes());
    match op {
        Op::Begin { fp, note, .. } => {
            out.extend_from_slice(&fp.0);
            out.push(note.as_bytes().len() as u8);
            out.extend_from_slice(note.as_bytes());
        }
        Op::Complete {
            fp, outcome, at, ..
        } => {
            out.extend_from_slice(&fp.0);
            out.push(u8::from(at.is_some()));
            if let Some(at) = at {
                out.extend_from_slice(&at.to_le_bytes());
            }
            out.extend_from_slice(&(outcome.as_bytes().len() as u16).to_le_bytes());
            out.extend_from_slice(outcome.as_bytes());
        }
        Op::Abandon { .. } | Op::Expire { .. } | Op::Commit { .. } | Op::Hold { .. } => {}
    }
}

/// A cursor that cannot run off the end.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], OpError> {
        if n > self.0.len() {
            return Err(OpError::Truncated);
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], OpError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn byte(&mut self) -> Result<u8, OpError> {
        Ok(self.array::<1>()?[0])
    }
}

/// The op in `bytes`, which must be exactly one.
pub fn decode_op(bytes: &[u8]) -> Result<Op, OpError> {
    let mut c = Cursor(bytes);
    if c.byte()? != VERSION {
        return Err(OpError::UnknownVersion);
    }
    let tag = c.byte()?;
    if !(BEGIN..=HOLD).contains(&tag) {
        return Err(OpError::UnknownTag);
    }
    let key_len = usize::from(c.byte()?);
    if tag == HOLD {
        // A hold names no key.
        if key_len != 0 {
            return Err(OpError::BadLength);
        }
        let cause = match c.byte()? {
            1 => HoldCause::Torn,
            2 => HoldCause::Salvaged,
            _ => return Err(OpError::UnknownTag),
        };
        let set = match c.byte()? {
            0 => false,
            1 => true,
            _ => return Err(OpError::UnknownTag),
        };
        return match c.0.is_empty() {
            true => Ok(Op::Hold { cause, set }),
            false => Err(OpError::TrailingBytes),
        };
    }
    let key = Key::new(c.take(key_len)?).ok_or(OpError::BadLength)?;
    let op = match tag {
        BEGIN => {
            let fp = Fingerprint(c.array()?);
            let len = usize::from(c.byte()?);
            let note = Note::new(c.take(len)?).ok_or(OpError::BadLength)?;
            Op::Begin { key, fp, note }
        }
        COMPLETE => {
            let fp = Fingerprint(c.array()?);
            let at = match c.byte()? {
                0 => None,
                1 => Some(u64::from_le_bytes(c.array()?)),
                _ => return Err(OpError::UnknownTag),
            };
            let len = usize::from(u16::from_le_bytes(c.array()?));
            if len > Outcome::MAX {
                return Err(OpError::BadLength);
            }
            let outcome = Outcome::new(c.take(len)?).ok_or(OpError::BadLength)?;
            Op::Complete {
                key,
                fp,
                outcome,
                at,
            }
        }
        ABANDON => Op::Abandon { key },
        EXPIRE => Op::Expire { key },
        _ => Op::Commit { key },
    };
    match c.0.is_empty() {
        true => Ok(op),
        false => Err(OpError::TrailingBytes),
    }
}

/// The `strict decoding` mutant: pads what is missing with zeros.
#[cfg(test)]
pub(crate) fn decode_op_lenient(bytes: &[u8]) -> Result<Op, OpError> {
    let mut padded = bytes.to_vec();
    for _ in 0..MAX_OP_LEN {
        match decode_op(&padded) {
            Err(OpError::Truncated) => padded.push(0),
            other => return other,
        }
    }
    decode_op(&padded)
}
