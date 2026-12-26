//! # device-identity
//!
//! What a device says it is, however it was found
//! (spec `code/specs/DIO06-device-identity.md`).
//!
//! A USB device, a network printer and a configured serial port all become one
//! [`DeviceIdentity`], so a transport does not need to know about printers and
//! a printer driver does not need to know about transports.
//!
//! ```text
//!   USB GET_DEVICE_ID ─┐                        ┌─► printer driver matching
//!   IPP device-id ─────┼─► KEY:VALUE; text ─► DeviceIdentity
//!   mDNS record ───────┘
//! ```
//!
//! ## Everything here is a claim
//!
//! A device says whatever it likes. Nothing in an identity proves anything, so
//! it must never be the reason to trust a device. What this crate does promise
//! is that the claim is *bounded* (no giant strings, no control or direction
//! characters that would forge log lines) and that nothing a device wrote can
//! be printed by accident.
//!
//! ## Fail closed
//!
//! A serial number names one physical unit. A device may put it under any key,
//! or inside its product name, so redaction cannot rely on the key:
//!
//! ```text
//!   Debug / Display     no device text at all, only counts and presence
//!   typed text          withheld (absent) if it may identify a unit:
//!                         - it holds a known serial, or its first or last 4
//!                           characters, also written full-width
//!                         - it holds a value sent under a key we do not know
//!                         - its letters and digits, whatever stands between
//!                           them, are shaped like a serial number
//!                         - it was the last pair of a cut text
//! ```
//!
//! What is left (a short or all-letter serial inside a product name, under no
//! key; lookalike letters) is only reachable
//! through `as_str()`, never through formatting.
//!
//! **A cut must be reported.** Text that lost its end, including because the
//! device announced a length shorter than what it sent, can hold half a serial
//! number that matches nothing. Pass a length-framed response to
//! [`parse_device_id_response`], and other text known to be short to
//! [`parse_truncated_device_id`]. Never slice by the announced length and call
//! [`parse_device_id`].
//!
//! The `KEY:VALUE;` grammar itself is parsed by `usb-wire`, the one parser of
//! it in the stack; this crate turns the pairs into fields.

#![forbid(unsafe_code)]
#![no_std]
#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::as_conversions
    )
)]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

pub use usb_wire::Serials;

/// The most bytes a [`BoundedText`] holds.
pub const MAX_TEXT_BYTES: usize = 128;
/// The most command sets kept.
pub const MAX_COMMAND_SETS: usize = 32;
/// The longest device-ID text accepted.
pub const MAX_DEVICE_ID_BYTES: usize = 65_535;
/// The most bytes [`BoundedText::cut`] looks at, so that a huge string costs no
/// more than a long one.
pub const MAX_CUT_SCAN_BYTES: usize = 4_096;
/// A shorter value under an unknown key is not searched for elsewhere.
const MIN_UNKNOWN_CHARS: usize = usb_wire::serial::MIN_HIDDEN_CHARS;
/// The most such values, and serial endings, remembered; past this,
/// everything is withheld.
const MAX_REMEMBERED: usize = 32;

/// Characters that are never stored: controls, and the invisible ones that
/// reorder or break the text around them (bidirectional marks and overrides,
/// zero-width characters, line separators, tags). Any of them can make a log
/// line or a screen say something other than what the text holds.
fn forbidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

/// Superscript, subscript and ordinal letters, and the letter each stands for.
/// Their code points are scattered, so they are listed.
const RAISED_LETTERS: [(char, char); 66] = [
    ('\u{aa}', 'a'),
    ('\u{ba}', 'o'),
    ('\u{1d2c}', 'A'),
    ('\u{1d2e}', 'B'),
    ('\u{1d30}', 'D'),
    ('\u{1d31}', 'E'),
    ('\u{1d33}', 'G'),
    ('\u{1d34}', 'H'),
    ('\u{1d35}', 'I'),
    ('\u{1d36}', 'J'),
    ('\u{1d37}', 'K'),
    ('\u{1d38}', 'L'),
    ('\u{1d39}', 'M'),
    ('\u{1d3a}', 'N'),
    ('\u{1d3c}', 'O'),
    ('\u{1d3e}', 'P'),
    ('\u{1d3f}', 'R'),
    ('\u{1d40}', 'T'),
    ('\u{1d41}', 'U'),
    ('\u{1d42}', 'W'),
    ('\u{1d43}', 'a'),
    ('\u{1d47}', 'b'),
    ('\u{1d48}', 'd'),
    ('\u{1d49}', 'e'),
    ('\u{1d4d}', 'g'),
    ('\u{1d4f}', 'k'),
    ('\u{1d50}', 'm'),
    ('\u{1d52}', 'o'),
    ('\u{1d56}', 'p'),
    ('\u{1d57}', 't'),
    ('\u{1d58}', 'u'),
    ('\u{1d5b}', 'v'),
    ('\u{1d62}', 'i'),
    ('\u{1d63}', 'r'),
    ('\u{1d64}', 'u'),
    ('\u{1d65}', 'v'),
    ('\u{2090}', 'a'),
    ('\u{2091}', 'e'),
    ('\u{2092}', 'o'),
    ('\u{2093}', 'x'),
    ('\u{2095}', 'h'),
    ('\u{2096}', 'k'),
    ('\u{2097}', 'l'),
    ('\u{2098}', 'm'),
    ('\u{2099}', 'n'),
    ('\u{209a}', 'p'),
    ('\u{209b}', 's'),
    ('\u{209c}', 't'),
    ('\u{2071}', 'i'),
    ('\u{207f}', 'n'),
    ('\u{2b0}', 'h'),
    ('\u{2b2}', 'j'),
    ('\u{2b3}', 'r'),
    ('\u{2b7}', 'w'),
    ('\u{2b8}', 'y'),
    ('\u{2e1}', 'l'),
    ('\u{2e2}', 's'),
    ('\u{2e3}', 'x'),
    ('\u{1d9c}', 'c'),
    ('\u{1da0}', 'f'),
    ('\u{1dbb}', 'z'),
    ('\u{2c7c}', 'j'),
    ('\u{2c7d}', 'V'),
    ('\u{a7f2}', 'C'),
    ('\u{a7f3}', 'F'),
    ('\u{a7f4}', 'Q'),
];

