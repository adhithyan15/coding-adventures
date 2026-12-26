//! Huge numbers, wrong buffers, lying sources; and the fault matrix.

use fault_plan::FaultPlan;
use print_raster::testing::{RowEffect, RowOp, ScriptedRows};
use print_raster::*;

const L: RasterLimits = RasterLimits::DEFAULT;
const ON: Pixel = Pixel::Mono(true);

#[test]
fn extreme_rectangles_clip() {
    let mut p = Raster::new(RasterSpec::mono(9, 2, 300), L).unwrap();
    p.fill_rect(i64::MIN, i64::MIN, u64::MAX, u64::MAX, ON)
        .unwrap();
    assert_eq!(p.as_bytes(), [0xFF, 0x80, 0xFF, 0x80]);
    p.fill_rect(i64::MAX, 0, u64::MAX, 1, Pixel::Mono(false))
        .unwrap();
    p.set(i64::MIN, i64::MAX, ON).unwrap();
    let small = p.clone();
    p.blit(&small, i64::MIN, i64::MAX, BlitOp::Mark).unwrap();
    assert_eq!(p, small);
}

#[test]
fn bad_specs_and_data() {
    let spec = |w, h| RasterSpec::mono(w, h, 300);
    assert!(matches!(
        Raster::new(spec(u32::MAX, u32::MAX), L),
        Err(RasterError::TooWide { .. })
    ));
    assert!(matches!(
        Raster::new(spec(8, u32::MAX), L),
        Err(RasterError::TooTall { .. })
    ));
    assert!(matches!(
        Raster::new(spec(16_384, 32_768), L),
        Err(RasterError::TooLarge { .. })
    ));
    assert_eq!(
        Raster::new(RasterSpec::mono(1, 1, 0), L),
        Err(RasterError::ZeroResolution)
    );
    for count in [0, 9, 255] {
        let mut s = spec(1, 1);
        s.layout = PixelLayout::Planes1 { count };
        assert_eq!(Raster::new(s, L), Err(RasterError::BadPlaneCount));
    }
    for layout in [
        PixelLayout::Gray8,
        PixelLayout::Rgb8,
        PixelLayout::Cmyk8,
        PixelLayout::Planes1 { count: 2 },
    ] {
        let mut s = spec(4, 4);
        s.layout = layout;
        assert!(s.row_bytes().unwrap() > 0);
        assert_eq!(
            Raster::new(s, L),
            Err(RasterError::UnsupportedLayout(layout))
        );
    }
    assert!(matches!(
        Raster::from_rows(spec(9, 1), vec![0; 3], L),
        Err(RasterError::DataLength { .. })
    ));
    assert_eq!(
        Raster::from_rows(spec(9, 1), vec![0, 1], L),
        Err(RasterError::PaddingBitsSet)
    );
    // Zero-sized pages are valid and empty.
    assert!(Raster::new(spec(0, 5), L).unwrap().as_bytes().is_empty());
    assert!(Raster::from_rows(spec(5, 0), vec![], L).is_ok());
}

#[test]
fn wrong_pixel_kinds_are_refused() {
    let mut p = Raster::new(RasterSpec::mono(8, 1, 300), L).unwrap();
    for pixel in [
        Pixel::Gray(0),
        Pixel::Rgb([0; 3]),
        Pixel::Cmyk([0; 4]),
        Pixel::Planes(1),
    ] {
        assert!(matches!(
            p.set(0, 0, pixel),
            Err(RasterError::WrongLayout { .. })
        ));
        assert!(p.fill_rect(0, 0, 1, 1, pixel).is_err());
    }
}

/// Every fault of the row producer: typed error, then a fresh source succeeds.
#[test]
fn row_fault_matrix() {
    let spec = RasterSpec::mono(9, 3, 300);
    let rows = vec![vec![0xAA, 0x80]; 3];
    for (effect, want) in [
        (RowEffect::Fail, RasterError::Producer("scripted failure")),
        (RowEffect::EndEarly, RasterError::EndedEarly { rows: 1 }),
        (RowEffect::Dirty, RasterError::PaddingBitsSet),
    ] {
        let mut plan = FaultPlan::new();
        plan.queue_after(RowOp::Row, 1, effect);
        let mut source = ScriptedRows::new(spec, rows.clone(), plan);
        assert_eq!(collect(&mut source, L), Err(want));
        // Recovery: ask for a new source; a source is single pass.
        let mut fresh = ScriptedRows::new(spec, rows.clone(), FaultPlan::new());
        assert_eq!(collect(&mut fresh, L).unwrap().as_bytes(), rows.concat());
    }
}

