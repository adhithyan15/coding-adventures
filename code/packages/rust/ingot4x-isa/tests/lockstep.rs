//! The model joins `cpu_lockstep::run_lockstep` as a third machine: the golden programs
//! G1-G7, G5e and U1 land on their recorded final states, the extended state is compared on
//! every row, and the three cases at the top of the address space (spec section 9.1) are
//! pinned.

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{
    mutation_sweep, run_lockstep, ExtFieldSet, GateMutable, Oracle, Termination, Verdict,
};
use ingot4x_isa::{Defect, IsaOracle, PcModulo4096};

/// (name, committed expect.json, image bytes, steps, final pc, non-zero registers)
type Golden = (
    &'static str,
    &'static str,
    usize,
    u64,
    &'static [(usize, u8)],
);

const GOLDEN: [Golden; 9] = [
    (
        "G1",
        include_str!("../../../../specs/data/ingot4/golden/G1.expect.json"),
        12,
        11,
        &[(2, 5), (3, 7), (4, 12)],
    ),
    (
        "G2",
        include_str!("../../../../specs/data/ingot4/golden/G2.expect.json"),
        32,
        31,
        &[(3, 1), (4, 1), (5, 2), (6, 3), (7, 5), (8, 8), (9, 13)],
    ),
    (
        "G3",
        include_str!("../../../../specs/data/ingot4/golden/G3.expect.json"),
        18,
        15,
        &[(1, 6), (2, 6)],
    ),
    (
        "G4",
        include_str!("../../../../specs/data/ingot4/golden/G4.expect.json"),
        8,
        5,
        &[(2, 1), (3, 11)],
    ),
    (
        "G5",
        include_str!("../../../../specs/data/ingot4/golden/G5.expect.json"),
        26,
        21,
        &[(2, 3), (3, 9), (4, 1), (5, 3)],
    ),
    (
        "G5e",
        include_str!("../../../../specs/data/ingot4/golden/G5e.expect.json"),
        26,
        20,
        &[(2, 4), (3, 1), (5, 3)],
    ),
    (
        "G6",
        include_str!("../../../../specs/data/ingot4/golden/G6.expect.json"),
        41,
        101,
        &[(1, 12), (2, 12), (3, 12), (4, 4), (5, 4)],
    ),
    (
        "G7",
        include_str!("../../../../specs/data/ingot4/golden/G7.expect.json"),
        37,
        180,
        &[(1, 1), (2, 13), (3, 5), (4, 7), (5, 7)],
    ),
    (
        "U1",
        include_str!("../../../../specs/data/ingot4/golden/U1.expect.json"),
        15,
        15,
        &[(2, 9), (3, 2), (4, 1), (5, 1)],
    ),
];

/// The `"image"` field of a committed `expect.json`, as bytes.
fn image(expect_json: &str) -> Vec<u8> {
    const KEY: &str = "\"image\": \"";
    let start = expect_json.find(KEY).expect("an image field") + KEY.len();
    let hex = &expect_json[start..start + expect_json[start..].find('"').expect("closing quote")];
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("hex digit"))
        .collect()
}

#[test]
fn golden_programs_agree_three_ways_with_every_extended_field_compared() {
    for (name, expect, bytes, steps, regs) in GOLDEN {
        let image = image(expect);
        assert_eq!(image.len(), bytes, "{name}");
        for w in [12, 8] {
            let mut sim = SimulatorOracle::new();
            let mut gate = GateLevelOracle::new();
            let mut model = IsaOracle::new(w).unwrap();
            let verdict =
                run_lockstep(&mut [&mut sim, &mut gate, &mut model], &image, 10_000).unwrap();
            let Verdict::Agree(run) = verdict else {
                panic!("{name} W={w}: {verdict:?}")
            };
            assert_eq!(run.termination, Termination::Halted, "{name}");
            assert_eq!(run.steps, steps, "{name}");
            run.require_ext_compared(ExtFieldSet::ALL, steps + 1)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let mut expected = [0u8; 16];
            for &(i, v) in regs {
                expected[i] = v;
            }
            let s = run.final_state;
            assert_eq!(s.regs, expected, "{name}");
            assert_eq!((s.acc, s.carry, s.halted), (0, false, true), "{name}");
        }
    }
}

/// Every RAM, status, port, `DCL` and `SRC` instruction, on a bank other than 0.
const ALL_MEMORY_OPS: [u8; 29] = [
    0x20, 0x25, 0xD1, 0xFD, 0x21, 0xD9, 0xE0, 0xE1, 0xD3, 0xE2, 0xD4, 0xE4, 0xD5, 0xE5, 0xD6, 0xE6,
    0xD7, 0xE7, 0xF0, 0xE9, 0xEB, 0xE8, 0xEA, 0xEC, 0xED, 0xEE, 0xEF, 0xE3, 0x01,
];

#[test]
fn every_memory_instruction_agrees_with_extended_state_compared() {
    let mut sim = SimulatorOracle::new();
    let mut gate = GateLevelOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let run = run_lockstep(&mut [&mut sim, &mut gate, &mut model], &ALL_MEMORY_OPS, 100)
        .unwrap()
        .into_agreement()
        .unwrap();
    run.require_halted().unwrap();
    run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
        .unwrap();
    assert_eq!(model.ext_claims(), ExtFieldSet::ALL);
}

