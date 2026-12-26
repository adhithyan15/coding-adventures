//! One test per rule the decoder and encoder enforce on what they are given.
//!
//! CWE-20: improper input validation. CWE-754: improper check for unusual
//! conditions. CWE-770: allocation without limits.
//!
//! The hand-built files start from [`valid`], which decodes, and break one
//! thing each, so a refusal can only be for that thing.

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

use image_codec_jpeg::{
    decode_jpeg_detailed, decode_jpeg_inner, decode_jpeg_with_limits, encode_jpeg,
    encode_jpeg_inner, DecodeLimits, JpegCodec, JpegError, JpegWarnings,
};
use pixel_container::{ImageCodec, PixelContainer};
use support::{dht, dht_one, dqt, jpeg, seg, sof0, with_sos, SOS};

/// DC and AC tables whose one code `0` means "difference 0" and "end of
/// block", so a block is the two bits `00`.
fn tables() -> [Vec<u8>; 2] {
    [dht_one(0, 0, 0), dht_one(1, 0, 0)]
}

fn header() -> Vec<Vec<u8>> {
    let [dc, ac] = tables();
    vec![dqt(0), sof0(8, 8, 0), dc, ac]
}

/// Three blocks of two zero bits, then 1-padding.
const SCAN: [u8; 1] = [0b0000_0011];

fn valid() -> Vec<u8> {
    jpeg(&header(), &SCAN)
}

/// The header with segment `index` replaced.
fn with_segment(index: usize, segment: Vec<u8>) -> Vec<u8> {
    let mut segments = header();
    segments[index] = segment;
    jpeg(&segments, &SCAN)
}

/// The header with an extra segment before SOS.
fn plus(segment: Vec<u8>) -> Vec<u8> {
    let mut segments = header();
    segments.push(segment);
    jpeg(&segments, &SCAN)
}

