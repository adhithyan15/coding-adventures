//! Round trips: payload -> repository encoder -> grid or printed picture ->
//! decoder -> the same payload.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use common::{encode, print, shape_of, text_of, Grid, Print, TABLE};
use data_matrix::SymbolShape;
use data_matrix_decode::{decode_grid, Options};

fn read(grid: &Grid) -> Result<Vec<u8>, data_matrix_decode::DecodeError> {
    decode_grid(&grid.modules, grid.rows, grid.cols, &Options::default()).map(|d| d.bytes)
}

#[test]
fn every_size_in_all_eight_orientations() {
    for &(rows, cols, data, ..) in &TABLE {
        let text = text_of(data, rows as u64 * 1000 + cols as u64);
        let grid = encode(&text, shape_of(rows, cols));
        assert_eq!((grid.rows, grid.cols), (rows, cols));
        let mut upright = grid.clone();
        for turn in 0..4 {
            for (mirrored, g) in [(false, upright.clone()), (true, upright.mirrored())] {
                let found = decode_grid(&g.modules, g.rows, g.cols, &Options::default())
                    .unwrap_or_else(|e| panic!("{rows}x{cols} turn {turn} {mirrored}: {e}"));
                assert_eq!(found.bytes, text, "{rows}x{cols}");
                assert_eq!((found.rows, found.cols), (rows, cols));
                assert_eq!(found.errors_corrected, 0);
                assert_eq!(found.mirrored, mirrored, "{rows}x{cols} turn {turn}");
            }
            upright = upright.turned();
        }
    }
}

/// The hand-built writer used for other modes agrees with the encoder, which
/// is scanner-verified. So it can be trusted for what the encoder cannot do.
#[test]
fn test_writer_matches_the_encoder_on_every_size() {
    for &(rows, cols, data, ..) in &TABLE {
        let text = text_of(data, 5);
        let words: Vec<u8> = text.iter().map(|b| b + 1).collect();
        assert_eq!(
            common::symbol_from_words(rows, cols, &words),
            encode(&text, shape_of(rows, cols)),
            "{rows}x{cols}"
        );
    }
}

#[test]
fn every_byte_value_and_digit_pairs() {
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(read(&encode(&all, SymbolShape::Square)), Ok(all));
    for text in [
        &b""[..],
        b"0",
        b"00",
        b"123456",
        b"99999999999999999999",
        b"1A2",
    ] {
        assert_eq!(
            read(&encode(text, SymbolShape::Square)),
            Ok(text.to_vec()),
            "{text:?}"
        );
    }
}

#[derive(Clone, Debug)]
struct Case {
    text: Vec<u8>,
    shape: SymbolShape,
}

fn generate(rng: &mut SplitMix64) -> Case {
    let shape = [
        SymbolShape::Square,
        SymbolShape::Rectangular,
        SymbolShape::Any,
    ][rng.bounded(3) as usize];
    let max = if shape == SymbolShape::Rectangular {
        24
    } else {
        300
    };
    let kind = rng.bounded(3);
    let len = rng.bounded(max) as usize;
    let text = (0..len)
        .map(|_| match kind {
            0 => b'0' + rng.bounded(10) as u8,
            1 => 32 + rng.bounded(95) as u8,
            _ => rng.bounded(256) as u8,
        })
        .collect::<Vec<u8>>();
    // A rectangle holds at most 49 codewords; two per high byte.
    Case { text, shape }
}

fn run(property: impl Fn(&Case) -> bool + std::panic::RefUnwindSafe, tests: usize) -> Verdict {
    let options = PbtOptions {
        num_tests: tests,
        max_retries: 50,
        max_shrink_steps: 50,
        is_ci: false,
    };
    check_property(
        0xDA7A,
        &options,
        |rng| Ok(generate(rng)),
        property,
        |c, _| (c, 0),
    )
}

#[test]
fn random_payloads_round_trip_through_grids() {
    let verdict = run(
        |c| read(&encode(&c.text, c.shape)) == Ok(c.text.clone()),
        600,
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn random_payloads_round_trip_through_pictures() {
    let verdict = run(
        |c| {
            let seed = c.text.len() as u64 * 31 + c.text.first().copied().unwrap_or(0) as u64;
            let mut rng = SplitMix64::new(seed);
            let how = Print {
                module: 3.5 + rng.bounded(40) as f64 / 10.0,
                angle: rng.bounded(360) as f64,
                ..Print::default()
            };
            let text = &c.text[..c.text.len().min(60)];
            let picture = print(&encode(text, c.shape), how);
            common::no_misread(&picture, text)
        },
        80,
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// The properties can fail: each mutant of the pipeline is caught.
#[test]
fn mutants_are_caught() {
    // A decoder that drops the last byte.
    let truncating = run(
        |c| {
            read(&encode(&c.text, c.shape)).map(|mut b| {
                b.pop();
                b
            }) == Ok(c.text.clone())
        },
        50,
    );
    // An encoder whose output is off by one byte.
    let wrong_payload = run(
        |c| {
            let mut other = c.text.clone();
            other.push(b'!');
            other.truncate(c.text.len().max(1));
            if let Some(first) = other.first_mut() {
                *first ^= 1;
            }
            read(&encode(&other, c.shape)) == Ok(c.text.clone())
        },
        50,
    );
    // A printer that damages every third module: far beyond correction.
    let damaged = run(
        |c| {
            let mut grid = encode(&c.text, c.shape);
            for r in 1..grid.rows - 1 {
                for col in (1..grid.cols - 1).step_by(3) {
                    grid.flip(r, col);
                }
            }
            read(&grid) == Ok(c.text.clone())
        },
        50,
    );
    for verdict in [truncating, wrong_payload, damaged] {
        assert_ne!(verdict, Verdict::Pass);
    }
}