/// The plain letter or digit that a compatibility character stands for (never
/// punctuation, which would add separators): full-width, mathematical,
/// superscript and subscript (letters and digits), segmented and enclosed (circled, parenthesized,
/// squared, dingbat) letters and digits. An enclosed number of two digits is
/// left as it is, one numeric character. Other lookalikes are left too.
fn plain(c: char) -> char {
    let code = u32::from(c);
    // The `n`th character after `first`.
    let from = |first: char, n: u32| char::from_u32(u32::from(first).saturating_add(n));
    let offset = |start: u32| code.saturating_sub(start);
    match code {
        0xff10..=0xff19 => from('0', offset(0xff10)),
        0xff21..=0xff3a => from('A', offset(0xff21)),
        0xff41..=0xff5a => from('a', offset(0xff41)),
        // Alphabets of 26 capitals then 26 small letters, one after another.
        0x1d400..=0x1d6a3 => match offset(0x1d400) % 52 {
            n @ 0..=25 => from('A', n),
            n => from('a', n.saturating_sub(26)),
        },
        0x1d7ce..=0x1d7ff => from('0', offset(0x1d7ce) % 10),
        0x00b2 => Some('2'),
        0x00b3 => Some('3'),
        0x00b9 => Some('1'),
        0x2070 => Some('0'),
        0x2074..=0x2079 => from('4', offset(0x2074)),
        0x2080..=0x2089 => from('0', offset(0x2080)),
        0x2460..=0x2468 => from('1', offset(0x2460)),
        0x2474..=0x247c => from('1', offset(0x2474)),
        0x2488..=0x2490 => from('1', offset(0x2488)),
        0x24f5..=0x24fd => from('1', offset(0x24f5)),
        0x2776..=0x277e => from('1', offset(0x2776)),
        0x2780..=0x2788 => from('1', offset(0x2780)),
        0x278a..=0x2792 => from('1', offset(0x278a)),
        0x24ea | 0x24ff | 0x1f100 | 0x1f10b | 0x1f10c => Some('0'),
        0x1f101..=0x1f10a => from('0', offset(0x1f101)),
        0x1fbf0..=0x1fbf9 => from('0', offset(0x1fbf0)),
        0x249c..=0x24b5 => from('a', offset(0x249c)),
        0x24b6..=0x24cf => from('A', offset(0x24b6)),
        0x24d0..=0x24e9 => from('a', offset(0x24d0)),
        0x1f110..=0x1f129 => from('A', offset(0x1f110)),
        0x1f130..=0x1f149 => from('A', offset(0x1f130)),
        0x1f150..=0x1f169 => from('A', offset(0x1f150)),
        0x1f170..=0x1f189 => from('A', offset(0x1f170)),
        0x1f1e6..=0x1f1ff => from('A', offset(0x1f1e6)),
        _ => RAISED_LETTERS
            .iter()
            .find_map(|&(raised, letter)| (raised == c).then_some(letter)),
    }
    .unwrap_or(c)
}

/// `text` with compatibility characters made plain.
fn fold(text: &str) -> String {
    text.chars().map(plain).collect()
}

/// `text` with its compatibility letters and digits made plain, as this crate
/// compares it: full-width, mathematical, superscript, subscript, segmented
/// and enclosed forms. For a caller with a check of its own to make.
pub fn plain_form(text: &str) -> String {
    fold(text)
}