#[track_caller]
fn malformed(file: &[u8], word: &str) {
    match decode_jpeg_inner(file) {
        Err(JpegError::Malformed(what)) => assert!(what.contains(word), "{what}"),
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn unsupported(file: &[u8], word: &str) {
    match decode_jpeg_inner(file) {
        Err(JpegError::Unsupported(what)) => assert!(what.contains(word), "{what}"),
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn truncated(file: &[u8]) {
    let result = decode_jpeg_inner(file);
    assert!(matches!(result, Err(JpegError::Truncated(_))), "{result:?}");
}

/// The warnings and pixels of a file that must decode.
#[track_caller]
fn decodes(file: &[u8]) -> (JpegWarnings, Vec<u8>) {
    let decoded = decode_jpeg_detailed(file, &DecodeLimits::default()).expect("decodes");
    (decoded.warnings, decoded.image.data)
}

#[track_caller]
fn intact(file: &[u8]) {
    assert_eq!(decodes(file).0, JpegWarnings::default());
}

#[track_caller]
fn truncated_picture(file: &[u8]) {
    assert!(decodes(file).0.truncated);
}

#[track_caller]
fn corrupt_picture(file: &[u8]) {
    assert!(decodes(file).0.corrupt);
}

#[test]
fn the_base_file_decodes_to_mid_grey() {
    let (w, h, rgba) = decode_jpeg_inner(&valid()).unwrap();
    assert_eq!((w, h), (8, 8));
    assert!(rgba.chunks(4).all(|p| p == [128, 128, 128, 255]));
}

// ---------------------------------------------------------------------------
// Frame header
// ---------------------------------------------------------------------------

/// The SOF0 payload of [`valid`].
const SOF: [u8; 15] = [8, 0, 8, 0, 8, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0];

fn sof_with(index: usize, value: u8) -> Vec<u8> {
    let mut payload = SOF;
    payload[index] = value;
    with_segment(1, seg(0xC0, &payload))
}

#[test]
fn cwe_197_precision_12_is_not_read_as_8() {
    for precision in [0, 7, 12, 16] {
        unsupported(&sof_with(0, precision), "-bit samples");
    }
}

#[test]
fn zero_dimensions() {
    malformed(&sof_with(2, 0), "zero dimensions");
    malformed(&sof_with(4, 0), "zero dimensions");
}

#[test]
fn only_one_or_three_components() {
    for count in [0, 2, 4] {
        unsupported(&sof_with(5, count), "components");
    }
    malformed(&sof_with(5, 1), "length");
}

/// A grey image is one component, never interleaved: its sampling factors
/// change nothing.
#[test]
fn a_single_component_is_grey_whatever_its_sampling() {
    for sampling in [0x11, 0x22, 0x44] {
        let mut segments = header();
        segments[1] = seg(0xC0, &[8, 0, 8, 0, 8, 1, 7, sampling, 0]);
        let file = with_sos(&segments, &[1, 7, 0, 0, 63, 0], &[0b0011_1111]);
        intact(&file);
        assert_eq!(decodes(&file).1, decodes(&valid()).1);
    }
}

#[test]
fn cwe_130_sof_length_disagrees_with_its_component_count() {
    for length in [0, 5] {
        malformed(&with_segment(1, seg(0xC0, &SOF[..length])), "too short");
    }
    for length in [6, 14] {
        malformed(&with_segment(1, seg(0xC0, &SOF[..length])), "length");
    }
    let long = [&SOF[..], &[0]].concat();
    malformed(&with_segment(1, seg(0xC0, &long)), "length");
}

#[test]
fn one_frame() {
    malformed(&plus(sof0(8, 8, 0)), "second SOF0");
}

#[test]
fn sampling_factors() {
    // Each factor is 1 to 4.
    for value in [0x00, 0x10, 0x01, 0x51, 0x15, 0xFF] {
        malformed(&sof_with(7, value), "sampling factors");
    }
    // 4:4 luma makes 18 blocks an MCU, and 3x1 beside 2x1 is not a ratio.
    unsupported(&sof_with(7, 0x44), "sampling factors");
    let mut payload = SOF;
    (payload[7], payload[10]) = (0x31, 0x21);
    unsupported(&with_segment(1, seg(0xC0, &payload)), "sampling factors");
}

#[test]
fn other_frame_types_are_named() {
    // SOF1 is the same coding as SOF0.
    intact(&with_segment(1, seg(0xC1, &SOF)));
    for (marker, word) in [
        (0xC2, "progressive"),
        (0xC3, "lossless"),
        (0xC5, "hierarchical"),
        (0xC9, "arithmetic"),
        (0xCF, "arithmetic"),
        (0xDE, "hierarchical"),
    ] {
        unsupported(&with_segment(1, seg(marker, &SOF)), word);
    }
}

#[test]
fn markers_in_a_header() {
    for marker in [0x02, 0xBF, 0xC8, 0xD8, 0xF0, 0xFD] {
        malformed(&plus(seg(marker, &[])), "marker");
    }
    // Restart and TEM markers carry nothing and are passed over.
    for marker in [0x01, 0xD0, 0xD7] {
        intact(&plus(vec![0xFF, marker]));
    }
}

#[test]
fn application_and_comment_segments_are_skipped() {
    for marker in [0xCC, 0xDC, 0xE0, 0xE1, 0xEE, 0xEF, 0xFE] {
        intact(&plus(seg(marker, b"anything")));
        // libjpeg forgives a length too small to count itself.
        for length in [0, 1] {
            intact(&plus(vec![0xFF, marker, 0, length]));
        }
    }
    // Fill bytes before a marker are legal.
    let mut file = valid();
    file.insert(2, 0xFF);
    intact(&file);
    // Stray bytes before a marker are skipped and reported.
    file.splice(2..2, [0x12, 0xFF, 0x00]);
    corrupt_picture(&file);
}

/// JFIF means YCbCr; else Adobe's transform byte decides; else component ids
/// spelling "RGB" mean RGB.
#[test]
fn colour_space_follows_libjpeg() {
    const YCC: [u8; 4] = [136, 136, 136, 255];
    const RGB: [u8; 4] = [136, 128, 128, 255];
    let adobe = |transform: u8| {
        let mut payload = b"Adobe\0\x64\0\0\0\0".to_vec();
        payload.push(transform);
        seg(0xEE, &payload)
    };
    let jfif = seg(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    // Only the first component differs from 128, by 8.
    let pixel = |ids: [u8; 3], extra: Vec<Vec<u8>>| {
        let [dc, ac] = tables();
        let mut sof = SOF;
        (sof[6], sof[9], sof[12]) = (ids[0], ids[1], ids[2]);
        let coarse = seg(0xDB, &[&[0u8][..], &[64; 64]].concat());
        let mut segments = vec![coarse, seg(0xC0, &sof), dc, ac, dht_one(0, 1, 1)];
        segments.extend(extra);
        let sos = [3, ids[0], 0x10, ids[1], 0, ids[2], 0, 0, 63, 0];
        let (.., rgba) = decode_jpeg_inner(&with_sos(&segments, &sos, &[0x41])).unwrap();
        [rgba[0], rgba[1], rgba[2], rgba[3]]
    };
    let numbers = [1, 2, 3];
    assert_eq!(pixel(numbers, vec![]), YCC);
    assert_eq!(pixel(numbers, vec![adobe(0)]), RGB);
    assert_eq!(pixel(numbers, vec![adobe(1)]), YCC);
    assert_eq!(pixel(numbers, vec![adobe(0), jfif.clone()]), YCC);
    assert_eq!(pixel(*b"RGB", vec![]), RGB);
    assert_eq!(pixel(*b"RGB", vec![adobe(1)]), YCC);
    assert_eq!(pixel(*b"RGB", vec![jfif]), YCC);
    // Ids may even repeat; the scan lists them in the frame's order.
    assert_eq!(pixel([1, 1, 1], vec![]), YCC);
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

#[test]
fn cwe_130_quantization_table_shorter_than_declared() {
    // libjpeg does not judge the values: zero and 16 bits are accepted.
    intact(&with_segment(0, seg(0xDB, &[0; 65])));
    let mut wide = vec![0x10];
    wide.extend([1; 128]);
    intact(&with_segment(0, seg(0xDB, &wide)));
    malformed(&with_segment(0, seg(0xDB, &[0; 64])), "cut short");
    malformed(&with_segment(0, seg(0xDB, &wide[..128])), "cut short");
    malformed(&plus(dqt(4)), "table ID");
}

#[test]
fn cwe_843_huffman_tables_of_a_bad_class_id_or_code() {
    let counts = |ones: u8| {
        let mut bits = [0u8; 16];
        bits[0] = ones;
        bits
    };
    malformed(&plus(seg(0xC4, &[0; 16])), "BITS");
    malformed(&plus(dht(0, 0, counts(2), &[1])), "HUFFVAL");
    let many = dht(
        1,
        0,
        [255, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[0; 257],
    );
    malformed(&plus(many), "HUFFVAL");
    malformed(&plus(dht_one(2, 0, 0)), "class/id");
    malformed(&plus(dht_one(0, 4, 0)), "class/id");
    // A code is only judged when a scan uses its table.
    for class in [0, 1] {
        intact(&plus(dht(class, 1, counts(3), &[0, 1, 2])));
        // Two one-bit codes would use the reserved all-ones code.
        for ones in [2, 3] {
            let symbols = vec![0; ones.into()];
            malformed(
                &plus(dht(class, 0, counts(ones), &symbols)),
                "over-subscribed",
            );
        }
    }
    // A DC symbol counts bits to read: 15 is the most. A symbol may repeat.
    let mut segments = header();
    segments[3] = dht(
        1,
        0,
        [0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[0, 0],
    );
    // Each block is now three zero bits.
    intact(&jpeg(&segments, &[0x00, 0x7F]));
    malformed(&plus(dht_one(0, 0, 16)), "DC category 16");
}

#[test]
fn restart_interval_segment() {
    for payload in [&[][..], &[0], &[0, 1, 0]] {
        malformed(&plus(seg(0xDD, payload)), "DRI");
    }
    // Zero switches restarts off; an interval longer than the image needs no
    // marker at all.
    for interval in [0, 1, 0xFF] {
        assert!(decode_jpeg_inner(&plus(seg(0xDD, &[0, interval]))).is_ok());
    }
}

// ---------------------------------------------------------------------------
// Scan header
// ---------------------------------------------------------------------------

fn sos_with(index: usize, value: u8) -> Vec<u8> {
    let mut sos = SOS;
    sos[index] = value;
    with_sos(&header(), &sos, &SCAN)
}

#[test]
fn only_one_interleaved_scan() {
    for length in [0, 9, 11] {
        let mut sos = SOS.to_vec();
        sos.resize(length, 0);
        malformed(&with_sos(&header(), &sos, &SCAN), "length");
    }
    for count in [0, 5] {
        let sos = vec![count; 2 * usize::from(count) + 4];
        malformed(&with_sos(&header(), &sos, &SCAN), "length");
    }
    for count in [1, 2, 4] {
        let sos = vec![count; 2 * usize::from(count) + 4];
        unsupported(&with_sos(&header(), &sos, &SCAN), "all the components");
    }
}

#[test]
fn scan_components_match_the_frame() {
    for (index, id) in [(1, 2), (3, 3), (5, 9)] {
        malformed(&sos_with(index, id), "do not match");
    }
}

/// Tables 0 and 1 have standard defaults; any other must have been defined.
#[test]
fn cwe_1287_a_scan_naming_a_missing_table_is_refused() {
    for index in [2, 4, 6] {
        for tables in [0x20, 0x02, 0x40, 0x04, 0xFF] {
            malformed(&sos_with(index, tables), "not defined");
        }
    }
    let mut segments = header();
    segments.extend([dht_one(0, 3, 0), dht_one(1, 2, 0)]);
    let sos = [3, 1, 0x32, 2, 0x32, 3, 0x32, 0, 63, 0];
    intact(&with_sos(&segments, &sos, &SCAN));
}

/// libjpeg only warns about these in a sequential scan.
#[test]
fn odd_spectral_selection_is_reported() {
    for (index, value) in [(7, 1), (8, 62), (8, 64), (9, 0x10), (9, 0x01)] {
        let file = sos_with(index, value);
        corrupt_picture(&file);
        assert_eq!(decodes(&file).1, decodes(&valid()).1);
    }
}

/// The tables are the ones the scan header names, not ones guessed from the
/// quantization table id (issue #23226).
#[test]
fn the_scan_header_chooses_the_huffman_tables() {
    let [dc, ac] = tables();
    // Table 1 decodes `0` as category 1; all components select it.
    let coarse = seg(0xDB, &[&[0u8][..], &[64; 64]].concat());
    let segments = [coarse, sof0(8, 8, 0), dc, ac, dht_one(0, 1, 1)];
    let sos = [3, 1, 0x10, 2, 0x10, 3, 0x10, 0, 63, 0];
    // Per block: DC code, one amplitude bit, AC code.
    let scan = [0b0100_1001, 0b0111_1111];
    let (.., rgba) = decode_jpeg_inner(&with_sos(&segments, &sos, &scan)).unwrap();
    assert!(rgba.chunks(4).all(|p| p == &rgba[..4]));
    assert_ne!(rgba[..4], [128, 128, 128, 255]);
}

#[test]
fn a_scan_needs_a_frame() {
    malformed(&with_segment(1, seg(0xFE, &[])), "no SOF0");
}

// ---------------------------------------------------------------------------
// The end of the scan, and the file
// ---------------------------------------------------------------------------

#[test]
fn what_may_follow_the_scan() {
    let base = valid();
    let body = &base[..base.len() - 2];
    let ending = |tail: &[u8]| [body, tail].concat();
    // The end of the file stands for EOI, as does a segment nobody reads
    // that is cut off.
    truncated_picture(body);
    truncated_picture(&ending(&[0xFF]));
    truncated_picture(&ending(&[0xFF, 0xFE, 0xFF, 0xD9]));
    truncated_picture(&ending(&[0xFF, 0xE1, 0x00]));
    corrupt_picture(&ending(&[0x00, 0xFF, 0xD9]));
    for tail in [
        &[0xFF, 0xFF, 0xD9][..],
        &[0xFF, 0xD9, 1, 2, 3],
        &[0xFF, 0xD0, 0xFF, 0xD9],
        &[0xFF, 0xFE, 0, 2, 0xFF, 0xD9],
    ] {
        intact(&ending(tail));
    }
    // libjpeg reads on to EOI, so these are still refused.
    let with = |marker: Vec<u8>| ending(&[&marker[..], &[0xFF, 0xD9]].concat());
    unsupported(&with(seg(0xDA, &SOS)), "second scan");
    malformed(&with(sof0(8, 8, 0)), "second SOF0");
    malformed(&with(vec![0xFF, 0xD8]), "second SOI");
    malformed(&with(seg(0xF0, &[])), "unexpected marker");
    malformed(&with(dqt(4)), "table ID");
    truncated(&with(vec![0xFF, 0xC4]));
}

/// A marker inside the scan ends the data; it is then read as usual.
#[test]
fn an_unexpected_marker_inside_the_scan() {
    let mut segments = header();
    segments[1] = sof0(64, 8, 0);
    let mut scan = vec![0; 8];
    scan[3..7].copy_from_slice(&[0xFF, 0xC4, 0, 0]);
    malformed(&jpeg(&segments, &scan), "length below 2");
    scan[4] = 0xD9;
    truncated_picture(&jpeg(&segments, &scan));
}

#[test]
fn a_file_that_stops_in_its_header() {
    let file = valid();
    for cut in 2..file.len() - 3 {
        truncated(&file[..cut]);
    }
    malformed(&file[..1], "SOI");
    truncated(&[0xFF, 0xD8, 0xFF, 0xFF]);
    truncated(&[0xFF, 0xD8, 0x00]);
    malformed(&[0xFF, 0xD8, 0xFF, 0xD9], "before SOS");
    malformed(&[0xFF, 0xD8, 0xFF, 0xDB, 0, 1], "length below 2");
}

/// A tiny file claiming a large frame is bounded by the pixel limit, and
/// shows as grey. libjpeg-turbo does the same.
#[test]
fn cwe_834_a_scan_far_too_short_is_bounded_work() {
    let mut segments = header();
    segments[1] = sof0(1024, 1024, 0);
    let file = jpeg(&segments, &[0]);
    let (warnings, rgba) = decodes(&file);
    assert!(warnings.truncated);
    assert!(rgba.chunks(4).all(|p| p == [128, 128, 128, 255]));
    // Negative control: the work is bounded by the pixel limit, and one
    // pixel less of it refuses the file before any of that work.
    let limits = DecodeLimits {
        max_pixels: 1024 * 1024 - 1,
        ..DecodeLimits::default()
    };
    assert!(matches!(
        decode_jpeg_with_limits(&file, &limits),
        Err(JpegError::TooManyPixels { .. })
    ));
}

// ---------------------------------------------------------------------------
// Caller limits: at limit - 1, limit and limit + 1
// ---------------------------------------------------------------------------

#[test]
fn cwe_400_input_size_limit_is_exact() {
    // Negative control: the same file passes at its own length and above.
    let file = valid();
    for (limit, ok) in [
        (file.len() - 1, false),
        (file.len(), true),
        (file.len() + 1, true),
    ] {
        let limits = DecodeLimits {
            max_input_bytes: limit,
            ..DecodeLimits::default()
        };
        let result = decode_jpeg_with_limits(&file, &limits);
        assert_eq!(result.is_ok(), ok, "{limit}");
        if !ok {
            let error = JpegError::InputTooLarge {
                len: file.len(),
                limit,
            };
            assert_eq!(result.err(), Some(error));
        }
    }
}

#[test]
fn the_default_input_size_limit() {
    let max = DecodeLimits::default().max_input_bytes;
    let mut file = valid();
    file.resize(max, 0); // bytes after EOI are ignored
    assert!(decode_jpeg_inner(&file).is_ok());
    file.push(0);
    assert_eq!(
        decode_jpeg_inner(&file),
        Err(JpegError::InputTooLarge {
            len: max + 1,
            limit: max
        })
    );
}

#[test]
fn cwe_770_pixel_limit_is_exact() {
    for (max_pixels, ok) in [(63, false), (64, true), (65, true)] {
        let limits = DecodeLimits {
            max_pixels,
            ..DecodeLimits::default()
        };
        let result = decode_jpeg_with_limits(&valid(), &limits);
        assert_eq!(result.is_ok(), ok, "{max_pixels}");
    }
}

// ---------------------------------------------------------------------------
// Encoder input
// ---------------------------------------------------------------------------

/// Issue #23288 and the panic on a short buffer (CWE-125, CWE-197).
#[test]
fn cwe_20_pixel_buffer_must_match_the_image() {
    for actual in [0, 4, 255, 257, 260] {
        assert_eq!(
            encode_jpeg_inner(8, 8, &vec![0; actual], 75),
            Err(JpegError::BufferLength {
                expected: 256,
                actual
            })
        );
    }
    assert!(encode_jpeg_inner(8, 8, &[0; 256], 75).is_ok());
    // Dimensions whose product would overflow 32 bits are still just a
    // wrong length.
    assert_eq!(
        encode_jpeg_inner(65535, 65535, &[], 75),
        Err(JpegError::BufferLength {
            expected: 65535 * 65535 * 4,
            actual: 0
        })
    );
}

#[test]
fn zero_dimensions_cannot_be_encoded() {
    for (width, height) in [(0, 0), (0, 1), (1, 0)] {
        assert_eq!(
            encode_jpeg_inner(width, height, &[], 75),
            Err(JpegError::EmptyImage { width, height })
        );
    }
}

#[test]
fn cwe_197_encoder_refuses_a_side_over_65535() {
    // Negative control: an unguarded cast would write 65537 as 1.
    assert_eq!(65537u32 as u16, 1);
    for (width, height) in [(65534, 1), (65535, 1), (1, 65535)] {
        let pixels = vec![0; width as usize * height as usize * 4];
        let file = encode_jpeg_inner(width, height, &pixels, 50).unwrap();
        let (w, h, _) = decode_jpeg_inner(&file).unwrap();
        assert_eq!((w, h), (width, height));
    }
    for (width, height) in [(65536, 1), (65537, 1), (1, 65540), (u32::MAX, u32::MAX)] {
        assert_eq!(
            encode_jpeg_inner(width, height, &[], 50),
            Err(JpegError::DimensionTooLarge { width, height })
        );
    }
}

/// The trait cannot return an error, so a refused image encodes to nothing.
#[test]
fn a_refused_container_encodes_to_no_bytes() {
    let mut short = PixelContainer::new(8, 8);
    short.data.truncate(4);
    let codec = JpegCodec::new(75);
    assert!(matches!(
        codec.try_encode(&short),
        Err(JpegError::BufferLength { .. })
    ));
    assert_eq!(codec.encode(&short), Vec::<u8>::new());
    assert_eq!(encode_jpeg(&short), Vec::<u8>::new());
    assert!(codec.decode(&[]).unwrap_err().starts_with("JPEG: "));
}

#[test]
fn every_error_says_it_is_from_jpeg() {
    use JpegError::*;
    for (error, word) in [
        (
            EmptyImage {
                width: 0,
                height: 1,
            },
            "empty 0x1",
        ),
        (
            DimensionTooLarge {
                width: 65536,
                height: 1,
            },
            "65535",
        ),
        (
            BufferLength {
                expected: 4,
                actual: 0,
            },
            "needs 4",
        ),
        (InputTooLarge { len: 2, limit: 1 }, "1 byte limit"),
        (
            TooManyPixels {
                width: 2,
                height: 1,
                limit: 1,
            },
            "1 pixel limit",
        ),
        (SizeOverflow, "overflows"),
        (Truncated("cut"), "truncated: cut"),
        (Unsupported("x".into()), "unsupported: x"),
        (Malformed("y".into()), "y"),
    ] {
        let text = error.to_string();
        assert!(text.starts_with("JPEG: ") && text.contains(word), "{text}");
    }
}
