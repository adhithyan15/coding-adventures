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
/// [`MAX_DIMENSION`], or a `data` buffer whose length does not match the
/// dimensions.
///
/// # Limits and memory
///
/// Only what GIF cannot hold is refused. [`MAX_PIXELS`](crate::MAX_PIXELS)
/// is the decoder's budget against hostile files and does not apply: the
/// caller already holds these pixels. Working memory, output included, stays
/// under three times `pixels.data.len()` plus 256 KiB.
pub fn try_encode_gif(pixels: &PixelContainer) -> Result<Vec<u8>, GifEncodeError> {
    validate(pixels)?;
    let width = pixels.width as usize;
    let height = pixels.height as usize;

    let data = &pixels.data;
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
    let mut palette = build_palette(opaque_colors, width * height, max_opaque);

    // Opaque pixels may only be matched against these entries, never against
    // the transparent slot added below.
    let opaque_len = palette.len();

    // If we need transparency, reserve the last palette slot for it.
    let transparent_index: u8 = if has_transparency {
        let ti = palette.len() as u8;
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
    let palette_size = palette.len();
    let gct_size_field = required_gct_field(palette_size);
    let gct_count = 1usize << (gct_size_field + 1);
    // Pad palette to gct_count entries.
    while palette.len() < gct_count {
        palette.push((0, 0, 0));
    }

    // ── Map pixels to palette indices ──
    let indices: Vec<u8> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            if p[3] < 128 {
                transparent_index
            } else {
                nearest_palette_index((p[0], p[1], p[2]), &palette[..opaque_len])
            }
        })
        .collect();

    // ── Determine lzw_minimum_code_size ──
    let min_code_size = required_min_code_size(palette_size);

    // ── Build the GIF byte stream ──
    let mut out: Vec<u8> = Vec::new();

    // Header: GIF89a if transparency needed, else GIF87a.
    if has_transparency {
        out.extend_from_slice(b"GIF89a");
    } else {
        out.extend_from_slice(b"GIF87a");
    }

    // Logical Screen Descriptor.
    out.extend_from_slice(&(width as u16).to_le_bytes());
    out.extend_from_slice(&(height as u16).to_le_bytes());
    // Packed byte: global_ct_flag=1, color_resolution=1 (unused), sort=0, gct_size_field.
    let packed: u8 = 0b1000_0000 | (gct_size_field as u8 & 0x07);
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
    out.extend_from_slice(&(width as u16).to_le_bytes());
    out.extend_from_slice(&(height as u16).to_le_bytes());
    out.push(0x00); // packed: no local color table, no interlace

    // LZW-compressed image data.
    let lzw_data = lzw::encode(&indices, min_code_size);
    out.extend_from_slice(&lzw_data);

    // Trailer.
    out.push(0x3B);

    Ok(out)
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
    let expected = u64::from(width) * u64::from(height) * 4;
    if pixels.data.len() as u64 != expected {
        return Err(GifEncodeError::DataLength {
            expected,
            actual: pixels.data.len(),
        });
    }
    Ok(())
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
) -> Vec<(u8, u8, u8)> {
    // The distinct colours so far, sorted; we stop one past the limit.
    let mut distinct: Vec<(u8, u8, u8)> = Vec::with_capacity(max_colors + 1);
    for color in colors.clone() {
        if let Err(at) = distinct.binary_search(&color) {
            distinct.insert(at, color);
            if distinct.len() > max_colors {
                break;
            }
        }
    }

    if distinct.is_empty() {
        return vec![(0, 0, 0)];
    }
    if distinct.len() <= max_colors {
        return distinct;
    }

    // Median-cut: partition the colour space into `max_colors` buckets.
    let mut all = Vec::with_capacity(pixel_count);
    all.extend(colors);
    median_cut(all, max_colors)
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
fn median_cut(mut colors: Vec<(u8, u8, u8)>, target: usize) -> Vec<(u8, u8, u8)> {
    // A bucket is a range of the one pixel buffer, sorted in place when it is
    // split. It carries its axis ranges, so its pixels are scanned once when
    // it is made rather than on every later split.
    let mut buckets = vec![Bucket::new(&colors, 0..colors.len())];

    while buckets.len() < target {
        // Find the first bucket with the largest total range.
        let mut best = 0;
        for (i, bucket) in buckets.iter().enumerate() {
            if bucket.total_range() > buckets[best].total_range() {
                best = i;
            }
        }
        let Bucket {
            span,
            ranges: [r, g, b],
        } = buckets.remove(best);

        // Sort by the widest axis and split at the median.
        let sorted = &mut colors[span.clone()];
        if r >= g && r >= b {
            sorted.sort_unstable_by_key(|c| c.0);
        } else if g >= b {
            sorted.sort_unstable_by_key(|c| c.1);
        } else {
            sorted.sort_unstable_by_key(|c| c.2);
        }
        let middle = span.start + span.len() / 2;
        buckets.push(Bucket::new(&colors, span.start..middle));
        buckets.push(Bucket::new(&colors, middle..span.end));
    }

    // Compute average colour for each bucket.
    buckets
        .iter()
        .map(|bucket| {
            let members = &colors[bucket.span.clone()];
            let (rs, gs, bs) = members
                .iter()
                .fold((0u64, 0u64, 0u64), |(r, g, b_), &(cr, cg, cb)| {
                    (r + cr as u64, g + cg as u64, b_ + cb as u64)
                });
            let n = members.len() as u64;
            ((rs / n) as u8, (gs / n) as u8, (bs / n) as u8)
        })
        .collect()
}

/// A non-empty run of pixels and the spread of each of its channels.
struct Bucket {
    span: Range<usize>,
    ranges: [u8; 3],
}

impl Bucket {
    fn new(colors: &[(u8, u8, u8)], span: Range<usize>) -> Self {
        let members = &colors[span.clone()];
        let range = |(lo, hi): (u8, u8)| hi - lo;
        let ranges = [
            range(min_max(members, |c| c.0)),
            range(min_max(members, |c| c.1)),
            range(min_max(members, |c| c.2)),
        ];
        Bucket { span, ranges }
    }

    fn total_range(&self) -> u32 {
        self.ranges.iter().map(|&r| u32::from(r)).sum()
    }
}

fn min_max<F: Fn(&(u8, u8, u8)) -> u8>(v: &[(u8, u8, u8)], f: F) -> (u8, u8) {
    let mut lo = 255u8;
    let mut hi = 0u8;
    for item in v {
        let val = f(item);
        if val < lo {
            lo = val;
        }
        if val > hi {
            hi = val;
        }
    }
    (lo, hi)
}

/// Find the nearest palette index for a given RGB colour using squared Euclidean distance.
fn nearest_palette_index(color: (u8, u8, u8), palette: &[(u8, u8, u8)]) -> u8 {
    let mut best_idx = 0usize;
    let mut best_dist = u32::MAX;
    let (r, g, b) = color;
    for (i, &(pr, pg, pb)) in palette.iter().enumerate() {
        let dr = (r as i32 - pr as i32).pow(2) as u32;
        let dg = (g as i32 - pg as i32).pow(2) as u32;
        let db = (b as i32 - pb as i32).pow(2) as u32;
        let dist = dr + dg + db;
        if dist < best_dist {
            best_dist = dist;
            best_idx = i;
            if dist == 0 {
                break; // exact match
            }
        }
    }
    best_idx as u8
}

/// Compute `size_of_gct` field: smallest n such that 2^(n+1) >= count.
/// `count` is at most 256, so n is at most 7.
fn required_gct_field(count: usize) -> usize {
    let mut n = 0usize;
    while (1 << (n + 1)) < count {
        n += 1;
    }
    n
}

/// Compute `lzw_minimum_code_size`: smallest n ≥ 2 such that 2^n >= palette_size.
/// `palette_size` is at most 256, so n is at most 8.
fn required_min_code_size(palette_size: usize) -> u8 {
    let mut n = 2u8;
    while (1usize << n) < palette_size {
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_min_code_size_values() {
        assert_eq!(required_min_code_size(2), 2);
        assert_eq!(required_min_code_size(4), 2);
        assert_eq!(required_min_code_size(5), 3);
        assert_eq!(required_min_code_size(16), 4);
        assert_eq!(required_min_code_size(17), 5);
        assert_eq!(required_min_code_size(256), 8);
    }

    #[test]
    fn required_gct_field_values() {
        assert_eq!(required_gct_field(2), 0); // 2^1 = 2
        assert_eq!(required_gct_field(4), 1); // 2^2 = 4
        assert_eq!(required_gct_field(5), 2); // 2^3 = 8
        assert_eq!(required_gct_field(256), 7); // 2^8 = 256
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
        let p = build_palette(colors.iter().copied(), colors.len(), 255);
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
