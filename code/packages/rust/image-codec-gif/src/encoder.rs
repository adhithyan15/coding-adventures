//! GIF87a/GIF89a encoder.
//!
//! Converts an RGBA `PixelContainer` into a complete GIF byte stream.
//!
//! # Encoding decisions (Phase 1)
//!
//! - Output format: GIF87a for fully opaque images; GIF89a with a Graphic
//!   Control Extension for images with transparent pixels (alpha < 128).
//! - Palette: exact palette if ≤ 256 distinct RGB colours appear; otherwise
//!   **median-cut quantization** to 256 colours.
//! - Interlacing: never (always write progressive scan).
//! - Animation: not supported — single frame only.
//! - `lzw_minimum_code_size` = max(2, ceil(log2(palette_size))).

use std::ops::Range;

use pixel_container::PixelContainer;

use crate::{lzw, GifEncodeError, MAX_DIMENSION};

// ─── Public entry point ────────────────────────────────────────────────────────

/// Encode a `PixelContainer` as a GIF byte stream.
///
/// Pixels with alpha < 128 are treated as fully transparent.
/// All other pixels are treated as fully opaque (alpha is ignored for RGB).
///
/// Returns a complete GIF file (starting with "GIF87a" or "GIF89a").
///
/// # Errors
///
/// [`GifEncodeError`] for an image with no pixels, a side over
/// [`MAX_DIMENSION`], a `data` buffer whose length does not match the
/// dimensions, or a buffer the allocator refused. Only the palette, the
/// median-cut bucket list (at most 256 entries) and the code tables, which
/// have fixed bounds, are allocated infallibly.
///
/// # Limits and memory
///
/// Only what GIF cannot hold is refused. [`MAX_PIXELS`](crate::MAX_PIXELS)
/// is the decoder's budget against hostile files and does not apply: the
/// caller already holds these pixels. Working memory, output included, stays
/// under three times `pixels.data.len()` plus 256 KiB.
pub fn try_encode_gif(pixels: &PixelContainer) -> Result<Vec<u8>, GifEncodeError> {
    try_encode_gif_counting(pixels).map(|(bytes, _)| bytes)
}

