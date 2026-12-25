//! The fault matrix. Every row: inject the fault, check the handling, and
//! check that the next good frame reads as before (there is no state).
//!
//! "Read" means the exact payload. "No misread" means the right payload or
//! nothing; `no_misread` panics on anything else.

mod common;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use common::{encode, layout, no_misread, print, shape_of, text_of, Grid, Picture, Print, TABLE};
use data_matrix::SymbolShape;
use data_matrix_decode::{decode_grid, decode_image, DecodeError, Options};

/// The labels used for image faults: small, medium, multi-region, rectangle.
fn labels() -> Vec<(&'static str, Vec<u8>, Grid)> {
    [
        ("12x12", 5, SymbolShape::Square),
        ("20x20", 22, SymbolShape::Square),
        ("32x32", 60, SymbolShape::Square),
        ("12x36", 22, SymbolShape::Rectangular),
    ]
    .into_iter()
    .map(|(name, len, shape)| {
        let text = text_of(len, len as u64);
        let grid = encode(&text, shape);
        (name, text, grid)
    })
    .collect()
}

/// Sweep a fault over its strengths: it must be read at each strength in
/// `reads`, and nothing wrong may ever come out at any strength in `all`.
fn sweep(name: &str, reads: &[f64], all: &[f64], fault: impl Fn(&Grid, f64) -> Picture) {
    for (size, text, grid) in labels() {
        for &x in reads {
            assert!(
                no_misread(&fault(&grid, x), &text),
                "{name} {x}: {size} not read"
            );
        }
        for &x in all {
            no_misread(&fault(&grid, x), &text);
        }
        // Recovery: the good frame reads as before.
        assert!(no_misread(&print(&grid, Print::default()), &text), "{size}");
    }
}

fn with(f: impl FnOnce(&mut Print)) -> Print {
    let mut how = Print::default();
    f(&mut how);
    how
}

#[test]
fn rotation_any_angle() {
    let angles: Vec<f64> = (0..72).map(|i| f64::from(i) * 5.0 + 0.7).collect();
    sweep("rotation", &angles, &[], |g, a| {
        print(g, with(|p| p.angle = a))
    });
}

#[test]
fn scale() {
    sweep(
        "scale",
        &[3.0, 4.0, 5.9, 9.0, 17.0],
        &[1.0, 1.5, 2.0, 2.5],
        |g, m| print(g, with(|p| p.module = m)),
    );
}

#[test]
fn blur() {
    sweep("blur", &[1.0, 2.0, 4.0], &[8.0, 16.0, 40.0], |g, n| {
        print(g, Print::default()).blur(n as usize)
    });
}

#[test]
fn noise() {
    sweep(
        "noise",
        &[5.0, 15.0, 30.0],
        &[50.0, 70.0, 90.0, 130.0],
        |g, s| print(g, Print::default()).noise(s, s as u64 + 1),
    );
}

#[test]
fn low_contrast() {
    sweep(
        "contrast",
        &[100.0, 50.0, 20.0],
        &[12.0, 6.0, 2.0, 0.0],
        |g, range| print(g, Print::default()).contrast(100, 100 + range as u8),
    );
}

#[test]
fn uneven_light() {
    sweep("gradient", &[0.6, 0.35], &[0.2, 0.1, 0.03], |g, dim| {
        print(g, with(|p| p.angle = 8.0)).gradient(dim)
    });
}

#[test]
fn skew() {
    sweep(
        "skew",
        &[0.05, -0.1, 0.2, 0.3],
        &[0.5, -0.8, 1.5],
        |g, k| {
            print(
                g,
                with(|p| {
                    p.skew = k;
                    p.angle = 11.0;
                }),
            )
        },
    );
}

#[test]
fn keystone() {
    sweep("tilt", &[0.04, 0.08, 0.12], &[0.2, 0.3, 0.45], |g, t| {
        print(
            g,
            with(|p| {
                p.tilt = t;
                p.angle = -7.0;
            }),
        )
    });
}

#[test]
fn module_growth_and_shrink() {
    sweep(
        "growth",
        &[-0.15, -0.08, 0.08, 0.15, 0.2],
        &[-0.45, -0.3, 0.3, 0.45],
        |g, x| print(g, with(|p| p.growth = x)),
    );
}

