//! Gate mutations: does the lock-step harness see a broken cell?
//!
//! ```text
//!   healthy netlist ---- cpu_lockstep::mutation_sweep ----> one MutationOutcome per mutant
//!   (baseline first)          reference: intel4004-simulator      killed at step N, or survived
//! ```
//!
//! The bounded tests run in debug; the full sweeps are `#[ignore]` because each
//! builds ~2 400 simulators (BUILD runs them in release with `--include-ignored`).

mod common;

use common::*;
use cpu_lockstep::adapters::SimulatorOracle;
use cpu_lockstep::{
    mutation_sweep, run_lockstep, ArchState, GateMutable, LockstepError, MutationOutcome, Oracle,
    OracleError, Retired, Verdict,
};
use ingot4_oracles::{Fault, NetlistOracle};

/// A view of the netlist oracle that offers only every `stride`-th mutant, so a
/// debug-profile test can sweep a spread sample through the real `mutation_sweep`.
struct Strided<'a> {
    inner: &'a mut NetlistOracle,
    stride: usize,
}

impl Oracle for Strided<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn reset(&mut self) {
        self.inner.reset();
    }
    fn load(&mut self, p: &[u8]) -> Result<(), OracleError> {
        self.inner.load(p)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.inner.step()
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        self.inner.state()
    }
}

impl GateMutable for Strided<'_> {
    fn mutation_count(&self) -> usize {
        self.inner.mutation_count().div_ceil(self.stride)
    }
    fn mutation_label(&self, i: usize) -> Option<String> {
        self.inner.mutation_label(i * self.stride)
    }
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), OracleError> {
        self.inner.set_mutation(i.map(|i| i * self.stride))
    }
    fn active_mutation(&self) -> Option<usize> {
        self.inner.active_mutation().map(|i| i / self.stride)
    }
}

fn sweep(net: &mut NetlistOracle, rom: &[u8]) -> Vec<MutationOutcome> {
    let mut sim = SimulatorOracle::new();
    mutation_sweep(&mut sim as &mut dyn Oracle, net, rom, 400).expect("sweep")
}

/// The first step (1-based) at which a mutant's state or error differs from the
/// healthy netlist's, found by stepping two netlist oracles side by side: no
/// reference simulator, no runner, so it is independent of what it checks.
fn first_affected(w: usize, index: usize, rom: &[u8]) -> Option<u64> {
    let mut good = NetlistOracle::new(w).unwrap();
    let mut bad = NetlistOracle::new(w).unwrap();
    bad.set_mutation(Some(index)).unwrap();
    for o in [&mut good, &mut bad] {
        o.reset();
        o.load(rom).unwrap();
    }
    if good.state().unwrap() != bad.state().unwrap() {
        return Some(0);
    }
    for step in 1..=400u64 {
        if good.state().unwrap().halted {
            return None;
        }
        let (g, b) = (good.step(), bad.step());
        let same_row = match (&g, &b) {
            (Ok(g), Ok(b)) => g == b,
            _ => false,
        };
        if !same_row || good.state().unwrap() != bad.state().unwrap() {
            return Some(step);
        }
    }
    None
}

#[test]
fn an_injected_alu_gate_flip_is_caught_at_the_first_instruction_it_affects() {
    let g1 = golden("G1");
    for w in [8usize, 12] {
        let mut net = NetlistOracle::new(w).unwrap();
        // The first XOR2 inside the ALU, turned into an XNOR2: a sum bit goes wrong.
        let index = (0..net.mutation_count())
            .find(|&i| {
                let m = net.mutation(i).unwrap();
                m.name.contains("alu")
                    && m.kind == "XOR2"
                    && matches!(m.fault, Fault::Dual("XNOR2"))
            })
            .expect("the ALU has an XOR2");
        let expected = first_affected(w, index, &g1).expect("the mutation changes behaviour");
        assert!(expected >= 1, "not a reset-path fault");

        net.set_mutation(Some(index)).unwrap();
        assert_eq!(net.active_mutation(), Some(index));
        let mut sim = SimulatorOracle::new();
        let verdict = run_lockstep(&mut [&mut sim as &mut dyn Oracle, &mut net], &g1, 400).unwrap();
        let Verdict::Diverged(d) = verdict else {
            panic!("W={w}: the mutant survived");
        };
        assert_eq!(
            d.step, expected,
            "W={w}: caught at the first affected instruction"
        );
        assert_eq!(d.disagreeing, [format!("ingot4-netlist-w{w}")]);
        assert!(!d.fields.is_empty());
        // The report names the instruction: the last row of the history is the diverging step.
        let history = &d.history[1].last;
        assert_eq!(history.last().unwrap().step, expected);
        println!(
            "W={w}: {} caught at step {} ({})",
            net.mutation_label(index).unwrap(),
            d.step,
            history.last().unwrap().mnemonic
        );
    }
}

