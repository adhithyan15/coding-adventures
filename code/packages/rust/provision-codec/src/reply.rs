//! What the device answers inside a sealed record.
//!
//! PRV00 section 5.5 gives a type number to `Error` (`0x3F`) and **none** to
//! `Ok`, `Info`, `Status` and `ScanPage`. So the first three are read and
//! written here as *bodies*, the bytes after a type byte that the
//! specification has still to name. `ScanPage` is missing altogether: the
//! encoding of its list of networks is not given either.

use core::fmt;

use crate::tlv::{byte, fixed, parse, required, short, word, Writer};
use crate::{CodecError, Decoded, MAX_MESSAGE_LEN};

/// The type byte of `Error`.
const ERROR: u8 = 0x3F;

fn bounded(body: &[u8]) -> Result<(), CodecError> {
    // With its type byte a body must still fit a message.
    match (body.len() < MAX_MESSAGE_LEN) | flawed!(no_size_limit) {
        true => Ok(()),
        false => Err(CodecError::TooLarge),
    }
}

/// `Error`: the request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorReply {
    /// The error's number. PRV00 assigns none yet.
    pub code: u16,
}

impl ErrorReply {
    /// Read a whole message, type byte included.
    pub fn decode(message: &[u8]) -> Result<Decoded<Self>, CodecError> {
        let (&kind, body) = message.split_first().ok_or(CodecError::Malformed)?;
        bounded(body)?;
        if kind != ERROR {
            return Err(CodecError::Malformed);
        }
        let f = parse(body, [1])?;
        let code = short(f.value[0])?;
        Ok(Decoded {
            value: Self { code },
            skipped: f.skipped,
        })
    }

    /// Write the message and give its length.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        let mut w = Writer::new(out);
        w.raw(&[ERROR])?;
        w.field(1, &self.code.to_be_bytes())?;
        Ok(w.len())
    }
}

/// `Ok` has no field. Read its body; the answer is how many unknown optional
/// fields it carried. There is nothing to encode: the body is empty.
pub fn decode_ok_body(body: &[u8]) -> Result<u8, CodecError> {
    bounded(body)?;
    parse(body, []).map(|f| f.skipped)
}

/// `Info`: what the device is.
///
/// `Debug` shows no byte of the two texts: they arrived from a peer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Info<'a> {
    /// 1 to 32 bytes.
    pub device_kind: &'a [u8],
    /// 1 to 32 bytes.
    pub firmware_version: &'a [u8],
    /// Bits PRV00 does not yet define.
    pub capability_bits: u32,
    /// Values PRV00 does not yet define.
    pub network_state: u8,
}

impl fmt::Debug for Info<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Info(..)")
    }
}

fn text_ok(text: &[u8]) -> bool {
    (1..=32).contains(&text.len()) | flawed!(values_unchecked)
}

impl<'a> Info<'a> {
    /// Read the body.
    pub fn decode_body(body: &'a [u8]) -> Result<Decoded<Self>, CodecError> {
        bounded(body)?;
        let f = parse(body, [1, 2, 3, 4])?;
        let [kind, version, capabilities, state] = f.value;
        let value = Self {
            device_kind: required(kind)?,
            firmware_version: required(version)?,
            capability_bits: word(capabilities)?,
            network_state: byte(state)?,
        };
        if !text_ok(value.device_kind) || !text_ok(value.firmware_version) {
            return Err(CodecError::Malformed);
        }
        Ok(Decoded {
            value,
            skipped: f.skipped,
        })
    }

    /// Write the body and give its length.
    pub fn encode_body(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        if !text_ok(self.device_kind) || !text_ok(self.firmware_version) {
            return Err(CodecError::Malformed);
        }
        let mut w = Writer::new(out);
        w.field(1, self.device_kind)?;
        w.field(2, self.firmware_version)?;
        w.field(3, &self.capability_bits.to_be_bytes())?;
        w.field(4, &[self.network_state])?;
        Ok(w.len())
    }
}

/// `Status`: where an attempt stands. All seven fields are required.
///
/// PRV00 gives the widths of these fields and no numbers for their values, so
/// they are carried as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status<'a> {
    /// The attempt.
    pub txn: &'a [u8; 16],
    /// `Unknown`, `Staged`, `Trying`, `AwaitingCommit`, `Committed` or
    /// `RolledBack`, once numbered.
    pub phase: u8,
    /// The join stage.
    pub stage: u8,
    /// The error, if any.
    pub error: u16,
    /// The warnings.
    pub warnings: u16,
    /// `Reported` or `Inferred`, once numbered.
    pub detail_confidence: u8,
    /// Seconds until the trial is undone.
    pub rollback_seconds: u16,
}

impl<'a> Status<'a> {
    /// Read the body.
    pub fn decode_body(body: &'a [u8]) -> Result<Decoded<Self>, CodecError> {
        bounded(body)?;
        let f = parse(body, [1, 2, 3, 4, 5, 6, 7])?;
        let [txn, phase, stage, error, warnings, confidence, rollback] = f.value;
        let value = Self {
            txn: fixed(txn)?,
            phase: byte(phase)?,
            stage: byte(stage)?,
            error: short(error)?,
            warnings: short(warnings)?,
            detail_confidence: byte(confidence)?,
            rollback_seconds: short(rollback)?,
        };
        Ok(Decoded {
            value,
            skipped: f.skipped,
        })
    }

    /// Write the body and give its length.
    pub fn encode_body(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        let mut w = Writer::new(out);
        w.field(1, self.txn)?;
        w.field(2, &[self.phase])?;
        w.field(3, &[self.stage])?;
        w.field(4, &self.error.to_be_bytes())?;
        w.field(5, &self.warnings.to_be_bytes())?;
        w.field(6, &[self.detail_confidence])?;
        w.field(7, &self.rollback_seconds.to_be_bytes())?;
        Ok(w.len())
    }
}
