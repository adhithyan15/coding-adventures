//! E4: `from_rows` on arbitrary headers, and byte-decoded drawing operations
//! against a per-dot model.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use print_raster::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 20_000;
const L: RasterLimits = RasterLimits {
    max_width: 64,
    max_height: 64,
    max_bytes: 512,
};

fn byte(input: &mut &[u8]) -> u8 {
    match input.split_first() {
        Some((&b, rest)) => {
            *input = rest;
            b
        }
        None => 0,
    }
}

fn coordinate(input: &mut &[u8]) -> i64 {
    match byte(input) {
        0 => i64::MIN,
        255 => i64::MAX,
        n => i64::from(n) - 100,
    }
}

fn run(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let spec = RasterSpec::mono(
        u32::from(byte(&mut input)),
        u32::from(byte(&mut input) % 80),
        u16::from(byte(&mut input)),
    );
    if let Err(e) = Raster::from_rows(spec, input.to_vec(), L) {
        edges(matches!(e, RasterError::PaddingBitsSet) as usize);
    }
    let Ok(mut page) = Raster::new(spec, L) else {
        return;
    };
    let mut model = vec![false; (spec.width * spec.height) as usize];
    for _ in 0..16 {
        let (x, y) = (coordinate(&mut input), coordinate(&mut input));
        let w = u64::from(byte(&mut input));
        let h = u64::from(byte(&mut input));
        let on = byte(&mut input) % 2 == 1;
        page.fill_rect(x, y, w, h, Pixel::Mono(on)).unwrap();
        for py in 0..spec.height {
            for px in 0..spec.width {
                let (dx, dy) = (
                    i128::from(px) - i128::from(x),
                    i128::from(py) - i128::from(y),
                );
                if dx >= 0 && dx < i128::from(w) && dy >= 0 && dy < i128::from(h) {
                    model[(py * spec.width + px) as usize] = on;
                }
            }
        }
        edges(2 + usize::from(on));
    }
    for py in 0..spec.height {
        for px in 0..spec.width {
            assert_eq!(
                page.get(px, py),
                Some(Pixel::Mono(model[(py * spec.width + px) as usize]))
            );
        }
    }
    // The bytes satisfy the constructor's own checks.
    assert!(Raster::from_rows(spec, page.as_bytes().to_vec(), L).is_ok());
    edges(8 + spec.width as usize);
}

#[test]
fn drawing_matches_the_model() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x0D10_0002,
        max_input_len: 120,
        base_energy: 10,
    };
    let seeds = [vec![17, 9, 1, 90, 100, 20, 3, 1, 0, 255, 255, 255, 0]];
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                run(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["drawing_matches_the_model".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > 1 << 20) => FuzzOutcome::Oom,
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
}