/// [`try_encode_gif`], also returning its unit of work, for budgets and
/// complexity tests: the number of pixels looked at, counted again each time a
/// loop passes over them, the quantizer's working copy included.
///
/// # Errors
///
/// As [`try_encode_gif`].
pub fn try_encode_gif_counting(pixels: &PixelContainer) -> Result<(Vec<u8>, u64), GifEncodeError> {
    validate(pixels)?;
    // `validate` bounds both sides by 65535 and ties the buffer to them.
    let [width_lo, width_hi, ..] = pixels.width.to_le_bytes();
    let [height_lo, height_hi, ..] = pixels.height.to_le_bytes();

    let data = &pixels.data;
    let pixel_count = data.as_chunks::<4>().0.len();
    let mut visits = 0;
    tally(&mut visits, pixel_count);
    let has_transparency = data.as_chunks::<4>().0.iter().any(|p| p[3] < 128);

    // ── Build palette ──
    // Only opaque pixels shape the palette.
    let opaque_colors = data
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] >= 128)
        .map(|p| (p[0], p[1], p[2]));

    // For opaque images we can use all 256 palette slots.
    // For images with transparency we must reserve one slot for the transparent
    // colour, so the opaque palette can hold at most 255 distinct colours.
    let max_opaque = if has_transparency { 255 } else { 256 };
    let mut palette = build_palette(opaque_colors, pixel_count, max_opaque, &mut visits)?;

    // Opaque pixels may only be matched against these entries, never against
    // the transparent slot added below.
    let opaque_len = palette.len();

    // If we need transparency, reserve the last palette slot for it.
    let transparent_index: u8 = if has_transparency {
        // At most 255 opaque entries precede it.
        let ti = u8::try_from(palette.len()).map_err(|_| broken("a slot is left for transparency"))?;
        palette.push((0, 0, 0)); // transparent color (value doesn't matter)
        ti
    } else {
        0
    };

    // Palette must have at least 2 entries; pad with black if needed.
    while palette.len() < 2 {
        palette.push((0, 0, 0));
    }

    // ── Determine GCT size ──
    // GCT size = 2^(n+1); find smallest n such that 2^(n+1) >= palette.len().
    // At most 256 entries, so `bits` is 1 to 8.
    let palette_size = palette.len();
    let bits = color_bits(palette_size);
    let gct_size_field = bits.saturating_sub(1);
    // Pad the palette to the table's 2^bits entries.
    palette.resize(palette_size.next_power_of_two(), (0, 0, 0));

    // ── Map pixels to palette indices ──
    let opaque = palette
        .get(..opaque_len)
        .ok_or(broken("the palette only grew"))?;
    let mut indices: Vec<u8> = Vec::new();
    reserve(&mut indices, pixel_count)?;
    tally(&mut visits, pixel_count);
    indices.extend(data.as_chunks::<4>().0.iter().map(|p| {
        if p[3] < 128 {
            transparent_index
        } else {
            nearest_palette_index((p[0], p[1], p[2]), opaque)
        }
    }));

    // ── Determine lzw_minimum_code_size ──
    let min_code_size = bits.max(2);

    // ── Build the GIF byte stream ──
    let mut out: Vec<u8> = Vec::new();

    // Header: GIF89a if transparency needed, else GIF87a.
    if has_transparency {
        out.extend_from_slice(b"GIF89a");
    } else {
        out.extend_from_slice(b"GIF87a");
    }

    // Logical Screen Descriptor.
    out.extend_from_slice(&[width_lo, width_hi, height_lo, height_hi]);
    // Packed byte: global_ct_flag=1, color_resolution=1 (unused), sort=0, gct_size_field.
    let packed: u8 = 0b1000_0000 | (gct_size_field & 0x07);
    out.push(packed);
    out.push(0); // background color index
    out.push(0); // pixel aspect ratio (unspecified)

    // Global Color Table.
    for &(r, g, b) in &palette {
        out.push(r);
        out.push(g);
        out.push(b);
    }

    // Graphic Control Extension (GIF89a only, for transparency).
    if has_transparency {
        out.push(0x21); // Extension Introducer
        out.push(0xF9); // Graphic Control label
        out.push(0x04); // block size
        out.push(0x01); // packed: transparent_color_flag = 1
        out.extend_from_slice(&0u16.to_le_bytes()); // delay = 0
        out.push(transparent_index);
        out.push(0x00); // terminator
    }

    // Image Descriptor.
    out.push(0x2C); // Image Separator
    out.extend_from_slice(&0u16.to_le_bytes()); // left = 0
    out.extend_from_slice(&0u16.to_le_bytes()); // top = 0
    out.extend_from_slice(&[width_lo, width_hi, height_lo, height_hi]);
    out.push(0x00); // packed: no local color table, no interlace

    // LZW-compressed image data.
    let lzw_data = lzw::encode(&indices, min_code_size)
        .map_err(|bytes| GifEncodeError::OutOfMemory { bytes })?;
    // The data and the trailer.
    reserve(&mut out, lzw_data.len().saturating_add(1))?;
    out.extend_from_slice(&lzw_data);

    // Trailer.
    out.push(0x3B);

    Ok((out, visits))
}

/// Refuse what GIF cannot store and a buffer that does not match its
/// dimensions. Sides are checked first, so the length fits in 35 bits; it is
/// compared as `u64` because a 32-bit `usize` could not hold every value.
fn validate(pixels: &PixelContainer) -> Result<(), GifEncodeError> {
    let (width, height) = (pixels.width, pixels.height);
    if width == 0 || height == 0 {
        return Err(GifEncodeError::ZeroDimension { width, height });
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(GifEncodeError::DimensionTooLarge { width, height });
    }
    let expected = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(4);
    if u64::try_from(pixels.data.len()) != Ok(expected) {
        return Err(GifEncodeError::DataLength {
            expected,
            actual: pixels.data.len(),
        });
    }
    Ok(())
}

// ─── Allocation, work and invariants ──────────────────────────────────────────

/// Make room for exactly `additional` more items, or say that the machine
/// refused (CWE-789): an infallible allocation would abort the process.
fn reserve<T>(buffer: &mut Vec<T>, additional: usize) -> Result<(), GifEncodeError> {
    buffer.try_reserve_exact(additional).map_err(|_| {
        let items = buffer.len().saturating_add(additional);
        GifEncodeError::OutOfMemory {
            bytes: items.saturating_mul(std::mem::size_of::<T>()),
        }
    })
}

/// Count one pass of a loop over `pixels` pixels. Every such loop calls this,
/// so that a rescan shows up in the total.
fn tally(visits: &mut u64, pixels: usize) {
    *visits = visits.saturating_add(u64::try_from(pixels).unwrap_or(u64::MAX));
}

