//! The network list of `ScanPage` (section 20.5).
//!
//! ```text
//!   field 3 = entry entry entry ...            0 to 16 entries
//!   entry   = length (u16, big-endian) | group
//!   group   = 1: SSID (0 to 32)  2: security (1)  3: signal (1, i8, dBm)
//! ```
//!
//! [`ScanEntries`] holds those bytes, checked once, and reads the entries out of
//! them as they are asked for: no heap and no large array. A device builds the
//! bytes with [`ScanEntry::encode`], one entry after another, into its own
//! buffer.

use core::fmt;

use crate::tlv::{byte, parse, required, Writer};
use crate::values::ScanSecurity;
use crate::{CodecError, MAX_MESSAGE_LEN};

/// The most entries on one page.
pub const MAX_ENTRIES: usize = 16;

/// One network that was seen.
///
/// `Debug` shows nothing of the name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScanEntry<'a> {
    /// The network name, 0 to 32 bytes of anything.
    pub ssid: &'a [u8],
    /// The strongest security it offers.
    pub security: ScanSecurity,
    /// Signal strength in dBm.
    pub signal_dbm: i8,
}

impl fmt::Debug for ScanEntry<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_secrets) {
            return write!(f, "{:?}", self.ssid);
        }
        f.write_str("ScanEntry(..)")
    }
}

fn ssid_ok(ssid: &[u8]) -> bool {
    (ssid.len() <= 32) | flawed!(accepts_bad_scan_pages)
}

impl<'a> ScanEntry<'a> {
    /// Write the entry, its length first, and give how many bytes it took.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        if !ssid_ok(self.ssid) {
            return Err(CodecError::Malformed);
        }
        let mut w = Writer::new(out);
        // Three field headers, the name, and one byte for each of the others.
        let length = u16::try_from(3 * 3 + self.ssid.len() + 2);
        w.raw(&length.map_err(|_| CodecError::TooLarge)?.to_be_bytes())?;
        w.field(1, self.ssid)?;
        w.field(2, &[self.security as u8])?;
        w.field(3, &self.signal_dbm.to_be_bytes())?;
        Ok(w.len())
    }

    /// Read the first entry of `bytes`: it, the unknown optional fields that
    /// were skipped in it, and what follows.
    fn split(bytes: &'a [u8]) -> Result<(Self, u8, &'a [u8]), CodecError> {
        let (length, after) = bytes.split_first_chunk().ok_or(CodecError::Malformed)?;
        let length = usize::from(u16::from_be_bytes(*length));
        if (length > after.len()) & !flawed!(trusts_a_length) {
            return Err(CodecError::Malformed);
        }
        let (group, rest) = after.split_at(length);
        let f = parse(group, [1, 2, 3])?;
        let [ssid, security, signal] = f.value;
        let entry = Self {
            ssid: required(ssid)?,
            security: ScanSecurity::from_wire(byte(security)?)?,
            signal_dbm: i8::from_be_bytes([byte(signal)?]),
        };
        if !ssid_ok(entry.ssid) {
            return Err(CodecError::Malformed);
        }
        Ok((entry, f.skipped, rest))
    }
}

/// A checked list of entries, in the device's order. Two may be equal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScanEntries<'a> {
    bytes: &'a [u8],
    count: usize,
    skipped: u8,
}

impl fmt::Debug for ScanEntries<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScanEntries(..)")
    }
}

impl<'a> ScanEntries<'a> {
    /// No entry.
    pub const EMPTY: Self = Self {
        bytes: &[],
        count: 0,
        skipped: 0,
    };

    /// Check the bytes of a list: whole entries, at most [`MAX_ENTRIES`].
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, CodecError> {
        if (bytes.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
            return Err(CodecError::TooLarge);
        }
        let mut list = Self {
            bytes,
            count: 0,
            skipped: 0,
        };
        let mut rest = bytes;
        while !rest.is_empty() {
            let (_, skipped, next) = ScanEntry::split(rest)?;
            list.skipped = list.skipped.saturating_add(skipped);
            list.count += 1;
            rest = next;
        }
        if (list.count > MAX_ENTRIES) & !flawed!(accepts_bad_scan_pages) {
            return Err(CodecError::Malformed);
        }
        Ok(list)
    }

    /// The bytes on the wire.
    pub fn as_bytes(self) -> &'a [u8] {
        self.bytes
    }

    /// How many entries there are.
    pub fn len(self) -> usize {
        self.count
    }

    /// Whether there are none.
    pub fn is_empty(self) -> bool {
        self.count == 0
    }

    /// Unknown optional fields that were skipped inside the entries.
    pub fn skipped(self) -> u8 {
        self.skipped
    }

    /// The entries.
    pub fn iter(self) -> impl Iterator<Item = ScanEntry<'a>> {
        let mut rest = self.bytes;
        core::iter::from_fn(move || {
            // The bytes were checked when the list was made.
            let (entry, _, next) = ScanEntry::split(rest).ok()?;
            rest = next;
            Some(entry)
        })
    }
}
