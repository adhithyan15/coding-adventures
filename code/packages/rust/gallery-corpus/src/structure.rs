//! What a picture file is made of, read from its headers.
//!
//! The nightly lane runs thousands of real files. "They all passed" means
//! little without knowing **which structures** they held: a corpus of seven
//! hundred baseline 4:2:0 photographs says nothing about restart markers. This
//! module answers that with a set of short keys, and also says what the case
//! line needs: the declared size, and whether a refusal would be a bug.
//!
//! ```text
//!   bytes ──magic──▶ JPEG markers │ GIF blocks │ PNG chunks
//!                         │
//!                         ▼
//!   Structure { format, width, height, supported, keys: {"jpeg.progressive", ...} }
//! ```
//!
//! It is a **header walker, not a decoder**: pixels are never expanded, work
//! is linear in the input, there is no recursion, and a file that ends early or
//! lies simply stops the walk. A key therefore means "the file says it has
//! this", which is what a coverage report needs.
//!
//! ## The support matrix (IC19 section 2.1)
//!
//! | format | a refusal is a bug when |
//! |---|---|
//! | JPEG | sequential Huffman, 8 bit, 1 or 3 components, one scan |
//! | GIF | exactly one image |
//! | PNG | 8 bit, colour type 2 or 6, not interlaced |

use std::collections::BTreeSet;

use crate::manifest::Format;

/// What the headers of one file say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Structure {
    /// From the first bytes, never from a name.
    pub format: Format,
    /// Declared width; 0 if the file never says.
    pub width: u32,
    /// Declared height; 0 if the file never says.
    pub height: u32,
    /// Whether the decoders claim to read a file like this.
    pub supported: bool,
    /// Structure keys, sorted and without repeats.
    pub keys: BTreeSet<String>,
}

/// Reads the structure of a JPEG, GIF or PNG; `None` for anything else.
pub fn inspect(bytes: &[u8]) -> Option<Structure> {
    let format = match bytes {
        [0xFF, 0xD8, ..] => Format::Jpeg,
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Format::Gif,
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Format::Png,
        _ => return None,
    };
    let mut found = Structure {
        format,
        width: 0,
        height: 0,
        supported: false,
        keys: BTreeSet::new(),
    };
    // A walker returns `None` where the file stops making sense.
    let complete = match format {
        Format::Jpeg => jpeg(bytes, &mut found),
        Format::Gif => gif(bytes, &mut found),
        Format::Png => png(bytes, &mut found),
    };
    if complete.is_none() {
        found.keys.insert(format!("{}.truncated", format.name()));
    }
    Some(found)
}

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(pair.try_into().ok()?))
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(pair.try_into().ok()?))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(quad.try_into().ok()?))
}

fn byte(bytes: &[u8], at: usize) -> Option<u8> {
    bytes.get(at).copied()
}

fn plus(a: usize, b: usize) -> Option<usize> {
    a.checked_add(b)
}

// ─── JPEG ───────────────────────────────────────────────────────────────────

/// The names of the frame markers `C0..=CF` (C4, C8 and CC are not frames).
fn frame_kind(marker: u8) -> &'static str {
    match marker {
        0xC0 => "baseline",
        0xC1 => "extended",
        0xC2 => "progressive",
        0xC3 => "lossless",
        0xC9 => "arith-ext",
        0xCA => "arith-prog",
        _ => "other-process",
    }
}

fn sampling_name(factors: &[u8]) -> &'static str {
    match factors {
        [_] => "grey",
        [0x11, 0x11, 0x11] => "4:4:4",
        [0x21, 0x11, 0x11] => "4:2:2",
        [0x12, 0x11, 0x11] => "4:4:0",
        [0x22, 0x11, 0x11] => "4:2:0",
        [0x41, 0x11, 0x11] => "4:1:1",
        _ => "other",
    }
}

fn jpeg_frame(marker: u8, body: &[u8], found: &mut Structure) -> Option<()> {
    let kind = frame_kind(marker);
    found.keys.insert(format!("jpeg.{kind}"));
    let precision = byte(body, 0)?;
    found.keys.insert(format!("jpeg.precision={precision}"));
    found.height = u32::from(be16(body, 1)?);
    found.width = u32::from(be16(body, 3)?);
    let components = usize::from(byte(body, 5)?);
    let factors: Vec<u8> = body
        .get(6..)?
        .as_chunks::<3>()
        .0
        .iter()
        .take(components)
        .map(|&[_, factor, _]| factor)
        .collect();
    if factors.len() != components {
        return None;
    }
    if components == 4 {
        found
            .keys
            .insert("jpeg.components=4(CMYK/YCCK)".to_string());
    } else {
        found
            .keys
            .insert(format!("jpeg.sampling={}", sampling_name(&factors)));
    }
    found.supported =
        matches!(marker, 0xC0 | 0xC1) && precision == 8 && matches!(components, 1 | 3);
    Some(())
}

