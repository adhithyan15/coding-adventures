//! # From data codewords to the message
//!
//! A Data Matrix message is a stream of 8-bit codewords. It starts in
//! **ASCII** mode; some codewords switch ("latch") into a denser mode and back:
//!
//! | Mode | Packs | Good for |
//! |------|-------|----------|
//! | ASCII | 1 char, or 2 digits, per codeword | general text, numbers |
//! | C40 / Text | 3 values per 2 codewords | upper / lower case text |
//! | X12 | 3 values per 2 codewords | EDI data |
//! | EDIFACT | 4 six-bit values per 3 codewords | punctuation-heavy caps |
//! | Base 256 | 1 byte per codeword | arbitrary bytes |
//!
//! The rule everywhere here: anything the standard does not define rejects the
//! whole symbol. A guess would be a wrong read.

use crate::{DecodeError, Eci, StructuredAppend};
use alloc::vec::Vec;

const BAD: DecodeError = DecodeError::Malformed;

/// What a symbol's data codewords say.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Message {
    pub bytes: Vec<u8>,
    pub gs1: bool,
    pub eci: Vec<Eci>,
    pub structured_append: Option<StructuredAppend>,
}

/// The pseudo-random offset the standard adds to the codeword at 1-based
/// `position`, so that long runs do not print as regular patterns.
fn scramble(position: usize, modulus: usize) -> usize {
    (149 * position) % modulus + 1
}

struct Reader<'a> {
    words: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn left(&self) -> usize {
        self.words.len() - self.at
    }

    fn next(&mut self) -> Result<u8, DecodeError> {
        let word = *self.words.get(self.at).ok_or(BAD)?;
        self.at += 1;
        Ok(word)
    }
}

/// Decode the whole data codeword stream.
pub(crate) fn decode(words: &[u8]) -> Result<Message, DecodeError> {
    let mut reader = Reader { words, at: 0 };
    let mut out = Message::default();
    let mut trailer = false;
    let mut upper = false;
    // Index of the first codeword that carries data: 4 after a structured
    // append header.
    let mut start = 0;

    while reader.left() > 0 {
        let position = reader.at;
        let word = reader.next()?;
        // An upper shift must be followed by one plain ASCII character.
        if upper && !(1..=128).contains(&word) {
            return Err(BAD);
        }
        match word {
            0 => return Err(BAD),
            1..=128 => {
                let shift = if upper { 128 } else { 0 };
                out.bytes.push(word - 1 + shift);
                upper = false;
            }
            129 => {
                // End of data: the rest must be exactly the padding sequence.
                while reader.left() > 0 {
                    let expected = (129 + scramble(reader.at + 1, 253) - 1) % 254 + 1;
                    if usize::from(reader.next()?) != expected {
                        return Err(BAD);
                    }
                }
            }
            130..=229 => {
                let pair = word - 130;
                out.bytes.extend([b'0' + pair / 10, b'0' + pair % 10]);
            }
            230 => c40(&mut reader, &mut out, false)?,
            231 => base256(&mut reader, &mut out)?,
            232 => {
                if position == start {
                    out.gs1 = true;
                } else if position == start + 1 && !out.gs1 {
                    // AIM application indicator: changes what the data means.
                    return Err(DecodeError::UnsupportedFeature);
                } else {
                    out.bytes.push(29);
                }
            }
            233 => {
                if position != 0 {
                    return Err(BAD);
                }
                let sequence = reader.next()?;
                let file_id = [reader.next()?, reader.next()?];
                let index = (sequence >> 4) + 1;
                let total = 17 - (sequence & 0x0F);
                if !(2..=16).contains(&total)
                    || index > total
                    || file_id.iter().any(|id| *id == 0 || *id == 255)
                {
                    return Err(BAD);
                }
                out.structured_append = Some(StructuredAppend {
                    index,
                    total,
                    file_id,
                });
                start = 4;
            }
            // Reader programming reconfigures a scanner; it is not data.
            234 => return Err(DecodeError::UnsupportedFeature),
            235 => upper = true,
            236 | 237 => {
                if position != start {
                    return Err(BAD);
                }
                out.bytes.extend_from_slice(b"[)>\x1e");
                out.bytes
                    .extend_from_slice(if word == 236 { b"05" } else { b"06" });
                out.bytes.push(0x1d);
                trailer = true;
            }
            238 => x12(&mut reader, &mut out)?,
            239 => c40(&mut reader, &mut out, true)?,
            240 => edifact(&mut reader, &mut out)?,
            241 => eci(&mut reader, &mut out)?,
            // A stray unlatch as the very last codeword carries nothing.
            254 if reader.left() == 0 => {}
            _ => return Err(BAD),
        }
    }
    if upper {
        return Err(BAD);
    }
    if trailer {
        out.bytes.extend_from_slice(b"\x1e\x04");
    }
    Ok(out)
}

