//! One test per rule the decoder and encoder enforce on what they are given.
//!
//! CWE-20: improper input validation. CWE-754: improper check for unusual
//! conditions. CWE-770: allocation without limits.
//!
//! The hand-built files start from [`valid`], which decodes, and break one
//! thing each, so a refusal can only be for that thing.

mod support;

use image_codec_jpeg::{
    decode_jpeg_inner, decode_jpeg_with_limits, encode_jpeg, encode_jpeg_inner, DecodeLimits,
    JpegCodec, JpegError,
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
fn only_8_bit_samples() {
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
fn only_three_components() {
    for count in [0, 1, 2, 4] {
        unsupported(&sof_with(5, count), "components");
    }
}

#[test]
fn sof0_length_must_match_its_component_count() {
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
fn one_frame_with_distinct_components() {
    malformed(&plus(sof0(8, 8, 0)), "second SOF0");
    for (index, id) in [(9, 1), (12, 1), (12, 2)] {
        malformed(&sof_with(index, id), "duplicate component");
    }
}

#[test]
fn sampling_factors_outside_the_four_layouts() {
    for (index, value) in [
        (7, 0x41),
        (7, 0x14),
        (7, 0x31),
        (7, 0x10),
        (7, 0x00),
        (10, 0x22),
    ] {
        unsupported(&sof_with(index, value), "sampling factors");
    }
}

#[test]
fn other_frame_types_are_named() {
    for (marker, word) in [
        (0xC1, "extended"),
        (0xC2, "progressive"),
        (0xC3, "lossless"),
        (0xC5, "hierarchical"),
        (0xC9, "arithmetic"),
        (0xCF, "arithmetic"),
        (0xCC, "DAC"),
        (0xDC, "DNL"),
        (0xDE, "hierarchical"),
    ] {
        unsupported(&with_segment(1, seg(marker, &SOF)), word);
    }
}

#[test]
fn markers_that_have_no_place_in_a_header() {
    for marker in [0x01, 0x02, 0xC8, 0xD0, 0xD8, 0xF0] {
        malformed(&plus(seg(marker, &[])), "unexpected marker");
    }
}

#[test]
fn application_and_comment_segments_are_skipped() {
    for marker in [0xE0, 0xE1, 0xEE, 0xEF, 0xFE] {
        assert!(decode_jpeg_inner(&plus(seg(marker, b"anything"))).is_ok());
    }
    // Fill bytes before a marker are legal.
    let mut file = valid();
    file.insert(2, 0xFF);
    assert!(decode_jpeg_inner(&file).is_ok());
}

/// JFIF means YCbCr; else Adobe's transform byte decides; else component ids
/// spelling "RGB" mean RGB.
#[test]
fn colour_space_follows_libjpeg() {
    let adobe = |transform: u8| {
        let mut payload = b"Adobe\0\x64\0\0\0\0".to_vec();
        payload.push(transform);
        seg(0xEE, &payload)
    };
    unsupported(&plus(adobe(0)), "RGB");
    assert!(decode_jpeg_inner(&plus(adobe(1))).is_ok());
    let jfif = seg(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    let mut segments = header();
    segments.extend([adobe(0), jfif.clone()]);
    assert!(decode_jpeg_inner(&jpeg(&segments, &SCAN)).is_ok());

    let mut sof = SOF;
    (sof[6], sof[9], sof[12]) = (b'R', b'G', b'B');
    let sos = [3, b'R', 0, b'G', 0, b'B', 0, 0, 63, 0];
    let mut segments = header();
    segments[1] = seg(0xC0, &sof);
    unsupported(&with_sos(&segments, &sos, &SCAN), "RGB");
    segments.push(jfif);
    assert!(decode_jpeg_inner(&with_sos(&segments, &sos, &SCAN)).is_ok());
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

#[test]
fn quantization_tables() {
    let mut zero = vec![0];
    zero.extend([1; 63]);
    zero.push(0);
    malformed(&with_segment(0, seg(0xDB, &zero[..])), "zero");
    let mut wide = vec![0x10];
    wide.extend([1; 128]);
    unsupported(&with_segment(0, seg(0xDB, &wide)), "16-bit");
    malformed(&with_segment(0, seg(0xDB, &[0; 64])), "cut short");
}

#[test]
fn huffman_tables() {
    let mut two_codes = [0u8; 16];
    two_codes[0] = 2;
    for class in [0, 1] {
        malformed(&plus(dht(class, 1, two_codes, &[5, 5])), "listed twice");
    }
    malformed(&plus(seg(0xC4, &[0; 16])), "BITS");
    malformed(&plus(dht(0, 0, two_codes, &[1])), "HUFFVAL");
    malformed(&plus(dht_one(2, 0, 0)), "class/id");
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
    for count in [0, 1, 2, 4] {
        unsupported(&sos_with(0, count), "all three");
    }
    unsupported(&with_sos(&header(), &[], &SCAN), "all three");
    malformed(&with_sos(&header(), &SOS[..9], &SCAN), "length");
    let long = [&SOS[..], &[0]].concat();
    malformed(&with_sos(&header(), &long, &SCAN), "length");
}

#[test]
fn scan_components_match_the_frame() {
    for (index, id) in [(1, 2), (3, 3), (5, 9)] {
        malformed(&sos_with(index, id), "do not match");
    }
}

#[test]
fn scan_table_ids_are_0_or_1() {
    for index in [2, 4, 6] {
        for tables in [0x20, 0x02, 0xFF] {
            malformed(&sos_with(index, tables), "table id");
        }
    }
}

#[test]
fn spectral_selection_is_that_of_a_sequential_scan() {
    for (index, value) in [(7, 1), (8, 62), (8, 64), (9, 0x10), (9, 0x01)] {
        malformed(&sos_with(index, value), "spectral");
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
fn only_eoi_may_follow_the_scan() {
    let base = valid();
    let body = &base[..base.len() - 2];
    let ending = |tail: &[u8]| [body, tail].concat();
    truncated(body);
    truncated(&ending(&[0xFF]));
    malformed(&ending(&[0x00, 0xFF, 0xD9]), "extraneous");
    for marker in [0xD0, 0xDA, 0xC4, 0xFE] {
        malformed(&ending(&[0xFF, marker, 0xFF, 0xD9]), "expected EOI");
    }
    // Fill bytes before EOI, and anything after it, are fine.
    for tail in [&[0xFF, 0xFF, 0xD9][..], &[0xFF, 0xD9, 1, 2, 3]] {
        assert!(decode_jpeg_inner(&ending(tail)).is_ok());
    }
}

#[test]
fn an_unexpected_marker_inside_the_scan() {
    let mut segments = header();
    segments[1] = sof0(64, 8, 0);
    let mut scan = vec![0; 6];
    scan[3..5].copy_from_slice(&[0xFF, 0xC4]);
    malformed(&jpeg(&segments, &scan), "unexpected marker");
}

#[test]
fn a_file_that_stops_in_its_header() {
    let file = valid();
    for cut in 2..file.len() - 3 {
        truncated(&file[..cut]);
    }
    malformed(&file[..1], "SOI");
    truncated(&[0xFF, 0xD8, 0xFF, 0xFF]);
    malformed(&[0xFF, 0xD8, 0x00], "expected a marker");
    malformed(&[0xFF, 0xD8, 0xFF, 0xD9], "before SOS");
    malformed(&[0xFF, 0xD8, 0xFF, 0xDB, 0, 1], "length below 2");
}

/// A tiny file claiming a large frame is refused before the planes are
/// allocated: the scan must hold two bits per block.
#[test]
fn the_scan_must_be_long_enough_for_the_frame() {
    let mut segments = header();
    // 1024 x 1024 at 4:4:4 is 49152 blocks: 12288 bytes of scan at least.
    segments[1] = sof0(1024, 1024, 0);
    truncated(&jpeg(&segments, &vec![0; 12_285]));
    assert!(decode_jpeg_inner(&jpeg(&segments, &vec![0; 12_288])).is_ok());
}

// ---------------------------------------------------------------------------
// Caller limits: at limit - 1, limit and limit + 1
// ---------------------------------------------------------------------------

#[test]
fn the_input_size_limit() {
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
fn the_pixel_limit() {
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
fn the_pixel_buffer_must_be_exactly_the_image() {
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
fn dimensions_are_limited_to_16_bits() {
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
