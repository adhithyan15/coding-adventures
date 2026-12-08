//! Lock-step of the step function against both 4004 oracles, one instruction at a time:
//! **exhaustive over each instruction's footprint**, the rest of the state sampled from a
//! seeded RNG, plus at least 10 000 random full states per opcode class against the behavioural
//! simulator (the gate-level oracle is ~13x slower to put in a state, so it gets a smaller
//! random sample; see the README timing table).
//!
//! The model is evaluated 64 cases at a time (`step_cases`), the oracles one case at a time.

mod common;
use common::*;
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::{step_cases, Case};
use ingot4_isa::opcodes::length;
use ingot4_isa::Isa;

/// Which oracle to ask.
enum Who {
    Sim(SimDriver),
    Gate(GateDriver),
}

impl Who {
    fn name(&self) -> &'static str {
        match self {
            Who::Sim(_) => "intel4004-simulator",
            Who::Gate(_) => "intel4004-gatelevel",
        }
    }
    fn step(&mut self, c: &Case) -> Option<ArchState> {
        match self {
            Who::Sim(s) => s.step(c),
            Who::Gate(g) => g.step(c),
        }
    }
}

/// Compare the model with an oracle on `cases`. Returns `(compared, refused)`.
fn compare(w: usize, who: &mut Who, cases: &[Case], what: &str) -> (usize, usize) {
    let isa = Isa::new(w).unwrap();
    let model = step_cases(&isa, cases, None).unwrap();
    let (mut compared, mut refused) = (0, 0);
    for (c, (m, used)) in cases.iter().zip(&model) {
        assert_eq!(
            *used,
            length(c.byte0),
            "{what}: consumed for {:#04x}",
            c.byte0
        );
        let Some(o) = who.step(c) else {
            refused += 1;
            continue;
        };
        compared += 1;
        assert_eq!(
            mask_state(o, w),
            *m,
            "{what} W={w}: model disagrees with {} on byte0={:#04x} byte1={:#04x}\n  before: {:?}",
            who.name(),
            c.byte0,
            c.byte1,
            c.state
        );
    }
    (compared, refused)
}

/// Run part `part.0` of `part.1` of a class's footprint (the big ones are split so the
/// slow gate-level oracle's work spreads over the test threads).
fn run_footprint(
    class: &str,
    w: usize,
    full_r: bool,
    gate: bool,
    seed: u64,
    part: (usize, usize),
) -> usize {
    let mut rng = Rng(seed);
    let all = footprint_cases(class, w, full_r, &mut rng);
    let cases = &all[all.len() * part.0 / part.1..all.len() * (part.0 + 1) / part.1];
    let mut who = if gate {
        Who::Gate(GateDriver::new())
    } else {
        Who::Sim(SimDriver::new())
    };
    let (compared, refused) = compare(w, &mut who, cases, &format!("{class} footprint"));
    // The oracles refuse only an instruction that would fetch past their 4 KiB ROM.
    assert_eq!(
        refused, 0,
        "{class}: an oracle refused a defined instruction"
    );
    compared
}

// ---- exhaustive footprint vs the simulator: every r, both widths -------------------------

macro_rules! footprint_sim {
    ($($name:ident: $class:literal),* $(,)?) => {$(
        #[test]
        fn $name() {
            let n12 = run_footprint($class, 12, true, false, 0x1000 + class_seed($class), (0, 1));
            let n8 = run_footprint($class, 8, true, false, 0x2000 + class_seed($class), (0, 1));
            assert!(n12 > 0 && n8 > 0);
        }
    )*};
}
footprint_sim! {
    sim_footprint_nop: "NOP", sim_footprint_hlt: "HLT", sim_footprint_jcn: "JCN",
    sim_footprint_fim: "FIM", sim_footprint_jun: "JUN", sim_footprint_jms: "JMS",
    sim_footprint_add: "ADD", sim_footprint_sub: "SUB", sim_footprint_ld: "LD",
    sim_footprint_xch: "XCH", sim_footprint_bbl: "BBL", sim_footprint_ldm: "LDM",
    sim_footprint_clb: "CLB", sim_footprint_clc: "CLC", sim_footprint_iac: "IAC",
    sim_footprint_cmc: "CMC", sim_footprint_cma: "CMA", sim_footprint_ral: "RAL",
    sim_footprint_rar: "RAR", sim_footprint_tcc: "TCC", sim_footprint_tcs: "TCS",
}

// ---- exhaustive footprint vs the gate-level oracle (r cycles), W = 12 --------------------

