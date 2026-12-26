//! The printer class's device id (IEEE 1284): a 2-byte **big-endian** length
//! that counts itself, then `KEY:VALUE;` pairs.
//!
//! ```text
//!   00 2C | MFG:Acme;CMD:ACME-RASTER;MDL:Label 100;...
//! ```
//!
//! Real devices get the length wrong, so one longer than what arrived marks
//! the result truncated and parses what is there (USB03).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::serial::{is_serial_key, Serials, REDACTED};

/// Most bytes accepted at all: what a 2-byte length field can announce. Past
/// this nothing is parsed, so the memory used does not grow with the input.
pub const MAX_INPUT_BYTES: usize = crate::serial::MAX_SCAN_BYTES;
/// Most bytes of text read.
pub const MAX_ID_BYTES: usize = 1024;
/// Most pairs kept.
pub const MAX_PAIRS: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdError {
    TooShort,
    BadLength,
    /// A part has no colon or an empty key.
    BadText,
    /// More than [`MAX_INPUT_BYTES`] of text.
    TooLong,
}

/// The parsed pairs, in order.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceId {
    pairs: Vec<(String, String)>,
    /// What `Debug` must not show.
    serials: Serials,
    /// Something was left out, so the last pair may be half of one.
    cut: bool,
    /// The length promised more bytes than arrived, or text was dropped.
    pub truncated: bool,
}

impl DeviceId {
    /// The value of the first pair with this key, ignoring case.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// The serial numbers, for hiding them in other output.
    pub fn serials(&self) -> &Serials {
        &self.serials
    }

    /// Every pair, including any serial number: handle with care.
    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        // A cut can fall inside a copy of the serial, leaving all but its last
        // characters in a pair that no match recognises. The last pair is
        // where a cut shows.
        let unsafe_tail = usize::from(self.cut);
        let whole = self.pairs.len().saturating_sub(unsafe_tail);
        for (at, (key, value)) in self.pairs.iter().enumerate() {
            if at >= whole {
                map.entry(&REDACTED, &REDACTED);
                continue;
            }
            map.entry(
                &self.serials.scrub(key),
                &if is_serial_key(key) {
                    REDACTED
                } else {
                    self.serials.scrub(value)
                },
            );
        }
        map.finish()
    }
}

/// Padding (spaces, NULs, other controls) is removed from both ends; control
/// characters and line or bidirectional marks left inside are replaced, so a device cannot forge log lines.
fn clean(text: &str) -> String {
    text.trim_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}')
        .chars()
        .map(|c| if unprintable(c) { '\u{FFFD}' } else { c })
        .collect()
}

/// Controls, line and paragraph separators, and bidirectional controls.
fn unprintable(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Parses a `GET_DEVICE_ID` response.
pub fn parse_device_id_response(response: &[u8]) -> Result<DeviceId, IdError> {
    let [hi, lo, body @ ..] = response else {
        return Err(IdError::TooShort);
    };
    let declared = usize::from(u16::from_be_bytes([*hi, *lo]));
    let text_len = declared.checked_sub(2).ok_or(IdError::BadLength)?;
    let truncated = text_len > body.len();
    let kept = body.get(..text_len).unwrap_or(body);
    // Serial numbers are looked for in everything received, not only in what
    // the length announces: a length that is too short would otherwise leave
    // half a serial under its key and the whole one in another field.
    parse(kept, body, truncated)
}

/// Parses the `KEY:VALUE;` text with no transport framing: the same grammar
/// arrives over USB, IPP (`printer-device-id`) and network discovery, and this
/// is its only parser in the stack (DIO06 delegates here). `truncated` says the
/// caller already knows bytes are missing.
pub fn parse_device_id_text(body: &[u8], truncated: bool) -> Result<DeviceId, IdError> {
    parse(body, body, truncated)
}

/// `body` is parsed; `received` (which starts with it) is searched for serials.
fn parse(body: &[u8], received: &[u8], truncated: bool) -> Result<DeviceId, IdError> {
    if body.len() > MAX_INPUT_BYTES {
        return Err(IdError::TooLong);
    }
    // Cut anywhere: by the sender, the announced length or a limit below.
    let cut = truncated || body.len() < received.len();
    let mut truncated = truncated;
    let kept = body.get(..MAX_ID_BYTES).unwrap_or(body);
    truncated |= kept.len() < body.len();
    let text = String::from_utf8_lossy(kept);
    let mut pairs = Vec::new();
    for part in text.split(';') {
        // Padding and a trailing `;` leave parts with nothing in them.
        if part
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .is_empty()
        {
            continue;
        }
        if pairs.len() >= MAX_PAIRS {
            truncated = true;
            break;
        }
        match part.split_once(':') {
            Some((key, value)) if !clean(key).is_empty() => {
                pairs.push((clean(key), clean(value)));
            }
            // A cut-off last pair is expected when the text was cut.
            _ if truncated => {}
            _ => return Err(IdError::BadText),
        }
    }
    let serials = Serials::from_id_text(received, cut);
    Ok(DeviceId {
        pairs,
        serials,
        cut: cut || truncated,
        truncated,
    })
}
