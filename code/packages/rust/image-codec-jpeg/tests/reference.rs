//! The decoder against libjpeg-turbo, on files it did not write (issues
//! #23126, #23225, #23226). See `fixtures/README.md` for where they come from.
//!
//! The reference IDCT is integer and ours is floating point, so samples can
//! differ by one before colour conversion magnifies it. The tolerance is
//! [`TOL_MAX`] per channel with a mean below [`TOL_MEAN`].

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
    decode_jpeg_detailed, decode_jpeg_inner, DecodeLimits, JpegError, JpegWarnings,
};

const TOL_MAX: u8 = 3;
const TOL_MEAN: f64 = 0.6;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Read a binary PPM (`P6`): a three-line text header, then RGB bytes.
fn ppm(data: &[u8]) -> (u32, u32, &[u8]) {
    let mut lines = data.splitn(4, |&b| b == b'\n');
    let mut line = || std::str::from_utf8(lines.next().unwrap()).unwrap();
    assert_eq!(line(), "P6");
    let mut size = line().split(' ').map(|n| n.parse().unwrap());
    let (w, h) = (size.next().unwrap(), size.next().unwrap());
    assert_eq!(line(), "255");
    (w, h, lines.next().unwrap())
}

/// Decode `name.jpg` and compare with `name.ppm`, channel by channel.
fn assert_matches_reference(name: &str) {
    let (width, height, rgba) = decode_jpeg_inner(&fixture(&format!("{name}.jpg")))
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let expected = fixture(&format!("{name}.ppm"));
    let (ref_width, ref_height, rgb) = ppm(&expected);
    assert_eq!((width, height), (ref_width, ref_height), "{name}");
    assert_eq!(rgba.len() / 4, rgb.len() / 3, "{name}");

    let (mut worst, mut total) = (0, 0u64);
    for (ours, theirs) in rgba.as_chunks::<4>().0.iter().zip(rgb.as_chunks::<3>().0) {
        assert_eq!(ours[3], 255);
        for (a, b) in ours.iter().zip(theirs) {
            let difference = a.abs_diff(*b);
            worst = worst.max(difference);
            total += u64::from(difference);
        }
    }
    let mean = total as f64 / rgb.len() as f64;
    println!("{name}: max {worst} mean {mean:.3}");
    assert!(
        worst <= TOL_MAX && mean < TOL_MEAN,
        "{name}: max {worst} mean {mean:.3}"
    );
}

#[test]
fn all_four_sampling_layouts() {
    for name in [
        "mix_444",
        "mix_422",
        "mix_440",
        "mix_420",
        "pillow420",
        "q100_420",
    ] {
        assert_matches_reference(name);
    }
}

/// Planes one or two samples wide are upsampled differently by libjpeg.
#[test]
fn cwe_131_subsampled_frames_smaller_than_a_block() {
    for size in ["w1", "w3", "w4", "w5", "w16"] {
        for layout in ["422", "440", "420"] {
            assert_matches_reference(&format!("{size}_{layout}"));
        }
    }
}

#[test]
fn restart_intervals() {
    for name in [
        "restart_444_every_mcu",
        "restart_420_4mcus",
        "restart_422_row",
    ] {
        assert_matches_reference(name);
    }
}

#[test]
fn a_shared_quantization_table_and_optimized_huffman_tables() {
    assert_matches_reference("oneq");
    assert_matches_reference("optimized_420");
}

#[test]
fn grey_rgb_and_the_other_sampling_ratios() {
    for name in [
        "grayscale",
        "gray_restart",
        "rgb",
        "rgb_420",
        "sample_411",
        "sample_4x2",
        "sample_1x4",
        "sample_3x1",
        "sample_3x2",
        "luma_subsampled",
        "sof1_16bit",
    ] {
        assert_matches_reference(name);
        assert_eq!(warnings(name), JpegWarnings::default(), "{name}");
    }
}

#[test]
fn features_outside_the_supported_set_are_refused_by_name() {
    for (file, word) in [
        ("progressive.jpg", "progressive"),
        ("arithmetic.jpg", "arithmetic"),
    ] {
        match decode_jpeg_inner(&fixture(file)) {
            Err(JpegError::Unsupported(what)) => assert!(what.contains(word), "{file}: {what}"),
            other => panic!("{file}: {other:?}"),
        }
    }
}

