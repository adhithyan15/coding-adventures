//! The model, bit-blasted. The same `Isa::step` that the other tests run on numbers is built
//! here in `hw_proof::Symbolic` into an AIG, and the AIG is simulated on the very batches the
//! concrete form evaluates; the two must agree on every output bit of every lane.
//!
//! Inputs are *not* restricted to reachable states: `sp = 3`, a halted machine and arbitrary
//! bytes are included, because the refinement claim quantifies over every state satisfying Inv
//! and the model has to be right (or at least identical in both forms) beyond the oracles.

mod common;
use common::*;
use cpu_lockstep::ArchState;
use hw_proof::{Concrete, Lanes};
use ingot4_isa::concrete::{pack_cases, Batch, Case, LANES};
use ingot4_isa::symbolic::{bit_blast, flatten_batch, flatten_outputs, DEFAULT_MAX_ANDS};
use ingot4_isa::{Defect, Isa, IsaError};

/// Any state at all: every field takes any bit pattern its width allows, `sp` may be 3, and a
/// quarter of the machines are halted.
fn any_case(rng: &mut Rng, w: usize) -> Case {
    let m = (1u64 << w) - 1;
    let mut regs = [0u8; 16];
    for r in &mut regs {
        *r = rng.below(16) as u8;
    }
    let b0 = if rng.below(4) == 0 {
        rng.next() as u8
    } else {
        // Mostly defined opcodes, so every instruction is hit.
        let defined: Vec<u8> = (0..=255u8)
            .filter(|&b| ingot4_isa::opcodes::decode(b).is_some())
            .collect();
        defined[rng.below(defined.len() as u64) as usize]
    };
    Case {
        state: ArchState {
            acc: rng.below(16) as u8,
            carry: rng.bit(),
            regs,
            pc: (rng.next() & m) as u16,
            stack: [
                (rng.next() & m) as u16,
                (rng.next() & m) as u16,
                (rng.next() & m) as u16,
            ],
            stack_ptr: rng.below(4) as u8,
            halted: rng.below(4) == 0,
        },
        byte0: b0,
        byte1: rng.next() as u8,
        test: rng.bit(),
    }
}

/// Concrete outputs of a batch, flattened in the AIG's output order.
fn concrete_outputs(isa: &Isa, b: &Batch, defect: Option<Defect>) -> Vec<u64> {
    let mut d = Concrete::new();
    let r = isa
        .step_with(&mut d, &b.state, &b.byte0, &b.byte1, &b.test, defect)
        .unwrap();
    flatten_outputs(&r.next, &r.consumed)
}

/// Compare the AIG and the concrete form on `cases`, 64 at a time. Returns lanes compared.
fn compare(w: usize, cases: &[Case], defect: Option<Defect>) -> usize {
    let isa = Isa::new(w).unwrap();
    let blast = bit_blast(w, DEFAULT_MAX_ANDS, defect).unwrap();
    let mut lanes = 0;
    for chunk in cases.chunks(LANES) {
        let b = pack_cases(&isa, chunk).unwrap();
        let aig: Vec<u64> = blast.simulate(&flatten_batch(&b));
        let conc = concrete_outputs(&isa, &b, defect);
        assert_eq!(aig.len(), conc.len());
        // Only the real lanes: the padding lanes of the last chunk are all-zero states.
        let keep = if chunk.len() == LANES {
            !0u64
        } else {
            (1u64 << chunk.len()) - 1
        };
        for (i, (a, c)) in aig.iter().zip(&conc).enumerate() {
            assert_eq!(a & keep, c & keep, "W={w} output bit {i} differs");
        }
        lanes += chunk.len();
    }
    lanes
}

#[test]
fn the_aig_exists_and_its_size_is_reported() {
    for w in 8..=12 {
        let b = bit_blast(w, DEFAULT_MAX_ANDS, None).unwrap();
        let inputs = w + 4 + 1 + 64 + 3 * w + 2 + 1 + 8 + 8 + 1;
        assert_eq!(b.inputs(), inputs, "W={w}");
        assert_eq!(b.outputs.len(), w + 4 + 1 + 64 + 3 * w + 2 + 1 + 2);
        assert_eq!(b.width, w);
        assert!(b.ands() > 500, "W={w}: {}", b.ands());
        assert!(b.live_ands() <= b.ands());
        assert!(b.live_ands() > 500);
        eprintln!(
            "AIG of one step at W={w}: {} inputs, {} outputs, {} AND nodes ({} live)",
            b.inputs(),
            b.outputs.len(),
            b.ands(),
            b.live_ands()
        );
    }
}

