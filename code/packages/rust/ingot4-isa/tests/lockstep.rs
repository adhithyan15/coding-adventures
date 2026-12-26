//! The model as a third machine in `cpu_lockstep::run_lockstep`, next to the two 4004 oracles.
//!
//! * The golden corpus G1-G7, G5e and U1 (`code/specs/data/ingot4/golden`): the model alone
//!   reaches the recorded final state, and all three machines agree step by step.
//! * Random programs: seeded, defined opcodes only, at both widths.
//! * The test of the test: every deliberately broken rule is killed by `mutation_sweep`.

mod common;
use common::Rng;
use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::ExtFieldSet;
use cpu_lockstep::{
    mutation_sweep, run_lockstep, ArchState, LockstepError, Oracle, Termination, Verdict,
};
use ingot4_isa::{Defect, IsaOracle};

/// `(name, hex image, expect.json)` for each golden program.
macro_rules! golden {
    ($($n:literal),*) => {
        [$((
            $n,
            include_str!(concat!("../../../../specs/data/ingot4/golden/", $n, ".hex")),
            include_str!(concat!("../../../../specs/data/ingot4/golden/", $n, ".expect.json")),
        )),*]
    };
}
const GOLDEN: [(&str, &str, &str); 9] =
    golden!("G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7", "U1");

/// Parse an Intel HEX file (data records only; the end-of-file record stops it) into the image.
/// Also checks every record's checksum.
fn ihex(text: &str) -> Vec<u8> {
    let mut image = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let raw: Vec<u8> = (1..line.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(line.as_bytes()[0], b':');
        assert_eq!(
            raw.iter().fold(0u8, |a, b| a.wrapping_add(*b)),
            0,
            "checksum"
        );
        let (len, addr, kind) = (
            usize::from(raw[0]),
            usize::from(raw[1]) << 8 | usize::from(raw[2]),
            raw[3],
        );
        match kind {
            0 => {
                assert_eq!(addr, image.len(), "records are contiguous from 0");
                image.extend_from_slice(&raw[4..4 + len]);
            }
            1 => break,
            other => panic!("record type {other}"),
        }
    }
    image
}

fn unhex(s: &str) -> Vec<u8> {
    ihex(s)
}

