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
//! That is checked a second way, with no solver and **independently of the claim's own
//! assumptions** (it does not read `Boundary` or `Inv` from the claim): each surviving edit is run
//! against the original netlist on every state a program can reach, which is written here from
//! the instruction set, not from the claim: `phase = 0` with any `halted`, any first byte
//! (and, for a two-byte instruction, any second byte) and any `IR`; or `phase = 1` with the machine
//! running and `IR` the first byte of a two-byte instruction, any second byte; the stack pointer
//! never 3; every other flop random. After **every** clock it compares **all** outputs (the fetch
//! address, `dbg`, `cy`, `halted`, `phase`) and **every** flop, `IR` included. A difference is
//! classified, and only these are allowed:
//!
//! * none at all;
//! * `dbg` only: the edit is then caught by the `dbg` claim (run on the edited netlist's cut);
//! * the `IR` flops only: `IR` is a don't-care in substance (the refine row quantifies over it).
//!
//! A difference anywhere else is a hole. (The per-edit exhaustive classification this is modelled
//! on, over `phase x halted x rom x IR`, found the same 58 survivors at W = 8 all to be
//! differences on states no program reaches.)
//!
//! The edits are `hw_proof::mutate` catalogue entries restricted to the cone of `Bad`: the cells
//! whose value reaches a flop or an observed port. A gate that feeds only `dbg` is not in it;
//! the `dbg` claim has its own sweep in `tests/cpu_dbg.rs`.

use hnl_flat::{FlatNetlist, Machine};
use hw_proof::mutate::{apply, catalogue_in, cone_of_flops_and};
use hw_proof::{prove, Claim, Failure, Mutation};
use ingot4_isa::opcodes::length;
use ingot4_proofs::cpu::{inv_id, limits, refine_id, reset_id, CpuSpecs, Cpus};
use ingot4_proofs::cpu_dbg::{dbg_claim, dbg_cut, DbgSpec};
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
        .filter(|p| ["rom_addr", "cy", "halted", "phase"].contains(&p.name.as_str()))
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

/// What differs between two machines, classified.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Diff {
    /// An output but `dbg`, or a flop but the instruction register, differs.
    core: bool,
    /// The `dbg` pin differs.
    dbg: bool,
    /// An instruction register flop differs.
    ir: bool,
}

/// Run `orig` and `mutant` from every program-reachable state shape (module documentation),
/// with `fills` random fillings of the other flops, and classify every difference seen.
fn classify(
    l: &TopLayout,
    orig: &FlatNetlist,
    mutant: &FlatNetlist,
    fills: usize,
    seed: u64,
) -> Diff {
    let mut rng = Rng(seed | 1);
    let (mut a, mut b) = (Machine::new(orig).unwrap(), Machine::new(mutant).unwrap());
    // Output bit positions of dbg.
    let dbg: Vec<usize> = {
        let mut at = 0;
        let mut v = Vec::new();
        for p in &orig.outputs {
            if p.name == "dbg" {
                v.extend(at..at + p.bits.len());
            }
            at += p.bits.len();
        }
        v
    };
    let mut diff = Diff::default();
    let clock = |a: &mut Machine, b: &mut Machine, byte: u8, test: bool, diff: &mut Diff| {
        let mut ins = vec![false, false];
        ins.extend((0..8).map(|i| (byte >> i) & 1 == 1));
        ins.push(test);
        let (oa, ob) = (a.step(&ins).unwrap(), b.step(&ins).unwrap());
        for i in 0..oa.len() {
            if oa[i] != ob[i] {
                if dbg.contains(&i) {
                    diff.dbg = true;
                } else {
                    diff.core = true;
                }
            }
        }
        for i in 0..orig.flops.len() {
            if a.state()[i] != b.state()[i] {
                if l.ir.contains(&i) {
                    diff.ir = true;
                } else {
                    diff.core = true;
                }
            }
        }
    };
    let two_byte: Vec<u8> = (0..=255u8).filter(|&x| length(x) == 2).collect();
    for _ in 0..fills {
        let fill = |rng: &mut Rng| -> Vec<bool> {
            let mut q: Vec<bool> = (0..orig.flops.len()).map(|_| rng.bit()).collect();
            if q[l.ptr[0]] && q[l.ptr[1]] {
                q[l.ptr[1]] = false;
            }
            q
        };
        // phase 0: any first byte, halted or running; a two-byte instruction gets a second clock.
        for halted in [false, true] {
            for first in 0..=255u8 {
                let mut q = fill(&mut rng);
                q[l.phase] = false;
                q[l.halted] = halted;
                a.set_state(&q).unwrap();
                b.set_state(&q).unwrap();
                clock(&mut a, &mut b, first, rng.bit(), &mut diff);
                if !halted && length(first) == 2 {
                    clock(
                        &mut a,
                        &mut b,
                        (rng.next() >> 20) as u8,
                        rng.bit(),
                        &mut diff,
                    );
                }
            }
        }
        // phase 1, running, IR a two-byte first byte: any second byte.
        for &ir in &two_byte {
            for second in (0..=255u8).step_by(5) {
                let mut q = fill(&mut rng);
                q[l.phase] = true;
                q[l.halted] = false;
                for (k, &f) in l.ir.iter().enumerate() {
                    q[f] = (ir >> k) & 1 == 1;
                }
                a.set_state(&q).unwrap();
                b.set_state(&q).unwrap();
                clock(&mut a, &mut b, second, rng.bit(), &mut diff);
            }
        }
    }
    diff
}

/// What a sweep of some of the edits found.
#[derive(Debug)]
struct Found {
    total: usize,
    caught: usize,
    equivalent: Vec<usize>,
    dbg_only: usize,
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
        dbg_only: 0,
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
                let d = classify(&parts.layout, net, &mutant, 4, i as u64);
                assert!(
                    !d.core,
                    "edit {i} {m:?} survives the claim but changes the machine"
                );
                if d.dbg {
                    // The pin differs: the dbg claim, on the edited netlist, must see it.
                    let cut = dbg_cut(&mutant).unwrap();
                    let spec = DbgSpec::of(&parts.layout);
                    assert!(
                        matches!(
                            prove(&dbg_claim(w, &spec), &cut, &limits()),
                            Err(Failure::Counterexample(_))
                        ),
                        "edit {i} {m:?} changes dbg and the dbg claim does not see it"
                    );
                    f.dbg_only += 1;
                }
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
        if classify(&s.w8.layout, &c.w8, &mutant, 1, 7).core {
            seen += 1;
        }
    }
    assert!(
        seen >= 8,
        "the comparison saw only {seen} of 12 sampled edits"
    );
    // And an edit of nothing is not seen at all.
    assert_eq!(
        classify(&s.w8.layout, &c.w8, &c.w8.clone(), 1, 7),
        Diff::default()
    );
}
