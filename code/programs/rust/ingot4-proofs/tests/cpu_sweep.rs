//! Every single-gate edit of the CPU netlist, against the refinement claim.
//!
//! The engine's own control of the refine row is *one* edit (the first of the catalogue). This
//! file tries **all** of them (W = 8), and a sixth of them (W = 12), each as its own run of the
//! claim: the edited netlist is handed to the same obligation, and the answer must be
//!
//! * SAT, a counterexample the engine replays on two evaluators (the edit is **caught**), or
//! * UNSAT again, with a DRAT certificate: the edit is **equivalent** to the original on every
//!   state the claim quantifies over (a redundant gate, or one that only matters where the
//!   invariant, the boundary or an ignored output excludes).
//!
//! An equivalent edit is not a hole in the claim unless it changes something the claim is about.
//! That is checked a second way, with no solver: each surviving edit is run against the original
//! netlist on random boundary states (any value of every flop, `phase = 0`, pointer not 3) and
//! any two ROM bytes, comparing the fetch address, `cy`, `halted` and every flop but the
//! instruction register after the instruction. A difference there would be a hole.
//!
//! The edits are `hw_proof::mutate` catalogue entries restricted to the cone of `Bad`: the cells
//! whose value reaches a flop or an observed port. A gate that feeds only `dbg` is not in it.

use hnl_flat::{FlatNetlist, Machine};
use hw_proof::mutate::{apply, catalogue_in, cone_of_flops_and};
use hw_proof::{prove, Claim, Failure, Mutation};
use ingot4_isa::opcodes::length;
use ingot4_proofs::cpu::{inv_id, limits, refine_id, reset_id, CpuSpecs, Cpus};
use ingot4_proofs::cpu_spec::TopLayout;
use std::sync::OnceLock;

fn cpus() -> &'static (Cpus, CpuSpecs) {
    static C: OnceLock<(Cpus, CpuSpecs)> = OnceLock::new();
    C.get_or_init(|| {
        let c = Cpus::build().unwrap();
        let s = CpuSpecs::new(&c).unwrap();
        (c, s)
    })
}

fn cell_edits(net: &FlatNetlist) -> Vec<Mutation> {
    let all = vec![true; net.flops.len()];
    let observed: Vec<u32> = net
        .outputs
        .iter()
        .filter(|p| ["rom_addr", "cy", "halted"].contains(&p.name.as_str()))
        .flat_map(|p| p.bits.iter().copied())
        .collect();
    let (cells, flops) = cone_of_flops_and(net, &all, &observed);
    catalogue_in(net, &cells, &flops, 100_000)
        .into_iter()
        .filter(|m| !matches!(m, Mutation::FlopSibling { .. }))
        .collect()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn bit(&mut self) -> bool {
        self.next() >> 33 & 1 == 1
    }
}

/// Run `orig` and `mutant` from the same random boundary state on the same random bytes: do the
/// observed ports and the state (but the instruction register) ever differ?
fn differ_on_random_boundary_states(
    l: &TopLayout,
    orig: &FlatNetlist,
    mutant: &FlatNetlist,
    trials: usize,
    seed: u64,
) -> bool {
    let mut rng = Rng(seed | 1);
    let (mut a, mut b) = (Machine::new(orig).unwrap(), Machine::new(mutant).unwrap());
    let observed: Vec<usize> = {
        // Output bit positions of rom_addr, cy, halted (everything but dbg and phase).
        let mut at = 0;
        let mut v = Vec::new();
        for p in &orig.outputs {
            if ["rom_addr", "cy", "halted"].contains(&p.name.as_str()) {
                v.extend(at..at + p.bits.len());
            }
            at += p.bits.len();
        }
        v
    };
    for _ in 0..trials {
        let mut q: Vec<bool> = (0..orig.flops.len()).map(|_| rng.bit()).collect();
        q[l.phase] = false;
        if q[l.ptr[0]] && q[l.ptr[1]] {
            q[l.ptr[1]] = false;
        }
        a.set_state(&q).unwrap();
        b.set_state(&q).unwrap();
        let byte0 = (rng.next() >> 20) as u8;
        let halted = q[l.halted];
        let clocks = if halted || length(byte0) == 1 { 1 } else { 2 };
        for k in 0..clocks {
            let byte = if k == 0 {
                byte0
            } else {
                (rng.next() >> 20) as u8
            };
            let mut ins = vec![false, false];
            ins.extend((0..8).map(|i| (byte >> i) & 1 == 1));
            ins.push(rng.bit());
            let (oa, ob) = (a.step(&ins).unwrap(), b.step(&ins).unwrap());
            if observed.iter().any(|&i| oa[i] != ob[i]) {
                return true;
            }
        }
        let skip: Vec<usize> = l.ir.clone();
        if (0..orig.flops.len())
            .filter(|i| !skip.contains(i))
            .any(|i| a.state()[i] != b.state()[i])
        {
            return true;
        }
    }
    false
}