#[test]
fn lying_specs_and_wrong_buffers() {
    // Claims more rows than it has.
    let mut short = ScriptedRows::new(RasterSpec::mono(8, 9, 300), vec![vec![0]], FaultPlan::new());
    assert_eq!(
        collect(&mut short, L),
        Err(RasterError::EndedEarly { rows: 1 })
    );
    // Claims a different width from its rows.
    let mut wide = ScriptedRows::new(
        RasterSpec::mono(80, 1, 300),
        vec![vec![0]],
        FaultPlan::new(),
    );
    assert!(matches!(
        collect(&mut wide, L),
        Err(RasterError::RowBuffer { .. })
    ));
    let p = Raster::new(RasterSpec::mono(8, 1, 300), L).unwrap();
    assert!(p.rows().next_row(&mut [0; 2]).is_err());
    assert_eq!(p.row(1), None);
    assert_eq!(p.get(8, 0), None);
    assert!(!RasterError::ZeroResolution.to_string().is_empty());
}

#[test]
fn span_masks_exhaustively() {
    for start in 0..=255u8 {
        for end in 0..=9u8 {
            let want = (0..8u8)
                .filter(|&b| b >= start && b < end)
                .fold(0u8, |m, b| m | (0x80 >> b));
            assert_eq!(span_mask(start, end), want);
        }
    }
}

/// A caller who raises the height limit can make a page 0 dots wide and four
/// billion rows tall: it holds no bytes, so nothing may loop over its rows.
/// (Before the early return in `blit` this test ran for minutes.)
#[test]
fn blit_of_a_zero_area_does_no_work() {
    let tall = RasterLimits {
        max_height: u32::MAX,
        ..L
    };
    let src = Raster::new(RasterSpec::mono(0, u32::MAX, 300), tall).unwrap();
    for width in [0, 8] {
        let height = if width == 0 { u32::MAX } else { 1 };
        let mut dst = Raster::new(RasterSpec::mono(width, height, 300), tall).unwrap();
        let before = dst.clone();
        dst.blit(&src, 0, 0, BlitOp::Replace).unwrap();
        assert_eq!(dst, before);
    }
}

/// The allocator refusing is a typed error, not an abort, and the next,
/// reasonable, request succeeds.
#[test]
fn a_refused_allocation_is_typed_and_recoverable() {
    let anything = RasterLimits {
        max_width: u32::MAX,
        max_height: u32::MAX,
        max_bytes: usize::MAX,
    };
    // 2^29 bytes a row times 2^32 rows: more than any address space we run on.
    let huge = RasterSpec::mono(u32::MAX, u32::MAX, 300);
    assert_eq!(
        Raster::new(huge, anything),
        Err(RasterError::AllocationFailed)
    );
    assert!(Raster::new(RasterSpec::mono(8, 1, 300), anything).is_ok());
}

/// Says `Ok(true)` for ever, and counts how often it is asked. It gives up
/// loudly after a few calls, so a reader that loops over rows fails at once
/// instead of running for billions of them.
struct Endless {
    spec: RasterSpec,
    calls: u32,
}

impl RowSource for Endless {
    fn spec(&self) -> RasterSpec {
        self.spec
    }
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        self.calls += 1;
        assert!(self.calls <= 16, "pulled more rows than any test declares");
        out.fill(0xF0);
        Ok(true)
    }
}

