//! How big does the file say its picture is? Asked **before** decoding.
//!
//! A few header bytes can declare 65535 x 65535 pixels, and the JPEG decoder on
//! main today allocates for whatever is declared: an abort, which nothing can
//! catch. The guard walks the same segments the decoders walk and returns the
//! largest size any of them would allocate for.
//!
//! It never refuses a file for being odd. If the walk stops early it returns
//! what it has seen, and the decoder, which stops in the same place, gets to
//! give its own answer. Otherwise the guard would hide decoder behaviour from
//! the oracle.

use gallery_corpus::Format;

/// The format the content says it is. File names are never consulted.
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Format::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else {
        None
    }
}

/// The largest `width * height` any size header declares; 0 if none is found.
pub fn declared_pixels(format: Format, bytes: &[u8]) -> u64 {
    match format {
        Format::Jpeg => jpeg_pixels(bytes),
        Format::Gif => gif_pixels(bytes),
        Format::Png => png_pixels(bytes),
    }
}

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    match bytes.get(at..at.checked_add(2)?)? {
        &[a, b] => Some(u16::from_be_bytes([a, b])),
        _ => None,
    }
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    be16(bytes, at).map(u16::swap_bytes)
}

/// Any `SOFn` header up to the first scan.
fn jpeg_pixels(bytes: &[u8]) -> u64 {
    let mut largest = 0u64;
    let mut at = 2usize;
    while bytes.get(at) == Some(&0xFF) {
        while bytes.get(at) == Some(&0xFF) {
            at = at.saturating_add(1);
        }
        let Some(&marker) = bytes.get(at) else {
            break;
        };
        at = at.saturating_add(1);
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        let Some(length) = be16(bytes, at).map(usize::from).filter(|&n| n >= 2) else {
            break;
        };
        // C4, C8 and CC are tables, not frames.
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let height = be16(bytes, at.saturating_add(3));
            let width = be16(bytes, at.saturating_add(5));
            if let Some((h, w)) = height.zip(width) {
                largest = largest.max(u64::from(h).saturating_mul(u64::from(w)));
            }
        }
        at = at.saturating_add(length);
    }
    largest
}

/// The `IHDR` chunk, which must come first: signature, length, type, then
/// width and height.
fn png_pixels(bytes: &[u8]) -> u64 {
    match bytes.get(16..24) {
        Some(&[a, b, c, d, e, f, g, h]) => u64::from(u32::from_be_bytes([a, b, c, d]))
            .saturating_mul(u64::from(u32::from_be_bytes([e, f, g, h]))),
        _ => 0,
    }
}

/// The logical screen and every image descriptor.
fn gif_pixels(bytes: &[u8]) -> u64 {
    let size_at = |at: usize| {
        le16(bytes, at)
            .zip(le16(bytes, at.saturating_add(2)))
            .map_or(0, |(w, h)| u64::from(w).saturating_mul(u64::from(h)))
    };
    let table = |packed: u8| {
        if packed & 0x80 == 0 {
            0
        } else {
            3usize << (usize::from(packed & 7).saturating_add(1))
        }
    };
    let skip_blocks = |mut at: usize| {
        while let Some(&length) = bytes.get(at) {
            at = at.saturating_add(usize::from(length)).saturating_add(1);
            if length == 0 {
                break;
            }
        }
        at
    };
    let mut largest = size_at(6);
    let Some(&packed) = bytes.get(10) else {
        return largest;
    };
    let mut at = 13usize.saturating_add(table(packed));
    loop {
        match bytes.get(at) {
            Some(0x21) => at = skip_blocks(at.saturating_add(2)),
            Some(0x2C) => {
                largest = largest.max(size_at(at.saturating_add(5)));
                let Some(&packed) = bytes.get(at.saturating_add(9)) else {
                    break;
                };
                // Descriptor, local table, minimum code size, data.
                at = skip_blocks(at.saturating_add(11).saturating_add(table(packed)));
            }
            _ => break,
        }
    }
    largest
}