#[test]
fn mirror_images() {
    for (size, text, grid) in labels() {
        let picture = print(&grid, with(|p| p.angle = 23.0)).mirrored();
        let found = picture.decode();
        assert_eq!(found.len(), 1, "{size}");
        assert_eq!(found[0].bytes, text);
        assert!(found[0].mirrored);
        // And refused when mirrors are not wanted.
        let strict = Options {
            mirrored: false,
            ..Options::default()
        };
        assert!(decode_image(picture.image(), &strict).unwrap().is_empty());
    }
}

#[test]
fn corners_are_where_the_symbol_is() {
    let grid = encode(b"CORNERS-12345", SymbolShape::Square);
    for angle in [0.0, 37.0, 190.0] {
        let how = with(|p| p.angle = angle);
        let found = print(&grid, how).decode();
        let (expected, ..) = layout(grid.rows, grid.cols, how);
        for (got, want) in found[0].corners.iter().zip(expected) {
            let off = (got.x - want.0).abs().max((got.y - want.1).abs());
            assert!(off < how.module * 0.6, "{angle}: {off}");
        }
    }
}

#[test]
fn several_symbols_in_one_picture() {
    let a = print(&encode(b"FIRST", SymbolShape::Square), Print::default());
    let b = print(
        &encode(b"SECOND-ONE", SymbolShape::Rectangular),
        with(|p| p.angle = 30.0),
    );
    let both = a.beside(&b);
    let mut texts: Vec<Vec<u8>> = both.decode().into_iter().map(|d| d.bytes).collect();
    texts.sort();
    assert_eq!(texts, [b"FIRST".to_vec(), b"SECOND-ONE".to_vec()]);
    let one = Options {
        max_symbols: 1,
        ..Options::default()
    };
    assert_eq!(decode_image(both.image(), &one).unwrap().len(), 1);
}

#[test]
fn padded_stride() {
    let grid = encode(b"STRIDE", SymbolShape::Square);
    let picture = print(&grid, Print::default());
    let stride = picture.width + 13;
    let mut data = vec![0u8; stride * picture.height];
    for y in 0..picture.height {
        data[y * stride..y * stride + picture.width]
            .copy_from_slice(&picture.data[y * picture.width..(y + 1) * picture.width]);
    }
    // The last row may stop at the width.
    data.truncate(stride * (picture.height - 1) + picture.width);
    let image = data_matrix_decode::GrayImage {
        data: &data,
        width: picture.width,
        height: picture.height,
        stride,
    };
    let found = decode_image(image, &Options::default()).unwrap();
    assert_eq!(found[0].bytes, b"STRIDE");
}

#[test]
fn missing_quiet_zone() {
    let grid = encode(b"NO-QUIET-ZONE", SymbolShape::Square);
    let how = with(|p| p.quiet = 0.0);
    let bare = print(&grid, how);
    // Surround it with dark instead of paper.
    let mut boxed = Picture::blank(bare.width + 40, bare.height + 40, 0);
    for y in 0..bare.height {
        for x in 0..bare.width {
            boxed.data[(y + 20) * boxed.width + x + 20] = bare.at(x, y);
        }
    }
    assert!(boxed.decode().is_empty());
}

/// Damage to the print: a blot or glare patch anywhere on the symbol.
#[test]
fn occlusion() {
    let mut rng = SplitMix64::new(0xB107);
    let (mut read, mut total) = (0, 0);
    for (_, text, grid) in labels() {
        let clean = print(&grid, Print::default());
        for _ in 0..60 {
            let w = 4 + rng.bounded(clean.width as u64 / 3) as usize;
            let h = 4 + rng.bounded(clean.height as u64 / 3) as usize;
            let x = rng.bounded((clean.width - w) as u64) as usize;
            let y = rng.bounded((clean.height - h) as u64) as usize;
            let level = [0, 255, 128][rng.bounded(3) as usize];
            total += 1;
            read += usize::from(no_misread(&clean.occlude(x, y, w, h, level), &text));
        }
        assert!(no_misread(&clean, &text));
    }
    println!("occlusion: {read}/{total} read, no misreads");
    assert!(read * 4 > total, "{read}/{total}");
}

#[test]
fn truncated_at_every_edge() {
    for (size, text, grid) in labels() {
        let clean = print(&grid, with(|p| p.quiet = 2.0));
        // Cut away from the right and bottom, then the left and top.
        for cut in (6..clean.width.min(clean.height)).step_by(3) {
            let (w, h) = (clean.width - cut, clean.height);
            let mut left = Picture::blank(w, h, 255);
            let mut right = Picture::blank(w, h, 255);
            for y in 0..h {
                for x in 0..w {
                    left.data[y * w + x] = clean.at(x, y);
                    right.data[y * w + x] = clean.at(x + cut, y);
                }
            }
            no_misread(&left, &text);
            no_misread(&right, &text);
        }
        assert!(no_misread(&clean, &text), "{size}");
    }
}