/// The `"image"` string of an expect.json, as bytes.
fn json_image(json: &str) -> Vec<u8> {
    let at = json.find("\"image\":").unwrap();
    let q1 = json[at + 8..].find('"').unwrap() + at + 8;
    let q2 = json[q1 + 1..].find('"').unwrap() + q1 + 1;
    let h = &json[q1 + 1..q2];
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// The number after `"key":` in a flat JSON object.
fn json_num(json: &str, key: &str) -> u64 {
    let at = json.find(&format!("\"{key}\":")).unwrap() + key.len() + 3;
    json[at..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

fn json_regs(json: &str) -> Vec<u8> {
    let at = json.find("\"registers\":").unwrap();
    let open = json[at..].find('[').unwrap() + at;
    let close = json[open..].find(']').unwrap() + open;
    json[open + 1..close]
        .split(',')
        .map(|n| n.trim().parse().unwrap())
        .collect()
}

#[test]
fn the_model_alone_reaches_every_recorded_final_state() {
    for w in [8usize, 12] {
        for (name, hex, expect) in GOLDEN {
            assert_eq!(
                unhex(hex),
                json_image(expect),
                "{name}: .hex and .expect.json agree"
            );
            let mut m = IsaOracle::new(w).unwrap();
            m.reset();
            m.load(&unhex(hex)).unwrap();
            let mut steps = 0u64;
            while !m.state().unwrap().halted {
                m.step().unwrap_or_else(|e| panic!("{name}: {e}"));
                steps += 1;
                assert!(steps < 100_000, "{name} does not halt");
            }
            let s = m.state().unwrap();
            assert_eq!(steps, json_num(expect, "steps"), "{name} W={w} steps");
            assert_eq!(u64::from(s.acc), json_num(expect, "acc"), "{name} acc");
            assert_eq!(
                u64::from(s.carry),
                json_num(expect, "carry"),
                "{name} carry"
            );
            assert_eq!(u64::from(s.pc), json_num(expect, "pc"), "{name} pc");
            assert_eq!(s.regs.to_vec(), json_regs(expect), "{name} registers");
            assert!(m.undefined().is_empty() && !m.wrapped(), "{name}");
        }
    }
}

#[test]
fn the_model_agrees_with_both_oracles_step_by_step_on_the_corpus() {
    for w in [8usize, 12] {
        for (name, hex, expect) in GOLDEN {
            let mut sim = SimulatorOracle::new();
            let mut gate = GateLevelOracle::new();
            let mut model = IsaOracle::new(w).unwrap();
            let verdict =
                run_lockstep(&mut [&mut sim, &mut gate, &mut model], &unhex(hex), 100_000).unwrap();
            let run = match verdict {
                Verdict::Agree(run) => run,
                Verdict::Diverged(d) => panic!("{name} W={w}: {d}"),
            };
            assert_eq!(run.termination, Termination::Halted, "{name}");
            assert_eq!(run.steps, json_num(expect, "steps"), "{name}");
            assert_eq!(run.oracles.len(), 3);
            // The two 4004 oracles vote on RAM, ports and selectors; hold them to it.
            run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
                .unwrap_or_else(|e| panic!("{name} W={w}: {e}"));
        }
    }
}

// ----------------------------------------------------------------- random programs --

/// The 163 first bytes that are defined opcodes, minus `HLT` (so a run is not cut short).
fn defined_bytes() -> Vec<u8> {
    (0..=255u8)
        .filter(|&b| ingot4_isa::opcodes::decode(b).is_some() && b != 0x01)
        .collect()
}

/// A random program of `size` bytes: defined opcodes only, `HLT` in the last two bytes (so
/// that neither oracle fetches off the end of its ROM). At width 8 every `JUN`/`JMS` target
/// has a zero high nibble, so the 4004 oracles (which keep all 12 bits) stay inside the image.
fn random_program(rng: &mut Rng, size: usize, w: usize) -> Vec<u8> {
    let pool = defined_bytes();
    let mut p: Vec<u8> = (0..size)
        .map(|_| pool[rng.below(pool.len() as u64) as usize])
        .collect();
    if w == 8 {
        for b in &mut p {
            if matches!(*b & 0xF0, 0x40 | 0x50) {
                *b &= 0xF0;
            }
        }
    }
    p[size - 2] = 0x01;
    p[size - 1] = 0x01;
    p
}

fn lockstep_random(w: usize, size: usize, seeds: std::ops::Range<u64>, bound: u64) -> u64 {
    let mut total = 0;
    for seed in seeds {
        let mut rng = Rng(seed * 0x9E37 + w as u64);
        let prog = random_program(&mut rng, size, w);
        let mut sim = SimulatorOracle::new();
        let mut gate = GateLevelOracle::new();
        let mut model = IsaOracle::new(w).unwrap();
        match run_lockstep(&mut [&mut sim, &mut gate, &mut model], &prog, bound).unwrap() {
            Verdict::Agree(run) => {
                run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
                    .unwrap_or_else(|e| panic!("seed {seed} W={w}: {e}"));
                total += run.steps;
            }
            Verdict::Diverged(d) => panic!("seed {seed} W={w}: {d}"),
        }
    }
    total
}

#[test]
fn random_programs_agree_three_ways_at_w12() {
    assert!(lockstep_random(12, 4096, 0..5, 1000) > 4_000);
}

#[test]
fn random_programs_agree_three_ways_at_w8() {
    assert!(lockstep_random(8, 256, 0..5, 1000) > 4_000);
}

// ------------------------------------------------------------------- the model's ROM --

#[test]
fn undefined_and_halted_and_oversized_are_reported_not_hidden() {
    let mut m = IsaOracle::new(8).unwrap();
    assert!(m.load(&[0u8; 257]).is_err());
    m.reset();
    // 0x6F (INC R15 on a 4004) is undefined here: executed as a NOP, then reported.
    m.load(&[0x6F, 0x01]).unwrap();
    assert!(m.step().is_err());
    assert_eq!(m.undefined(), &[(0, 0x6F)]);
    assert_eq!(m.state().unwrap().pc, 1);
    assert_eq!(m.step().unwrap().mnemonic, "HLT");
    assert!(m.step().is_err()); // halted
}

#[test]
fn the_undefined_list_is_bounded_and_wrap_is_noticed() {
    let mut m = IsaOracle::new(8).unwrap();
    m.load(&[0xFF; 256]).unwrap();
    for _ in 0..300 {
        let _ = m.step();
    }
    assert_eq!(m.undefined().len(), ingot4_isa::oracle::MAX_UNDEFINED);
    assert!(m.wrapped(), "falling off the end of a 256-byte space wraps");
    assert_eq!(m.width(), 8);
    assert_eq!(m.name(), "ingot4-isa-w8");
}

#[test]
fn a_jump_to_the_last_address_is_not_a_wrap() {
    let mut m = IsaOracle::new(8).unwrap();
    // JUN 0x000 at 0: no fall-through past the end.
    m.load(&[0x40, 0x00]).unwrap();
    m.step().unwrap();
    assert!(!m.wrapped());
}

#[test]
fn the_test_pin_is_live_in_the_model() {
    // JCN 1,3 jumps when TEST is asserted: addresses 0,1 = JCN; 2 = HLT; 3 = HLT (target).
    let prog = [0x11, 0x03, 0x01, 0x01];
    for (test, pc) in [(false, 2), (true, 3)] {
        let mut m = IsaOracle::new(8).unwrap();
        m.set_test(test);
        m.load(&prog).unwrap();
        m.step().unwrap();
        assert_eq!(m.state().unwrap().pc, pc, "test = {test}");
    }
}

#[test]
fn bad_width_is_refused() {
    assert!(IsaOracle::new(7).is_err());
    assert!(IsaOracle::new(13).is_err());
}

// ----------------------------------------------------------- the test of the test --

/// A program that uses every defined opcode in a way that exposes each broken rule: carries
/// in and out, every `JCN` condition, a call and return, a jump across a page boundary.
fn probe_program() -> Vec<u8> {
    let mut body: Vec<u8> = Vec::new();
    // Registers: FIM P0,0x9F  P1,0x35   (R0=9 R1=15 R2=3 R3=5)
    body.extend([0x20, 0x9F, 0x22, 0x35]);
    body.extend([0xF1, 0xD9, 0x81]); // CLC; LDM 9; ADD R1: 9 + 15 = 24 -> acc 8, cy 1
    body.push(0x80); // ADD R0 with carry in: 8 + 9 + 1 = 18 -> acc 2, cy 1
    body.push(0x92); // SUB R2 with cy=1 (no borrow in): 2 - 3 -> acc 15, cy 0
    body.push(0x93); // SUB R3 with cy=0 (borrow in)
    body.extend([0xF3, 0xF3, 0xF3]); // CMC three times
    body.extend([0xDF, 0xF2, 0xF9]); // LDM 15; IAC -> acc 0, cy 1; TCS with cy=1 -> acc 10
    body.extend([0xF5, 0xF5, 0xF6, 0xF6]); // RAL RAL RAR RAR
    body.extend([0xF7, 0xF9, 0xF4, 0xF0]); // TCC TCS CMA CLB
    body.extend([0xD5, 0xB4, 0xB4]); // LDM 5; XCH R4; XCH R4
                                     // Carry observed through TCC (acc <- cy): CMC CLB TCC (CLB must clear cy), CMC CLC TCC
                                     // (CLC must), CMC TCC TCC (TCC must clear cy: the second reads 0).
    body.extend([0xF3, 0xF0, 0xF7, 0xF3, 0xF1, 0xF7, 0xF3, 0xF7, 0xF7]);
    // JCN with each condition, for acc zero and nonzero, cy clear and set. Each jump skips one
    // `LDM`, so the taken and not-taken outcomes leave different accumulators.
    for (acc, cy) in [(5u8, false), (5, true), (0, false), (0, true)] {
        body.extend([0xD0 | acc, 0xF1]); // LDM acc; CLC
        if cy {
            body.push(0xF3); // CMC
        }
        for cond in [0x1, 0x2, 0x4, 0x6, 0x8, 0x9, 0xA, 0xC, 0xE] {
            let skip = body.len() + 3;
            body.extend([0x10 | cond, skip as u8, 0xD0 | (cond & 0xF)]);
        }
    }
    // JMS to a subroutine that returns, then a long jump to the page-crossing JCN.
    body.extend([0x51, 0xC0]); // JMS 0x1C0 (page 1)
    body.extend([0x40, 0xFE]); // JUN 0x0FE
    assert!(body.len() < 0xFE);
    let mut p = vec![0u8; 0x300];
    p[..body.len()].copy_from_slice(&body);
    p[0x1C0..0x1C2].copy_from_slice(&[0xC7, 0x01]); // 0x1C0: BBL 7
                                                    // At 0xFE a JCN (acc != 0): the page of the NEXT instruction is page 1, so the target is 0x110.
    p[0xFE..0x100].copy_from_slice(&[0x1C, 0x10]);
    p[0x100] = 0x01; // not taken: HLT
    p[0x110..0x112].copy_from_slice(&[0x40, 0x01]); // JUN 0x001: back to page 0
    p
}

#[test]
fn every_broken_rule_is_killed_by_the_lockstep() {
    let mut killed = vec![false; Defect::ALL.len()];
    let mut programs = vec![probe_program()];
    for (_, hex, _) in GOLDEN {
        programs.push(unhex(hex));
    }
    let mut rng = Rng(77);
    for _ in 0..2 {
        programs.push(random_program(&mut rng, 4096, 12));
    }
    for prog in &programs {
        let mut reference = SimulatorOracle::new();
        let mut mutant = IsaOracle::new(12).unwrap();
        let outcomes = mutation_sweep(&mut reference, &mut mutant, prog, 1500).unwrap();
        assert_eq!(outcomes.len(), Defect::ALL.len());
        for o in outcomes {
            assert_eq!(o.label, Defect::ALL[o.index].label());
            killed[o.index] |= o.killed();
        }
    }
    for (i, k) in killed.iter().enumerate() {
        if !Defect::ALL[i].visible_to_the_oracles() {
            continue; // killed by tests/netlist.rs
        }
        assert!(
            k,
            "the lock-step did not notice: {}",
            Defect::ALL[i].label()
        );
    }
}

#[test]
fn the_sweep_refuses_a_healthy_model_that_already_disagrees() {
    // Reference = the model with a rule broken, mutant = healthy: baseline diverges.
    let mut broken = IsaOracle::new(12).unwrap();
    cpu_lockstep::GateMutable::set_mutation(&mut broken, Some(0)).unwrap();
    let mut healthy = IsaOracle::new(12).unwrap();
    let err = mutation_sweep(&mut broken, &mut healthy, &probe_program(), 3000).unwrap_err();
    assert!(matches!(err, LockstepError::BaselineDiverged { .. }));
}

#[test]
fn mutation_interface_edges() {
    use cpu_lockstep::GateMutable;
    let mut m = IsaOracle::new(8).unwrap();
    let n = Defect::ALL.len();
    assert_eq!(m.mutation_count(), n);
    assert!(m.mutation_label(n).is_none());
    assert!(m.set_mutation(Some(n)).is_err());
    assert_eq!(m.active_mutation(), None);
    m.set_mutation(Some(3)).unwrap();
    m.reset();
    assert_eq!(m.active_mutation(), Some(3));
    m.set_mutation(None).unwrap();
    assert_eq!(m.active_mutation(), None);
}

/// A tiny check that the harness really compares the model's *state*: a one-bit lie in `acc`
/// is a divergence at the first step.
#[test]
fn a_lying_model_is_a_divergence_at_the_first_step() {
    struct Liar(IsaOracle);
    impl Oracle for Liar {
        fn name(&self) -> &str {
            "liar"
        }
        fn reset(&mut self) {
            self.0.reset();
        }
        fn load(&mut self, p: &[u8]) -> Result<(), cpu_lockstep::OracleError> {
            self.0.load(p)
        }
        fn step(&mut self) -> Result<cpu_lockstep::Retired, cpu_lockstep::OracleError> {
            self.0.step()
        }
        fn state(&self) -> Result<ArchState, cpu_lockstep::OracleError> {
            let mut s = self.0.state()?;
            s.acc ^= 1;
            Ok(s)
        }
    }
    let mut sim = SimulatorOracle::new();
    let mut liar = Liar(IsaOracle::new(12).unwrap());
    // The power-on state already differs (acc 1 vs 0): step 0.
    match run_lockstep(&mut [&mut sim, &mut liar], &[0x01], 10).unwrap() {
        Verdict::Diverged(d) => assert_eq!(d.step, 0),
        Verdict::Agree(_) => panic!("a lie went unnoticed"),
    }
}
