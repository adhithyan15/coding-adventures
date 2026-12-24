//! Golden label images: symbols from the repository encoder (and one GS1
//! symbol from the test writer) as a 300 dpi label printer draws them, 6
//! dots per module (0.5 mm), black and white only. They carry test strings.
//!
//! `cargo test -p data-matrix-decode --test previews -- --ignored` rewrites
//! them; the normal run also checks they have not drifted from the encoder.

mod common;

use common::{encode, print, symbol_from_words, Grid, Picture, Print};
use data_matrix::SymbolShape;
use data_matrix_decode::{decode_image, GrayImage, Options};
use png::{decode_png_rgba, encode_png_rgba};

fn label(grid: &Grid) -> Picture {
    print(
        grid,
        Print {
            module: 6.0,
            quiet: 2.0,
            ..Print::default()
        },
    )
}

/// `(file name, committed bytes, the grid it shows, message)`.
fn fixtures() -> Vec<(&'static str, &'static [u8], Grid, Vec<u8>)> {
    let gs1: &[u8] = &[232, 131, 139, 141, 142, 143, 144, 145, 146, 232, 140, 142];
    vec![
        (
            "test-0001.png",
            include_bytes!("fixtures/test-0001.png"),
            encode(b"TEST-0001", SymbolShape::Square),
            b"TEST-0001".to_vec(),
        ),
        (
            "rect.png",
            include_bytes!("fixtures/rect.png"),
            encode(b"BIN 12-A7", SymbolShape::Rectangular),
            b"BIN 12-A7".to_vec(),
        ),
        (
            "rotated.png",
            include_bytes!("fixtures/rotated.png"),
            encode(
                b"LOT 2026-12-23 / serial 000417 / line B",
                SymbolShape::Square,
            )
            .turned(),
            b"LOT 2026-12-23 / serial 000417 / line B".to_vec(),
        ),
        (
            "gs1.png",
            include_bytes!("fixtures/gs1.png"),
            symbol_from_words(20, 20, gs1),
            b"01091112131415"
                .iter()
                .chain(b"16\x1d1012")
                .copied()
                .collect(),
        ),
    ]
}

fn grey(file: &[u8]) -> (Vec<u8>, usize, usize) {
    let (width, height, rgba) = decode_png_rgba(file).expect("fixture PNG");
    // The previews are pure grey, so any channel is the luminance.
    (
        rgba.chunks(4).map(|p| p[0]).collect(),
        width as usize,
        height as usize,
    )
}

#[test]
fn label_previews_decode() {
    for (name, file, grid, message) in fixtures() {
        let (data, width, height) = grey(file);
        assert_eq!(data, label(&grid).data, "{name} is stale");
        let image = GrayImage {
            data: &data,
            width,
            height,
            stride: width,
        };
        let found = decode_image(image, &Options::default()).expect("valid image");
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].bytes, message, "{name}");
        assert_eq!(found[0].errors_corrected, 0, "{name}");
        assert_eq!(found[0].gs1, name == "gs1.png");
    }
}

#[test]
#[ignore = "writes the fixture files"]
fn regenerate_fixtures() {
    let gs1: &[u8] = &[232, 131, 139, 141, 142, 143, 144, 145, 146, 232, 140, 142];
    let grids = [
        ("test-0001.png", encode(b"TEST-0001", SymbolShape::Square)),
        ("rect.png", encode(b"BIN 12-A7", SymbolShape::Rectangular)),
        (
            "rotated.png",
            encode(
                b"LOT 2026-12-23 / serial 000417 / line B",
                SymbolShape::Square,
            )
            .turned(),
        ),
        ("gs1.png", symbol_from_words(20, 20, gs1)),
    ];
    for (name, grid) in grids {
        let picture = label(&grid);
        let rgba: Vec<u8> = picture.data.iter().flat_map(|&v| [v, v, v, 255]).collect();
        let png = encode_png_rgba(picture.width as u32, picture.height as u32, &rgba);
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, png).expect("fixture written");
    }
}