/// The EXIF orientation tag (0x0112) of IFD0.
fn exif_orientation(tiff: &[u8]) -> Option<u16> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |at| {
        if little {
            le16(tiff, at)
        } else {
            be16(tiff, at)
        }
    };
    let long = |at: usize| {
        let (a, b) = (short(at)?, short(plus(at, 2)?)?);
        let (high, low) = if little { (b, a) } else { (a, b) };
        Some(u32::from(high) << 16 | u32::from(low))
    };
    let ifd = usize::try_from(long(4)?).ok()?;
    let entries = usize::from(short(ifd)?);
    for index in 0..entries {
        let at = plus(plus(ifd, 2)?, index.checked_mul(12)?)?;
        if short(at)? == 0x0112 {
            return short(plus(at, 8)?);
        }
    }
    None
}

fn jpeg_application(marker: u8, body: &[u8], found: &mut Structure) {
    let key = match marker {
        0xE1 => {
            let orientation = body.strip_prefix(b"Exif\0\0").and_then(exif_orientation);
            if let Some(value @ 1..=8) = orientation {
                found.keys.insert(format!("exif.orientation={value}"));
            }
            body.starts_with(b"Exif\0\0").then_some("jpeg.exif")
        }
        0xE2 if body.starts_with(b"ICC_PROFILE\0") => Some("jpeg.icc"),
        0xE2 if body.starts_with(b"MPF\0") => Some("jpeg.mpf(multi-picture)"),
        0xEE if body.starts_with(b"Adobe") => Some("jpeg.adobe"),
        _ => None,
    };
    if let Some(key) = key {
        found.keys.insert(key.to_string());
    }
}

/// The position of the marker that ends the entropy-coded data at `at`.
/// `FF00` is a stuffed byte, `FFD0..D7` restarts and `FFFF` fill.
fn end_of_scan(bytes: &[u8], mut at: usize, found: &mut Structure) -> usize {
    while let Some(pair) = bytes.get(at..plus(at, 2).unwrap_or(at)) {
        match *pair {
            [0xFF, 0xD0..=0xD7] => {
                found.keys.insert("jpeg.restart-markers".to_string());
            }
            [0xFF, next] if next != 0 && next != 0xFF => return at,
            _ => {}
        }
        at = at.saturating_add(1);
    }
    bytes.len()
}

fn jpeg(bytes: &[u8], found: &mut Structure) -> Option<()> {
    let mut at = 2usize;
    let mut scans = 0usize;
    loop {
        // Stray bytes before a marker are skipped, as libjpeg skips them;
        // stopping here would report no size for a file it can read.
        if byte(bytes, at)? != 0xFF {
            found.keys.insert("jpeg.junk-between-markers".to_string());
            at = plus(at, 1)?;
            continue;
        }
        let marker = byte(bytes, plus(at, 1)?)?;
        match marker {
            0x00 => {
                found.keys.insert("jpeg.junk-between-markers".to_string());
                at = plus(at, 2)?;
            }
            0xFF => at = plus(at, 1)?,
            0x01 | 0xD0..=0xD8 => at = plus(at, 2)?,
            0xD9 => {
                if plus(at, 2)? < bytes.len() {
                    found.keys.insert("jpeg.trailing-data".to_string());
                }
                break;
            }
            _ => {
                let length = usize::from(be16(bytes, plus(at, 2)?)?);
                let body = bytes.get(plus(at, 4)?..plus(plus(at, 2)?, length)?)?;
                match marker {
                    0xC4 | 0xC8 | 0xCC => {}
                    0xC0..=0xCF => jpeg_frame(marker, body, found)?,
                    0xE0..=0xEF => jpeg_application(marker, body, found),
                    _ => {}
                }
                at = plus(plus(at, 2)?, length)?;
                if marker == 0xDA {
                    scans = scans.saturating_add(1);
                    at = end_of_scan(bytes, at, found);
                }
            }
        }
    }
    if scans > 1 && !found.keys.contains("jpeg.progressive") {
        found.keys.insert("jpeg.sequential-multi-scan".to_string());
        found.supported = false;
    }
    Some(())
}

// ─── GIF ────────────────────────────────────────────────────────────────────

/// Past the chain of data sub-blocks starting at `at`.
fn sub_blocks(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = usize::from(byte(bytes, at)?);
        at = plus(at, 1)?;
        if length == 0 {
            return Some(at);
        }
        at = plus(at, length)?;
    }
}

