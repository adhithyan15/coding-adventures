//! E4. Two targets, both with bounded input and bounded pages:
//!
//! * `fuzz_from_rows`: any header, any limits, any bytes into the two
//!   constructors, checked against an independent statement of when they may
//!   succeed.
//! * `fuzz_ops`: a byte-decoded list of operations (every public one that
//!   takes a caller's size, coordinate or buffer) against a per-dot model.
//!
//! (`fuzz_convert` belongs to conversions, which are not built.)

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use fault_plan::FaultPlan;
use print_raster::testing::{RowEffect, RowOp, ScriptedRows};
use print_raster::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 20_000;
/// Pages in `fuzz_ops` are small, so the per-dot model is cheap.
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

/// Small numbers around the page, and every end of the type.
fn coordinate(input: &mut &[u8]) -> i64 {
    match byte(input) {
        0 => i64::MIN,
        1 => i64::MIN + 1,
        254 => i64::MAX - 1,
        255 => i64::MAX,
        n => i64::from(n) - 100,
    }
}

fn length(input: &mut &[u8]) -> u64 {
    match byte(input) {
        254 => i64::MAX as u64 + 1,
        255 => u64::MAX,
        n => u64::from(n),
    }
}

/// A `u32` that is usually small and sometimes enormous.
fn dimension(input: &mut &[u8]) -> u32 {
    match byte(input) {
        250 => 4096,
        251 => 65_536,
        252 => 1 << 29,
        253 => u32::MAX - 7,
        254 => u32::MAX - 1,
        255 => u32::MAX,
        n => u32::from(n),
    }
}

fn layout(input: &mut &[u8]) -> PixelLayout {
    match byte(input) % 6 {
        0 | 1 => PixelLayout::Mono1,
        2 => PixelLayout::Gray8,
        3 => PixelLayout::Rgb8,
        4 => PixelLayout::Cmyk8,
        _ => PixelLayout::Planes1 { count: byte(input) },
    }
}