fn warnings(name: &str) -> JpegWarnings {
    let file = fixture(&format!("{name}.jpg"));
    let decoded = decode_jpeg_detailed(&file, &DecodeLimits::default());
    decoded.unwrap_or_else(|e| panic!("{name}: {e}")).warnings
}

const TRUNCATED: JpegWarnings = JpegWarnings {
    truncated: true,
    corrupt: false,
};
const CORRUPT: JpegWarnings = JpegWarnings {
    truncated: false,
    corrupt: true,
};
const BOTH: JpegWarnings = JpegWarnings {
    truncated: true,
    corrupt: true,
};

/// Files cut off part way decode to what djpeg shows, padding and all
/// (issue #23228: the damage is now reported, not silent).
#[test]
fn truncated_files_decode_as_libjpeg_does() {
    for name in [
        "cut_no_scan",
        "cut_first_byte",
        "cut_quarter",
        "cut_half",
        "cut_late",
        "cut_no_eoi",
        "cut_mid_eoi",
        "cut_gray",
        "early_eoi",
        "rst_cut",
    ] {
        assert_matches_reference(name);
        assert_eq!(warnings(name), TRUNCATED, "{name}");
    }
}

/// The files djpeg decodes with a "Corrupt JPEG data" warning.
#[test]
fn cwe_436_damaged_files_decode_as_the_reference_does() {
    for (name, expected) in [
        ("junk_before_eoi", CORRUPT),
        ("junk_in_header", CORRUPT),
        ("bad_huffman", CORRUPT),
        ("odd_sos_parameters", CORRUPT),
        ("rst_ahead", BOTH),
        ("rst_behind", BOTH),
        ("rst_far", CORRUPT),
        // The fourth marker two or three ahead or behind: with the four
        // above, both sides of every threshold of the restart resync.
        ("rst_ahead_two", BOTH),
        ("rst_ahead_three", CORRUPT),
        ("rst_behind_two", BOTH),
        ("rst_behind_three", CORRUPT),
        ("rst_missing", BOTH),
        ("rst_doubled", BOTH),
        ("rst_without_dri", BOTH),
    ] {
        assert_matches_reference(name);
        assert_eq!(warnings(name), expected, "{name}");
    }
}

/// Where the entropy-coded data begins: just after the SOS segment.
fn scan_start(file: &[u8]) -> usize {
    let sos = file.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    sos + 2 + usize::from(u16::from_be_bytes([file[sos + 2], file[sos + 3]]))
}

/// Every proper prefix of a file: cut in the header it is refused as
/// truncated; cut in the scan it is a full-size picture marked truncated.
#[test]
fn cwe_252_every_truncation_is_refused_or_reported() {
    for name in ["mix_420.jpg", "restart_420_4mcus.jpg", "grayscale.jpg"] {
        let file = fixture(name);
        // Negative control: the whole file is reported as whole.
        let whole = decode_jpeg_detailed(&file, &DecodeLimits::default()).unwrap();
        assert!(!whole.warnings.truncated, "{name}");
        for cut in 2..file.len() {
            let result = decode_jpeg_detailed(&file[..cut], &DecodeLimits::default());
            if cut < scan_start(&file) {
                assert!(
                    matches!(result, Err(JpegError::Truncated(_))),
                    "{name} cut at {cut}"
                );
            } else {
                let decoded = result.unwrap_or_else(|e| panic!("{name} cut at {cut}: {e}"));
                assert!(decoded.warnings.truncated, "{name} cut at {cut}");
                assert_eq!((decoded.image.width, decoded.image.height), (33, 29));
            }
        }
    }
}

/// Fill bytes before a restart marker are legal, not damage.
#[test]
fn fill_bytes_before_a_restart_marker() {
    let file = fixture("restart_444_every_mcu.jpg");
    let marker = (scan_start(&file)..)
        .find(|&i| file[i..i + 2] == [0xFF, 0xD0])
        .unwrap();
    let mut filled = file.clone();
    filled.insert(marker, 0xFF);
    let decoded = decode_jpeg_detailed(&filled, &DecodeLimits::default()).unwrap();
    assert_eq!(decoded.warnings, JpegWarnings::default());
    assert_eq!(decoded.image.data, decode_jpeg_inner(&file).unwrap().2);
}