/// Letters and digits only, upper case: the form text is compared in.
fn canonical(text: &str) -> String {
    text.chars()
        .map(plain)
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Does `text` look like one unit's number rather than a model's name?
///
/// Only letters and digits are looked at, as one string: whatever stands
/// between them (spaces, punctuation, combining marks, variation selectors,
/// zero-width characters) is skipped, so it cannot break a serial into
/// harmless pieces. Some marks and invisible fillers count as letters to
/// Rust, so only an ASCII letter ends a run of digits. It looks like a serial
/// with 6 digits in a row, or with 5 digits in 8 or more characters.
///
/// | text             | letters and digits | verdict                      |
/// |------------------|--------------------|------------------------------|
/// | `LP-800`         | `LP800`            | kept (3 digits)              |
/// | `X1234AB`        | `X1234AB`          | kept (4 digits)              |
/// | `X7Q123456`      | `X7Q123456`        | withheld (6 digits in a row) |
/// | `4F9A-2C7B-1`    | `4F9A2C7B1`        | withheld (5 digits of 9)     |
/// | `4 8 2 1 3 9`    | `482139`           | withheld (6 digits in a row) |
///
/// This is eager on purpose: a long name with many digits is lost too.
fn serial_shaped(text: &str) -> bool {
    let (mut length, mut digits, mut run, mut longest) = (0_usize, 0_usize, 0_usize, 0_usize);
    for c in text.chars().filter(|c| c.is_alphanumeric()) {
        length = length.saturating_add(1);
        if c.is_numeric() {
            digits = digits.saturating_add(1);
            run = run.saturating_add(1);
            longest = longest.max(run);
        } else if c.is_ascii() {
            run = 0;
        }
    }
    longest >= 6 || (length >= 8 && digits >= 5)
}

/// Keys whose values are names of a kind of device: exposed in `fields`.
const NAME_KEYS: [&str; 8] = [
    "MFG",
    "MANUFACTURER",
    "MDL",
    "MODEL",
    "CMD",
    "COMMANDSET",
    "CLS",
    "CLASS",
];
/// Keys that describe in free text: never exposed, but not taken for serials.
const DESCRIPTIVE_KEYS: [&str; 4] = ["DES", "DESCRIPTION", "CID", "COMPATIBLEID"];

/// What may not appear in text an identity keeps.
#[derive(Clone, Default, PartialEq, Eq)]
struct Withheld {
    /// Serial numbers. `usb-wire` hides text holding the first four characters
    /// of one, which catches cut copies.
    serials: Serials,
    /// The last four characters of each serial number, which labels and names
    /// often carry.
    tails: Vec<String>,
    /// Values sent under unknown keys, canonical. Matched whole: by their
    /// first characters alone, ordinary words would hide each other.
    unknown: Vec<String>,
    /// Too much to remember, or a cut left nothing to match by.
    all: bool,
}

/// Adds `value` to a capped list; `false` if there is no room for it.
fn keep(list: &mut Vec<String>, value: String) -> bool {
    if list.contains(&value) {
        return true;
    }
    let room = list.len() < MAX_REMEMBERED;
    if room {
        list.push(value);
    }
    room
}

/// Is this key's value a comma-separated list of command sets?
fn is_list_key(key: &str) -> bool {
    matches!(canonical(key).as_str(), "CMD" | "COMMANDSET")
}

/// The serial keys as devices write them, beside the name and description ones.
const PLAIN_SERIAL_KEYS: [&str; 10] = [
    "SN",
    "SER",
    "SERN",
    "SERNUM",
    "SERNO",
    "CSN",
    "USN",
    "SERIAL",
    "SERIALNUMBER",
    "SERIAL NUMBER",
];

/// Does `bytes` start with a key that device IDs are known to start with? If
/// not, its first two bytes may be a length header, whatever their values.
fn starts_with_known_key(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.split_once(':').is_some_and(|(key, _)| {
        let key = fold(key).to_uppercase();
        // Exactly: header bytes glued to a key must not pass as part of it.
        is_known_key(&key) || key == "COMMAND SET" || PLAIN_SERIAL_KEYS.contains(&key.as_str())
    })
}

/// Is a value under this key free to be a name or a description?
fn is_known_key(key_form: &str) -> bool {
    NAME_KEYS.contains(&key_form) || DESCRIPTIVE_KEYS.contains(&key_form)
}

impl Withheld {
    /// Everything in all that was received, including what the parser
    /// dropped. A key that is neither a serial key, a name nor a description
    /// may be a serial key spelled some other way, so its value is withheld
    /// too. `last` is the last pair kept of a text that was cut.
    fn in_text(received: &[u8], serials: &Serials, last: Option<&(String, String)>) -> Self {
        let mut withheld = Withheld {
            serials: serials.clone(),
            ..Withheld::default()
        };
        // `raw` may hold only the announced part of what was received, and
        // `usb-wire` compares only what it is given.
        let cut = last.is_some();
        withheld.serials.merge(Serials::from_id_text(received, cut));
        let text = String::from_utf8_lossy(received);
        let folded = fold(&text);
        if folded != text {
            withheld
                .serials
                .merge(Serials::from_id_text(folded.as_bytes(), cut));
        }
        // Separators are those of the text as sent.
        for part in text.split(';') {
            let Some((key, value)) = part.split_once(':') else {
                continue;
            };
            if usb_wire::is_serial_key(&fold(key)) {
                withheld.tail(value);
            } else if !is_known_key(&canonical(key)) {
                withheld.unknown(canonical(value), MIN_UNKNOWN_CHARS);
            }
        }
        if let Some((key, value)) = last {
            let key = fold(key);
            let serial = usb_wire::is_serial_key(&key);
            if serial || !is_known_key(&canonical(&key)) {
                let value = canonical(value);
                // Nothing of it arrived: any name may be the rest of it.
                withheld.all |= value.is_empty();
                // A cut serial is already searched for from one character.
                if !serial && !value.is_empty() {
                    withheld.unknown(value, 1);
                }
            }
        }
        withheld
    }

    fn serial(&mut self, serial: &str) {
        self.serials.merge(Serials::of(&fold(serial)));
        self.tail(serial);
    }

    fn tail(&mut self, serial: &str) {
        let form = canonical(serial);
        let length = form.chars().count();
        if length >= MIN_UNKNOWN_CHARS {
            let tail = form
                .chars()
                .skip(length.saturating_sub(MIN_UNKNOWN_CHARS))
                .collect();
            self.all |= !keep(&mut self.tails, tail);
        }
    }

    fn unknown(&mut self, value: String, least: usize) {
        if value.chars().count() >= least {
            self.all |= !keep(&mut self.unknown, value);
        }
    }

    /// Also withholds what `other` withholds.
    fn merge(&mut self, other: Withheld) {
        self.serials.merge(other.serials);
        for tail in other.tails {
            self.all |= !keep(&mut self.tails, tail);
        }
        for value in other.unknown {
            self.all |= !keep(&mut self.unknown, value);
        }
        self.all |= other.all;
    }

    /// The serial keys alone, of a length-framed answer read from its first
    /// byte, in case it had no header after all (a stray NUL before the text).
    /// Only serials: a real header glued to the first key would otherwise make
    /// that key unknown and hide an ordinary name.
    fn serial_keys(&mut self, received: &[u8]) {
        self.serials.merge(Serials::from_id_text(received, false));
        for part in String::from_utf8_lossy(received).split(';') {
            match part.split_once(':') {
                Some((key, value)) if usb_wire::is_serial_key(&fold(key)) => self.serial(value),
                _ => {}
            }
        }
    }

    fn withholds(&self, text: &str) -> bool {
        self.knows(text) || serial_shaped(&fold(text))
    }

    /// As [`withholds`](Self::withholds), for a list of command sets: each
    /// command is judged by its own shape, so that the digits of several do
    /// not add up to a serial. Known values are looked for in the whole list.
    fn withholds_list(&self, list: &str) -> bool {
        self.knows(list) || list.split(',').any(|item| serial_shaped(&fold(item)))
    }

    /// Does `text` hold anything the ID gave away?
    fn knows(&self, text: &str) -> bool {
        let text = fold(text);
        let form = canonical(&text);
        self.all
            || self.serials.hides(&text)
            || self
                .tails
                .iter()
                .chain(&self.unknown)
                .any(|v| form.contains(v.as_str()))
    }

    /// `text` made to fit, unless it may identify a unit or nothing is left.
    fn admit(&self, text: &str) -> Option<BoundedText> {
        let text = BoundedText::cut(text);
        (!text.as_str().is_empty() && !self.withholds(text.as_str())).then_some(text)
    }
}

/// The pair at the end of `text` that no `;` closes: it may be half of what
/// was sent.
fn unterminated(text: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(text);
    let (key, value) = text.rsplit(';').next()?.split_once(':')?;
    Some((key.to_string(), value.to_string()))
}

/// The last pair of a text known to be cut, closed by a `;` or not.
fn last_pair(text: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(text);
    let (key, value) = text.rsplit(';').find_map(|part| part.split_once(':'))?;
    Some((key.to_string(), value.to_string()))
}

/// A device's own words, made to fit, if they may be shown as the name of a
/// kind of device: `None` if they may identify the unit, or nothing is left.
/// This is the check [`DeviceIdentity::apply_device_id`] applies to names, for
/// a caller that holds raw descriptor strings.
///
/// `device_id` is the `GET_DEVICE_ID` answer, with or without its two length
/// bytes, if the device gave one. It need not parse: an answer the parser
/// refuses still hides its serial. A last pair that no `;` closes is taken as
/// possibly cut, and so is the last pair of an answer whose length header does
/// not match. Without an ID, text shaped like a serial is still refused.
///
/// What it cannot do: recognise a short or word-like serial that the ID does
/// not put under any key.
pub fn admit_name(device_id: Option<&[u8]>, text: &str) -> Option<BoundedText> {
    let mut withheld = Withheld::default();
    if let Some(bytes) = device_id {
        // No text ID starts below a space, so such a first byte is a header.
        // Any other first byte may be a header too (8192 bytes announced, or
        // more), unless the text starts with a key we know. When unsure, the
        // answer is read both ways: an extra reading can only hide more.
        let binary = bytes.first().is_some_and(|&b| b < 0x20);
        if binary {
            withheld.serial_keys(bytes);
        } else {
            // Parsing would add nothing: nobody said this text was cut, and
            // `in_text` reads all of it, past every limit of the parser.
            let last = unterminated(bytes);
            withheld.merge(Withheld::in_text(bytes, &Serials::default(), last.as_ref()));
        }
        if binary || !starts_with_known_key(bytes) {
            // The parser applies a length that is too long or too short.
            if let Ok(id) = parse_device_id_response(bytes) {
                withheld.merge(id.withheld);
            }
            let body = bytes.get(2..).unwrap_or_default();
            // It refuses a length too small to count its own two bytes, so
            // that cut is applied here.
            let last = match bytes {
                [0, 0 | 1, ..] => last_pair(body),
                _ => unterminated(body),
            };
            withheld.merge(Withheld::in_text(body, &Serials::default(), last.as_ref()));
        }
    }
    withheld.admit(text)
}

/// The model a device named, kept to be compared and never read back: a model
/// name can look like a serial number (and a device can put its serial there),
/// yet a driver still has to be chosen by it. It does not print and has no way
/// to get the text out.
///
/// An ID that names two different models (`MDL:A;MODEL:B;`) gives a key that
/// is [conflicting](Self::is_conflicting): it matches nothing, so no driver is
/// chosen by whichever pair happened to come first.
#[derive(Clone, PartialEq, Eq)]
pub struct ModelKey(Option<BoundedText>);

impl ModelKey {
    fn of(value: &str) -> Option<Self> {
        let text = BoundedText::cut(value.trim());
        (!text.as_str().is_empty()).then_some(ModelKey(Some(text)))
    }

    /// Did the ID name disagreeing models? Holds neither of them.
    pub fn is_conflicting(&self) -> bool {
        self.0.is_none()
    }

    /// Is this the model `candidate`, ignoring ASCII case and outer spaces?
    pub fn matches(&self, candidate: &str) -> bool {
        self.0
            .as_ref()
            .is_some_and(|model| same_model(model.as_str(), candidate))
    }
}

fn same_model(model: &str, candidate: &str) -> bool {
    model.trim().eq_ignore_ascii_case(candidate.trim())
}

impl fmt::Debug for ModelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// UTF-8 of at most [`MAX_TEXT_BYTES`] bytes with no control or invisible
/// direction character. The text may identify a device, so `Debug` does not
/// show it and there is no `Display`: [`as_str`](BoundedText::as_str) is the
/// only way to read it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoundedText(String);

/// Why text was refused. Holds none of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextError {
    TooLong,
    ControlCharacter,
}

