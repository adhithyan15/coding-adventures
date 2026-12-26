//! Interoperability tests for the GIF codec (IC07 §7.4, #23224).
//!
//! A round trip through our own encoder and decoder cannot find a bug the two
//! share: both widened LZW codes one entry early and every self round trip
//! passed.  So nothing here lets the crate mark its own homework:
//!
//! * `fixtures/independent/` holds files written by Pillow and ImageMagick,
//!   with the pixels Pillow reads from them;
//! * `fixtures/encoder/` holds this crate's output, checked against Pillow and
//!   giflib by `fixtures/generate.py --verify`;
//! * a small *reference* reader and writer below derive every code's width
//!   from the closed formula in the spec, not from the incremental rule the
//!   crate implements.
//!
//! Fixtures are compiled in with `include_bytes!`, so the tests read no files.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::integer_division_remainder_used
)]

use image_codec_gif::{try_decode_gif, try_encode_gif};
use pixel_container::PixelContainer;

// ── Fixtures ─────────────────────────────────────────────────────────────────

struct Fixture {
    name: &'static str,
    width: u32,
    height: u32,
    /// GIF from an independent encoder.
    independent: &'static [u8],
    /// Pillow's decoding of it, one gray byte per pixel.
    gray: &'static [u8],
    /// Our encoder's output for `gray`, verified by independent decoders.
    encoded: &'static [u8],
    /// Widest code in `independent` / in `encoded`.
    widths: (u8, u8),
    /// Number of CLEAR codes in `encoded`; above 1 means the table filled.
    clears: usize,
}

macro_rules! fixture {
    ($name:literal, $w:expr, $h:expr, $widths:expr, $clears:expr) => {
        Fixture {
            name: $name,
            width: $w,
            height: $h,
            independent: include_bytes!(concat!("fixtures/independent/", $name, ".gif")),
            gray: include_bytes!(concat!("fixtures/independent/", $name, ".gray")),
            encoded: include_bytes!(concat!("fixtures/encoder/", $name, ".gif")),
            widths: $widths,
            clears: $clears,
        }
    };
}

fn fixtures() -> Vec<Fixture> {
    vec![
        fixture!("magick-4x16", 16, 16, (7, 7), 1),
        fixture!("magick-4x100", 100, 100, (12, 12), 1),
        fixture!("magick-4x200", 200, 200, (12, 12), 3),
        fixture!("magick-64x100", 100, 100, (12, 12), 2),
        fixture!("pillow-ramp16", 16, 16, (10, 10), 1),
        fixture!("pillow-solid200", 200, 200, (10, 9), 1),
        fixture!("pillow-noise32", 32, 32, (11, 11), 1),
        fixture!("pillow-noise48", 48, 48, (12, 12), 1),
        fixture!("pillow-noise100", 100, 100, (12, 12), 3),
    ]
}

fn gray_image(width: u32, height: u32, gray: &[u8]) -> PixelContainer {
    let mut image = PixelContainer::new(width, height);
    for (i, &v) in gray.iter().enumerate() {
        let i = i as u32;
        image.set_pixel(i % width, i / width, v, v, v, 255);
    }
    image
}

fn assert_gray(name: &str, image: &PixelContainer, width: u32, height: u32, gray: &[u8]) {
    assert_eq!((image.width, image.height), (width, height), "{name}: size");
    for (i, &v) in gray.iter().enumerate() {
        let i = i as u32;
        let got = image.pixel_at(i % width, i / width);
        assert_eq!(got, (v, v, v, 255), "{name}: pixel {i}");
    }
}

// ── The reference rule ───────────────────────────────────────────────────────

/// IC07 §7.4: the code read while the decoder's next free slot is `next_code`
/// is `min(12, bit_length(next_code))` bits wide.
fn reference_width(next_code: u32) -> u32 {
    (32 - next_code.leading_zeros()).min(12)
}

/// What the reference reader learns from a stream.
#[derive(Debug)]
struct Trace {
    /// Palette indices.
    pixels: Vec<u8>,
    widest: u8,
    clears: usize,
    /// Bits used up to and including EOI, and the bytes that carried them.
    bits: usize,
    raw: Vec<u8>,
}

