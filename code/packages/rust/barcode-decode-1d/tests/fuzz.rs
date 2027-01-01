//! Fuzzing: arbitrary bytes, arbitrary shapes. The decoder must never panic,
//! and the memory it asks for must stay bounded.

mod common;

use barcode_decode_1d::{decode_image, decode_scanline, DecodeOptions, GrayImage, MAX_SCANLINES};
use coding_adventures_test_bootstrap::counting_alloc::{measure, CountingAllocator};
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Heap bytes (summed over a whole call) that a small input may cause.
const ALLOCATION_BUDGET: u64 = 32 * 1024 * 1024;

fn crash(kind: &str) -> FuzzOutcome {
    FuzzOutcome::Crash {
        kind: kind.into(),
        frames: vec![],
    }
}

/// Four header bytes choose the claimed width, height and stride; the rest are
/// the pixels. Claims may well be wrong: that must be an error, not a panic.
fn target(input: &[u8]) -> FuzzOutcome {
    let [a, b, c, d, pixels @ ..] = input else {
        return FuzzOutcome::Pass;
    };
    let width = usize::from(u16::from_le_bytes([*a, *b]) % 2000);
    let height = usize::from(*c);
    let stride = width + usize::from(*d % 8) - usize::from(*d % 8 == 7 && width >= 8) * 14;
    let options = DecodeOptions {
        min_confirmations: 1 + *d % 3,
        require_itf_check_digit: *d & 64 != 0,
        ..DecodeOptions::default()
    };
    let run = catch_unwind(AssertUnwindSafe(|| {
        measure(|| {
            let image = GrayImage {
                data: pixels,
                width,
                height,
                stride,
            };
            let _ = decode_image(image, &options);
            let _ = decode_scanline(pixels, &options);
        })
    }));
    match run {
        Err(_) => crash("panic"),
        Ok((_, Some(stats))) if stats.bytes_allocated > ALLOCATION_BUDGET => FuzzOutcome::Oom,
        Ok((_, Some(_))) => FuzzOutcome::Pass,
        Ok((_, None)) => crash("allocator not installed"),
    }
}

/// Seeds that reach deep into the decoders: real symbols, plus junk.
fn corpus() -> Vec<Vec<u8>> {
    let mut seeds: Vec<Vec<u8>> = common::ALL
        .iter()
        .map(|s| {
            let label = common::sample_label(*s);
            let print = common::Print {
                module: 2.0,
                bar_height: 4,
                ..Default::default()
            };
            let picture = common::print_modules(&label.modules, print);
            let row = picture.height / 2;
            let width = (picture.width as u16).to_le_bytes();
            let mut seed = vec![width[0], width[1], 6, 0];
            for _ in 0..6 {
                seed.extend_from_slice(
                    &picture.data[row * picture.width..(row + 1) * picture.width],
                );
            }
            seed
        })
        .collect();
    let mut rng = SplitMix64::new(11);
    seeds.push((0..3000).map(|_| rng.bounded(256) as u8).collect());
    seeds.push(vec![0; 8]);
    seeds.push(vec![255, 255, 255, 255]);
    seeds
}

#[test]
fn arbitrary_bytes_never_panic() {
    let options = FuzzOptions {
        max_iterations: 3000,
        seed: 0xF022,
        max_input_len: 8192,
        base_energy: 4,
    };
    let report = fuzz_target(&corpus(), &options, |input, _| target(input));
    assert!(
        report.is_clean(),
        "{} crashes, {} ooms",
        report.crashes.len(),
        report.ooms
    );
}

/// Damaged run structure: random bytes written over real symbols.
#[test]
fn corrupted_symbols_never_panic() {
    let mut rng = SplitMix64::new(0xD00D);
    for seed in corpus() {
        for _ in 0..400 {
            let mut input = seed.clone();
            for _ in 0..1 + rng.bounded(12) {
                let at = 4 + rng.bounded((input.len() - 3) as u64) as usize;
                let len = 1 + rng.bounded(40) as usize;
                let value = [0, 255, rng.bounded(256) as u8][rng.bounded(3) as usize];
                input.iter_mut().skip(at).take(len).for_each(|b| *b = value);
            }
            assert_eq!(target(&input), FuzzOutcome::Pass);
        }
    }
}

/// The largest accepted frames, filled with the busiest content there is.
#[test]
fn worst_case_frames_finish() {
    let mut rng = SplitMix64::new(4);
    let (width, height) = (8192, 2048);
    let noise: Vec<u8> = (0..width * height)
        .map(|_| rng.bounded(256) as u8)
        .collect();
    let stripes: Vec<u8> = (0..width * height)
        .map(|i| if (i % width) / 2 % 2 == 0 { 0 } else { 255 })
        .collect();
    for data in [noise, stripes] {
        let image = GrayImage {
            data: &data,
            width,
            height,
            stride: width,
        };
        // The caller can ask for the most scanlines there are: still bounded.
        let most = DecodeOptions {
            scanlines: MAX_SCANLINES,
            ..DecodeOptions::default()
        };
        for options in [DecodeOptions::default(), most] {
            let (_, stats) = measure(|| decode_image(image, &options));
            // Proportional to scanlines x length, not to the 16 megapixels.
            assert!(stats.unwrap().bytes_allocated < 512 * 1024 * 1024);
        }
    }
}
