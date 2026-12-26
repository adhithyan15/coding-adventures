//! Coverage-guided mutation of valid and hostile JPEG files (VER06 engine).
//!
//! For any bytes at all, the decoder must
//!
//! 1. return rather than panic,
//! 2. return an image no larger than the limit, with `width * height * 4`
//!    bytes of pixels, and
//! 3. request no more heap than a frame within the limit needs.
//!
//! The campaign is seeded and counts iterations, never time, so a run is
//! reproducible. The default is short enough for every build. For a longer
//! one:
//!
//! ```text
//! JPEG_FUZZ_ITERS=2000000 JPEG_FUZZ_SEED=7 \
//!     cargo test --release -p image-codec-jpeg --test fuzz_decode -- --nocapture
//! ```
//!
//! The engine's coverage map is fed from what the decoder reports (which
//! error, or which dimensions and pixels), since stable Rust has no built-in
//! edge instrumentation to plug in.

mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::fuzz::{self, CoverageBitmap, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::prng::{fnv1a64, SplitMix64};
use coding_adventures_test_bootstrap::{counting_alloc, install_counting_allocator};
use image_codec_jpeg::{decode_jpeg_with_limits, encode_jpeg, DecodeLimits, JpegCodec};
use pixel_container::{ImageCodec, PixelContainer};
use support::{dht_one, dqt, jpeg, sof0};

install_counting_allocator!();

/// Small frames keep each iteration cheap without changing any code path.
const LIMITS: DecodeLimits = DecodeLimits {
    max_pixels: 4096,
    max_input_bytes: 8192,
};

/// Everything a 4096-pixel frame can cost, with room to spare. The worst
/// shape, 1x4096, pads to eight times its pixel count in three `f32` planes.
const HEAP_BUDGET: u64 = 8 * 1024 * 1024;

fn check(input: &[u8], coverage: &mut CoverageBitmap) -> FuzzOutcome {
    let crash = |kind: String| FuzzOutcome::Crash {
        kind,
        frames: vec!["decode_jpeg_with_limits".to_string()],
    };
    let (result, stats) = counting_alloc::measure(|| {
        catch_unwind(AssertUnwindSafe(|| decode_jpeg_with_limits(input, &LIMITS)))
    });
    let requested = stats.expect("counting allocator installed").bytes_allocated;
    if requested > HEAP_BUDGET {
        return crash(format!("requested {requested} bytes"));
    }
    let edge = |bytes: &[u8]| fnv1a64(bytes) as usize;
    match result {
        Err(_) => return crash("panic".to_string()),
        Ok(Err(error)) => {
            // Digits vary with the input; the sentence identifies the path.
            let shape: String = error
                .to_string()
                .chars()
                .filter(|c| !c.is_ascii_digit())
                .collect();
            coverage.record_edge(edge(shape.as_bytes()));
        }
        Ok(Ok(image)) => {
            let pixels = image.width as usize * image.height as usize;
            if pixels == 0 || pixels > LIMITS.max_pixels || image.data.len() != pixels * 4 {
                return crash(format!("bad image {}x{}", image.width, image.height));
            }
            coverage.record_edge(edge(&[image.width as u8, image.height as u8]));
            coverage.record_edge(edge(&image.data[..4]));
        }
    }
    FuzzOutcome::Pass
}

/// Valid files of several shapes plus the structures the hostile tests use.
fn seeds() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for (width, height, quality) in [(1, 1, 75), (8, 8, 100), (17, 9, 20)] {
        let mut image = PixelContainer::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let v = (x * 37 + y * 91) as u8;
                image.set_pixel(x, y, v, 255 - v, v ^ 0x5A, 255);
            }
        }
        out.push(JpegCodec::new(quality).encode(&image));
    }
    out.push(encode_jpeg(&PixelContainer::new(64, 64)));
    out.push(jpeg(&[dqt(0), sof0(16, 8, 0)], &[0; 8]));
    out.push(jpeg(
        &[
            dqt(0),
            sof0(8, 8, 0),
            dht_one(0, 0, 11),
            dht_one(1, 0, 0x0A),
        ],
        &[0; 8],
    ));
    // Independently encoded files of every supported layout, so mutation
    // reaches subsampling and restart handling.
    for name in [
        "w16_420",
        "w16_422",
        "w16_440",
        "w5_420",
        "w1_420",
        "oneq",
        "optimized_420",
        "restart_420_4mcus",
        "restart_444_every_mcu",
        "grayscale",
        "rgb_420",
        "sample_4x2",
        "sof1_16bit",
        "rst_missing",
    ] {
        let path = format!("{}/tests/fixtures/{name}.jpg", env!("CARGO_MANIFEST_DIR"));
        out.push(std::fs::read(path).expect("fixture"));
    }
    out
}