impl BoundedText {
    /// Accepts `text` as it is, or says why not.
    pub fn new(text: &str) -> Result<Self, TextError> {
        if text.len() > MAX_TEXT_BYTES {
            Err(TextError::TooLong)
        } else if text.chars().any(forbidden) {
            Err(TextError::ControlCharacter)
        } else {
            Ok(BoundedText(text.to_string()))
        }
    }

    /// Makes `text` fit: forbidden characters are removed and what is left is
    /// cut at the last whole character within the limit. Only the first
    /// [`MAX_CUT_SCAN_BYTES`] bytes are read.
    pub fn cut(text: &str) -> Self {
        let mut out = String::new();
        let read = text
            .char_indices()
            .take_while(|&(at, _)| at < MAX_CUT_SCAN_BYTES);
        for (_, c) in read.filter(|&(_, c)| !forbidden(c)) {
            if out.len().saturating_add(c.len_utf8()) > MAX_TEXT_BYTES {
                break;
            }
            out.push(c);
        }
        BoundedText(out)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for BoundedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<text>")
    }
}

/// A serial number. It identifies one physical device (and so often a person
/// or a place), so it prints as `<redacted>`; [`expose`](Redacted::expose) is
/// the only way to read it.
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted(BoundedText);

impl Redacted {
    pub fn new(serial: BoundedText) -> Self {
        Redacted(serial)
    }