fn broken(invariant: &'static str) -> GifEncodeError {
    GifEncodeError::Internal { invariant }
}

// ─── Palette helpers ──────────────────────────────────────────────────────────

/// Build a palette with at most `max_colors` entries from the opaque pixels,
/// of which there are at most `pixel_count`.
///
/// If the distinct colour count is ≤ `max_colors`, uses the exact set.
/// Otherwise, applies median-cut quantization. The pixels are only copied in
/// that second case.
fn build_palette(
    colors: impl Iterator<Item = (u8, u8, u8)> + Clone,
    pixel_count: usize,
    max_colors: usize,
    visits: &mut u64,
) -> Result<Vec<(u8, u8, u8)>, GifEncodeError> {
    // The distinct colours so far, sorted; we stop one past the limit.
    let mut distinct: Vec<(u8, u8, u8)> = Vec::with_capacity(max_colors.saturating_add(1));
    for color in colors.clone() {
        tally(visits, 1);
        if let Err(at) = distinct.binary_search(&color) {
            distinct.insert(at, color);
            if distinct.len() > max_colors {
                break;
            }
        }
    }

    if distinct.is_empty() {
        return Ok(vec![(0, 0, 0)]);
    }
    if distinct.len() <= max_colors {
        return Ok(distinct);
    }

    // Median-cut: partition the colour space into `max_colors` buckets.
    let mut all = Vec::new();
    reserve(&mut all, pixel_count)?;
    all.extend(colors);
    tally(visits, all.len());
    median_cut(all, max_colors, visits)
}

/// Median-cut colour quantization.
///
/// Repeatedly splits the bucket with the greatest colour range along its
/// widest axis, until there are `target` buckets. Each bucket's
/// representative is its average RGB.
///
/// The caller passes more than `target` distinct colours. So while there are
/// fewer than `target` buckets, some bucket holds two distinct colours, the
/// chosen bucket has a positive range, and both halves of it are non-empty.
fn median_cut(
    mut colors: Vec<(u8, u8, u8)>,
    target: usize,
    visits: &mut u64,
) -> Result<Vec<(u8, u8, u8)>, GifEncodeError> {
    // A bucket is a range of the one pixel buffer, sorted in place when it is
    // split. It carries its axis ranges, so its pixels are scanned once when
    // it is made rather than on every later split.
    let mut buckets = vec![Bucket::new(&colors, 0..colors.len(), visits)?];

    while buckets.len() < target {
        // Find the first bucket with the largest total range.
        let mut best = 0;
        let mut widest = 0;
        for (i, bucket) in buckets.iter().enumerate() {
            if bucket.total_range() > widest {
                widest = bucket.total_range();
                best = i;
            }
        }
        let Bucket {
            span,
            ranges: [r, g, b],
        } = buckets.remove(best);
        // Sort by the widest axis and split at the median.
        let sorted = colors
            .get_mut(span.clone())
            .ok_or(broken("a bucket lies inside the pixels"))?;
        tally(visits, sorted.len());
        if r >= g && r >= b {
            sorted.sort_unstable_by_key(|c| c.0);
        } else if g >= b {
            sorted.sort_unstable_by_key(|c| c.1);
        } else {
            sorted.sort_unstable_by_key(|c| c.2);
        }
        let middle = span.start.saturating_add(sorted.len() >> 1);
        buckets.push(Bucket::new(&colors, span.start..middle, visits)?);
        buckets.push(Bucket::new(&colors, middle..span.end, visits)?);
    }

    // Compute average colour for each bucket (at most `target`).
    buckets
        .iter()
        .map(|bucket| {
            let members = colors
                .get(bucket.span.clone())
                .ok_or(broken("a bucket lies inside the pixels"))?;
            tally(visits, members.len());
            let (rs, gs, bs) = members
                .iter()
                .fold((0u64, 0u64, 0u64), |(r, g, b), &(cr, cg, cb)| {
                    (
                        r.saturating_add(cr.into()),
                        g.saturating_add(cg.into()),
                        b.saturating_add(cb.into()),
                    )
                });
            let n = u64::try_from(members.len()).unwrap_or(u64::MAX);
            let mean = |sum: u64| {
                sum.checked_div(n)
                    .and_then(|mean| u8::try_from(mean).ok())
                    .ok_or(broken("a bucket is not empty"))
            };
            Ok((mean(rs)?, mean(gs)?, mean(bs)?))
        })
        .collect()
}

