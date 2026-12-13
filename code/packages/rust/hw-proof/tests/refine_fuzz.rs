//! A fuzz of random small multi-cycle designs against an explicit-state oracle. The oracle
//! is `hnl_flat::Machine` (the cycle model: no AIG, no SAT, no code shared with the engine)
//! plus a plain-Rust model of the toy ISA, run over every start state of the claim's premise
//! and every input pair.
//!
//! * **Family A, random netlist edits.** The correct toy CPU with one or two random cell
//!   edits of the catalogue the control uses (`mutate::catalogue`): sibling cells, swapped mux
//!   arms, stuck inputs, flop edits. Most are wrong in a way the oracle sees, some are
//!   equivalent mutants, some break the structural rules (a data input in an address cone).
//! * **Family B, random claim shapes.** The correct CPU and a few buggy ones under every
//!   `K` in 1..=3 and every subset of the `Inv` conjuncts, so the premise (the set of start
//!   states) changes and the oracle's exhaustive search changes with it.
//!
//! What is compared, point for point:
//!
//! * **Soundness** (the point): an engine `Ok` means the oracle finds no violation anywhere.
//! * **Completeness of the decision**: an engine counterexample means the oracle finds a
//!   violation, and the counterexample's own point (state and two clocks of inputs) is a
//!   violation under the claim's premise, on the cycle model.
//! * A violation the oracle finds is never answered by anything but `HW03` or `HW10`: a
//!   refinement that does not hold is never an `HW06` or `HW07` (those come after UNSAT).
//! * `HW10` is the structural refusal (a mutant that reads the ROM byte into the address),
//!   `HW06` is a mutant equivalent to the original that no control can tell from it:
//!   neither is a verdict, and both are counted.

mod common;
use common::toy::*;
use common::*;
use hw_proof::mutate::{apply, catalogue};
use hw_proof::{Claim, Code, Failure, Limits, Refinement};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}

#[derive(Default, Debug)]
struct Tally {
    ok: usize,
    sat: usize,
    structural: usize,
    no_control: usize,
    other: usize,
}

/// One round: the engine's verdict on `r` against the oracle on `cfg`.
fn compare(
    net: &hnl_flat::FlatNetlist,
    r: &Refinement<'_>,
    cfg: OracleCfg,
    t: &mut Tally,
    what: &str,
) {
    let truth = toy_oracle_exhaustive_cfg(net, cfg);
    let claim = Claim::refine("gate/toy/refine", r, "gate/toy/inv", "gate/toy/reset2");
    match prove(&claim, net, &Limits::default()) {
        Ok(_) => {
            assert!(
                truth.is_empty(),
                "{what}: the engine accepted a refinement the oracle refutes: {truth:?}"
            );
            t.ok += 1;
        }
        Err(Failure::Counterexample(c)) => {
            assert!(
                !truth.is_empty(),
                "{what}: the engine refutes what the oracle accepts"
            );
            let mut m = hnl_flat::Machine::new(net).unwrap();
            // A K = 1 counterexample has one clock of inputs; the oracle reads two.
            let mut i = c.i.clone();
            i.resize(10, false);
            let viol = toy_oracle_cfg(&mut m, &c.s, &i, cfg)
                .unwrap_or_else(|| panic!("{what}: the counterexample is outside the premise"));
            assert!(
                !viol.is_empty(),
                "{what}: the cycle model sees no violation at the counterexample"
            );
            // The group the engine names is a violation the oracle sees at that point.
            let tags: Vec<String> = c
                .groups
                .iter()
                .filter_map(|g| g.split(' ').next().map(str::to_string))
                .collect();
            // (a) is the one obligation that stops the others: an instruction that needs
            // more than K clocks has no end state to compare, so the oracle says only (a)
            // there and the engine may say more about the clocks it does unroll.
            let agree = if tags.iter().any(|g| g == "(a)") {
                viol.contains(&"(a)")
            } else {
                tags.iter().all(|g| viol.contains(&g.as_str()))
            };
            assert!(
                agree,
                "{what}: engine groups {:?} vs model {viol:?}",
                c.groups
            );
            t.sat += 1;
        }
        Err(f) => {
            match f.code() {
                Some(Code::Hw10) => t.structural += 1,
                Some(Code::Hw06) => t.no_control += 1,
                _ => t.other += 1,
            }
            assert!(
                matches!(f.code(), Some(Code::Hw10 | Code::Hw06 | Code::Hw07)),
                "{what}: an unexpected failure {f:?}"
            );
            if f.code() != Some(Code::Hw10) {
                // UNSAT but no control (or vacuity): the claim holds, so the oracle agrees.
                assert!(
                    truth.is_empty(),
                    "{what}: {f:?} on a design the oracle refutes ({truth:?})"
                );
            }
        }
    }
}