    /// The serial number itself. Think before logging the result.
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl fmt::Display for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Where a device is. Drivers treat this as opaque.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DeviceAddress {
    Usb { bus_path: BoundedText },
    Net { host: BoundedText, port: u16 },
    Ble { id: BoundedText },
    Serial { port: BoundedText },
}

/// What the device is currently acting as. A label printer in its "mass
/// storage" mode is present but cannot print, and the user must be told so.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceMode {
    Printer,
    MassStorage,
    FirmwareUpdate,
    Unknown,
}

/// USB vendor and product numbers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UsbIds {
    pub vendor: u16,
    pub product: u16,
}

/// One device, however it was found.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub address: DeviceAddress,
    pub make: Option<BoundedText>,
    /// The model as it may be shown: absent if it may identify the unit. To
    /// choose a driver use [`model_matches`](Self::model_matches), not this.
    pub model: Option<BoundedText>,
    /// The model as the last device ID named it, for comparing only.
    pub model_key: Option<ModelKey>,
    /// At most [`MAX_COMMAND_SETS`].
    pub command_sets: Vec<BoundedText>,
    pub usb: Option<UsbIds>,
    pub serial: Option<Redacted>,
    pub uuid: Option<[u8; 16]>,
    pub mode: DeviceMode,
}

