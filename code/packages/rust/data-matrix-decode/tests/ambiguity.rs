//! A square symbol and its mirror image share the finder and clock pattern, so
//! only the codewords can tell them apart. When both readings decode, and they
//! disagree, neither may be reported: by the grid path or by the image path.

mod common;

use common::{encode, print, Grid, Print};
use data_matrix::SymbolShape;
use data_matrix_decode::{decode_grid, decode_image, DecodeError, Options};

/// A 10x10 grid within correction range of one message read as it stands and
/// of a different one read in a mirror. Found by a seeded search: the symbol
/// for `EBC` with random modules of two codewords flipped.
const TWO_WAYS: [&str; 10] = [
    "#.#.#.#.#.",
    "#.##....##",
    "#...####..",
    "#.####.#.#",
    "##.#.#..#.",
    "#.##....##",
    "##.######.",
    "#...##.#.#",
    "#.#...###.",
    "##########",
];

fn two_ways() -> Grid {
    Grid {
        rows: 10,
        cols: 10,
        modules: TWO_WAYS
            .iter()
            .flat_map(|row| row.bytes().map(|b| b == b'#'))
            .collect(),
    }
}

const STRICT: Options = Options {
    max_symbols: 16,
    mirrored: false,
    require_quiet_zone: true,
};

#[test]
fn a_grid_that_reads_two_ways_is_ambiguous() {
    for grid in [two_ways(), two_ways().mirrored(), two_ways().turned()] {
        let got = decode_grid(&grid.modules, 10, 10, &Options::default());
        assert_eq!(got.err(), Some(DecodeError::Ambiguous));
    }
}

#[test]
fn a_picture_that_reads_two_ways_is_ambiguous() {
    for angle in [0.0, 33.0, 90.0, 200.0] {
        let how = Print {
            angle,
            ..Print::default()
        };
        for picture in [print(&two_ways(), how), print(&two_ways(), how).mirrored()] {
            let got = decode_image(picture.image(), &Options::default());
            assert_eq!(got, Err(DecodeError::Ambiguous), "{angle}");
        }
    }
    // Refusing mirror images leaves exactly one reading, as for grids.
    let strict = decode_image(print(&two_ways(), Print::default()).image(), &STRICT).unwrap();
    assert_eq!(strict.len(), 1);
    assert_eq!(strict[0].bytes, b"EBC");
}

/// Beside a good symbol, only the good one is listed; and the next frame is
/// unaffected.
#[test]
fn an_ambiguous_symbol_does_not_hide_its_neighbour() {
    let good = print(&encode(b"GOOD", SymbolShape::Square), Print::default());
    let both = print(&two_ways(), Print::default()).beside(&good);
    let found = both.decode();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bytes, b"GOOD");
    assert_eq!(good.decode()[0].bytes, b"GOOD");
}