#[test]
fn random_edits_of_the_toy_cpu_agree_with_the_explicit_state_oracle() {
    let good = toy_cpu(ToyNet::Good);
    let cat = catalogue(&good, 4096);
    assert!(cat.len() > 100, "{}", cat.len());
    let p = ToyParts::good();
    let r = p.refinement();
    let mut rng = Rng(0x5eed_7011_2024_0003);
    let mut t = Tally::default();
    for round in 0..48 {
        let m1 = &cat[rng.below(cat.len())];
        let Some(first) = apply(&good, m1) else {
            continue;
        };
        // One round in three stacks a second edit, on the same catalogue.
        let (net, label) = if round % 3 == 2 {
            let m2 = &cat[rng.below(cat.len())];
            match apply(&first, m2) {
                Some(n) => (n, format!("{m1:?} then {m2:?}")),
                None => (first, format!("{m1:?}")),
            }
        } else {
            (first, format!("{m1:?}"))
        };
        compare(&net, &r, FULL, &mut t, &label);
    }
    println!("family A: {t:?}");
    assert!(t.sat >= 10, "the fuzz must refute many mutants: {t:?}");
    assert!(
        t.ok + t.no_control >= 1,
        "and keep some equivalent ones: {t:?}"
    );
    assert_eq!(t.other, 0, "{t:?}");
}

#[test]
fn random_claim_shapes_agree_with_the_explicit_state_oracle() {
    let nets = [
        ToyNet::Good,
        ToyNet::AccIgnoresLat,
        ToyNet::PcNoSkip,
        ToyNet::AddrXorLat,
        ToyNet::OneByte,
    ];
    let p = ToyParts::good();
    let mut t = Tally::default();
    let mut seen_k = [0usize; 4];
    for v in nets {
        let net = toy_cpu(v);
        for k in 1..=3u32 {
            for (inv_z, inv_lat) in [(true, true), (true, false), (false, true)] {
                let mut r = Refinement::new(&p.isa, TOY_SRC, k)
                    .abs(toy_abs())
                    .boundary("phase0", &p.phase0)
                    .rst(&p.rst)
                    .observe_memory("addr")
                    .observe("acc")
                    .ignore_output("ph")
                    .data_input("rom")
                    .control_input("rst");
                if inv_z {
                    r = r.inv(&p.zlow);
                }
                if inv_lat {
                    r = r.inv(&p.lat_clear);
                }
                let cfg = OracleCfg {
                    k: k as usize,
                    inv_z,
                    inv_lat,
                };
                compare(
                    &net,
                    &r,
                    cfg,
                    &mut t,
                    &format!("{v:?} K={k} z={inv_z} lat={inv_lat}"),
                );
                seen_k[k as usize] += 1;
            }
        }
    }
    println!("family B: {t:?}");
    assert_eq!(seen_k[1..], [15, 15, 15]);
    assert!(t.ok >= 2 && t.sat >= 10, "{t:?}");
    assert_eq!(t.other, 0, "{t:?}");
}