/// The next pair of codewords as three values, or `None` when the mode ends:
/// an explicit unlatch (254), or a single codeword left (which is ASCII).
fn triple(reader: &mut Reader<'_>) -> Result<Option<[u8; 3]>, DecodeError> {
    if reader.left() < 2 {
        if reader.words.get(reader.at) == Some(&254) {
            reader.at += 1;
        }
        return Ok(None);
    }
    let first = reader.next()?;
    if first == 254 {
        return Ok(None);
    }
    let value = (u32::from(first) * 256 + u32::from(reader.next()?))
        .checked_sub(1)
        .ok_or(BAD)?;
    if value >= 40 * 40 * 40 {
        return Err(BAD);
    }
    Ok(Some([
        (value / 1600) as u8,
        (value / 40 % 40) as u8,
        (value % 40) as u8,
    ]))
}

/// C40 and Text mode. They differ only in which case is the cheap one.
fn c40(reader: &mut Reader<'_>, out: &mut Message, text: bool) -> Result<(), DecodeError> {
    // `set` is the pending shift: 0 none, 1..=3 for the next value.
    let mut set = 0u8;
    let mut upper = false;
    while let Some(values) = triple(reader)? {
        for v in values {
            let character = match set {
                0 => match v {
                    0..=2 => {
                        set = v + 1;
                        continue;
                    }
                    3 => b' ',
                    4..=13 => b'0' + v - 4,
                    14..=39 => (if text { b'a' } else { b'A' }) + v - 14,
                    _ => return Err(BAD),
                },
                1 if v < 32 => v,
                2 => match v {
                    0..=14 => b'!' + v,
                    15..=21 => b':' + v - 15,
                    22..=26 => b'[' + v - 22,
                    // FNC1 as a separator.
                    27 => 29,
                    30 if !upper => {
                        upper = true;
                        set = 0;
                        continue;
                    }
                    _ => return Err(BAD),
                },
                3 if v < 32 => match v {
                    1..=26 if text => b'A' + v - 1,
                    _ => 96 + v,
                },
                _ => return Err(BAD),
            };
            set = 0;
            out.bytes
                .push(if upper { character | 0x80 } else { character });
            upper = false;
        }
    }
    // A final lone "shift 1" is how a short last triple is padded out.
    if upper || set > 1 {
        return Err(BAD);
    }
    Ok(())
}

fn x12(reader: &mut Reader<'_>, out: &mut Message) -> Result<(), DecodeError> {
    while let Some(values) = triple(reader)? {
        for v in values {
            out.bytes.push(match v {
                0 => b'\r',
                1 => b'*',
                2 => b'>',
                3 => b' ',
                4..=13 => b'0' + v - 4,
                14..=39 => b'A' + v - 14,
                _ => return Err(BAD),
            });
        }
    }
    Ok(())
}

fn edifact(reader: &mut Reader<'_>, out: &mut Message) -> Result<(), DecodeError> {
    // With two or fewer codewords left the symbol is back in ASCII.
    while reader.left() > 2 {
        let start = reader.at;
        let mut bits = 0u32;
        for _ in 0..3 {
            bits = bits << 8 | u32::from(reader.next()?);
        }
        for i in 0..4 {
            let v = (bits >> (18 - 6 * i) & 0x3F) as u8;
            if v == 0x1F {
                // Unlatch: ASCII resumes at the next whole codeword.
                reader.at = start + (i + 1).min(3);
                return Ok(());
            }
            out.bytes.push(if v & 0x20 == 0 { v | 0x40 } else { v });
        }
    }
    Ok(())
}

/// Read one Base 256 codeword and remove its scrambling.
fn unscramble(reader: &mut Reader<'_>) -> Result<u8, DecodeError> {
    let position = reader.at + 1;
    let word = reader.next()?;
    Ok(word.wrapping_sub(scramble(position, 255) as u8))
}

fn base256(reader: &mut Reader<'_>, out: &mut Message) -> Result<(), DecodeError> {
    let first = usize::from(unscramble(reader)?);
    let length = match first {
        0 => reader.left(),
        1..=249 => first,
        _ => 250 * (first - 249) + usize::from(unscramble(reader)?),
    };
    if length > reader.left() {
        return Err(BAD);
    }
    for _ in 0..length {
        out.bytes.push(unscramble(reader)?);
    }
    Ok(())
}

/// Extended Channel Interpretation: one to three codewords naming how later
/// bytes should be read. The bytes themselves are not changed.
fn eci(reader: &mut Reader<'_>, out: &mut Message) -> Result<(), DecodeError> {
    let word = |reader: &mut Reader<'_>| -> Result<u32, DecodeError> {
        let w = reader.next()?;
        (1..=254).contains(&w).then(|| u32::from(w)).ok_or(BAD)
    };
    let first = word(reader)?;
    let designator = match first {
        1..=127 => first - 1,
        128..=191 => (first - 128) * 254 + 127 + word(reader)? - 1,
        192..=207 => {
            let second = word(reader)?;
            (first - 192) * 64_516 + 16_383 + (second - 1) * 254 + word(reader)? - 1
        }
        _ => return Err(BAD),
    };
    if designator > 999_999 {
        return Err(BAD);
    }
    out.eci.push(Eci {
        offset: out.bytes.len(),
        designator,
    });
    Ok(())
}
