//! The three-way lock-step: behavioural simulator, gate-level model, netlist.
//!
//! ```text
//!   intel4004-simulator --\
//!   intel4004-gatelevel ---+-- run_lockstep, every instruction, W = 8 and W = 12
//!   NetlistOracle ---------/        then the golden .expect.json final state
//! ```

mod common;

use common::*;
use cpu_lockstep::{ExtFieldSet, Run, Termination, Verdict};
use ingot4_oracles::stimulus::{random_program, random_program_in_page};
use ingot4_oracles::NetlistOracle;

/// The `steps` and `registers` of a golden program's `.expect.json`.
fn expected(name: &str) -> (u64, Vec<u8>) {
    let path = format!(
        "{}/../../../specs/data/ingot4/golden/{name}.expect.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let num = |key: &str| -> &str {
        let at = text.find(key).unwrap() + key.len();
        text[at..]
            .trim_start_matches([' ', ':'])
            .split([',', '\n'])
            .next()
            .unwrap()
    };
    let steps = num("\"steps\"").trim().parse().unwrap();
    let at = text.find("\"registers\": [").unwrap() + 14;
    let regs = text[at..text[at..].find(']').unwrap() + at]
        .split(',')
        .map(|r| r.trim().parse().unwrap())
        .collect();
    (steps, regs)
}

#[test]
fn every_golden_program_agrees_three_ways_at_both_widths() {
    for name in CORPUS {
        let image = golden(name);
        let (steps, regs) = expected(name);
        for w in [8usize, 12] {
            let verdict = three_way(w, &image, 5_000).unwrap();
            let Verdict::Agree(run) = verdict else {
                panic!("{name} W={w}: {}", verdict_text(&verdict));
            };
            assert_eq!(run.termination, Termination::Halted, "{name} W={w}");
            assert_eq!(run.steps, steps, "{name} W={w}: instruction count");
            assert_eq!(
                run.final_state.regs.to_vec(),
                regs,
                "{name} W={w}: registers"
            );
            assert!(run.final_state.halted && run.final_state.acc == 0 && !run.final_state.carry);
            assert_eq!(run.oracles.len(), 3);
            assert_ext_covered(&run);
            assert_eq!(run.oracles[2], format!("ingot4-netlist-w{w}"));
        }
    }
}

/// The two 4004 oracles vote on RAM, ports and selectors (the netlist has no RAM),
/// so a three-way agreement must have compared every field at every row.
fn assert_ext_covered(run: &Run) {
    run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
        .unwrap();
}

fn verdict_text(v: &Verdict) -> String {
    match v {
        Verdict::Diverged(d) => d.to_string(),
        Verdict::Agree(_) => "agree".to_string(),
    }
}

#[test]
fn the_netlist_reports_no_undefined_behaviour_on_the_corpus() {
    for name in CORPUS {
        for w in [8usize, 12] {
            let mut net = NetlistOracle::new(w).unwrap();
            let mut sim = cpu_lockstep::adapters::SimulatorOracle::new();
            let v = cpu_lockstep::run_lockstep(
                &mut [&mut sim as &mut dyn cpu_lockstep::Oracle, &mut net],
                &golden(name),
                5_000,
            )
            .unwrap();
            assert!(matches!(v, Verdict::Agree(_)), "{name} W={w}");
            assert!(
                net.undefined().is_empty(),
                "{name} W={w}: {:?}",
                net.undefined()
            );
            assert!(net.clocks() >= 1);
        }
    }
}

#[test]
fn seeded_random_valid_programs_agree_three_ways() {
    for seed in 0..60u64 {
        let body = 20 + (seed as usize % 41);
        // W = 8 needs the image below 256 bytes (page 0); W = 12 may use any page.
        for (w, rom) in [
            (8usize, random_program(seed, body)),
            (12, random_program_in_page(seed, body, seed as usize % 16)),
        ] {
            match three_way(w, &rom, 5_000).unwrap() {
                // Every fourth seed pops an empty stack and loops: bounded, not halted.
                Verdict::Agree(r) => {
                    assert_ext_covered(&r);
                    if seed % 4 == 3 {
                        assert!(r.steps > 0);
                    } else {
                        assert_eq!(r.termination, Termination::Halted, "seed {seed}");
                    }
                }
                d => panic!("seed {seed} W={w}: {}", verdict_text(&d)),
            }
        }
    }
}

/// A four-deep call chain, then returns: the fourth `JMS` overwrites the oldest
/// return address (PF46 section 5), so the returns never get back to the first
/// call site and the program loops in the innermost frames until the step bound.
/// The point is that every stack slot and the pointer match the oracles after every
/// instruction, under the `kit[(k+1)%3]` renumbering, through the wrap-around.
#[test]
fn a_four_deep_call_chain_wraps_the_stack_like_the_oracles() {
    let mut rom = vec![0u8; 0x80];
    rom[0..2].copy_from_slice(&[0x50, 0x20]); // JMS 0x20
    rom[2] = 0x01; // HLT: never reached, the first return address was overwritten
    for (at, next) in [(0x20, 0x30), (0x30, 0x40), (0x40, 0x50)] {
        rom[at..at + 2].copy_from_slice(&[0x50, next]); // JMS next
        rom[at + 2] = 0xC0 | (at as u8 >> 4); // BBL n
    }
    rom[0x50] = 0xD7; // LDM 7
    rom[0x51] = 0xC9; // BBL 9
    for w in [8usize, 12] {
        let Verdict::Agree(run) = three_way(w, &rom, 60).unwrap() else {
            panic!("W={w}");
        };
        assert_eq!(run.termination, Termination::BoundReached, "the wrap loops");
        assert_eq!(run.steps, 60);
        assert_ext_covered(&run);
    }
}

/// Without the renumbering the raw kit slots would not match: the harness's
/// normalisation is doing real work, not comparing equal things by accident.
#[test]
fn the_stack_renumbering_is_not_the_identity() {
    use ingot4_netlist::TopCpu;
    let rom = [0x50, 0x10, 0x00]; // JMS 0x10 (return address 2)
    let mut cpu = TopCpu::build(8).unwrap();
    cpu.retire(&rom).unwrap();
    let s = cpu.state();
    let oracle_view = s.oracle_stack();
    assert_ne!(
        s.stack, oracle_view,
        "kit slots {:?} vs oracle slots {:?}",
        s.stack, oracle_view
    );
    // ...and the adapter reports the oracle view.
    let mut net = NetlistOracle::new(8).unwrap();
    cpu_lockstep::Oracle::load(&mut net, &rom).unwrap();
    cpu_lockstep::Oracle::step(&mut net).unwrap();
    let a = cpu_lockstep::Oracle::state(&net).unwrap();
    assert_eq!(a.stack, oracle_view);
    assert_eq!(a.stack_ptr, s.stack_ptr);
}
