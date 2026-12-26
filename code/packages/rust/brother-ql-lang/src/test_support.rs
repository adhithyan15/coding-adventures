//! Jobs written byte by byte, so the oracle is not the crate's own table.

use crate::model::{ModelLimits, Tape};
use crate::validator::{Expectations, Loaded};

pub const EXPECT: Expectations = Expectations {
    model: ModelLimits::QL_800,
    loaded: Some(Loaded::continuous(62)),
    pages: 1,
};

/// Offsets into a job built by [`job`].
pub const AT_INFO: usize = 406;
pub const AT_VARIOUS: usize = 419;
pub const AT_MARGIN: usize = 431;
pub const AT_LINES: usize = 436;

/// One 62 mm raster line with black dots on stream pins 12 and 707.
pub fn line() -> [u8; 93] {
    let mut l = [0u8; 93];
    l[..3].copy_from_slice(&[0x67, 0x00, 0x5A]);
    l[3 + 1] = 0x08;
    l[3 + 88] = 0x10;
    l
}

/// A job of `pages` pages of `lines` lines, as the hardware takes it.
pub fn job(pages: u32, lines: u32) -> Vec<u8> {
    let mut v = vec![0u8; 400];
    v.extend_from_slice(&[0x1B, 0x40]);
    for page in 0..pages {
        v.extend_from_slice(&[0x1B, 0x69, 0x61, 0x01]);
        v.extend_from_slice(&[0x1B, 0x69, 0x7A, 0x86, 0x0A, 0x3E, 0x00]);
        v.extend_from_slice(&lines.to_le_bytes());
        v.extend_from_slice(&[u8::from(page > 0), 0x00]);
        v.extend_from_slice(&[0x1B, 0x69, 0x4D, 0x40, 0x1B, 0x69, 0x41, 0x01]);
        v.extend_from_slice(&[0x1B, 0x69, 0x4B, 0x08, 0x1B, 0x69, 0x64, 0x23, 0x00]);
        for _ in 0..lines {
            v.extend_from_slice(&line());
        }
        v.push(if page + 1 == pages { 0x1A } else { 0x0C });
    }
    v
}

/// A model that is not the built-in one: narrow head, short pages.
pub const SMALL: ModelLimits = ModelLimits {
    line_bytes: 4,
    min_lines: 2,
    max_lines: 5,
    min_margin: 0,
    max_margin: 10,
    min_invalidate: 8,
    max_invalidate: 64,
    max_pages: 3,
    tapes: &[Tape {
        width_mm: 9,
        right_pins: 3,
        print_pins: 24,
    }],
};
