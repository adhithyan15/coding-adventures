//! Property: the decoder reads any stream that follows the IC07 §7.4 width
//! rule, including choices our own encoder never makes: CLEAR at arbitrary
//! points and a full table kept in use ("deferred clear").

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

mod support;

use std::collections::HashMap;

use image_codec_gif::try_decode_gif;
use support::{gif, pack, Rng};

/// A reference LZW writer. Widths come from the closed formula applied to the
/// count of codes since CLEAR, never from the writer's own table.
struct Writer {
    codes: Vec<(u16, u8)>,
    clear: u16,
    since_clear: u32,
}

impl Writer {
    fn push(&mut self, code: u16) {
        self.since_clear += 1;
        let next_code = (u32::from(self.clear) + 2 + self.since_clear.saturating_sub(2)).min(4096);
        let width = (32 - next_code.leading_zeros()).min(12) as u8;
        self.codes.push((code, width));
        if code == self.clear {
            self.since_clear = 0;
        }
    }
}

/// Compress `pixels`; `clear_every` restarts the table after that many codes.
fn compress(pixels: &[u8], min_code_size: u8, clear_every: Option<u32>) -> Vec<(u16, u8)> {
    let clear = 1u16 << min_code_size;
    let mut writer = Writer { codes: Vec::new(), clear, since_clear: 0 };
    writer.push(clear);
    if clear_every.is_some() {
        writer.push(clear); // a repeated CLEAR is legal
    }
    let mut table: HashMap<(u16, u8), u16> = HashMap::new();
    let mut next = clear + 2;
    let mut prefix = u16::from(pixels[0]);
    for &byte in &pixels[1..] {
        if let Some(&code) = table.get(&(prefix, byte)) {
            prefix = code;
            continue;
        }
        writer.push(prefix);
        if next < 4096 {
            table.insert((prefix, byte), next);
            next += 1;
        }
        if clear_every.is_some_and(|n| writer.since_clear >= n) {
            writer.push(clear);
            writer.push(clear);
            table.clear();
            next = clear + 2;
        }
        prefix = u16::from(byte);
    }
    writer.push(prefix);
    writer.push(clear + 1);
    writer.codes
}

#[test]
fn decoder_reads_every_reference_stream() {
    let mut rng = Rng::new(0x23224);
    for case in 0..400 {
        let min_code_size = 2 + rng.below(7) as u8;
        // Mostly small images; every 20th is large enough to fill the table.
        let (width, height) = if case % 20 == 0 {
            (200u16, 150u16)
        } else {
            (1 + rng.below(60) as u16, 1 + rng.below(60) as u16)
        };
        // Few levels give long matches (including the KwKwK case).
        let levels = if case % 3 == 0 { 2 } else { 1 << min_code_size };
        let pixels: Vec<u8> = (0..usize::from(width) * usize::from(height))
            .map(|_| rng.below(levels) as u8)
            .collect();
        let clear_every = (case % 4 == 1).then(|| 1 + rng.below(600));

        let codes = compress(&pixels, min_code_size, clear_every);
        let file = gif(width, height, min_code_size, &pack(&codes));
        let image = try_decode_gif(&file)
            .unwrap_or_else(|e| panic!("case {case} (mcs {min_code_size}): {e}"));
        let got: Vec<u8> = image.data.chunks(4).map(|p| p[0]).collect();
        assert_eq!(got, pixels, "case {case} (mcs {min_code_size})");
    }
}