#[test]
fn inverted_symbols_are_not_supported_and_not_misread() {
    for (_, text, grid) in labels() {
        no_misread(&print(&grid, Print::default()).inverted(), &text);
    }
}

#[test]
fn noise_and_clutter_read_as_nothing() {
    let mut rng = SplitMix64::new(0xC1u64);
    for trial in 0..200 {
        let (w, h) = (96, 96);
        let block = 1 + trial % 7;
        let cells: Vec<bool> = (0..w * h).map(|_| rng.bounded(2) == 1).collect();
        let mut picture = Picture::blank(w, h, 255);
        for y in 8..h - 8 {
            for x in 8..w - 8 {
                if cells[y / block * w + x / block] {
                    picture.data[y * w + x] = 0;
                }
            }
        }
        assert!(picture.decode().is_empty(), "trial {trial}");
    }
}

/// Random data inside a perfect frame: the image path's worst lure.
#[test]
fn perfect_frames_around_garbage_read_as_nothing() {
    let mut rng = SplitMix64::new(0xF4A3E);
    for trial in 0..3000u64 {
        let &(rows, cols, data, ..) = &TABLE[[0, 1, 2, 24, 25][trial as usize % 5]];
        let mut grid = encode(&text_of(data, trial), shape_of(rows, cols));
        for r in 1..rows - 1 {
            for c in 1..cols - 1 {
                if !(rows == 8 && cols == 32 && (c == 15 || c == 16)) && rng.bounded(2) == 1 {
                    grid.flip(r, c);
                }
            }
        }
        let got = decode_grid(&grid.modules, rows, cols, &Options::default());
        assert!(got.is_err(), "trial {trial} {rows}x{cols}: {got:?}");
        if trial % 100 == 0 {
            assert!(print(&grid, Print::default()).decode().is_empty());
        }
    }
}

/// Every codeword of the data area changed, one per byte position, up to and
/// beyond capacity. The changes are made in module space, through the same
/// placement, by rebuilding symbols from damaged codeword streams.
#[test]
fn reed_solomon_capacity() {
    let mut rng = SplitMix64::new(0x125);
    for &(rows, cols, data, check, blocks, rh, rw) in &TABLE {
        let text = text_of(data, 1);
        let clean = encode(&text, shape_of(rows, cols));
        let total = data + blocks * check;
        // Which modules belong to codeword n: blank it in a two-symbol probe.
        let cells = codeword_cells(rows, cols, rh, rw, total);
        let t = check / 2;
        let damage = |count_per_block: usize, rng: &mut SplitMix64| {
            let mut grid = clean.clone();
            for b in 0..blocks {
                // Codewords of this block: its data, then its check symbols.
                let mut own: Vec<usize> = (b..data).step_by(blocks).collect();
                let slot = if blocks == 10 { (b + 2) % 10 } else { b };
                own.extend((0..check).map(|i| data + i * blocks + slot));
                for i in 0..count_per_block {
                    let j = i + rng.bounded((own.len() - i) as u64) as usize;
                    own.swap(i, j);
                    let flips = 1 + rng.bounded(255) as u8;
                    for (bit, &(r, c)) in cells[own[i]].iter().enumerate() {
                        if flips & (0x80 >> bit) != 0 {
                            grid.flip(r, c);
                        }
                    }
                }
            }
            grid
        };
        for errors in [1, t / 2, t] {
            let g = damage(errors, &mut rng);
            let found = decode_grid(&g.modules, rows, cols, &Options::default())
                .unwrap_or_else(|e| panic!("{rows}x{cols} {errors} errors: {e}"));
            assert_eq!(found.bytes, text);
            assert_eq!(found.errors_corrected as usize, errors * blocks);
        }
        let trials = if total < 100 { 300 } else { 5 };
        for errors in [t + 1, t + 2, check] {
            for _ in 0..trials {
                let g = damage(errors, &mut rng);
                let got = decode_grid(&g.modules, rows, cols, &Options::default());
                assert!(
                    got.is_err(),
                    "{rows}x{cols} {errors} errors accepted: {got:?}"
                );
            }
        }
    }
}

