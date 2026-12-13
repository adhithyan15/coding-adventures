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
use ingot4_isa::state::FIELD_COUNT;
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
    flatten_outputs(&r)
}

/// Compare the AIG and the concrete form on `cases`, 64 at a time. Returns lanes compared.
fn compare(w: usize, cases: &[Case], defect: Option<Defect>) -> usize {
    let isa = Isa::new(w).unwrap();
    let blast = bit_blast(w, DEFAULT_MAX_ANDS, defect).unwrap();
    let mut lanes = 0;
    for chunk in cases.chunks(LANES) {
        let b = pack_cases(&isa, chunk).unwrap();
        let aig: Vec<u64> = blast.simulate(&flatten_batch(&b)).unwrap();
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
        assert_eq!(
            b.outputs().len(),
            w + 4 + 1 + 64 + 3 * w + 2 + 1 + 2 + 2 + 1
        );
        assert_eq!(b.width(), w);
        assert!(b.ands() > 500, "W={w}: {}", b.ands());
        assert!(b.live_ands() <= b.ands());
        assert!(b.live_ands() > 500);
        eprintln!(
            "AIG of one step at W={w}: {} inputs, {} outputs, {} AND nodes ({} live)",
            b.inputs(),
            b.outputs().len(),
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
            differs |= healthy.simulate(&inp).unwrap() != broken.simulate(&inp).unwrap();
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

// ---- structure of the circuit the miter will use (N6) ------------------------------------

/// The AIG inputs that the cone of a set of output edges reaches, as input indices.
fn support(b: &ingot4_isa::symbolic::StepAig, edges: &[bit_blaster::aig::Edge]) -> Vec<usize> {
    use bit_blaster::aig::Node;
    let aig = b.aig();
    let mut seen = vec![false; aig.num_nodes()];
    let mut stack: Vec<usize> = edges.iter().map(|e| e.node()).collect();
    let mut inputs = Vec::new();
    while let Some(n) = stack.pop() {
        if std::mem::replace(&mut seen[n], true) {
            continue;
        }
        match aig.node(n) {
            Node::And(x, y) => {
                stack.push(x.node());
                stack.push(y.node());
            }
            Node::Input(i) => inputs.push(i),
            _ => {}
        }
    }
    inputs.sort_unstable();
    inputs
}

/// Where each input bit sits: `(name, offset)` ranges in the documented input order.
fn input_layout(w: usize) -> Vec<(&'static str, std::ops::Range<usize>)> {
    let mut at = 0;
    let mut out = Vec::new();
    for (name, n) in ingot4_isa::state::FIELD_NAMES
        .iter()
        .zip(ingot4_isa::state::field_widths(w))
    {
        out.push((*name, at..at + n));
        at += n;
    }
    for (name, n) in [("byte0", 8), ("byte1", 8), ("test", 1)] {
        out.push((name, at..at + n));
        at += n;
    }
    out
}

#[test]
fn the_cone_of_consumed_lies_within_halted_and_byte0() {
    for w in [8usize, 12] {
        let b = bit_blast(w, DEFAULT_MAX_ANDS, None).unwrap();
        let widths = b.output_widths();
        let start: usize = widths[..FIELD_COUNT].iter().sum();
        let consumed = &b.outputs()[start..start + 2];
        let layout = input_layout(w);
        let allowed: Vec<usize> = layout
            .iter()
            .filter(|(n, _)| matches!(*n, "halted" | "byte0"))
            .flat_map(|(_, r)| r.clone())
            .collect();
        let sup = support(&b, consumed);
        assert!(!sup.is_empty());
        assert!(
            sup.iter().all(|i| allowed.contains(i)),
            "W={w}: consumed depends on {sup:?}, allowed {allowed:?}"
        );
        // clocks and done_1 are the same function of the same two things.
        let rest = &b.outputs()[start + 2..];
        assert!(support(&b, rest).iter().all(|i| allowed.contains(i)));
    }
}

#[test]
fn outputs_do_not_depend_on_byte1_unless_the_instruction_has_two_bytes() {
    // Concrete form of the structural fact: change byte1 on a case that consumes < 2 bytes
    // and no output moves.
    let isa = Isa::new(12).unwrap();
    let blast = bit_blast(12, DEFAULT_MAX_ANDS, None).unwrap();
    let mut rng = Rng(0xB1);
    let mut checked = 0;
    for _ in 0..40 {
        let cases: Vec<Case> = (0..64).map(|_| any_case(&mut rng, 12)).collect();
        let mut other = cases.clone();
        for c in &mut other {
            c.byte1 = !c.byte1;
        }
        let a = blast
            .simulate(&flatten_batch(&pack_cases(&isa, &cases).unwrap()))
            .unwrap();
        let b = blast
            .simulate(&flatten_batch(&pack_cases(&isa, &other).unwrap()))
            .unwrap();
        // consumed bit 1 set means two bytes.
        let widths = blast.output_widths();
        let consumed_at: usize = widths[..FIELD_COUNT].iter().sum();
        let two = a[consumed_at + 1];
        for (x, y) in a.iter().zip(&b) {
            // Lanes that are not two-byte instructions must be identical.
            assert_eq!((x ^ y) & !two, 0);
        }
        checked += (!two).count_ones();
    }
    assert!(checked > 1000, "{checked}");
}

// ---- hostile callers (L2, L3) -------------------------------------------------------------

#[test]
fn simulate_refuses_a_wrong_length_instead_of_panicking() {
    let b = bit_blast(8, DEFAULT_MAX_ANDS, None).unwrap();
    let n = b.inputs();
    for len in [0, 1, n - 1, n + 1, 10_000] {
        assert_eq!(
            b.simulate(&vec![0; len]).err(),
            Some(IsaError::Shape {
                what: "simulation inputs",
                expected: n,
                got: len
            })
        );
    }
    assert!(b.simulate(&vec![0; n]).is_ok());
}

#[test]
fn an_absurd_and_budget_is_clamped_to_the_ceiling() {
    use ingot4_isa::symbolic::AND_CEILING;
    // usize::MAX must not mean "unbounded": the build still succeeds (the step is ~1.4k ANDs)
    // and a budget below the real size is still the typed error.
    let b = bit_blast(12, usize::MAX, None).unwrap();
    assert!(b.ands() < AND_CEILING);
    assert!(matches!(
        bit_blast(12, 0, None),
        Err(IsaError::Domain(hw_proof::DomainFault::TooLarge { .. }))
    ));
}