/// Bytes of a colour table announced by the packed field `flags`.
fn table_bytes(flags: u8) -> usize {
    if flags & 0x80 == 0 {
        0
    } else {
        3usize << (usize::from(flags & 7).saturating_add(1))
    }
}

fn gif_image(bytes: &[u8], at: usize, found: &mut Structure) -> Option<usize> {
    let left = u32::from(le16(bytes, plus(at, 1)?)?);
    let top = u32::from(le16(bytes, plus(at, 3)?)?);
    let width = u32::from(le16(bytes, plus(at, 5)?)?);
    let height = u32::from(le16(bytes, plus(at, 7)?)?);
    let flags = byte(bytes, plus(at, 9)?)?;
    if flags & 0x40 != 0 {
        found.keys.insert("gif.interlaced".to_string());
    }
    if flags & 0x80 != 0 {
        found.keys.insert("gif.local-table".to_string());
    }
    if (left, top, width, height) != (0, 0, found.width, found.height) {
        found.keys.insert("gif.partial-or-offset-frame".to_string());
    }
    if left.saturating_add(width) > found.width || top.saturating_add(height) > found.height {
        found.keys.insert("gif.frame-outside-screen".to_string());
    }
    // One byte of minimum code size, then the compressed data.
    sub_blocks(bytes, plus(plus(at, 11)?, table_bytes(flags))?)
}

fn gif_extension(bytes: &[u8], at: usize, found: &mut Structure) -> Option<usize> {
    let label = byte(bytes, plus(at, 1)?)?;
    let start = plus(at, 2)?;
    if label == 0xFE && byte(bytes, start)? == 0 {
        found.keys.insert("gif.empty-comment".to_string());
    }
    if label == 0xF9 {
        let flags = byte(bytes, plus(start, 1)?)?;
        found
            .keys
            .insert(format!("gif.disposal={}", (flags >> 2) & 7));
        if flags & 1 != 0 {
            found.keys.insert("gif.transparency".to_string());
        }
    }
    if label == 0xFF && bytes.get(plus(start, 1)?..plus(start, 12)?) == Some(b"NETSCAPE2.0") {
        found.keys.insert("gif.loop".to_string());
    }
    sub_blocks(bytes, start)
}

fn gif(bytes: &[u8], found: &mut Structure) -> Option<()> {
    let version = if byte(bytes, 4)? == b'7' {
        "87a"
    } else {
        "89a"
    };
    found.keys.insert(format!("gif.version={version}"));
    found.width = u32::from(le16(bytes, 6)?);
    found.height = u32::from(le16(bytes, 8)?);
    let mut at = plus(13, table_bytes(byte(bytes, 10)?))?;
    let mut frames = 0usize;
    let complete = loop {
        match byte(bytes, at) {
            Some(0x3B) => break Some(()),
            Some(0x21) => match gif_extension(bytes, at, found) {
                Some(next) => at = next,
                None => break None,
            },
            Some(0x2C) => {
                frames = frames.saturating_add(1);
                match gif_image(bytes, at, found) {
                    Some(next) => at = next,
                    None => break None,
                }
            }
            _ => break None,
        }
    };
    let count = match frames {
        0 => "0",
        1 => "1",
        _ => "many",
    };
    found.keys.insert(format!("gif.frames={count}"));
    found.supported = frames == 1;
    complete
}

// ─── PNG ────────────────────────────────────────────────────────────────────

fn png(bytes: &[u8], found: &mut Structure) -> Option<()> {
    let mut at = 8usize;
    loop {
        let length = usize::try_from(be32(bytes, at)?).ok()?;
        let kind = bytes.get(plus(at, 4)?..plus(at, 8)?)?;
        let body = bytes.get(plus(at, 8)?..plus(plus(at, 8)?, length)?)?;
        match kind {
            b"IHDR" => {
                found.width = be32(body, 0)?;
                found.height = be32(body, 4)?;
                let (depth, colour) = (byte(body, 8)?, byte(body, 9)?);
                let interlaced = byte(body, 12)? != 0;
                let suffix = if interlaced { ",adam7" } else { "" };
                found
                    .keys
                    .insert(format!("png.type={colour},depth={depth}{suffix}"));
                found.supported = depth == 8 && matches!(colour, 2 | 6) && !interlaced;
            }
            b"tRNS" => {
                found.keys.insert("png.tRNS".to_string());
            }
            b"acTL" => {
                found.keys.insert("png.acTL".to_string());
            }
            b"iCCP" => {
                found.keys.insert("png.iCCP".to_string());
            }
            b"IEND" => return Some(()),
            _ => {}
        }
        // Length, type, body and checksum.
        at = plus(plus(at, 12)?, length)?;
    }
}