/// Runs one target; a panic is a crash and a large allocation is an OOM.
fn drive(name: &str, seed: u64, seeds: &[Vec<u8>], run: fn(&[u8], &mut dyn FnMut(usize))) {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed,
        max_input_len: 160,
        base_energy: 10,
    };
    let report = fuzz_target(seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                run(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![name.into()],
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

// ── fuzz_from_rows ──────────────────────────────────────────────────────────

fn headers(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let input = &mut input;
    let mut spec = RasterSpec::mono(dimension(input), dimension(input), u16::from(byte(input)));
    spec.resolution.y_dpi = u16::from(byte(input));
    spec.layout = layout(input);
    let limits = RasterLimits {
        max_width: dimension(input),
        max_height: dimension(input),
        max_bytes: usize::from(byte(input)) * 16,
    };

    // The row size in wider arithmetic than the crate uses.
    let w = u128::from(spec.width);
    let row = match spec.layout {
        PixelLayout::Mono1 => Some(w.div_ceil(8)),
        PixelLayout::Gray8 => Some(w),
        PixelLayout::Rgb8 => Some(3 * w),
        PixelLayout::Cmyk8 => Some(4 * w),
        PixelLayout::Planes1 { count } if (1..=8).contains(&count) => {
            Some(u128::from(count) * w.div_ceil(8))
        }
        PixelLayout::Planes1 { .. } => None,
    };
    assert_eq!(
        spec.row_bytes().ok().map(|n| n as u128),
        row.filter(|&n| n <= usize::MAX as u128)
    );

    let total = row.map(|row| row * u128::from(spec.height));
    let may_exist = spec.resolution.x_dpi != 0
        && spec.resolution.y_dpi != 0
        && spec.layout == PixelLayout::Mono1
        && spec.width <= limits.max_width
        && spec.height <= limits.max_height
        && total.is_some_and(|t| t <= limits.max_bytes as u128);

    let data = input.to_vec();
    let padding_clear = may_exist && {
        let stride = spec.width.div_ceil(8) as usize;
        let used = spec.width % 8;
        used == 0
            || stride == 0
            || data
                .chunks(stride)
                .all(|r| r.last().is_some_and(|&b| b & (0xFF >> used) == 0))
    };

    match Raster::new(spec, limits) {
        Ok(page) => {
            assert!(may_exist);
            assert_eq!(Some(page.as_bytes().len() as u128), total);
            edges(1);
        }
        Err(_) => {
            assert!(!may_exist);
            edges(2);
        }
    }
    let length_right = total == Some(data.len() as u128);
    match Raster::from_rows(spec, data.clone(), limits) {
        Ok(page) => {
            assert!(may_exist && length_right && padding_clear);
            assert_eq!(page.as_bytes(), data);
            edges(3);
        }
        Err(RasterError::PaddingBitsSet) => {
            assert!(may_exist && length_right && !padding_clear);
            edges(4);
        }
        Err(RasterError::DataLength { .. }) => {
            assert!(may_exist && !length_right);
            edges(5);
        }
        Err(_) => {
            assert!(!may_exist);
            edges(6);
        }
    }
}

#[test]
fn fuzz_from_rows() {
    let seeds = [
        // 9 x 2, Mono1, within limits, exactly four bytes of data.
        vec![9, 2, 90, 90, 0, 64, 64, 32, 0xFF, 0x80, 0, 0],
        // The same with a padding bit set.
        vec![9, 2, 90, 90, 0, 64, 64, 32, 0, 1, 0, 0],
        // Enormous dimensions under enormous limits.
        vec![255, 255, 90, 90, 0, 255, 255, 255],
        // Too many planes.
        vec![8, 1, 90, 90, 5, 9, 64, 64, 32],
    ];
    drive("fuzz_from_rows", 0x0D10_0002, &seeds, headers);
}

// ── fuzz_ops ────────────────────────────────────────────────────────────────

/// The reference page: one boolean per dot.
#[derive(Clone)]
struct Model {
    w: u32,
    h: u32,
    dots: Vec<bool>,
}

impl Model {
    fn at(&self, x: i128, y: i128) -> Option<bool> {
        (x >= 0 && y >= 0 && x < i128::from(self.w) && y < i128::from(self.h))
            .then(|| self.dots[y as usize * self.w as usize + x as usize])
    }

    /// Replaces every dot with what `f` says for its position and old value.
    fn repaint(&mut self, f: impl Fn(i128, i128, bool) -> bool) {
        for y in 0..self.h {
            for x in 0..self.w {
                let i = y as usize * self.w as usize + x as usize;
                self.dots[i] = f(x.into(), y.into(), self.dots[i]);
            }
        }
    }

    /// The page and the model agree on every dot, and the bytes still satisfy
    /// the constructor's own checks (length and clear padding).
    fn check(&self, page: &Raster) {
        for y in 0..self.h {
            for x in 0..self.w {
                assert_eq!(page.get(x, y), self.at(x.into(), y.into()).map(Pixel::Mono));
            }
        }
        assert!(Raster::from_rows(page.spec(), page.as_bytes().to_vec(), L).is_ok());
    }
}

/// A page filled from the input, and its model.
fn page_from(input: &mut &[u8]) -> (Raster, Model) {
    let (w, h) = (u32::from(byte(input) % 40), u32::from(byte(input) % 12));
    let mut page = Raster::new(RasterSpec::mono(w, h, 300), L).unwrap();
    let mut model = Model {
        w,
        h,
        dots: vec![false; (w * h) as usize],
    };
    let pattern = [byte(input), byte(input), byte(input)];
    for y in 0..h {
        for x in 0..w {
            let n = (y * w + x) as usize;
            let on = pattern[(n / 8) % 3] & (1 << (n % 8)) != 0;
            page.set(x.into(), y.into(), Pixel::Mono(on)).unwrap();
            model.dots[n] = on;
        }
    }
    (page, model)
}

fn operations(mut input: &[u8], edges: &mut dyn FnMut(usize)) {
    let input = &mut input;
    let (mut page, mut model) = page_from(input);
    let (source, source_model) = page_from(input);
    model.check(&page);

    for _ in 0..12 {
        let op = byte(input) % 8;
        edges(usize::from(op));
        match op {
            0 => {
                let (x, y) = (coordinate(input), coordinate(input));
                let on = byte(input) % 2 == 1;
                page.set(x, y, Pixel::Mono(on)).unwrap();
                let (x, y) = (i128::from(x), i128::from(y));
                model.repaint(|px, py, old| if px == x && py == y { on } else { old });
            }
            1 => {
                let (x, y) = (coordinate(input), coordinate(input));
                let (w, h) = (length(input), length(input));
                let on = byte(input) % 2 == 1;
                page.fill_rect(x, y, w, h, Pixel::Mono(on)).unwrap();
                model.repaint(|px, py, old| {
                    let (dx, dy) = (px - i128::from(x), py - i128::from(y));
                    let inside = dx >= 0 && dx < i128::from(w) && dy >= 0 && dy < i128::from(h);
                    if inside {
                        on
                    } else {
                        old
                    }
                });
            }
            2 => {
                let (x, y) = (coordinate(input), coordinate(input));
                let mark = byte(input) % 2 == 1;
                let how = if mark { BlitOp::Mark } else { BlitOp::Replace };
                page.blit(&source, x, y, how).unwrap();
                model.repaint(|px, py, old| {
                    match source_model.at(px - i128::from(x), py - i128::from(y)) {
                        Some(on) => on || (mark && old),
                        None => old,
                    }
                });
            }
            3 => {
                let (x, y) = (dimension(input), dimension(input));
                assert_eq!(
                    page.get(x, y),
                    model.at(x.into(), y.into()).map(Pixel::Mono)
                );
                let row = page.row(y);
                assert_eq!(row.is_some(), y < model.h);
                assert!(row.is_none_or(|r| r.len() == model.w.div_ceil(8) as usize));
            }
            4 => {
                // A caller's row buffer of any length.
                let mut buffer = vec![0; usize::from(byte(input) % 8)];
                let right = buffer.len() == model.w.div_ceil(8) as usize;
                let mut rows = page.rows();
                for n in 0..=model.h {
                    let got = rows.next_row(&mut buffer);
                    if right {
                        assert_eq!(got, Ok(n < model.h));
                    } else {
                        assert!(matches!(got, Err(RasterError::RowBuffer { .. })));
                    }
                }
            }
            5 => assert_eq!(collect(&mut page.rows(), L).as_ref(), Ok(&page)),
            6 => {
                // A source that claims one shape, holds another and fails on
                // the way. It must give an error or a page of the claimed shape.
                let claimed =
                    RasterSpec::mono(dimension(input), dimension(input), u16::from(byte(input)));
                let stride = usize::from(byte(input) % 10);
                let rows = vec![vec![byte(input); stride]; usize::from(byte(input) % 10)];
                let mut plan = FaultPlan::new();
                let effect = match byte(input) % 4 {
                    0 => Some(RowEffect::Fail),
                    1 => Some(RowEffect::EndEarly),
                    2 => Some(RowEffect::Dirty),
                    _ => None,
                };
                if let Some(effect) = effect {
                    plan.queue_after(RowOp::Row, u32::from(byte(input) % 8), effect);
                }
                let mut lying = ScriptedRows::new(claimed, rows, plan);
                if let Ok(got) = collect(&mut lying, L) {
                    assert_eq!(got.spec(), claimed);
                    assert!(Raster::from_rows(claimed, got.as_bytes().to_vec(), L).is_ok());
                }
            }
            _ => {
                // The wrong kind of pixel changes nothing; `span_mask` takes
                // any two bytes.
                let pixel = match byte(input) % 4 {
                    0 => Pixel::Gray(byte(input)),
                    1 => Pixel::Rgb([byte(input); 3]),
                    2 => Pixel::Cmyk([byte(input); 4]),
                    _ => Pixel::Planes(byte(input)),
                };
                let (x, y) = (coordinate(input), coordinate(input));
                assert!(page.set(x, y, pixel).is_err());
                let (w, h) = (length(input), length(input));
                assert!(page.fill_rect(x, y, w, h, pixel).is_err());
                let (start, end) = (byte(input), byte(input));
                let bits = (start.min(8)..end.min(8)).count() as u32;
                assert_eq!(span_mask(start, end).count_ones(), bits);
            }
        }
        model.check(&page);
    }
}

#[test]
fn fuzz_ops() {
    // One seed per operation, on an 11 x 5 page with a 9 x 3 source.
    let seeds: Vec<Vec<u8>> = (0..8u8)
        .map(|op| {
            let mut seed = vec![11, 5, 0xA5, 0x3C, 0x0F, 9, 3, 0x5A, 0xC3, 0xF0];
            for _ in 0..4 {
                seed.extend([op, 101, 101, 20, 3, 1, 9, 2, 8, 1, 3, 2]);
            }
            seed
        })
        .collect();
    drive("fuzz_ops", 0x0D10_0003, &seeds, operations);
}
