//! Keeping serial numbers out of formatted output.
//!
//! A serial number names one physical unit, so it is private data. Three things
//! make "redact the `SN` pair" too weak on its own:
//!
//! | the device sends                | why a plain match misses it          |
//! |---------------------------------|--------------------------------------|
//! | `\\0SN:123;` (NUL padding)      | the key is not spelled `SN`          |
//! | UTF-16 text                     | a NUL sits between all the letters   |
//! | `MDL:Box 123;SN:123;`           | the number is also in another field  |
//!
//! So everything is compared in a **canonical** form: letters and digits only,
//! upper case. `\\0s n`, `S/N` and `SN` are one key, and `ab-12` is found
//! inside `Box AB12`.
//!
//! Text may also be cut in the middle of a copy. So a value that holds the
//! first [`MIN_HIDDEN_CHARS`] characters of a serial is withheld too, not only
//! one that holds all of it.
//!
//! What this cannot do: recognise a serial that the device never puts under a
//! serial key.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A serial shorter than this (in canonical characters) is redacted under its
/// own key but not searched for elsewhere: one or two digits occur everywhere,
/// in `Label 100` for example, and identify nothing.
pub const MIN_HIDDEN_CHARS: usize = 4;
/// The most serial values remembered. A device that sends more has everything
/// hidden.
const MAX_SERIALS: usize = 32;
/// The most text searched. Longer text has everything hidden.
pub const MAX_SCAN_BYTES: usize = 65_535;

/// Letters and digits only, upper case.
fn canonical(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Keys whose values identify one particular device, however they are padded,
/// cased or punctuated.
pub fn is_serial_key(key: &str) -> bool {
    let key = canonical(key);
    key.contains("SERIAL")
        || ["SN", "SER", "SERN", "SERNUM", "SERNO", "CSN", "USN"].contains(&key.as_str())
}

/// The serial values of one device, held only to hide them. `Debug` shows none.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Serials {
    values: Vec<String>,
    overflow: bool,
}

impl Serials {
    /// Every serial value anywhere in `KEY:VALUE;` text. This reads all of
    /// `body`, past the parser's limits and past malformed parts, so that what
    /// the parser drops is still hidden. `truncated`: the text was cut, so a
    /// serial in its last part may be only a prefix of the real one.
    pub fn from_id_text(body: &[u8], truncated: bool) -> Self {
        if body.len() > MAX_SCAN_BYTES {
            // Too much to search: hide everything rather than guess.
            return Serials {
                values: Vec::new(),
                overflow: true,
            };
        }
        let text = String::from_utf8_lossy(body);
        let mut found = Serials::default();
        let mut parts = text.split(';').peekable();
        while let Some(part) = parts.next() {
            match part.split_once(':') {
                Some((key, value)) if is_serial_key(key) => {
                    found.add(value, truncated && parts.peek().is_none());
                }
                _ => {}
            }
        }
        found
    }

    /// One serial number that is already known.
    pub fn of(serial: &str) -> Self {
        let mut one = Serials::default();
        one.add(serial, false);
        one
    }

    fn add(&mut self, value: &str, partial: bool) {
        let value = canonical(value);
        let min = if partial { 1 } else { MIN_HIDDEN_CHARS };
        if value.chars().count() >= min {
            self.keep(value);
        }
    }

    /// Remembers a canonical value, within [`MAX_SERIALS`].
    fn keep(&mut self, value: String) {
        if self.values.contains(&value) {
        } else if self.values.len() < MAX_SERIALS {
            self.values.push(value);
        } else {
            self.overflow = true;
        }
    }

    /// Also hides what `other` hides.
    pub fn merge(&mut self, other: Serials) {
        self.overflow |= other.overflow;
        for value in other.values {
            self.keep(value);
        }
    }

    /// Must `text` be withheld because a serial number is in it?
    pub fn hides(&self, text: &str) -> bool {
        let text = canonical(text);
        // The first few characters stand for the whole: a cut copy keeps them.
        let start = |v: &String| v.chars().take(MIN_HIDDEN_CHARS).collect::<String>();
        self.overflow || self.values.iter().any(|v| text.contains(&start(v)))
    }

    /// `text`, or `<redacted>` if it holds a serial number.
    pub fn scrub<'a>(&self, text: &'a str) -> &'a str {
        if self.hides(text) {
            REDACTED
        } else {
            text
        }
    }
}

/// What is printed in place of a serial number.
pub const REDACTED: &str = "<redacted>";

impl fmt::Debug for Serials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}
