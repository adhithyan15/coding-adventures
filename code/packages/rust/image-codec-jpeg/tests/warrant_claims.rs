//! The examples and claims of `code/specs/image-codec-jpeg.warrant`, one
//! test each, under the same names. A claim's `forall` is sampled here:
//! exhaustively where the domain is a byte, by seeded PRNG otherwise. The
//! `heap` bound is in `heap_bound.rs`.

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

use coding_adventures_test_bootstrap::prng::SplitMix64;
use image_codec_jpeg::{
    decode_jpeg_detailed, decode_jpeg_with_limits, encode_jpeg_inner, DecodeLimits, JpegError,
    JpegWarnings,
};
use pixel_container::PixelContainer;
use support::unhex;

/// `decode_jpeg` of the warrant: the limits are arguments.
fn decode_at(data: &[u8], max_pixels: usize) -> Result<PixelContainer, JpegError> {
    let limits = DecodeLimits {
        max_pixels,
        max_input_bytes: 67_108_864,
    };
    decode_jpeg_with_limits(data, &limits)
}

fn decode(data: &[u8]) -> Result<PixelContainer, JpegError> {
    decode_at(data, 16_777_216)
}

// The warrant's models, with the same names.

/// SOI, quantization table 0, SOF0 and the two Huffman tables.
fn head(size: &str, luma: u8) -> String {
    let dqt = format!("ffdb004300{}", "01".repeat(64));
    let sof0 = format!("ffc0001108{size}0301{luma:02x}00021100031100");
    let dht = "ffc40014000100000000000000000000000000000000\
               ffc40014100100000000000000000000000000000000";
    format!("ffd8{dqt}{sof0}{dht}")
}

const DRI: &str = "ffdd00040001";
const SOS: &str = "ffda000c03010002000300003f00";

fn file(size: &str, luma: u8, scan: &str) -> Vec<u8> {
    unhex(&format!("{}{SOS}{scan}ffd9", head(size, luma)))
}

fn grey() -> Vec<u8> {
    file("00080008", 17, "03")
}

fn two_mcus(rest: &str) -> Vec<u8> {
    unhex(&format!("{}{DRI}{SOS}{rest}", head("00080010", 17)))
}

#[track_caller]
fn is_grey(result: Result<PixelContainer, JpegError>, width: u32, height: u32) {
    let image = result.expect("accepted");
    assert_eq!((image.width, image.height), (width, height));
    assert_eq!(image.data.len(), (4 * width * height) as usize);
    assert_eq!(image.data[..4], [128, 128, 128, 255]);
}

#[track_caller]
fn refused<T: std::fmt::Debug>(result: Result<T, JpegError>, case: &str) {
    let error = result.expect_err("refused");
    let name = match error {
        JpegError::EmptyImage { .. } => "EMPTY_IMAGE",
        JpegError::DimensionTooLarge { .. } => "DIMENSION_TOO_LARGE",
        JpegError::BufferLength { .. } => "BUFFER_LENGTH",
        JpegError::InputTooLarge { .. } => "INPUT_TOO_LARGE",
        JpegError::TooManyPixels { .. } => "TOO_MANY_PIXELS",
        JpegError::SizeOverflow => "SIZE_OVERFLOW",
        JpegError::AllocationFailed { .. } => "ALLOCATION_FAILED",
        JpegError::Truncated(_) => "TRUNCATED",
        JpegError::Unsupported(_) => "UNSUPPORTED",
        JpegError::Malformed(_) => "MALFORMED",
    };
    assert_eq!(name, case, "{error}");
}

#[test]
fn decode_grey_444() {
    is_grey(decode(&grey()), 8, 8);
}

#[test]
fn decode_grey_420() {
    is_grey(decode(&file("00080008", 34, "000f")), 8, 8);
}

#[test]
fn decode_grey_422() {
    is_grey(decode(&file("00080008", 33, "00")), 8, 8);
}

#[test]
fn decode_grey_440() {
    is_grey(decode(&file("00080008", 18, "00")), 8, 8);
}

#[test]
fn decode_restart_marker() {
    is_grey(decode(&two_mcus("03ffd003ffd9")), 16, 8);
}

/// Whether the file was (truncated, corrupt).
fn warnings(data: &[u8]) -> (bool, bool) {
    let JpegWarnings { truncated, corrupt } = decode_jpeg_detailed(data, &DecodeLimits::default())
        .expect("accepted")
        .warnings;
    (truncated, corrupt)
}

#[test]
fn restart_marker_out_of_order_is_reported() {
    let file = two_mcus("03ffd103ffd9");
    is_grey(decode(&file), 16, 8);
    assert_eq!(warnings(&file), (true, true));
}

#[test]
fn missing_restart_marker_is_reported() {
    let file = two_mcus("0303ffd9");
    is_grey(decode(&file), 16, 8);
    assert_eq!(warnings(&file), (true, true));
}