/// What a sweep of some of the edits found.
#[derive(Debug)]
struct Found {
    total: usize,
    caught: usize,
    equivalent: Vec<usize>,
}

fn sweep(w: usize, pick: impl Fn(usize) -> bool) -> Found {
    let (c, s) = cpus();
    let (net, parts) = if w == 8 {
        (&c.w8, &s.w8)
    } else {
        (&c.w12, &s.w12)
    };
    let r = parts.refinement();
    let edits = cell_edits(net);
    let mut f = Found {
        total: 0,
        caught: 0,
        equivalent: Vec::new(),
    };
    for (i, m) in edits.iter().enumerate().filter(|(i, _)| pick(*i)) {
        f.total += 1;
        let mutant = apply(net, m).expect("the edit applies");
        let claim = Claim::refine(&refine_id(w), &r, &inv_id(w), &reset_id(w));
        match prove(&claim, &mutant, &limits()) {
            Err(Failure::Counterexample(cex)) => {
                assert!(!cex.groups.is_empty(), "edit {i}: {m:?}");
                f.caught += 1;
            }
            Ok(_) => {
                // Equivalent for the claim: the cycle model must agree it changes nothing the
                // claim is about.
                assert!(
                    !differ_on_random_boundary_states(&parts.layout, net, &mutant, 400, i as u64),
                    "edit {i} {m:?} survives the claim but changes the machine"
                );
                f.equivalent.push(i);
            }
            Err(e) => panic!("edit {i} {m:?}: {e}"),
        }
    }
    f
}

fn expect(found: Found, at_least: usize, max_equivalent_per_100: usize) {
    println!("{found:?}");
    assert!(found.total >= at_least, "swept only {}", found.total);
    assert_eq!(found.caught + found.equivalent.len(), found.total);
    assert!(
        found.equivalent.len() * 100 <= found.total * max_equivalent_per_100,
        "{} of {} edits survive",
        found.equivalent.len(),
        found.total
    );
}

// Four shards of the whole W = 8 catalogue, so they run side by side.
#[test]
fn every_gate_edit_at_w8_is_caught_or_equivalent_shard_0() {
    expect(sweep(8, |i| i % 4 == 0), 600, 3);
}

#[test]
fn every_gate_edit_at_w8_is_caught_or_equivalent_shard_1() {
    expect(sweep(8, |i| i % 4 == 1), 600, 3);
}

#[test]
fn every_gate_edit_at_w8_is_caught_or_equivalent_shard_2() {
    expect(sweep(8, |i| i % 4 == 2), 600, 3);
}

#[test]
fn every_gate_edit_at_w8_is_caught_or_equivalent_shard_3() {
    expect(sweep(8, |i| i % 4 == 3), 600, 3);
}

#[test]
fn a_sixth_of_the_gate_edits_at_w12_are_caught_or_equivalent() {
    expect(sweep(12, |i| i % 6 == 0), 400, 3);
}

#[test]
fn the_random_boundary_comparison_sees_a_real_difference() {
    // The control of the comparison above: an edit that the claim catches IS seen by it.
    let (c, s) = cpus();
    let edits = cell_edits(&c.w8);
    let mut seen = 0;
    for m in edits.iter().step_by(97).take(12) {
        let mutant = apply(&c.w8, m).unwrap();
        if differ_on_random_boundary_states(&s.w8.layout, &c.w8, &mutant, 4000, 7) {
            seen += 1;
        }
    }
    assert!(
        seen >= 8,
        "the comparison saw only {seen} of 12 sampled edits"
    );
    // And an edit of nothing is not seen.
    assert!(!differ_on_random_boundary_states(
        &s.w8.layout,
        &c.w8,
        &c.w8.clone(),
        400,
        7
    ));
}