/// Read the single image of a GIF using only the closed-form width rule.
fn reference_read(gif: &[u8]) -> Result<Trace, String> {
    let mut pos = 13;
    if gif[10] & 0x80 != 0 {
        pos += 3 << ((gif[10] & 7) + 1);
    }
    while gif[pos] == 0x21 {
        pos += 2;
        while gif[pos] != 0 {
            pos += 1 + gif[pos] as usize;
        }
        pos += 1;
    }
    assert_eq!(gif[pos], 0x2C, "image descriptor");
    let packed = gif[pos + 9];
    pos += 10;
    if packed & 0x80 != 0 {
        pos += 3 << ((packed & 7) + 1);
    }
    let min_code_size = gif[pos];
    pos += 1;
    let mut raw = Vec::new();
    while gif[pos] != 0 {
        let len = gif[pos] as usize;
        raw.extend_from_slice(&gif[pos + 1..pos + 1 + len]);
        pos += 1 + len;
    }

    let clear = 1u32 << min_code_size;
    let first_dynamic = clear + 2;
    let mut table: Vec<Vec<u8>> = Vec::new();
    let reset = |table: &mut Vec<Vec<u8>>| {
        table.clear();
        table.extend((0..clear).map(|v| vec![v as u8]));
        table.extend([Vec::new(), Vec::new()]);
    };
    reset(&mut table);

    let mut previous: Option<Vec<u8>> = None;
    let mut trace = Trace {
        pixels: Vec::new(),
        widest: 0,
        clears: 0,
        bits: 0,
        raw: Vec::new(),
    };
    loop {
        let next_code = table.len() as u32;
        let width = reference_width(next_code.max(first_dynamic));
        if trace.bits + width as usize > raw.len() * 8 {
            return Err("stream ended without EOI".into());
        }
        let mut code = 0u32;
        for i in 0..width {
            let bit = trace.bits + i as usize;
            code |= u32::from((raw[bit / 8] >> (bit % 8)) & 1) << i;
        }
        trace.bits += width as usize;
        trace.widest = trace.widest.max(width as u8);

        if code == clear {
            trace.clears += 1;
            reset(&mut table);
            previous = None;
            continue;
        }
        if code == clear + 1 {
            break;
        }
        let entry = match (table.get(code as usize), &previous) {
            (Some(entry), _) => entry.clone(),
            (None, Some(prev)) if code == next_code => [&prev[..], &prev[..1]].concat(),
            _ => return Err(format!("code {code} is outside the table ({next_code})")),
        };
        if let Some(mut grown) = previous.take() {
            if table.len() < 4096 {
                grown.push(entry[0]);
                table.push(grown);
            }
        }
        trace.pixels.extend_from_slice(&entry);
        previous = Some(entry);
    }
    trace.raw = raw;
    Ok(trace)
}

/// Palette indices of `trace` mapped back to gray through the file's GCT.
fn trace_gray(gif: &[u8], trace: &Trace) -> Vec<u8> {
    trace.pixels.iter().map(|&i| gif[13 + 3 * i as usize]).collect()
}

/// Our encoder's stream must be exactly as long as the reference widths say,
/// padded with zero bits and nothing else.
fn assert_tight(name: &str, trace: &Trace) {
    assert_eq!(trace.raw.len(), trace.bits.div_ceil(8), "{name}: trailing bytes");
    if !trace.bits.is_multiple_of(8) {
        assert_eq!(trace.raw[trace.bits / 8] >> (trace.bits % 8), 0, "{name}: padding");
    }
}

// ── Tests against independent implementations ────────────────────────────────

#[test]
fn decodes_streams_from_independent_encoders() {
    let mut failures = Vec::new();
    for f in fixtures() {
        match try_decode_gif(f.independent) {
            Ok(image) => assert_gray(f.name, &image, f.width, f.height, f.gray),
            Err(e) => failures.push(format!("{}: {e}", f.name)),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn encoder_output_is_what_independent_decoders_verified() {
    for f in fixtures() {
        let got = try_encode_gif(&gray_image(f.width, f.height, f.gray)).unwrap();
        assert!(got == f.encoded, "{}: encoder output changed", f.name);
    }
}

#[test]
fn fixtures_cross_every_width_boundary_and_fill_the_table() {
    for f in fixtures() {
        let theirs = reference_read(f.independent).unwrap();
        let ours = reference_read(f.encoded).unwrap();
        assert_eq!(trace_gray(f.encoded, &ours), f.gray, "{}", f.name);
        assert_tight(f.name, &ours);
        assert_eq!((theirs.widest, ours.widest), f.widths, "{}: widths", f.name);
        assert_eq!(ours.clears, f.clears, "{}: clears", f.name);
    }
}
