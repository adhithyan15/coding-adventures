//! A SAT proof of the length rule, for every 64-bit value.
//!
//! The output grows only by `push`, and only when `admits(used, add, max)`
//! says so. If that rule keeps `used + add <= max`, computed one bit wider so
//! that nothing wraps, then by induction from the empty string (which the
//! crate creates itself; no caller touches the buffer) the output never passes
//! its cap. So we ask the solver for a counterexample:
//!
//! ```text
//!   used <= max  and  add <= max - used  and  used + add > max      (65 bits)
//! ```
//!
//! "Unsatisfiable" means there is none, and an independent DRAT checker
//! verifies that answer. The circuit is a hand transcription of `admits`, so
//! `the_code_is_the_rule` ties the two together on a complete small domain and
//! at the 64-bit edges.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::{self, BitVec};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf, SolveResult, Solver};
use mosaic_text_ingest::admits;

const WIDTH: usize = 64;

/// The counterexample circuit for a guard over `(aig, used, add, max)`.
fn counterexample(guard: fn(&mut Aig, &BitVec, &BitVec, &BitVec) -> Edge) -> (Aig, Edge) {
    let mut aig = Aig::new();
    let used = BitVec::input(&mut aig, WIDTH);
    let add = BitVec::input(&mut aig, WIDTH);
    let max = BitVec::input(&mut aig, WIDTH);
    // The invariant before the step, the guard, and the invariant broken after.
    let before = bv::ule(&mut aig, &used, &max);
    let allowed = guard(&mut aig, &used, &add, &max);
    let sum = {
        let used = bv::zext(&used, 1);
        let add = bv::zext(&add, 1);
        bv::add(&mut aig, &used, &add)
    };
    let max = bv::zext(&max, 1);
    let broken = bv::ugt(&mut aig, &sum, &max);
    let goal = aig.and_all(&[before, allowed, broken]);
    (aig, goal)
}

fn the_rule(aig: &mut Aig, used: &BitVec, add: &BitVec, max: &BitVec) -> Edge {
    let held = bv::ule(aig, used, max);
    let room = bv::sub(aig, max, used);
    let fits = bv::ule(aig, add, &room);
    aig.and(held, fits)
}

#[test]
fn no_admitted_step_passes_the_cap() {
    let (aig, goal) = counterexample(the_rule);
    let mut cnf = Cnf::new(0);
    Tseitin::new().assert_true(&aig, goal, &mut cnf);
    let mut solver = Solver::from_cnf_with_proof(&cnf);
    assert_eq!(solver.solve(), SolveResult::Unsat);
    let proof = solver
        .proof()
        .expect("proof logging enabled")
        .to_drat_text();
    drat_check::check(&write_dimacs(&cnf), &proof).expect("the checker accepts the proof");
}

/// The control: forget what is already used and the solver finds the overrun.
#[test]
fn a_guard_that_forgets_what_is_used_has_a_counterexample() {
    let (aig, goal) = counterexample(|aig, _, add, max| bv::ule(aig, add, max));
    let mut cnf = Cnf::new(0);
    Tseitin::new().assert_true(&aig, goal, &mut cnf);
    assert_eq!(Solver::from_cnf(&cnf).solve(), SolveResult::Sat);
}

#[test]
fn the_code_is_the_rule() {
    for used in 0..=255_usize {
        for add in 0..=255 {
            for max in 0..=255 {
                assert_eq!(admits(used, add, max), used <= max && used + add <= max);
            }
        }
    }
    let edges = [0, 1, 2, usize::MAX / 2, usize::MAX - 1, usize::MAX];
    for used in edges {
        for add in edges {
            for max in edges {
                let exact = used <= max && used as u128 + add as u128 <= max as u128;
                assert_eq!(admits(used, add, max), exact);
            }
        }
    }
}
