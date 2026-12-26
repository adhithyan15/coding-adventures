//! The decoder against libjpeg-turbo, on files it did not write (issues
//! #23126, #23225, #23226). See `fixtures/README.md` for where they come from.
//!
//! The reference IDCT is integer and ours is floating point, so samples can
//! differ by one before colour conversion magnifies it. The tolerance is
//! [`TOL_MAX`] per channel with a mean below [`TOL_MEAN`].

mod support;

use image_codec_jpeg::{decode_jpeg_inner, JpegError};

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
    for (ours, theirs) in rgba.chunks_exact(4).zip(rgb.chunks_exact(3)) {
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
fn subsampled_images_smaller_than_a_block() {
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
fn features_outside_the_supported_set_are_refused_by_name() {
    for (file, word) in [
        ("progressive.jpg", "progressive"),
        ("arithmetic.jpg", "arithmetic"),
        ("grayscale.jpg", "1 components"),
        ("rgb.jpg", "RGB"),
        ("sample_411.jpg", "sampling factors"),
    ] {
        match decode_jpeg_inner(&fixture(file)) {
            Err(JpegError::Unsupported(what)) => assert!(what.contains(word), "{file}: {what}"),
            other => panic!("{file}: {other:?}"),
        }
    }
}

/// Where the entropy-coded data begins: just after the SOS segment.
fn scan_start(file: &[u8]) -> usize {
    let sos = file.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    sos + 2 + usize::from(u16::from_be_bytes([file[sos + 2], file[sos + 3]]))
}

/// Every proper prefix of an independently encoded file is an error, never a
/// partly filled image (issue #23228, CWE-252 / CWE-754). libjpeg-turbo pads
/// such files and warns; we refuse them.
#[test]
fn every_truncation_is_an_error() {
    for name in ["mix_420.jpg", "restart_420_4mcus.jpg"] {
        let file = fixture(name);
        for cut in 0..file.len() {
            let result = decode_jpeg_inner(&file[..cut]);
            assert!(result.is_err(), "{name} cut at {cut}");
            if cut >= scan_start(&file) {
                assert!(
                    matches!(result, Err(JpegError::Truncated(_))),
                    "{name} cut at {cut}: {result:?}"
                );
            }
        }
    }
}

/// A scan cut short but still closed by EOI is as truncated as one that is
/// not.
#[test]
fn a_shortened_scan_with_an_eoi_is_an_error() {
    let file = fixture("mix_420.jpg");
    let start = scan_start(&file);
    for cut in start..file.len() - 3 {
        let mut short = file[..cut].to_vec();
        short.extend_from_slice(&[0xFF, 0xD9]);
        assert!(decode_jpeg_inner(&short).is_err(), "cut at {cut}");
    }
}

/// Restart markers must be present, in order, where DRI says.
#[test]
fn damaged_restart_markers_are_errors() {
    let file = fixture("restart_444_every_mcu.jpg");
    let start = scan_start(&file);
    let markers: Vec<usize> = (start..file.len() - 2)
        .filter(|&i| file[i] == 0xFF && (0xD0..=0xD7).contains(&file[i + 1]))
        .collect();
    assert!(
        markers.len() > 8,
        "the numbering must wrap: {}",
        markers.len()
    );
    assert_eq!(file[markers[8] + 1], 0xD0);

    let mut misnumbered = file.clone();
    misnumbered[markers[2] + 1] = 0xD7;
    assert!(matches!(
        decode_jpeg_inner(&misnumbered),
        Err(JpegError::Malformed(_))
    ));

    let mut missing = file.clone();
    missing.drain(markers[2]..markers[2] + 2);
    assert!(decode_jpeg_inner(&missing).is_err());

    // A marker replaced by EOI: the file stops early.
    let mut early = file.clone();
    early[markers[2] + 1] = 0xD9;
    assert!(matches!(
        decode_jpeg_inner(&early),
        Err(JpegError::Truncated(_))
    ));

    // Fill bytes before a marker are legal.
    let mut filled = file.clone();
    filled.insert(markers[2], 0xFF);
    assert_eq!(decode_jpeg_inner(&filled), decode_jpeg_inner(&file));
}

/// Without its DRI segment a restart file has markers where none may be.
#[test]
fn restart_markers_without_dri_are_errors() {
    let mut file = fixture("restart_444_every_mcu.jpg");
    let dri = file.windows(2).position(|w| w == [0xFF, 0xDD]).unwrap();
    file.drain(dri..dri + 6);
    assert!(decode_jpeg_inner(&file).is_err());
}