fn setting(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(text) => text.parse().unwrap_or_else(|_| panic!("{name}={text}")),
        Err(_) => default,
    }
}

#[test]
fn mutated_files_never_panic_or_overshoot_the_limits() {
    let options = FuzzOptions {
        max_iterations: setting("JPEG_FUZZ_ITERS", 20_000) as usize,
        seed: setting("JPEG_FUZZ_SEED", 23124),
        max_input_len: 8192,
        base_energy: 16,
    };
    let report = fuzz::fuzz_target(&seeds(), &options, check);
    println!(
        "iterations={} corpus={} edges={}",
        report.iterations, report.admitted_seeds, report.total_edges
    );
    assert!(report.is_clean(), "{:#?}", report.crashes);
}

/// Mutation alone rarely rewrites one header field and leaves the rest
/// intact, so this aims random values straight at each field.
#[test]
fn random_header_fields_never_panic_or_overshoot_the_limits() {
    let seed = setting("JPEG_FUZZ_SEED", 23125);
    let mut rng = SplitMix64::new(seed);
    let mut decoded = 0u64;
    for round in 0..setting("JPEG_FUZZ_ITERS", 20_000) {
        let mut byte = |usual: u64| {
            // Half the draws stay legal so that later fields are reached.
            let bound = if rng.bounded(2) == 0 { usual } else { 256 };
            rng.bounded(bound) as u8
        };
        let size = |b: u8| if b == 0 { 65535 } else { u16::from(b) };
        let (width, height) = (size(byte(32)), size(byte(32)));
        let qt_id = byte(4);
        let luma = [0x11, 0x21, 0x12, 0x22, 0x41][usize::from(byte(4) % 5)];
        let dc = byte(12);
        let ac = if byte(2) == 0 { 0 } else { byte(11) };
        let mut counts = [0u8; 16];
        counts[0] = byte(3);
        counts[1] = byte(3);
        let total = usize::from(counts[0]) + usize::from(counts[1]);
        let table = support::dht(byte(2), byte(2), counts, &vec![byte(12); total]);
        let interval = byte(3);
        // Most rounds leave the extra table and the restart interval out.
        let extras = byte(2) != 0 && byte(2) != 0;
        let length = usize::from(byte(64)) * (1 + usize::from(byte(4)));
        let noise: Vec<u8> = (0..length).map(|_| byte(2)).collect();
        // A scan of zero bits is exactly right when both tables decode the
        // code `0`, it is just long enough, and the AC symbol is EOB. Half
        // the rounds aim near that, so that some get all the way through.
        let (h, v) = (usize::from(luma >> 4), usize::from(luma & 0x0F));
        let mcus = usize::from(width).div_ceil(8 * h) * usize::from(height).div_ceil(8 * v);
        let exact = mcus.min(4096) * (h * v + 2) * (usize::from(dc) + 2);
        let scan = if rng.bounded(2) == 0 {
            vec![0; exact.div_ceil(8).min(4096)]
        } else {
            noise
        };
        let mut segments = vec![
            dqt((rng.bounded(8) == 0) as u8),
            support::sof0_sampled(width, height, qt_id, luma),
            dht_one(0, 0, dc),
            dht_one(1, 0, ac),
        ];
        if extras {
            segments.push(table);
            segments.push(support::seg(0xDD, &[0, interval]));
        }
        let file = jpeg(&segments, &scan);
        let outcome = check(&file, &mut CoverageBitmap::new());
        assert_eq!(outcome, FuzzOutcome::Pass, "seed {seed} round {round}");
        decoded += u64::from(decode_jpeg_with_limits(&file, &LIMITS).is_ok());
    }
    // The field values are not all rejected up front: some reach the scan.
    println!("decoded={decoded}");
    assert!(decoded > 0, "seed {seed}");
}