#[test]
fn reset_keeps_the_mutation_and_a_bad_index_is_an_error() {
    let mut net = NetlistOracle::new(8).unwrap();
    assert_eq!(net.active_mutation(), None);
    let n = net.mutation_count();
    assert!(n > 1_000, "{n} mutants");
    assert!(net.mutation_label(n).is_none());
    assert!(net.mutation_label(0).is_some());
    let e = net.set_mutation(Some(n)).unwrap_err();
    assert!(e.0.contains("out of range"), "{e}");
    assert_eq!(net.active_mutation(), None, "a failed set changes nothing");
    net.set_mutation(Some(5)).unwrap();
    net.reset();
    assert_eq!(
        net.active_mutation(),
        Some(5),
        "the contract the sweep checks"
    );
    net.set_mutation(None).unwrap();
    assert_eq!(net.active_mutation(), None);
}

#[test]
fn the_sweep_stops_when_the_healthy_netlist_already_disagrees() {
    // SRC (0x21) is outside the subset: the *healthy* netlist diverges from the simulator.
    let mut net = NetlistOracle::new(8).unwrap();
    let mut sim = SimulatorOracle::new();
    let r = mutation_sweep(&mut sim as &mut dyn Oracle, &mut net, &[0x21, 0x01], 10);
    assert_eq!(r.unwrap_err(), LockstepError::BaselineDiverged { step: 1 });
    assert_eq!(net.active_mutation(), None);
}

#[test]
fn a_dropped_reset_is_caught_because_the_netlist_is_warmed_up_first() {
    let mut net = NetlistOracle::new(8).unwrap();
    let index = (0..net.mutation_count())
        .find(|&i| {
            let m = net.mutation(i).unwrap();
            matches!(m.fault, Fault::DropReset) && m.name.starts_with("u_acc")
        })
        .expect("the accumulator has DFF_R flops");
    net.set_mutation(Some(index)).unwrap();
    let mut sim = SimulatorOracle::new();
    let verdict = run_lockstep(
        &mut [&mut sim as &mut dyn Oracle, &mut net],
        &golden("G1"),
        100,
    )
    .unwrap();
    let Verdict::Diverged(d) = verdict else {
        panic!("a flop that ignores reset must be seen");
    };
    assert_eq!(d.step, 0, "caught at power-on, before any instruction");
    assert!(d.fields[0].field.starts_with('a') || d.fields[0].field == "carry");
}

/// Every mutant, on a tiny ROM: collect the first thing the netlist oracle complains
/// about.  The point is that each kind of complaint the adapter can make (a wrong clock
/// count, no boundary, a pin that disagrees with its flop, a halted machine that moved)
/// is *reachable* by some single-cell fault, so none of those checks is dead code.
#[test]
#[ignore = "builds ~2 400 simulators: run with --release --include-ignored"]
fn every_error_kind_the_adapter_can_raise_is_reachable_by_a_mutant() {
    let mut net = NetlistOracle::new(8).unwrap();
    let mut kinds = std::collections::BTreeMap::new();
    let rom = [0x50, 0x04, 0xD3, 0x00, 0x01];
    for i in 0..net.mutation_count() {
        net.set_mutation(Some(i)).unwrap();
        net.reset();
        net.load(&rom).unwrap();
        for _ in 0..8 {
            if let Err(e) = net.step() {
                let kind = [
                    "clock(s)",
                    "no instruction boundary",
                    "pin ",
                    "halted netlist changed state",
                    "is halted",
                ]
                .into_iter()
                .find(|k| e.0.contains(k))
                .unwrap_or("other");
                kinds
                    .entry(kind)
                    .or_insert_with(|| net.mutation_label(i).unwrap());
                break;
            }
        }
    }
    println!("first mutant per error kind: {kinds:#?}");
    for k in [
        "clock(s)",
        "no instruction boundary",
        "pin ",
        "halted netlist changed state",
    ] {
        assert!(kinds.contains_key(k), "no mutant provokes {k:?}: {kinds:?}");
    }
}