macro_rules! footprint_gate {
    ($($name:ident: $class:literal $(, $part:expr)?);* $(;)?) => {$(
        #[test]
        fn $name() {
            let part = footprint_gate!(@part $($part)?);
            // The seed depends on the class only, so the parts of one class are slices of one list.
            let seed = 0x3000 + class_seed($class);
            assert!(run_footprint($class, 12, false, true, seed, part) > 0);
        }
    )*};
    (@part $p:expr) => { $p };
    (@part) => { (0, 1) };
}
footprint_gate! {
    gate_footprint_nop: "NOP"; gate_footprint_hlt: "HLT"; gate_footprint_jcn_a: "JCN", (0, 2);
    gate_footprint_jcn_b: "JCN", (1, 2);
    gate_footprint_fim: "FIM"; gate_footprint_jun_a: "JUN", (0, 2); gate_footprint_jun_b: "JUN", (1, 2);
    gate_footprint_jms_a: "JMS", (0, 2); gate_footprint_jms_b: "JMS", (1, 2);
    gate_footprint_add: "ADD"; gate_footprint_sub: "SUB"; gate_footprint_ld: "LD";
    gate_footprint_xch: "XCH"; gate_footprint_bbl: "BBL"; gate_footprint_ldm: "LDM";
    gate_footprint_clb: "CLB"; gate_footprint_clc: "CLC"; gate_footprint_iac: "IAC";
    gate_footprint_cmc: "CMC"; gate_footprint_cma: "CMA"; gate_footprint_ral: "RAL";
    gate_footprint_rar: "RAR"; gate_footprint_tcc: "TCC"; gate_footprint_tcs: "TCS";
}

// ---- sampled: random full states --------------------------------------------------------

/// Random full states per opcode class against the simulator (at least 10 000 each) at both widths.
const SIM_SAMPLES: usize = 10_000;
/// Random full states per opcode class against the gate-level oracle.
const GATE_SAMPLES: usize = 150;

#[test]
fn random_states_every_class_against_the_simulator() {
    let mut total = 0;
    for (k, (class, _)) in classes().iter().enumerate() {
        for w in [8usize, 12] {
            let mut rng = Rng(0xA000 + (k as u64) * 16 + w as u64);
            let cases = random_cases(class, w, SIM_SAMPLES, &mut rng);
            let mut who = Who::Sim(SimDriver::new());
            let (compared, refused) = compare(w, &mut who, &cases, &format!("{class} random"));
            assert_eq!(refused, 0, "{class}");
            total += compared;
        }
    }
    assert_eq!(total, 21 * 2 * SIM_SAMPLES);
}

macro_rules! random_gate {
    ($($name:ident: $range:expr),* $(,)?) => {$(
        #[test]
        fn $name() {
            let all = classes();
            for k in $range {
                let class = all[k].0;
                for (w, n) in [(12usize, GATE_SAMPLES), (8, GATE_SAMPLES / 2)] {
                    let mut rng = Rng(0xB000 + (k as u64) * 16 + w as u64);
                    let cases = random_cases(class, w, n, &mut rng);
                    let mut who = Who::Gate(GateDriver::new());
                    let (compared, refused) =
                        compare(w, &mut who, &cases, &format!("{class} random"));
                    assert_eq!((compared, refused), (n, 0), "{class}");
                }
            }
        }
    )*};
}
random_gate! {
    random_states_against_the_gate_level_a: 0..6,
    random_states_against_the_gate_level_b: 6..11,
    random_states_against_the_gate_level_c: 11..16,
    random_states_against_the_gate_level_d: 16..21,
}

// ---- the test of the test: a model with one rule broken is caught by the footprint run ----

#[test]
fn every_broken_rule_disagrees_with_the_simulator_on_some_footprint_case() {
    use ingot4_isa::Defect;
    let isa = Isa::new(12).unwrap();
    let mut sim = SimDriver::new();
    let mut rng = Rng(0xBAD);
    let mut cases = Vec::new();
    for (class, _) in classes() {
        cases.extend(footprint_cases(class, 12, true, &mut rng));
    }
    // The defects that live in undefined bytes and the halted machine are invisible to the
    // oracles by construction; `tests/netlist.rs` kills those.
    // The page-edge cases of JCN, where `JcnPageOfCurrent` differs, are in the footprint list
    // (EDGE_PCS); the jump-nibble cases of JUN/JMS expose `JumpDropsHighNibble`.
    let oracle: Vec<Option<ArchState>> = cases.iter().map(|c| sim.step(c)).collect();
    for defect in Defect::ALL
        .into_iter()
        .filter(|d| d.visible_to_the_oracles())
    {
        let broken = step_cases(&isa, &cases, Some(defect)).unwrap();
        let wrong = broken
            .iter()
            .zip(&oracle)
            .filter(|((m, _), o)| o.is_some_and(|o| mask_state(o, 12) != *m))
            .count();
        assert!(wrong > 0, "{} escaped the footprint run", defect.label());
        eprintln!(
            "{:<34} caught on {wrong} of {} cases",
            defect.label(),
            cases.len()
        );
    }
}
