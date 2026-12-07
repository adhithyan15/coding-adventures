//! G3 integration: Nib source -> `nib-compiler` -> bytes -> both oracles in lock
//! step through this harness -> the final state PF46 section 10.3 predicts.
//!
//! The Nib sources are the committed corpus under `code/specs/data/ingot4/golden/`,
//! embedded at compile time with `include_str!` so this pure library's tests open no
//! file at run time.

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{run_lockstep, Termination, Verdict};

/// (name, source, image bytes, steps, non-zero registers)
type Case = (
    &'static str,
    &'static str,
    usize,
    u64,
    &'static [(usize, u8)],
);

const CASES: [Case; 8] = [
    (
        "G1",
        include_str!("../../../../specs/data/ingot4/golden/G1.nib"),
        12,
        11,
        &[(2, 5), (3, 7), (4, 12)],
    ),
    (
        "G2",
        include_str!("../../../../specs/data/ingot4/golden/G2.nib"),
        32,
        31,
        &[(3, 1), (4, 1), (5, 2), (6, 3), (7, 5), (8, 8), (9, 13)],
    ),
    (
        "G3",
        include_str!("../../../../specs/data/ingot4/golden/G3.nib"),
        18,
        15,
        &[(1, 6), (2, 6)],
    ),
    (
        "G4",
        include_str!("../../../../specs/data/ingot4/golden/G4.nib"),
        8,
        5,
        &[(2, 1), (3, 11)],
    ),
    (
        "G5",
        include_str!("../../../../specs/data/ingot4/golden/G5.nib"),
        26,
        21,
        &[(2, 3), (3, 9), (4, 1), (5, 3)],
    ),
    (
        "G5e",
        include_str!("../../../../specs/data/ingot4/golden/G5e.nib"),
        26,
        20,
        &[(2, 4), (3, 1), (5, 3)],
    ),
    (
        "G6",
        include_str!("../../../../specs/data/ingot4/golden/G6.nib"),
        41,
        101,
        &[(1, 12), (2, 12), (3, 12), (4, 4), (5, 4)],
    ),
    (
        "G7",
        include_str!("../../../../specs/data/ingot4/golden/G7.nib"),
        37,
        180,
        &[(1, 1), (2, 13), (3, 5), (4, 7), (5, 7)],
    ),
];

#[test]
fn every_golden_program_compiles_runs_on_both_oracles_and_lands_on_the_predicted_state() {
    for (name, source, bytes, steps, regs) in CASES {
        let artifacts = nib_compiler::compile_source(source)
            .unwrap_or_else(|e| panic!("{name} does not compile: {e}"));
        assert_eq!(artifacts.binary.len(), bytes, "{name}: image size");

        let mut sim = SimulatorOracle::new();
        let mut gate = GateLevelOracle::new();
        let verdict = run_lockstep(&mut [&mut sim, &mut gate], &artifacts.binary, 10_000).unwrap();
        let Verdict::Agree(run) = verdict else {
            panic!("{name}: oracles diverged: {verdict:?}")
        };
        assert_eq!(run.termination, Termination::Halted, "{name}");
        assert_eq!(run.steps, steps, "{name}: step count");

        let mut expected = [0u8; 16];
        for &(i, v) in regs {
            expected[i] = v;
        }
        let s = run.final_state;
        assert_eq!(s.regs, expected, "{name}: registers");
        assert_eq!(
            (s.acc, s.carry, s.halted),
            (0, false, true),
            "{name}: ACC/CY/halt"
        );
    }
}

/// PF46 section 10.3 prints G1's image as a flat hex string; the compiler must still
/// produce exactly that.
#[test]
fn g1_image_matches_the_hex_printed_in_pf46() {
    let a = nib_compiler::compile_source(CASES[0].1).unwrap();
    let flat: String = a.binary.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(flat, "500301d5b2d7b3f1a283b4c0");
}

/// G5 and G5e differ only in the literal, and must take opposite arms.
#[test]
fn g5_takes_the_then_arm_and_g5e_the_else_arm() {
    let run = |src: &str| {
        let bin = nib_compiler::compile_source(src).unwrap().binary;
        let mut a = SimulatorOracle::new();
        let mut b = GateLevelOracle::new();
        let Verdict::Agree(r) = run_lockstep(&mut [&mut a, &mut b], &bin, 1000).unwrap() else {
            panic!()
        };
        r.final_state.regs[3]
    };
    assert_eq!(run(CASES[4].1), 9, "a == 3: then arm, b = 9");
    assert_eq!(run(CASES[5].1), 1, "a == 4: else arm, b = 1");
}