/// For each codeword, its eight modules (MSB first), found by writing symbols
/// with one stream bit set at a time through the Annex F copy.
fn codeword_cells(
    rows: usize,
    cols: usize,
    rh: usize,
    rw: usize,
    total: usize,
) -> Vec<[(usize, usize); 8]> {
    let (mr, mc) = (rows / (rh + 2) * rh, cols / (rw + 2) * rw);
    let array = common::placement(mr, mc);
    let mut cells = vec![[(0, 0); 8]; total];
    for (i, &cell) in array.iter().enumerate() {
        if cell >= 10 {
            let (r, c) = (i / mc, i % mc);
            cells[cell / 10 - 1][cell % 10 - 1] = (r + 2 * (r / rh) + 1, c + 2 * (c / rw) + 1);
        }
    }
    cells
}

#[test]
fn hostile_grids_and_options() {
    let grid = encode(b"X", SymbolShape::Square);
    let go = |m: &[bool], r, c| decode_grid(m, r, c, &Options::default()).map(|d| d.bytes);
    assert_eq!(go(&[], 0, 0), Err(DecodeError::EmptyImage));
    assert_eq!(go(&[], usize::MAX, 2), Err(DecodeError::UnsupportedSize));
    assert_eq!(go(&[true; 4], 2, 2), Err(DecodeError::UnsupportedSize));
    assert_eq!(go(&[true; 99], 10, 10), Err(DecodeError::BufferTooSmall));
    assert_eq!(go(&[true; 101], 10, 10), Err(DecodeError::BufferTooSmall));
    assert_eq!(go(&[true; 100], 10, 10), Err(DecodeError::NotDataMatrix));
    assert_eq!(go(&[false; 100], 10, 10), Err(DecodeError::NotDataMatrix));
    assert_eq!(go(&grid.modules, 10, 10), Ok(b"X".to_vec()));
    for max_symbols in [0, 17] {
        let options = Options {
            max_symbols,
            ..Options::default()
        };
        assert_eq!(
            decode_grid(&grid.modules, 10, 10, &options),
            Err(DecodeError::InvalidOptions)
        );
    }
}

#[test]
fn hostile_dimensions_and_stride() {
    let data = vec![255u8; 400];
    let go = |width, height, stride| {
        let image = data_matrix_decode::GrayImage {
            data: &data,
            width,
            height,
            stride,
        };
        decode_image(image, &Options::default()).map(|v| v.len())
    };
    assert_eq!(go(20, 20, 20), Ok(0));
    assert_eq!(go(0, 20, 20), Err(DecodeError::EmptyImage));
    assert_eq!(go(20, 0, 20), Err(DecodeError::EmptyImage));
    assert_eq!(go(8193, 1, 8193), Err(DecodeError::DimensionTooLarge));
    assert_eq!(
        go(usize::MAX, usize::MAX, 1),
        Err(DecodeError::DimensionTooLarge)
    );
    assert_eq!(go(8192, 8192, 8192), Err(DecodeError::DimensionTooLarge));
    assert_eq!(go(20, 20, usize::MAX), Err(DecodeError::DimensionTooLarge));
    assert_eq!(go(21, 19, 20), Err(DecodeError::StrideTooSmall));
    assert_eq!(go(20, 21, 20), Err(DecodeError::BufferTooSmall));
}

#[test]
fn errors_have_messages() {
    for e in [
        DecodeError::EmptyImage,
        DecodeError::DimensionTooLarge,
        DecodeError::StrideTooSmall,
        DecodeError::BufferTooSmall,
        DecodeError::InvalidOptions,
        DecodeError::WorkLimitExceeded,
        DecodeError::UnsupportedSize,
        DecodeError::NotDataMatrix,
        DecodeError::Uncorrectable,
        DecodeError::Ambiguous,
        DecodeError::Malformed,
        DecodeError::UnsupportedFeature,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

/// Several large, slightly tilted symbols in one frame need more module
/// samples than the 6,000,000 an earlier draft of the specification stated:
/// with that budget this frame yields nothing but `WorkLimitExceeded`.
#[test]
fn a_frame_of_large_symbols_fits_the_sample_budget() {
    let text = text_of(700, 2);
    let one = print(
        &encode(&text, SymbolShape::Square),
        with(|p| {
            p.module = 5.0;
            p.angle = 7.0;
            p.tilt = 0.03;
            p.skew = 0.02;
        }),
    );
    let sheet = one.beside(&one).beside(&one).beside(&one);
    let found = sheet.decode();
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|d| d.bytes == text));
}
