//! Hostile corpus for the fields the decoder takes from the file and then
//! indexes, shifts or adds with (issue #23125).
//!
//! CWE-129: improper validation of an array index.
//! CWE-190: integer overflow or wraparound.
//! CWE-1335: incorrect bitwise shift of an integer.
//!
//! Debug builds (overflow checks on) and release builds must behave alike,
//! and a panic fails the test. Where libjpeg-turbo decodes such a file, so do
//! we; the arithmetic it lets wrap, wraps here explicitly.

// Test code may panic and do plain arithmetic (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used
)]

mod support;

use image_codec_jpeg::decode_jpeg;
use support::{dht, dht_one, dqt, jpeg, sof0};

fn error_of(bytes: &[u8]) -> String {
    match decode_jpeg(bytes) {
        Ok(image) => panic!("accepted as a {}x{} image", image.width, image.height),
        Err(error) => error,
    }
}

fn decodes(bytes: &[u8], width: u32) {
    let image = decode_jpeg(bytes).expect("libjpeg-turbo reads this");
    assert_eq!((image.width, image.height), (width, 8));
}

/// An 8x8 frame using table set 0 with the given extra DHT segments.
fn with_tables(tables: &[Vec<u8>], scan: &[u8]) -> Vec<u8> {
    let mut segments = vec![dqt(0), sof0(8, 8, 0)];
    segments.extend_from_slice(tables);
    jpeg(&segments, scan)
}

#[test]
fn cwe_129_quant_table_id_outside_the_four_slots() {
    // 200 is the value in the report; 4 is the first index past the array.
    for qt_id in [4, 200, 255] {
        let error = error_of(&jpeg(&[dqt(0), sof0(8, 8, qt_id)], &[0]));
        assert!(error.contains("not defined"), "{qt_id}: {error}");
    }
}

#[test]
fn cwe_129_quant_table_id_that_no_dqt_defines() {
    // Negative control: the same file decodes once slot 3 is defined.
    assert!(image_codec_jpeg::decode_jpeg(&jpeg(&[dqt(3), sof0(8, 8, 3)], &[0])).is_ok());
    let error = error_of(&jpeg(&[dqt(0), sof0(8, 8, 3)], &[0]));
    assert!(error.contains("not defined"), "{error}");
}

#[test]
fn cwe_129_table_ids_in_dqt_and_dht() {
    let dqt_id_4 = jpeg(&[dqt(4), sof0(8, 8, 0)], &[0]);
    assert!(error_of(&dqt_id_4).contains("invalid table ID"));
    for (class, id) in [(2, 0), (0, 4), (15, 15)] {
        let error = error_of(&with_tables(&[dht_one(class, id, 0)], &[0]));
        assert!(error.contains("class/id"), "{class}/{id}: {error}");
    }
}

#[test]
fn cwe_1335_dc_category_that_overflows_a_shift() {
    // Negative control: the unguarded shift the amplitude needs does not
    // exist for such a category.
    assert_eq!(1i16.checked_shl(16), None);
    // 20 panicked "attempt to shift right with overflow"; 16 panicked
    // "attempt to shift left with overflow".
    for category in [16, 17, 20, 255] {
        let file = with_tables(&[dht_one(0, 0, category)], &[0; 33]);
        let error = error_of(&file);
        assert!(error.contains("DC category"), "{category}: {error}");
    }
}

#[test]
fn cwe_190_dc_category_15_overflows_the_amplitude_subtraction() {
    // Negative control: the unguarded 16-bit subtraction overflows.
    assert_eq!((1i16.wrapping_shl(15)).checked_sub(1), None);
    // (1i16 << 15) - 1 panicked "attempt to subtract with overflow".
    for category in [12, 15] {
        for byte in [0x00, 0x7F] {
            decodes(&with_tables(&[dht_one(0, 0, category)], &[byte; 8]), 8);
        }
    }
}

#[test]
fn cwe_1335_ac_sizes_up_to_15_shift_within_the_type() {
    for symbol in [0x0B, 0x0F, 0xFB, 0xFF] {
        let tables = [dht_one(0, 0, 0), dht_one(1, 0, symbol)];
        decodes(&with_tables(&tables, &[0; 3]), 8);
    }
}

#[test]
fn cwe_129_over_subscribed_huffman_counts() {
    // Three codes of length 1: only two such codes exist.
    let mut three_of_length_one = [0u8; 16];
    three_of_length_one[0] = 3;
    // Both 1-bit codes used, so no 2-bit code can be prefix-free.
    let mut nothing_left = [0u8; 16];
    nothing_left[0] = 2;
    nothing_left[1] = 1;
    for counts in [three_of_length_one, nothing_left] {
        let error = error_of(&with_tables(&[dht(0, 0, counts, &[0, 1, 2])], &[0; 3]));
        assert!(error.contains("over-subscribed"), "{error}");
    }
}

// ---------------------------------------------------------------------------
// The DC predictor
// ---------------------------------------------------------------------------

/// Pack `blocks` identical 13-bit blocks, MSB first, stuffing `FF`.
///
/// Each block is: the one-bit DC code `0` (category 11), eleven amplitude
/// bits, then the one-bit AC code `0` (end of block).
fn scan_of(blocks: usize, amplitude_bit: u8) -> Vec<u8> {
    let mut bits = Vec::new();
    for _ in 0..blocks {
        bits.push(0);
        bits.extend([amplitude_bit; 11]);
        bits.push(0);
    }
    bits.resize(bits.len().next_multiple_of(8), 1);
    let mut out = Vec::new();
    for chunk in bits.chunks(8) {
        let byte = chunk.iter().fold(0u8, |acc, &bit| (acc << 1) | bit);
        out.push(byte);
        if byte == 0xFF {
            out.push(0);
        }
    }
    out
}

/// A `columns`-block-wide strip in which every DC difference is +-2047.
fn strip(columns: u16, amplitude_bit: u8) -> Vec<u8> {
    let segments = [
        dqt(0),
        sof0(columns * 8, 8, 0),
        dht_one(0, 0, 11),
        dht_one(1, 0, 0x00),
    ];
    jpeg(&segments, &scan_of(usize::from(columns) * 3, amplitude_bit))
}

#[test]
fn cwe_190_dc_predictor_past_16_bits_wraps_as_in_libjpeg() {
    // Negative control: a checked 16-bit predictor would overflow here.
    let unguarded = (0..17).try_fold(0i16, |sum, _| sum.checked_add(2047));
    assert_eq!(unguarded, None);
    // 16 * 2047 = 32752 fits an i16; 17 * 2047 does not, on either side.
    for amplitude_bit in [0, 1] {
        for columns in [16, 17, 40] {
            decodes(&strip(columns, amplitude_bit), u32::from(columns) * 8);
        }
    }
}
