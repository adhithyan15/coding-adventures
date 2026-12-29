//! Hostile corpus, CWE-789 (memory allocation with an excessive size value).
//!
//! SOF0 states the image size in two 16-bit fields. Trusting them means a
//! file of 107 bytes can ask for 65535 x 65535 pixels: about 17 GiB for the
//! RGBA buffer alone and 51 GiB of sample planes. A failed allocation aborts
//! the process, so no caller can recover from it (issue #23124).
//!
//! This binary installs a counting allocator so the tests can say not only
//! "it returned `Err`" but "and it never asked for the memory".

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

use coding_adventures_test_bootstrap::{counting_alloc, install_counting_allocator};
use image_codec_jpeg::decode_jpeg;
use support::{dqt, jpeg, sof0, unhex};

install_counting_allocator!();

/// The exact file of issue #23124: DQT, SOF0 65535x65535, SOS, one byte, EOI.
const BOMB_23124: &str = "
    ffd8 ffdb004300
    0101010101010101010101010101010101010101010101010101010101010101
    0101010101010101010101010101010101010101010101010101010101010101
    ffc00011 08 ffff ffff 03 011100 021100 031100
    ffda000c 03 0100 0211 0311 003f00
    00 ffd9";

/// Decode, returning the error and the bytes requested from the heap.
fn refused(bytes: &[u8]) -> (String, u64) {
    let (result, stats) = counting_alloc::measure(|| decode_jpeg(bytes));
    let error = match result {
        Ok(image) => panic!("decoded a {}x{} frame", image.width, image.height),
        Err(error) => error,
    };
    (
        error,
        stats.expect("counting allocator installed").bytes_allocated,
    )
}

#[test]
fn cwe_789_issue_23124_bomb_is_refused_without_the_allocation() {
    let bytes = unhex(BOMB_23124);
    // Negative control: the declared frame really is over the limit.
    assert!(65535usize * 65535 > image_codec_jpeg::DecodeLimits::default().max_pixels);
    assert_eq!(bytes.len(), 107);
    let (error, requested) = refused(&bytes);
    assert!(error.contains("pixel limit"), "{error}");
    assert!(requested < 64 * 1024, "requested {requested} bytes");
}

#[test]
fn cwe_789_every_oversized_shape_is_refused() {
    // One pixel over the cap, a full-width strip over it, a full-height one.
    for (width, height) in [(4097, 4096), (4096, 4097), (65535, 257), (257, 65535)] {
        let bytes = jpeg(&[dqt(0), sof0(width, height, 0)], &[0]);
        let (error, requested) = refused(&bytes);
        assert!(error.contains("pixel limit"), "{width}x{height}: {error}");
        assert!(requested < 64 * 1024, "{width}x{height}: {requested}");
    }
}

#[test]
fn cwe_20_zero_dimensions_are_refused() {
    for (width, height) in [(0, 8), (8, 0), (0, 0)] {
        let bytes = jpeg(&[dqt(0), sof0(width, height, 0)], &[0]);
        let (error, _) = refused(&bytes);
        assert!(
            error.contains("zero dimensions"),
            "{width}x{height}: {error}"
        );
    }
}

#[test]
fn a_scan_with_no_frame_header_is_refused() {
    let (error, _) = refused(&jpeg(&[dqt(0)], &[0]));
    assert!(error.contains("SOF0"), "{error}");
}