impl DeviceIdentity {
    /// Nothing known but where it is.
    pub fn new(address: DeviceAddress) -> Self {
        DeviceIdentity {
            address,
            make: None,
            model: None,
            model_key: None,
            command_sets: Vec::new(),
            usb: None,
            serial: None,
            uuid: None,
            mode: DeviceMode::Unknown,
        }
    }

    /// Is this the model `candidate`? Answers by what the device ID named,
    /// shown or not; without one, by [`model`](Self::model).
    pub fn model_matches(&self, candidate: &str) -> bool {
        match (&self.model_key, &self.model) {
            (Some(key), _) => key.matches(candidate),
            (None, Some(model)) => {
                !model.as_str().is_empty() && same_model(model.as_str(), candidate)
            }
            (None, None) => false,
        }
    }

    /// Did the last device ID that named a model name disagreeing ones? Then
    /// [`model_matches`](Self::model_matches) refuses every candidate.
    pub fn model_conflict(&self) -> bool {
        self.model_key
            .as_ref()
            .is_some_and(ModelKey::is_conflicting)
    }

    /// The model if it may be shown to a person.
    pub fn shown_model(&self) -> Option<&str> {
        self.model.as_ref().map(BoundedText::as_str)
    }

    /// Fills in what a device-ID string says. Fields it does not mention are
    /// left alone, except that text which may identify the unit is removed,
    /// whether it is new or was already there.
    pub fn apply_device_id(&mut self, id: &DeviceId1284) {
        // Everything the whole ID revealed, and the serials old and new: the
        // identity may hold text learned from another source.
        let mut withheld = id.withheld.clone();
        for serial in self.serial.iter().chain(&id.serial) {
            withheld.serial(serial.expose());
        }
        if let Some(serial) = &id.serial {
            self.serial = Some(serial.clone());
        }
        self.command_sets.truncate(MAX_COMMAND_SETS);
        self.make = self.make.take().and_then(|t| withheld.admit(t.as_str()));
        self.model = self.model.take().and_then(|t| withheld.admit(t.as_str()));
        self.command_sets
            .retain(|t| !withheld.withholds(t.as_str()));
        if let Some(make) = &id.manufacturer {
            self.make = withheld.admit(make);
        }
        if id.model_key.is_some() || id.model.is_some() {
            self.model_key = id.model_key.clone();
            // Also when it may not be shown: the older name is gone.
            self.model = id.model.as_deref().and_then(|m| withheld.admit(m));
        }
        if !id.command_sets.is_empty() {
            self.command_sets = id
                .command_sets
                .iter()
                .take(MAX_COMMAND_SETS)
                .filter_map(|c| withheld.admit(c))
                .collect();
        }
    }
}

/// A keyed hash chosen and keyed by the application: a MAC such as
/// HMAC-SHA-256 under a secret key of at least 128 bits. This crate holds no
/// key and draws no randomness.
///
/// A serial number has little entropy, so a plain or publicly salted hash can
/// be reversed by trying every value. Only a secret key prevents that.
pub trait KeyedHash {
    /// The MAC of `message`, or `None` if the key cannot be used.
    fn keyed_hash(&self, message: &[u8]) -> Option<[u8; 32]>;
}

/// Which unit a device is, as a keyed hash. Stable for one key. It still
/// follows one unit around, so it does not print; `bytes` is the only way to
/// read it (for `device-link`'s `Fingerprint`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceFingerprint([u8; 32]);

impl DeviceFingerprint {
    pub fn bytes(&self) -> [u8; 32] {
        self.0
    }
}

impl fmt::Debug for DeviceFingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Separates these messages from anything else hashed with the same key.
const FINGERPRINT_DOMAIN: &[u8] = b"device-identity/fingerprint/v1\0";
/// A serial this long may have been cut to fit [`BoundedText`], and two units
/// could then share it.
const MAX_WHOLE_SERIAL_BYTES: usize = MAX_TEXT_BYTES.saturating_sub(4);

/// A serial that can tell units apart: not empty, not possibly cut, not
/// damaged in decoding, and not one repeated character (a common placeholder).
fn tells_units_apart(serial: &str) -> bool {
    let form = canonical(serial);
    let mut chars = form.chars();
    let first = chars.next();
    serial.len() <= MAX_WHOLE_SERIAL_BYTES
        && !serial.contains('\u{fffd}')
        && chars.any(|c| Some(c) != first)
}

