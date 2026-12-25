//! Invariants P3 to P5 of the README, with mutants that must fail. (P1 and P2
//! are the round trips in `roundtrip.rs`.) Seeds and cases are never printed.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use common::{encode, placement, text_of, Grid, TABLE};
use data_matrix::SymbolShape;
use data_matrix_decode::{decode_grid, Options};

/// Single-region square sizes (10x10 to 26x26), where codeword `k` occupies
/// the modules `placement` marks `k`, one module in from the border.
#[derive(Clone, Debug)]
struct Case {
    grid: Grid,
    text: Vec<u8>,
    /// Distinct codewords to damage, numbered from 1, each with a non-zero
    /// pattern of module flips.
    damage: Vec<(usize, u8)>,
}

/// The damage is correlated with the size: the number of damaged codewords is
/// drawn up to that size's capacity plus `over`.
fn generate(rng: &mut SplitMix64, over: usize) -> Case {
    let &(rows, _, data, check, ..) = &TABLE[rng.bounded(9) as usize];
    let text = text_of(data, rng.bounded(1 << 32));
    let capacity = check / 2;
    let count = if over == 0 {
        1 + rng.bounded(capacity as u64) as usize
    } else {
        capacity + over
    };
    let mut words: Vec<usize> = (1..=data + check).collect();
    let damage = (0..count)
        .map(|_| {
            let word = words.swap_remove(rng.bounded(words.len() as u64) as usize);
            (word, 1 + rng.bounded(255) as u8)
        })
        .collect();
    let grid = encode(&text, SymbolShape::Square);
    assert_eq!(grid.rows, rows);
    Case { grid, text, damage }
}

fn damaged(case: &Case) -> Grid {
    let mut grid = case.grid.clone();
    let side = grid.rows - 2;
    let map = placement(side, side);
    for r in 0..side {
        for c in 0..side {
            let cell = map[r * side + c];
            for &(word, pattern) in &case.damage {
                if cell / 10 == word && pattern & (0x80 >> (cell % 10 - 1)) != 0 {
                    grid.flip(r + 1, c + 1);
                }
            }
        }
    }
    grid
}

fn run(over: usize, property: impl Fn(&Case) -> bool + std::panic::RefUnwindSafe) -> Verdict {
    let options = PbtOptions {
        num_tests: 300,
        max_retries: 50,
        max_shrink_steps: 50,
        is_ci: false,
    };
    check_property(
        0xD3C0DE,
        &options,
        |rng| Ok(generate(rng, over)),
        property,
        |c, _| (c, 0),
    )
}

fn read(grid: &Grid, options: &Options) -> Option<(Vec<u8>, u32, bool)> {
    decode_grid(&grid.modules, grid.rows, grid.cols, options)
        .ok()
        .map(|d| (d.bytes, d.errors_corrected, d.mirrored))
}

fn repaired(case: &Case) -> bool {
    read(&damaged(case), &Options::default())
        == Some((case.text.clone(), case.damage.len() as u32, false))
}

fn never_changes(case: &Case) -> bool {
    read(&damaged(case), &Options::default()).is_none_or(|(bytes, ..)| bytes == case.text)
}

fn same_in_all_orientations(case: &Case, options: &Options) -> bool {
    let mut upright = case.grid.clone();
    (0..4).all(|_| {
        let ok = [(false, upright.clone()), (true, upright.mirrored())]
            .iter()
            .all(|(mirrored, g)| read(g, options) == Some((case.text.clone(), 0, *mirrored)));
        upright = upright.turned();
        ok
    })
}

#[test]
fn p3_damage_within_capacity_is_repaired() {
    assert_eq!(run(0, repaired), Verdict::Pass);
}

#[test]
fn p4_damage_never_changes_the_message() {
    for over in [0, 1, 4] {
        assert_eq!(run(over, never_changes), Verdict::Pass);
    }
}

#[test]
fn p5_orientation_does_not_change_the_message() {
    let property = |c: &Case| same_in_all_orientations(c, &Options::default());
    assert_eq!(run(0, property), Verdict::Pass);
}

#[test]
fn mutants_of_p3_to_p5_are_caught() {
    // P3 with damage one codeword past what can be repaired.
    assert_ne!(run(1, repaired), Verdict::Pass);
    // P4 strengthened to "always reads", which damage must break.
    let always = |c: &Case| read(&damaged(c), &Options::default()).is_some();
    assert_ne!(run(4, always), Verdict::Pass);
    // P5 against a decoder that does not try mirror images.
    let no_mirrors = |c: &Case| {
        let options = Options {
            mirrored: false,
            ..Options::default()
        };
        same_in_all_orientations(c, &options)
    };
    assert_ne!(run(0, no_mirrors), Verdict::Pass);
}