/// A source with more rows than it declared is refused, never cut short, after
/// exactly one call past the declared height.
#[test]
fn a_source_that_never_ends_is_refused_after_one_extra_row() {
    for height in [0, 3] {
        let mut source = Endless {
            spec: RasterSpec::mono(8, height, 300),
            calls: 0,
        };
        assert_eq!(
            collect(&mut source, L),
            Err(RasterError::TooManyRows { rows: height })
        );
        assert_eq!(source.calls, height + 1);
    }
    // The same from the fake, and a source of the right length then succeeds.
    let spec = RasterSpec::mono(8, 2, 300);
    let mut long = ScriptedRows::new(spec, vec![vec![1]; 3], FaultPlan::new());
    assert_eq!(
        collect(&mut long, L),
        Err(RasterError::TooManyRows { rows: 2 })
    );
    let mut right = ScriptedRows::new(spec, vec![vec![1]; 2], FaultPlan::new());
    assert_eq!(collect(&mut right, L).unwrap().as_bytes(), [1, 1]);
}

/// A failure on the extra call is not swallowed.
#[test]
fn an_error_after_the_last_row_is_reported() {
    let mut plan = FaultPlan::new();
    plan.queue_after(RowOp::Row, 2, RowEffect::Fail);
    let spec = RasterSpec::mono(8, 2, 300);
    let mut source = ScriptedRows::new(spec, vec![vec![0]; 2], plan);
    assert_eq!(
        collect(&mut source, L),
        Err(RasterError::Producer("scripted failure"))
    );
}

/// A page 0 dots wide holds no bytes, so its source is never asked for a row,
/// however many it declares.
#[test]
fn a_zero_width_source_is_not_pulled() {
    let tall = RasterLimits {
        max_height: u32::MAX,
        ..L
    };
    let mut source = Endless {
        spec: RasterSpec::mono(0, u32::MAX, 300),
        calls: 0,
    };
    let page = collect(&mut source, tall).unwrap();
    assert_eq!(page.spec(), source.spec);
    assert!(page.as_bytes().is_empty());
    assert_eq!(source.calls, 0);
}

/// Rows carry bytes, not a width. A source wider than it claims (same bytes per
/// row) is caught when a dot lands in the padding; a narrower one cannot be.
#[test]
fn a_width_mismatch_with_equal_row_bytes() {
    let source = |claimed: u32, bytes: [u8; 2]| {
        ScriptedRows::new(
            RasterSpec::mono(claimed, 1, 300),
            vec![bytes.to_vec()],
            FaultPlan::new(),
        )
    };
    // Really 12 dots wide, claims 9: dot 11 is outside the claim.
    assert_eq!(
        collect(&mut source(9, [0, 0x10]), L),
        Err(RasterError::PaddingBitsSet)
    );
    // Really 9 wide, claims 12: indistinguishable from three white dots.
    assert!(collect(&mut source(12, [0, 0x80]), L).is_ok());
}

/// The fake keeps the `RowSource` contract itself: once done, done for ever.
/// A dirty row of no bytes has no padding bit to set.
#[test]
fn the_scripted_source_stays_done() {
    let mut plan = FaultPlan::new();
    plan.queue(RowOp::Row, RowEffect::EndEarly);
    let spec = RasterSpec::mono(8, 2, 300);
    let mut ended = ScriptedRows::new(spec, vec![vec![0]; 2], plan);
    for _ in 0..3 {
        assert_eq!(ended.next_row(&mut [0]), Ok(false));
    }

    let mut plan = FaultPlan::new();
    plan.queue(RowOp::Row, RowEffect::Dirty);
    let empty = RasterSpec::mono(0, 1, 300);
    let mut thin = ScriptedRows::new(empty, vec![vec![]], plan);
    assert_eq!(thin.next_row(&mut []), Ok(true));
    assert_eq!(thin.next_row(&mut []), Ok(false));
}

/// With no rows the page holds no bytes, so only the width limit bounds a row.
/// The scratch row for the extra call must still respect `max_bytes`.
#[test]
fn the_extra_row_buffer_respects_max_bytes() {
    let narrow = RasterLimits {
        max_width: u32::MAX,
        max_bytes: 4,
        ..L
    };
    let mut source = Endless {
        spec: RasterSpec::mono(33, 0, 300),
        calls: 0,
    };
    assert_eq!(
        collect(&mut source, narrow),
        Err(RasterError::TooLarge { bytes: 5, max: 4 })
    );
    assert_eq!(source.calls, 0);
    // A row of exactly `max_bytes` is still probed.
    source.spec = RasterSpec::mono(32, 0, 300);
    assert_eq!(
        collect(&mut source, narrow),
        Err(RasterError::TooManyRows { rows: 0 })
    );
}
