//! The pictures handed to the independent encoders, as PGM or PPM bytes.
//!
//! They are deliberately **not** smooth. A smooth picture looks almost the
//! same under nearest-neighbour and bilinear chroma upsampling, so it cannot
//! tell a right decoder from a wrong one.

use crate::cases::{Fill, GifCase};

/// The largest side [`jpeg_source`] and [`gif_source`] will draw.
pub const MAX_SOURCE_SIDE: u32 = 1024;

fn pnm(magic: &str, width: u32, height: u32) -> Vec<u8> {
    format!("{magic}\n{width} {height}\n255\n").into_bytes()
}

fn side_ok(side: u32) -> bool {
    (1..=MAX_SOURCE_SIDE).contains(&side)
}

/// The colour picture of the JPEG matrix, as a binary PPM:
/// `((7x + 3y) mod 256, (x^2 + y) mod 256, (11y + x^3) mod 256)`.
///
/// Returns `None` for a side of 0 or over [`MAX_SOURCE_SIDE`].
pub fn jpeg_source(width: u32, height: u32) -> Option<Vec<u8>> {
    if !(side_ok(width) && side_ok(height)) {
        return None;
    }
    let mut out = pnm("P6", width, height);
    for y in 0..u64::from(height) {
        for x in 0..u64::from(width) {
            // All operands are below 1024, so nothing here can saturate.
            let red = x.saturating_mul(7).saturating_add(y.saturating_mul(3));
            let green = x.saturating_mul(x).saturating_add(y);
            let blue = y
                .saturating_mul(11)
                .saturating_add(x.saturating_mul(x).saturating_mul(x));
            out.extend([low_byte(red), low_byte(green), low_byte(blue)]);
        }
    }
    Some(out)
}

/// `value mod 256`.
fn low_byte(value: u64) -> u8 {
    let [byte, ..] = value.to_le_bytes();
    byte
}

/// A 32-bit xorshift step, the noise generator of the GIF cases (seed 7).
pub fn xorshift(state: u32) -> u32 {
    let mut s = state;
    s ^= s << 13;
    s ^= s >> 17;
    s ^= s << 5;
    s
}

/// The grey picture of a GIF case, as a binary PGM. Levels are spread over
/// 0..=255 so that `colours` distinct values survive quantisation.
///
/// Returns `None` if a side or the colour count is out of range.
pub fn gif_source(case: GifCase) -> Option<Vec<u8>> {
    if !(side_ok(case.width) && side_ok(case.height) && case.colours <= 256) {
        return None;
    }
    // Fewer than two colours has no step between levels: refused here.
    let step = 255u32.checked_div(u32::from(case.colours).saturating_sub(1))?;
    let count = u64::from(case.width).saturating_mul(u64::from(case.height));
    let mut out = pnm("P5", case.width, case.height);
    let mut state = 7u32;
    for index in 0..count {
        state = xorshift(state);
        let level = match case.fill {
            Fill::Noise => u64::from(state >> 8),
            Fill::Ramp => index,
            Fill::Solid => 1,
        };
        let level = level.checked_rem(u64::from(case.colours))?;
        out.push(low_byte(level.saturating_mul(u64::from(step))));
    }
    Some(out)
}
