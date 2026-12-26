//! Every `Defect` of spec section 10 is killed **at the first affected instruction**, on a
//! small directed program (the fuzz repeats the check on random ones).
//!
//! For each program the healthy model and the mutant run side by side to find the first step
//! `k` at which their compared state differs; the two oracles then run beside the mutant and
//! must first disagree with it at exactly `k`.

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{run_lockstep, ArchState, ExtState, GateMutable, Oracle, Verdict};
use ingot4x_isa::{Defect, IsaOracle};

/// (defect, program bytes placed at addresses, expected first affected step)
type Program = (Defect, &'static [(usize, u8)], u32);

const PROGRAMS: [Program; 16] = [
    // JUN 0x0FE; JCN 8,0x10 at 0x0FE: the next page (0x110), not this one (0x010).
    (
        Defect::PageFromOwnAddress,
        &[(0, 0x40), (1, 0xFE), (0xFE, 0x18), (0xFF, 0x10)],
        2,
    ),
    // LDM 15; XCH R0; INC R0 (wraps: the mutant sets cy).
    (
        Defect::IncChangesCarry,
        &[(0, 0xDF), (1, 0xB0), (2, 0x60)],
        3,
    ),
    // LDM 1; DCL; FIM P0,0; SRC P0; LDM 7; WRM (bank 1 lands in bank 0).
    (
        Defect::RamBanksAliased,
        &[
            (0, 0xD1),
            (1, 0xFD),
            (2, 0x20),
            (4, 0x21),
            (5, 0xD7),
            (6, 0xE0),
        ],
        6,
    ),
    // FIM P0,0; SRC P0; LDM 7; WR0.
    (
        Defect::StatusWritesMain,
        &[(0, 0x20), (2, 0x21), (3, 0xD7), (4, 0xE4)],
        4,
    ),
    // LDM 1; DCL; WMP.
    (
        Defect::WmpIgnoresBank,
        &[(0, 0xD1), (1, 0xFD), (2, 0xE1)],
        3,
    ),
    // FIM P0,0x25; SRC P0; LDM 1; DCL (the compared latch is now bank 1's); WRM.
    (
        Defect::SrcLatchSelectedOnly,
        &[
            (0, 0x20),
            (1, 0x25),
            (2, 0x21),
            (3, 0xD1),
            (4, 0xFD),
            (5, 0xE0),
        ],
        4,
    ),
    // FIM P0,0x25; SRC P0; LDM 9; WRM; FIM P1,0x31; SRC P1 (the mutant writes 0 at 0x25).
    (
        Defect::SrcDecodedAsWrm,
        &[
            (0, 0x20),
            (1, 0x25),
            (2, 0x21),
            (3, 0xD9),
            (4, 0xE0),
            (5, 0x22),
            (6, 0x31),
            (7, 0x23),
        ],
        6,
    ),
    // STC; DAA.
    (Defect::DaaClearsCarry, &[(0, 0xFA), (1, 0xFB)], 2),
    // Three nested JMS: the third push overwrites slot 0 of a two-slot stack.
    (
        Defect::TwoSlotStack,
        &[
            (0, 0x50),
            (1, 0x02),
            (2, 0x50),
            (3, 0x04),
            (4, 0x50),
            (5, 0x06),
        ],
        2,
    ),
    // LDM 5; SUB R0.
    (Defect::SubCarryInNotInverted, &[(0, 0xD5), (1, 0x90)], 2),
    // LDM 5; DAC.
    (Defect::DacCarry, &[(0, 0xD5), (1, 0xF8)], 2),
    // LDM 8; KBP.
    (Defect::KbpWrongEntry, &[(0, 0xD8), (1, 0xFC)], 2),
    // JMS 2.
    (Defect::JmsPushesPcPlus1, &[(0, 0x50), (1, 0x02)], 1),
    // LDM 15; XCH R0; ISZ R0,6 (new value 0: falls through).
    (
        Defect::IszBranchesOnOldValue,
        &[(0, 0xDF), (1, 0xB0), (2, 0x70), (3, 0x06)],
        3,
    ),
    // FIN P0 reads ROM[0] = 0x30, so R0:R1 becomes 0x30; the mutant reads ROM[0x30].
    (Defect::FinUsesNewR0R1, &[(0, 0x30), (0x30, 0x77)], 1),
    // LDM 2; DCL (bank 2, not acc[3:1] = 1).
    (Defect::DclStoresWrongBits, &[(0, 0xD2), (1, 0xFD)], 2),
];

fn rom_of(bytes: &[(usize, u8)]) -> Vec<u8> {
    let mut rom = vec![0u8; 4096];
    for &(a, b) in bytes {
        rom[a] = b;
    }
    rom
}

/// What the harness compares after a step.
fn observe(o: &dyn Oracle) -> (ArchState, ExtState) {
    (o.state().unwrap(), o.ext_state().unwrap())
}

fn mutant(defect: Defect) -> IsaOracle {
    let mut o = IsaOracle::new(12).unwrap();
    let index = Defect::ALL.iter().position(|&d| d == defect).unwrap();
    o.set_mutation(Some(index)).unwrap();
    o
}

#[test]
fn each_defect_is_caught_at_the_first_affected_instruction() {
    let mut covered = std::collections::BTreeSet::new();
    let mut pc_only = std::collections::BTreeSet::new();
    for (defect, bytes, expected_step) in PROGRAMS {
        covered.insert(defect.label());
        let rom = rom_of(bytes);
        let mut healthy = IsaOracle::new(12).unwrap();
        let mut broken = mutant(defect);
        let mut sim = SimulatorOracle::new();
        let mut gate = GateLevelOracle::new();
        let mut oracles: [&mut dyn Oracle; 4] = [&mut healthy, &mut broken, &mut sim, &mut gate];
        for o in &mut oracles {
            o.reset();
            o.load(&rom).unwrap();
        }
        let mut found = None;
        for step in 1..=16u32 {
            for o in &mut oracles {
                o.step().unwrap();
            }
            let [h, m, s, g] = [0, 1, 2, 3].map(|i| observe(&*oracles[i]));
            assert_eq!((h, s), (s, g), "{}: healthy vs oracles", defect.label());
            let affected = m != h;
            let detected = m != g;
            assert_eq!(affected, detected, "{}", defect.label());
            if affected {
                // Is `pc` the only thing the mutant got wrong?
                let mut same_pc = m;
                same_pc.0.pc = h.0.pc;
                if same_pc == h {
                    pc_only.insert(defect.label());
                }
                found = Some(step);
                break;
            }
        }
        println!(
            "defect {:<24} first affected step {found:?}",
            defect.label()
        );
        assert_eq!(found, Some(expected_step), "{}", defect.label());

        // And `run_lockstep` reports it. Its tuple holds the PC *before* a step, so a
        // PC-only difference shows exactly one row later; anything else shows at once.
        let mut broken = mutant(defect);
        let mut sim = SimulatorOracle::new();
        let mut gate = GateLevelOracle::new();
        let verdict = run_lockstep(
            &mut [&mut sim, &mut gate, &mut broken],
            &rom,
            u64::from(expected_step) + 1,
        )
        .unwrap();
        let Verdict::Diverged(d) = verdict else {
            panic!("{}: not killed", defect.label())
        };
        let row_delay = u64::from(pc_only.contains(defect.label()));
        assert_eq!(
            d.step,
            u64::from(expected_step) + row_delay,
            "{}",
            defect.label()
        );
        assert!(d.disagreeing.iter().any(|n| n.starts_with("ingot4x")));
    }
    assert_eq!(
        pc_only.into_iter().collect::<Vec<_>>(),
        ["IszBranchesOnOldValue", "PageFromOwnAddress"],
        "the defects allowed to show one row late"
    );
    assert_eq!(
        covered.len(),
        Defect::ALL.len(),
        "every defect has a program"
    );
}