/// A non-empty run of pixels and the spread of each of its channels.
struct Bucket {
    span: Range<usize>,
    ranges: [u8; 3],
}

impl Bucket {
    fn new(
        colors: &[(u8, u8, u8)],
        span: Range<usize>,
        visits: &mut u64,
    ) -> Result<Self, GifEncodeError> {
        let members = colors
            .get(span.clone())
            .ok_or(broken("a bucket lies inside the pixels"))?;
        tally(visits, members.len());
        // One pass finds the lowest and highest of all three channels.
        let (mut low, mut high) = ([u8::MAX; 3], [0; 3]);
        for &(r, g, b) in members {
            for ((lo, hi), value) in low.iter_mut().zip(&mut high).zip([r, g, b]) {
                *lo = (*lo).min(value);
                *hi = (*hi).max(value);
            }
        }
        let ([r_low, g_low, b_low], [r_high, g_high, b_high]) = (low, high);
        Ok(Bucket {
            span,
            ranges: [
                r_high.saturating_sub(r_low),
                g_high.saturating_sub(g_low),
                b_high.saturating_sub(b_low),
            ],
        })
    }

    fn total_range(&self) -> u32 {
        self.ranges
            .iter()
            .fold(0, |sum, &r| sum.saturating_add(r.into()))
    }
}

/// Find the nearest palette index for a given RGB colour using squared Euclidean distance.
fn nearest_palette_index(color: (u8, u8, u8), palette: &[(u8, u8, u8)]) -> u8 {
    let mut best_idx = 0;
    let mut best_dist = u32::MAX;
    let (r, g, b) = color;
    let square = |a: u8, b: u8| u32::from(a.abs_diff(b)).saturating_pow(2);
    for (i, &(pr, pg, pb)) in (0..=u8::MAX).zip(palette) {
        let dist = square(r, pr)
            .saturating_add(square(g, pg))
            .saturating_add(square(b, pb));
        if dist < best_dist {
            best_dist = dist;
            best_idx = i;
            if dist == 0 {
                break; // exact match
            }
        }
    }
    best_idx
}

/// The bits a table of `count` colours needs: the smallest n ≥ 1 with
/// 2^n >= count. `count` is at most 256, so n is at most 8. The table size
/// field is n - 1, and `lzw_minimum_code_size` is max(2, n).
fn color_bits(count: usize) -> u8 {
    debug_assert!(count <= 256);
    u8::try_from(count.max(2).next_power_of_two().trailing_zeros()).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_bits_values() {
        for (count, bits) in [(1, 1), (2, 1), (4, 2), (5, 3), (16, 4), (17, 5), (256, 8)] {
            assert_eq!(color_bits(count), bits, "{count}");
        }
    }

    #[test]
    fn nearest_index_exact_match() {
        let palette = vec![(255, 0, 0), (0, 255, 0), (0, 0, 255)];
        assert_eq!(nearest_palette_index((255, 0, 0), &palette), 0);
        assert_eq!(nearest_palette_index((0, 255, 0), &palette), 1);
        assert_eq!(nearest_palette_index((0, 0, 255), &palette), 2);
    }

    #[test]
    fn build_palette_exact_under_limit() {
        let colors: Vec<(u8, u8, u8)> = vec![(0, 0, 0), (255, 0, 0), (0, 255, 0)];
        let p = build_palette(colors.iter().copied(), colors.len(), 255, &mut 0).unwrap();
        assert_eq!(p.len(), 3);
    }

    #[test]
    fn encode_starts_with_gif87a() {
        let mut pc = PixelContainer::new(1, 1);
        pc.set_pixel(0, 0, 255, 0, 0, 255);
        let bytes = try_encode_gif(&pc).unwrap();
        assert_eq!(&bytes[..6], b"GIF87a");
    }

    #[test]
    fn encode_transparent_starts_with_gif89a() {
        let mut pc = PixelContainer::new(1, 1);
        pc.set_pixel(0, 0, 0, 0, 0, 0); // fully transparent
        let bytes = try_encode_gif(&pc).unwrap();
        assert_eq!(&bytes[..6], b"GIF89a");
    }

    #[test]
    fn encode_ends_with_trailer() {
        let mut pc = PixelContainer::new(2, 2);
        pc.fill(100, 150, 200, 255);
        let bytes = try_encode_gif(&pc).unwrap();
        assert_eq!(*bytes.last().unwrap(), 0x3B);
    }
}