#[test]
fn symbolic_and_concrete_agree_on_random_states_at_every_width() {
    for w in 8..=12usize {
        let mut rng = Rng(0x5EED + w as u64);
        let cases: Vec<Case> = (0..64 * 60).map(|_| any_case(&mut rng, w)).collect();
        assert_eq!(compare(w, &cases, None), 64 * 60);
    }
}

#[test]
fn symbolic_and_concrete_agree_on_every_footprint_case() {
    for w in [8usize, 12] {
        let mut rng = Rng(0xF007 + w as u64);
        let mut total = 0;
        for (class, _) in classes() {
            let cases = footprint_cases(class, w, true, &mut rng);
            total += compare(w, &cases, None);
        }
        assert!(total > 20_000, "{total}");
    }
}

#[test]
fn symbolic_and_concrete_agree_on_every_first_byte_with_awkward_states() {
    // All 256 first bytes x halted/running x sp 0..3 x test, at both ends of the PC range.
    for w in [8usize, 12] {
        let mut rng = Rng(9);
        let mut cases = Vec::new();
        for b0 in 0..=255u8 {
            for sp in 0..4u8 {
                for halted in [false, true] {
                    let mut c = any_case(&mut rng, w);
                    c.byte0 = b0;
                    c.state.stack_ptr = sp;
                    c.state.halted = halted;
                    c.state.pc = if rng.bit() {
                        (1 << w) - 1
                    } else {
                        (1 << w) - 2
                    };
                    cases.push(c);
                }
            }
        }
        compare(w, &cases, None);
    }
}

#[test]
fn symbolic_and_concrete_agree_with_each_rule_broken() {
    let mut rng = Rng(0xDEFEC7);
    let cases: Vec<Case> = (0..64 * 12).map(|_| any_case(&mut rng, 12)).collect();
    for d in Defect::ALL {
        compare(12, &cases, Some(d));
    }
}

#[test]
fn a_broken_rule_changes_the_circuit() {
    // The AIG of a defective model is a different function: simulate both on the same inputs
    // and find a lane where they differ.
    let isa = Isa::new(12).unwrap();
    let mut rng = Rng(11);
    let cases: Vec<Case> = (0..64 * 40)
        .map(|i| {
            let mut c = any_case(&mut rng, 12);
            if i % 8 == 0 {
                c.state.pc = (c.state.pc & 0xF00) | 0xFE | (i as u16 >> 3 & 1); // a page edge
            }
            c
        })
        .collect();
    for d in Defect::ALL {
        let healthy = bit_blast(12, DEFAULT_MAX_ANDS, None).unwrap();
        let broken = bit_blast(12, DEFAULT_MAX_ANDS, Some(d)).unwrap();
        let mut differs = false;
        for chunk in cases.chunks(LANES) {
            let b = pack_cases(&isa, chunk).unwrap();
            let inp = flatten_batch(&b);
            differs |= healthy.simulate(&inp) != broken.simulate(&inp);
        }
        assert!(differs, "{} does not change the circuit", d.label());
    }
}

#[test]
fn the_and_budget_is_a_typed_error() {
    match bit_blast(12, 10, None) {
        Err(IsaError::Domain(hw_proof::DomainFault::TooLarge { max: 10, .. })) => {}
        other => panic!("{:?}", other.map(|b| b.ands())),
    }
    assert_eq!(
        bit_blast(7, DEFAULT_MAX_ANDS, None).err(),
        Some(IsaError::BadWidth { width: 7 })
    );
}

#[test]
fn the_symbolic_reset_state_is_constant() {
    // State::reset in the symbolic domain is all constants: no input, no AND.
    use bit_blaster::aig::Aig;
    use hw_proof::Symbolic;
    let mut d = Symbolic::new(Aig::new(), 100);
    let s = ingot4_isa::State::reset(&mut d, 12);
    assert!(s
        .fields()
        .iter()
        .all(|v| v.bits.iter().all(|e| e.is_constant())));
    assert_eq!(d.aig().num_ands(), 0);
    let _: Lanes = Vec::new();
}
