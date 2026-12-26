//! The identifier a label can carry, and the name a job carries to a device.
//!
//! ## `LabelId`: 64 bits as 14 characters
//!
//! ```text
//!   J 0 0 0 0 0 0 0 0 0 0 0 0 1
//!   │ └──────── 13 base32 digits, most significant first
//!   └ prefix
//! ```
//!
//! The digits are Crockford's: `0-9 A-Z` without `I`, `L`, `O` and `U`, which
//! people confuse with `1`, `0` and `V`. Crockford lets a reader accept those
//! aliases; this parser does **not**, so that each identifier has exactly one
//! spelling and a changed character can never name the same job.
//!
//! Thirteen digits hold 65 bits, one more than needed, so the first digit is at
//! most `F`.

use crate::Switches;

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// 64 bits naming a job on its label. Derived by the queue (PRN09).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelId(pub u64);

/// The 14 characters of a [`LabelId`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LabelText([u8; 14]);

impl LabelText {
    /// The characters.
    pub fn as_str(&self) -> &str {
        // Only ASCII is ever written.
        core::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl core::fmt::Debug for LabelText {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_str().fmt(f)
    }
}

/// Why a label text was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelIdError {
    /// Not 14 bytes.
    Length,
    /// Does not start with `J`.
    Prefix,
    /// A character outside the alphabet.
    Alphabet,
    /// The value does not fit in 64 bits.
    Range,
}

impl LabelId {
    /// The text to print.
    pub fn to_text(&self) -> LabelText {
        let mut out = [b'J'; 14];
        for (i, slot) in out.iter_mut().skip(1).enumerate() {
            // Digit 0 holds bits 60..65, digit 12 holds bits 0..5.
            *slot = ALPHABET[((self.0 >> (60 - 5 * i)) & 31) as usize];
        }
        LabelText(out)
    }

    /// Strict parse of a scanned or typed label.
    pub fn parse(text: &str) -> Result<LabelId, LabelIdError> {
        Self::parse_with(text, Switches::SOUND)
    }

    pub(crate) fn parse_with(text: &str, s: Switches) -> Result<LabelId, LabelIdError> {
        let bytes = text.as_bytes();
        if bytes.len() != 14 {
            return Err(LabelIdError::Length);
        }
        if bytes[0] != b'J' {
            return Err(LabelIdError::Prefix);
        }
        let mut value: u64 = 0;
        for (i, &byte) in bytes[1..].iter().enumerate() {
            let byte = if s.lowercase_alias {
                byte.to_ascii_uppercase()
            } else {
                byte
            };
            let digit = ALPHABET
                .iter()
                .position(|&a| a == byte)
                .ok_or(LabelIdError::Alphabet)? as u64;
            if i == 0 && digit > 15 {
                return Err(LabelIdError::Range);
            }
            value = value << 5 | digit;
        }
        Ok(LabelId(value))
    }
}

/// Name a job carries to the device so that it can be asked about later:
/// 1 to 48 printable ASCII bytes, unique per submission.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct JobTag {
    bytes: [u8; 48],
    len: u8,
}

/// The text is empty, longer than 48 bytes or not printable ASCII.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobTagError;

impl JobTag {
    /// Checks and copies `text`.
    pub fn new(text: &str) -> Result<JobTag, JobTagError> {
        let printable = |b: u8| (0x20..=0x7E).contains(&b);
        if text.is_empty() || text.len() > 48 || !text.bytes().all(printable) {
            return Err(JobTagError);
        }
        let mut bytes = [0; 48];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Ok(JobTag {
            bytes,
            len: text.len() as u8,
        })
    }

    /// The characters.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }
}

impl core::fmt::Debug for JobTag {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_str().fmt(f)
    }
}