#[test]
fn intact_file_has_no_warnings() {
    assert_eq!(warnings(&grey()), (false, false));
}

#[test]
fn decode_empty_rejected() {
    refused(decode(b""), "MALFORMED");
}

#[test]
fn progressive_rejected() {
    refused(decode(&unhex("ffd8ffc20002")), "UNSUPPORTED");
}

#[test]
fn decode_grey_411() {
    is_grey(decode(&file("00080008", 65, "000f")), 8, 8);
}

#[test]
fn oversized_mcu_rejected() {
    refused(decode(&file("00080008", 68, "00")), "UNSUPPORTED");
}

#[test]
fn zero_sampling_rejected() {
    refused(decode(&file("00080008", 0, "00")), "MALFORMED");
}

#[test]
fn zero_width_rejected() {
    refused(decode(&file("00080000", 17, "03")), "MALFORMED");
}

#[test]
fn huge_frame_rejected() {
    refused(decode(&file("ffffffff", 17, "03")), "TOO_MANY_PIXELS");
}

#[test]
fn short_scan_is_grey_and_reported() {
    let data = file("00400040", 17, "03");
    is_grey(decode(&data), 64, 64);
    assert_eq!(warnings(&data), (true, true));
}

#[test]
fn pixel_limit_is_inclusive() {
    is_grey(decode_at(&grey(), 64), 8, 8);
    refused(decode_at(&grey(), 63), "TOO_MANY_PIXELS");
}

#[test]
fn encode_empty_rejected() {
    refused(encode_jpeg_inner(0, 1, b"", 75), "EMPTY_IMAGE");
}

#[test]
fn encode_65536_rejected() {
    refused(encode_jpeg_inner(65536, 1, b"", 75), "DIMENSION_TOO_LARGE");
}

#[test]
fn encode_short_buffer_rejected() {
    refused(encode_jpeg_inner(8, 8, &[0; 4], 75), "BUFFER_LENGTH");
}

#[test]
fn wrong_first_byte_is_rejected() {
    for c in 0..255u8 {
        let mut data = vec![c];
        data.extend(grey());
        refused(decode(&data), "MALFORMED");
    }
}

#[test]
fn every_header_prefix_is_truncated() {
    let file = grey();
    assert!(file.len() <= 256, "n is a U8 in the claim");
    for n in 2..file.len() - 3 {
        refused(decode(&file[..n]), "TRUNCATED");
    }
}

#[test]
fn every_scan_prefix_is_grey() {
    let file = grey();
    for n in file.len() - 3..=file.len() {
        is_grey(decode(&file[..n]), 8, 8);
    }
}

#[test]
fn bytes_after_eoi_are_ignored() {
    let mut rng = SplitMix64::new(1);
    let whole = decode(&grey()).map(|i| i.data);
    for _ in 0..500 {
        let mut data = grey();
        data.extend((0..rng.bounded(300)).map(|_| rng.next_u64() as u8));
        assert_eq!(decode(&data).map(|i| i.data), whole);
    }
}

#[test]
fn accepted_images_are_within_the_limit() {
    let mut rng = SplitMix64::new(2);
    let mut accepted = 0;
    for _ in 0..3000 {
        let mut data = grey();
        // Damage a byte or two, often enough in the SOF0 size fields.
        for _ in 0..1 + rng.bounded(2) {
            let at = rng.bounded(data.len() as u64) as usize;
            data[at] = rng.next_u64() as u8;
        }
        let max_pixels = rng.bounded(256) as usize;
        if let Ok(image) = decode_at(&data, max_pixels) {
            let pixels = image.width as usize * image.height as usize;
            assert!(pixels <= max_pixels);
            assert_eq!(image.data.len(), 4 * pixels);
            accepted += 1;
        }
    }
    assert!(accepted > 0);
}

#[test]
fn one_pixel_round_trips_in_size() {
    let mut rng = SplitMix64::new(3);
    for q in 0..=u8::MAX {
        let [r, g, b, ..] = rng.next_u64().to_le_bytes();
        let encoded = encode_jpeg_inner(1, 1, &[r, g, b, 255], q).expect("one pixel");
        let image = decode(&encoded).expect("our own file");
        assert_eq!((image.width, image.height), (1, 1));
    }
}

/// `bound encode_jpeg: output <= 400 * len(rgba) + 2048`, on the images that
/// compress worst: noise at quality 100, and thin strips.
#[test]
fn encoder_output_bound() {
    let mut rng = SplitMix64::new(4);
    for (width, height) in [(1, 1), (8, 8), (64, 64), (1, 301), (301, 1)] {
        let rgba: Vec<u8> = (0..width * height * 4)
            .map(|_| rng.next_u64() as u8)
            .collect();
        let encoded = encode_jpeg_inner(width, height, &rgba, 100).unwrap();
        assert!(encoded.len() <= 400 * rgba.len() + 2048, "{width}x{height}");
    }
}