impl DeviceIdentity {
    /// Which unit this is, or `None` if nothing here can tell it from another
    /// of its kind (so a caller that must stay with one device refuses it).
    ///
    /// The first of these that is usable is hashed: the serial number (with
    /// the USB vendor, not the product, which changes with the device's mode),
    /// the UUID, a BLE id. A network host or a port path names a place, not a
    /// unit.
    ///
    /// ```text
    ///   domain | kind (1) | vendor known (1) | vendor (2) | identifier
    /// ```
    pub fn fingerprint(&self, key: &dyn KeyedHash) -> Option<DeviceFingerprint> {
        let serial = self.serial.as_ref().map(Redacted::expose);
        let (kind, identifier): (u8, &[u8]) =
            match (serial.filter(|s| tells_units_apart(s)), &self.uuid) {
                (Some(serial), _) => (1, serial.as_bytes()),
                (None, Some(uuid)) if *uuid != [0; 16] => (2, uuid),
                _ => match &self.address {
                    DeviceAddress::Ble { id } if !id.as_str().is_empty() => {
                        (3, id.as_str().as_bytes())
                    }
                    _ => return None,
                },
            };
        // Only a serial number is scoped by its maker.
        let vendor = self.usb.filter(|_| kind == 1).map(|usb| usb.vendor);
        let mut message = Vec::from(FINGERPRINT_DOMAIN);
        message.push(kind);
        message.push(u8::from(vendor.is_some()));
        message.extend_from_slice(&vendor.unwrap_or(0).to_be_bytes());
        message.extend_from_slice(identifier);
        key.keyed_hash(&message).map(DeviceFingerprint)
    }
}

// No device text is formatted: a serial number can be anywhere in it, under any
// key or none. Printing also costs the same whatever the public fields hold.
impl fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceIdentity")
            .field("address", &self.address)
            .field("make", &self.make)
            .field("model", &self.model)
            .field("model_key", &self.model_key)
            .field("command_sets", &self.command_sets.len())
            .field("usb", &self.usb)
            .field("serial", &self.serial)
            // A UUID can be derived from a serial number; say only if known.
            .field("uuid", &self.uuid.map(|_| "<redacted>"))
            .field("mode", &self.mode)
            .finish()
    }
}

impl fmt::Debug for DeviceId1284 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let present = |t: &Option<String>| t.as_ref().map(|_| "<text>");
        f.debug_struct("DeviceId1284")
            .field("manufacturer", &present(&self.manufacturer))
            .field("model", &present(&self.model))
            .field("command_sets", &self.command_sets.len())
            .field("fields", &self.fields.len())
            .field("serial", &self.serial)
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// The fields of an IEEE 1284 device-ID string.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceId1284 {
    pub manufacturer: Option<String>,
    /// The model if it may be shown. To choose a driver use `model_key`.
    pub model: Option<String>,
    /// The model for comparing only, whether or not it may be shown.
    pub model_key: Option<ModelKey>,
    pub command_sets: Vec<String>,
    /// Every pair in order. Only the values of make, model, command-set and
    /// class keys are kept; the rest, and anything that may identify the unit,
    /// read `<redacted>`.
    pub fields: Vec<(String, String)>,
    pub serial: Option<Redacted>,
    /// Some of the text is missing: the caller said it was cut
    /// ([`parse_truncated_device_id`]), the announced length did not match, or
    /// a limit dropped part of it. Setting it by hand withholds nothing.
    pub truncated: bool,
    /// What the whole ID showed may not appear in an identity's text.
    withheld: Withheld,
}

impl DeviceId1284 {
    /// Did the ID name disagreeing models? Then `model` is absent and
    /// `model_key` matches nothing.
    pub fn model_conflict(&self) -> bool {
        self.model_key
            .as_ref()
            .is_some_and(ModelKey::is_conflicting)
    }
}

/// Why a device-ID string was refused. Holds none of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdError {
    TooLong,
    /// A part is not `KEY:VALUE`, or a key is empty.
    Malformed,
}

/// Parses `KEY:VALUE;` text, without any transport framing, that is known to
/// be all of it. If it is not, use [`parse_truncated_device_id`], or
/// [`parse_device_id_response`] for a length-framed response.
pub fn parse_device_id(text: &[u8]) -> Result<DeviceId1284, IdError> {
    parse_text(text, false)
}

/// Parses text the transport knows was cut short (less arrived than was
/// announced, or the announced length was shorter than what arrived). Its last
/// pair may be half a value, so that pair is withheld.
pub fn parse_truncated_device_id(text: &[u8]) -> Result<DeviceId1284, IdError> {
    parse_text(text, true)
}

/// Parses a `GET_DEVICE_ID` response: a 2-byte big-endian length, which counts
/// itself, then the text. Give it everything that arrived. A length that
/// promises more, or less (NUL padding apart), than arrived marks the result
/// truncated.
pub fn parse_device_id_response(response: &[u8]) -> Result<DeviceId1284, IdError> {
    if response.len() > MAX_DEVICE_ID_BYTES.saturating_add(2) {
        return Err(IdError::TooLong);
    }
    let [high, low, body @ ..] = response else {
        return Err(IdError::Malformed);
    };
    let declared = usize::from(u16::from_be_bytes([*high, *low]));
    let announced = declared.checked_sub(2).ok_or(IdError::Malformed)?;
    let left_over = body
        .get(announced..)
        .is_some_and(|rest| rest.iter().any(|&b| b != 0));
    // Bytes past the announced end mean the text was cut there, perhaps inside
    // a key; `usb-wire` is told so, or it would call half a pair damage.
    let raw = match body.get(..announced).filter(|_| left_over) {
        Some(kept) => usb_wire::parse_device_id_text(kept, true),
        None => usb_wire::parse_device_id_response(response),
    }
    .map_err(|_| IdError::Malformed)?;
    Ok(read(&raw, body, raw.truncated))
}

