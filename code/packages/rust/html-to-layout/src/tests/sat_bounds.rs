//! SAT proofs of the two pieces of bounded arithmetic this crate relies on.
//! Each claim is checked for **every** 64-bit input at once: the solver is
//! asked for a counterexample, and `drat-check` certifies that there is none.
//!
//! The circuits are tied to the Rust code by simulating them against it, so a
//! proof about a formula nobody runs would fail here.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::{self, BitVec};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf, SolveResult, Solver};
use layout_grid::GridItemStyle;

use crate::grid::clamp_placement;
use crate::limits::{MAX_GRID_TRACKS, MAX_SELECTOR_PARTS};
use crate::selectors::Specificity;

/// Assert that `violation` is true for no input.
fn prove_impossible(g: &Aig, violation: Edge) {
    let mut cnf = Cnf::new(0);
    Tseitin::new().assert_true(g, violation, &mut cnf);
    let mut solver = Solver::from_cnf_with_proof(&cnf);
    assert_eq!(
        solver.solve(),
        SolveResult::Unsat,
        "there is a counterexample"
    );
    let proof = solver.proof().expect("proof logging is on").to_drat_text();
    drat_check::check(&write_dimacs(&cnf), &proof).expect("the kernel rejects the proof");
}

fn minimum(g: &mut Aig, a: &BitVec, b: &BitVec) -> BitVec {
    let less = bv::ult(g, a, b);
    bv::ite(g, less, a, b)
}

/// `clamp_placement` for a given start line and span:
/// `max(min(span, M + 1 - min(start, M)), 1)`. Returns the result and whether
/// the subtraction would underflow.
fn clamp_circuit(g: &mut Aig, start: &BitVec, span: &BitVec) -> (BitVec, Edge) {
    let tracks = BitVec::constant(64, MAX_GRID_TRACKS as u128);
    let past = BitVec::constant(64, MAX_GRID_TRACKS as u128 + 1);
    let one = BitVec::constant(64, 1);
    let held = minimum(g, start, &tracks);
    let underflow = bv::ult(g, &past, &held);
    let room = bv::sub(g, &past, &held);
    let clamped = minimum(g, span, &room);
    let empty = bv::ult(g, &clamped, &one);
    (bv::ite(g, empty, &one, &clamped), underflow)
}

#[test]
fn clamped_grid_items_end_inside_the_grid_for_every_start_and_span() {
    let mut g = Aig::new();
    let (start, span) = (BitVec::input(&mut g, 64), BitVec::input(&mut g, 64));
    let (result, underflow) = clamp_circuit(&mut g, &start, &span);
    let one = BitVec::constant(64, 1);
    let tracks = BitVec::constant(64, MAX_GRID_TRACKS as u128);
    // Lines are numbered from 1.
    let numbered = bv::ult(&mut g, &start, &one);
    let zero_based = bv::sub(&mut g, &start, &one);
    let end = bv::add(&mut g, &zero_based, &result);
    let wraps = bv::ult(&mut g, &end, &result);
    let too_far = bv::ult(&mut g, &tracks, &end);
    let too_wide = bv::ult(&mut g, &tracks, &result);
    let empty = bv::ult(&mut g, &result, &one);
    // Start lines reaching here are already clamped to 1..=M.
    let beyond = bv::ult(&mut g, &tracks, &start);
    let admitted = g.and(!numbered, !beyond);
    let bad = g.or_all(&[underflow, wraps, too_far, too_wide, empty]);
    let violation = g.and(admitted, bad);
    prove_impossible(&g, violation);

    // With no admitted-domain restriction there is still no underflow.
    prove_impossible(&g, underflow);
}

#[test]
fn the_grid_circuit_is_the_grid_code() {
    let edges = [
        1,
        2,
        MAX_GRID_TRACKS - 1,
        MAX_GRID_TRACKS,
        MAX_GRID_TRACKS + 1,
        usize::MAX,
    ];
    let mut g = Aig::new();
    let (start, span) = (BitVec::input(&mut g, 64), BitVec::input(&mut g, 64));
    let (result, _) = clamp_circuit(&mut g, &start, &span);
    for line in edges {
        for wanted in edges {
            let mut item = GridItemStyle {
                column_start: Some(line),
                column_span: wanted,
                ..GridItemStyle::default()
            };
            clamp_placement(&mut item);
            let inputs = [line, wanted]
                .iter()
                .flat_map(|value| (0..64).map(move |bit| (*value as u64) >> bit & 1 == 1))
                .collect::<Vec<_>>();
            let simulated = (0..64).fold(0u64, |total, bit| {
                total | u64::from(g.eval(result.bits[bit], &inputs)) << bit
            });
            assert_eq!(item.column_span as u64, simulated, "{line} {wanted}");
        }
    }
}

/// A selector adds at most one to one counter per part, and takes at most
/// `MAX_SELECTOR_PARTS` parts. Inductive step over 32-bit counters: from any
/// total no larger than the parts seen so far, one more part neither wraps nor
/// outruns the part count.
#[test]
fn specificity_counters_cannot_overflow() {
    let mut g = Aig::new();
    let total = BitVec::input(&mut g, 32);
    let parts = BitVec::input(&mut g, 32);
    let weight = g.input();
    let limit = BitVec::constant(32, MAX_SELECTOR_PARTS as u128);
    let one = BitVec::constant(32, 1);
    let zero = BitVec::constant(32, 0);
    let added = bv::ite(&mut g, weight, &one, &zero);
    let next_total = bv::add(&mut g, &total, &added);
    let next_parts = bv::add(&mut g, &parts, &one);
    let holds_before = bv::ule(&mut g, &total, &parts);
    let room = bv::ult(&mut g, &parts, &limit);
    let wrapped = bv::ult(&mut g, &next_total, &total);
    let outran = bv::ult(&mut g, &next_parts, &next_total);
    let over = bv::ult(&mut g, &limit, &next_total);
    let before = g.and(holds_before, room);
    let bad = g.or_all(&[wrapped, outran, over]);
    let violation = g.and(before, bad);
    prove_impossible(&g, violation);
}

/// And if a future limit made it possible, the counters saturate.
#[test]
fn specificity_addition_saturates() {
    let full = Specificity {
        inline: false,
        ids: u32::MAX,
        classes: u32::MAX,
        types: u32::MAX,
    };
    let one = Specificity {
        inline: false,
        ids: 1,
        classes: 1,
        types: 1,
    };
    assert_eq!(full.add(one), full);
    assert!(Specificity::INLINE > full);
}