/// A spread sample (every 25th mutant) of the whole plan, through the real sweep.
#[test]
fn a_bounded_sample_sweep_kills_most_mutants_and_every_outcome_is_consistent() {
    for w in [8usize, 12] {
        let mut full = NetlistOracle::new(w).unwrap();
        let total = full.mutation_count();
        let mut net = Strided {
            inner: &mut full,
            stride: 25,
        };
        let outcomes = sweep_strided(&mut net, &golden("G1"));
        let sampled = outcomes.len();
        assert_eq!(sampled, total.div_ceil(25));
        let killed = outcomes.iter().filter(|o| o.killed()).count();
        println!("W={w}: sample killed {killed} of {sampled}");
        assert!(
            killed * 100 >= sampled * 45,
            "W={w}: kill rate {killed}/{sampled}"
        );
        assert!(
            killed < sampled,
            "W={w}: some mutants survive G1 (registers it never touches)"
        );
        // Every outcome has its label; the sweep restored the healthy design.
        assert!(outcomes.iter().all(|o| !o.label.is_empty()));
        assert_eq!(net.active_mutation(), None);
    }
}

fn sweep_strided(net: &mut Strided<'_>, rom: &[u8]) -> Vec<MutationOutcome> {
    let mut sim = SimulatorOracle::new();
    mutation_sweep(&mut sim as &mut dyn Oracle, net, rom, 400).expect("sweep")
}

// ------------------------------------------------------- the full sweeps

fn full_sweep_report(w: usize, programs: &[&str]) -> (usize, usize, Vec<String>) {
    let mut net = NetlistOracle::new(w).unwrap();
    let total = net.mutation_count();
    let mut killed = vec![false; total];
    for name in programs {
        for o in sweep(&mut net, &golden(name)) {
            killed[o.index] |= o.killed();
        }
    }
    let survivors: Vec<String> = (0..total)
        .filter(|&i| !killed[i])
        .map(|i| net.mutation_label(i).unwrap())
        .collect();
    (total, killed.iter().filter(|k| **k).count(), survivors)
}

#[test]
#[ignore = "builds ~2 400 simulators per program: run with --release --include-ignored"]
fn full_sweep_of_g1_at_both_widths() {
    for w in [8usize, 12] {
        let (total, killed, survivors) = full_sweep_report(w, &["G1"]);
        println!(
            "W={w} G1: killed {killed} of {total} ({} survive)",
            survivors.len()
        );
        // Measured 58.3% at W = 8.  A floor, not a target: G1 uses three registers.
        assert!(killed * 100 >= total * 50, "W={w}: {killed}/{total}");
        assert!(killed < total);
    }
}

#[test]
#[ignore = "builds ~2 400 simulators per program: run with --release --include-ignored"]
fn full_sweep_of_the_whole_corpus_at_both_widths() {
    for w in [8usize, 12] {
        let (total, killed, survivors) = full_sweep_report(w, &CORPUS);
        println!(
            "W={w} corpus union: killed {killed} of {total} ({} survive)",
            survivors.len()
        );
        assert!(killed * 100 >= total * 78, "W={w}: {killed}/{total}");
    }
}

/// The page-crossing carry of the program counter: no program that stays inside one
/// 256-byte page ever carries out of PC bit 7, so the incrementer's high carry terms
/// survive both the corpus and the random programs.  A NOP sled that runs from page 0
/// across the 0x800 boundary sets every lower PC bit and kills them.
#[test]
fn a_nop_sled_across_a_page_kills_the_pc_high_carry_mutants() {
    let mut rom = vec![0u8; 0x802];
    rom[0x801] = 0x01; // HLT
    let mut net = NetlistOracle::new(12).unwrap();
    let carries: Vec<usize> = (0..net.mutation_count())
        .filter(|&i| {
            let m = net.mutation(i).unwrap();
            m.name.starts_with("u_pc_u_and2_") && matches!(m.fault, Fault::Stuck(false))
        })
        .collect();
    assert!(carries.len() >= 4);
    let mut sim = SimulatorOracle::new();
    let mut killed = 0;
    for i in carries {
        net.set_mutation(Some(i)).unwrap();
        let v = run_lockstep(&mut [&mut sim as &mut dyn Oracle, &mut net], &rom, 3_000).unwrap();
        killed += usize::from(matches!(v, Verdict::Diverged(_)));
    }
    assert!(killed >= 4, "{killed} carry mutants killed by the sled");
    net.set_mutation(None).unwrap();
}