/// A 4 KiB image: `JUN 0xFFF` at 0, then `last` at `0xFFF` (and `first_two` overrides).
fn top_program(last: u8) -> Vec<u8> {
    let mut rom = vec![0u8; 4096];
    rom[0] = 0x4F; // JUN 0xFFF
    rom[1] = 0xFF;
    rom[0xFFF] = last;
    rom
}

#[test]
fn an_instruction_ending_at_0xfff_is_voted_by_all_with_pc_modulo_4096() {
    let rom = top_program(0xD5); // LDM 5 at 0xFFF
                                 // Without the modulo the behavioural oracle's 0x1000 differs from the model's 0.
    let mut sim = SimulatorOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let verdict = run_lockstep(&mut [&mut sim, &mut model], &rom, 2).unwrap();
    assert!(matches!(verdict, Verdict::Diverged(_)));
    let mut sim = PcModulo4096(SimulatorOracle::new());
    let mut gate = GateLevelOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let run = run_lockstep(&mut [&mut sim, &mut gate, &mut model], &rom, 2)
        .unwrap()
        .into_agreement()
        .unwrap();
    assert_eq!((run.final_state.pc, run.final_state.acc), (0, 5));
    run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
        .unwrap();
    assert_eq!(sim.name(), "intel4004-simulator");
    assert_eq!(sim.ext_claims(), ExtFieldSet::ALL);
}

#[test]
fn the_next_fetch_at_0x000_is_gate_level_only() {
    let rom = top_program(0xD5);
    // The behavioural oracle refuses the third instruction: a "step" divergence, never
    // "agree".
    let mut sim = PcModulo4096(SimulatorOracle::new());
    let mut gate = GateLevelOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let verdict = run_lockstep(&mut [&mut sim, &mut gate, &mut model], &rom, 3).unwrap();
    let Verdict::Diverged(d) = verdict else {
        panic!("the behavioural oracle cannot vote")
    };
    assert_eq!((d.step, d.fields[0].field.as_str()), (3, "step"));
    assert_eq!(d.disagreeing, ["intel4004-simulator"]);
    // The gate-level oracle alone carries on.
    let mut gate = GateLevelOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let run = run_lockstep(&mut [&mut gate, &mut model], &rom, 3)
        .unwrap()
        .into_agreement()
        .unwrap();
    run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
        .unwrap();
}

#[test]
fn a_two_byte_instruction_at_0xfff_is_model_only() {
    let rom = top_program(0x40); // JUN at 0xFFF, truncated for the oracles
    let mut sim = PcModulo4096(SimulatorOracle::new());
    let mut gate = GateLevelOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let verdict = run_lockstep(&mut [&mut sim, &mut gate, &mut model], &rom, 2).unwrap();
    let Verdict::Diverged(d) = verdict else {
        panic!("no oracle votes on a truncated instruction")
    };
    assert_eq!((d.step, d.fields[0].field.as_str()), (2, "step"));
}

/// `GateMutable` over [`Defect`], through `cpu-lockstep`'s own sweep.
#[test]
fn the_mutation_sweep_kills_the_memory_defects_it_can_reach() {
    let mut sim = SimulatorOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    assert_eq!(model.mutation_count(), Defect::ALL.len());
    assert!(model.mutation_label(0).is_some() && model.mutation_label(99).is_none());
    assert!(model.set_mutation(Some(99)).is_err());
    let outcome = mutation_sweep(&mut sim, &mut model, &ALL_MEMORY_OPS, 100).unwrap();
    assert!(model.active_mutation().is_none());
    for d in [
        Defect::RamBanksAliased,
        Defect::StatusWritesMain,
        Defect::WmpIgnoresBank,
    ] {
        assert!(
            outcome
                .iter()
                .find(|o| o.label == d.label())
                .is_some_and(|o| o.killed()),
            "{} survived: {outcome:?}",
            d.label()
        );
    }
}

/// Finding F17: a fourth nested `JMS` overwrites the oldest return address. Published silicon
/// differs; the two oracles agree with each other (and the fuzz can therefore never report
/// it), so it is pinned here.
#[test]
fn a_fourth_nested_call_loses_the_oldest_return_address() {
    let mut rom = vec![0u8; 0x41];
    for (at, target) in [(0x00, 0x10), (0x10, 0x20), (0x20, 0x30), (0x30, 0x40)] {
        rom[at] = 0x50;
        rom[at + 1] = target;
    }
    for at in [0x40, 0x32, 0x22, 0x12] {
        rom[at] = 0xC0; // BBL 0
    }
    let mut sim = SimulatorOracle::new();
    let mut gate = GateLevelOracle::new();
    let mut model = IsaOracle::new(12).unwrap();
    let run = run_lockstep(&mut [&mut sim, &mut gate, &mut model], &rom, 8)
        .unwrap()
        .into_agreement()
        .unwrap();
    run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
        .unwrap();
    // The fourth return goes to 0x032 again, not to 0x002.
    assert_eq!((run.steps, run.final_state.pc), (8, 0x032));
}
