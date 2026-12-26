//! Hostile corpus for the fields the decoder takes from the file and then
//! indexes, shifts or adds with (issue #23125).
//!
//! CWE-129: improper validation of an array index.
//! CWE-190: integer overflow or wraparound.
//! CWE-1335: incorrect bitwise shift of an integer.
//!
//! Every case must be an `Err` in debug builds (overflow checks on) and in
//! release builds alike. A panic fails the test.

mod support;

use image_codec_jpeg::decode_jpeg;
use support::{dht, dht_one, dqt, jpeg, sof0};

fn error_of(bytes: &[u8]) -> String {
    match decode_jpeg(bytes) {
        Ok(image) => panic!("accepted as a {}x{} image", image.width, image.height),
        Err(error) => error,
    }
}

/// An 8x8 frame using table set 0 with the given extra DHT segments.
fn with_tables(tables: &[Vec<u8>], scan: &[u8]) -> Vec<u8> {
    let mut segments = vec![dqt(0), sof0(8, 8, 0)];
    segments.extend_from_slice(tables);
    jpeg(&segments, scan)
}

#[test]
fn cwe129_quant_table_id_outside_the_four_slots() {
    // 200 is the value in the report; 4 is the first index past the array.
    for qt_id in [4, 200, 255] {
        let error = error_of(&jpeg(&[dqt(0), sof0(8, 8, qt_id)], &[0]));
        assert!(error.contains("quantization table ID"), "{qt_id}: {error}");
    }
}

#[test]
fn cwe129_quant_table_id_that_no_dqt_defines() {
    let error = error_of(&jpeg(&[dqt(0), sof0(8, 8, 3)], &[0]));
    assert!(error.contains("not defined"), "{error}");
}

#[test]
fn cwe129_table_ids_in_dqt_and_dht() {
    let dqt_id_4 = jpeg(&[dqt(4), sof0(8, 8, 0)], &[0]);
    assert!(error_of(&dqt_id_4).contains("invalid table ID"));
    for (class, id) in [(2, 0), (0, 2), (15, 15)] {
        let error = error_of(&with_tables(&[dht_one(class, id, 0)], &[0]));
        assert!(error.contains("class/id"), "{class}/{id}: {error}");
    }
}

#[test]
fn cwe1335_dc_category_that_overflows_a_shift() {
    // 20 panicked "attempt to shift right with overflow"; 16 panicked
    // "attempt to shift left with overflow".
    for category in [12, 16, 17, 20, 255] {
        let file = with_tables(&[dht_one(0, 0, category)], &[0; 33]);
        let error = error_of(&file);
        assert!(error.contains("DC category"), "{category}: {error}");
    }
}

#[test]
fn cwe190_dc_category_15_overflows_the_amplitude_subtraction() {
    // (1i16 << 15) - 1 panicked "attempt to subtract with overflow".
    let error = error_of(&with_tables(&[dht_one(0, 0, 15)], &[0; 2]));
    assert!(error.contains("DC category"), "{error}");
}

#[test]
fn cwe190_ac_category_15_reaches_the_same_subtraction() {
    // DC symbol 0 then AC symbol "no run, 15 amplitude bits".
    let tables = [dht_one(0, 0, 0), dht_one(1, 0, 0x0F)];
    let error = error_of(&with_tables(&tables, &[0; 3]));
    assert!(error.contains("AC category"), "{error}");
}

#[test]
fn ac_sizes_above_ten_are_refused_even_in_an_unused_table() {
    for symbol in [0x0B, 0xFB] {
        let error = error_of(&with_tables(&[dht_one(1, 1, symbol)], &[0; 3]));
        assert!(error.contains("AC category"), "{symbol:#04x}: {error}");
    }
}

#[test]
fn cwe129_over_subscribed_huffman_counts() {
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
fn cwe190_dc_predictor_overflow_in_both_directions() {
    // 17 * 2047 = 34799, past i16 on either side.
    for amplitude_bit in [0, 1] {
        let error = error_of(&strip(17, amplitude_bit));
        assert!(error.contains("DC predictor"), "{amplitude_bit}: {error}");
    }
}

#[test]
fn dc_predictor_just_inside_the_range_still_decodes() {
    // 16 * 2047 = 32752, the largest run of this difference that fits.
    for amplitude_bit in [0, 1] {
        let image = decode_jpeg(&strip(16, amplitude_bit)).expect("in range");
        assert_eq!((image.width, image.height), (128, 8));
    }
}
