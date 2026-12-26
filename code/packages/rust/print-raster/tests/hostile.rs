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