fn parse_text(text: &[u8], cut: bool) -> Result<DeviceId1284, IdError> {
    if text.len() > MAX_DEVICE_ID_BYTES {
        return Err(IdError::TooLong);
    }
    let raw = usb_wire::parse_device_id_text(text, cut).map_err(|_| IdError::Malformed)?;
    Ok(read(&raw, text, raw.truncated))
}

/// Turns the parsed pairs into fields. `received` is all that arrived and
/// `cut` says that some of the text is missing from `raw`.
fn read(raw: &usb_wire::DeviceId, received: &[u8], cut: bool) -> DeviceId1284 {
    let last = raw.pairs().last().filter(|_| cut);
    let withheld = Withheld::in_text(received, raw.serials(), last);
    // When anything was cut, the last pair kept may be a fragment: of a name,
    // or of a serial number which then matches nothing.
    let whole_pairs = raw.pairs().len().saturating_sub(usize::from(cut));
    // The first pair with one of these keys, unless it may be cut. An empty
    // model value names nothing and is passed over.
    let whole = |names: [&str; 2]| {
        names
            .iter()
            .find_map(|name| {
                raw.pairs().iter().enumerate().find(|(_, (key, value))| {
                    key.eq_ignore_ascii_case(name)
                        && !(is_model_key(key) && value.trim().is_empty())
                })
            })
            .filter(|(at, _)| *at < whole_pairs)
    };
    // The same, if it may be shown.
    let first = |names: [&str; 2]| {
        whole(names)
            .filter(|(_, (key, value))| {
                if is_list_key(key) {
                    !withheld.withholds_list(value)
                } else {
                    !withheld.withholds(value)
                }
            })
            .map(|(_, (_, value))| value.clone())
    };
    let disagree = models_disagree(raw, whole_pairs);
    let command_sets = first(["CMD", "COMMAND SET"])
        .map(|list| {
            list.split(',')
                .map(str::trim)
                .filter(|c| !c.is_empty() && !withheld.withholds(c))
                .take(MAX_COMMAND_SETS)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let mut serial = None;
    let mut fields = Vec::new();
    for (at, (key, value)) in raw.pairs().iter().enumerate() {
        let is_serial = usb_wire::is_serial_key(key);
        // The first non-empty one wins.
        if is_serial && serial.is_none() && at < whole_pairs && !canonical(value).is_empty() {
            serial = Some(Redacted::new(BoundedText::cut(value)));
        }
        let shown = at < whole_pairs
            && !is_serial
            && NAME_KEYS.contains(&canonical(key).as_str())
            && if is_list_key(key) {
                !withheld.withholds_list(value)
            } else {
                !withheld.withholds(value)
            };
        let redacted = || usb_wire::serial::REDACTED.to_string();
        fields.push((
            if withheld.withholds(key) {
                redacted()
            } else {
                key.clone()
            },
            if shown { value.clone() } else { redacted() },
        ));
    }
    DeviceId1284 {
        manufacturer: first(["MFG", "MANUFACTURER"]),
        model: first(["MDL", "MODEL"]).filter(|_| !disagree),
        model_key: if disagree {
            Some(ModelKey(None))
        } else {
            whole(["MDL", "MODEL"]).and_then(|(_, (_, value))| ModelKey::of(value))
        },
        command_sets,
        fields,
        serial,
        truncated: cut,
        withheld,
    }
}

fn is_model_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("MDL") || key.eq_ignore_ascii_case("MODEL")
}

/// Do the model pairs name more than one model? Every `MDL` and `MODEL` pair
/// is read, not only the first. Empty values name nothing. The pair a cut ran
/// through (at `whole_pairs` or later) may be half a name, so it disagrees only
/// if a whole name does not begin with it.
///
/// ```text
///   MDL:QL-800;MODEL:ql-800      agree
///   MDL:QL-800;MDL:QL-810W;      disagree
///   MDL:QL-800;MDL:QL-8  (cut)   agree: QL-800, perhaps
///   MDL:QL-800;MDL:QL-81 (cut)   disagree: not the start of QL-800
/// ```
fn models_disagree(raw: &usb_wire::DeviceId, whole_pairs: usize) -> bool {
    let mut named: Option<&str> = None;
    for (at, (key, value)) in raw.pairs().iter().enumerate() {
        let value = value.trim();
        if !is_model_key(key) || value.is_empty() {
            continue;
        }
        match named {
            Some(model) if at < whole_pairs => {
                if !same_model(model, value) {
                    return true;
                }
            }
            Some(model) => {
                let start = model.as_bytes().get(..value.len());
                if !start.is_some_and(|s| s.eq_ignore_ascii_case(value.as_bytes())) {
                    return true;
                }
            }
            // The cut pair is last, so nothing is compared with it.
            None => named = Some(value),
        }
    }
    false
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
