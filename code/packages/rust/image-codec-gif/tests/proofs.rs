//! SAT proofs of the arithmetic the codec rests on, certified by `drat-check`.
//!
//! * **LZW code width (IC07 §7.4).** The codec never computes
//!   `min(12, bit_length(next_code))`; it keeps a width and bumps it. By
//!   induction over every table state: if the width is right before an entry
//!   is added, the bump rule makes it right after. Base case and the real
//!   Rust functions are covered by the exhaustive test in `src/lzw.rs`; here
//!   the step is proved for every 13-bit `next_code` and 4-bit width at once,
//!   and a threshold that is off by one is shown to be refutable.
//! * **Size arithmetic.** Sides within the GIF limit give an encoder buffer
//!   length under 2^35, which needs `u64` and never wraps it. A pixel count
//!   within the decoder's limit gives a canvas that fits 32 bits.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::integer_division_remainder_used
)]

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::{self, BitVec};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf, SolveResult, Solver};

/// Is there an input making `violation` true? `false` comes with a proof the
/// independent checker accepts.
fn satisfiable(g: &Aig, violation: Edge) -> bool {
    let mut cnf = Cnf::new(0);
    Tseitin::new().assert_true(g, violation, &mut cnf);
    let mut solver = Solver::from_cnf_with_proof(&cnf);
    match solver.solve() {
        SolveResult::Sat => true,
        SolveResult::Unsat => {
            let proof = solver.proof().unwrap().to_drat_text();
            drat_check::check(&write_dimacs(&cnf), &proof).expect("certificate");
            false
        }
        other => panic!("solver gave up: {other:?}"),
    }
}

const BITS: usize = 16;

fn constant(value: u128) -> BitVec {
    BitVec::constant(BITS, value)
}

/// `min(12, bit_length(n))`, written as a chain of comparisons.
fn reference_width(g: &mut Aig, n: &BitVec) -> BitVec {
    let mut width = constant(0);
    for bit in 0..12u32 {
        let reaches = bv::uge(g, n, &constant(1 << bit));
        width = bv::ite(g, reaches, &constant(u128::from(bit) + 1), &width);
    }
    width
}

/// One bump of the incremental rule: `width < 12 && n >= (1 << width) + slack`.
/// `slack` 0 is the decoder's `>=`; 1 is the encoder's `>`.
fn bump(g: &mut Aig, n: &BitVec, width: &BitVec, slack: u128) -> BitVec {
    let below_max = bv::ult(g, width, &constant(12));
    let power = bv::shl(g, &constant(1), width);
    let threshold = bv::add(g, &power, &constant(slack));
    let reached = bv::uge(g, n, &threshold);
    let grow = g.and(below_max, reached);
    let wider = bv::add(g, width, &constant(1));
    bv::ite(g, grow, &wider, width)
}

/// Is the step refutable? `n` is the adding side's `next_code` after the new
/// entry, `lag` how far the code it then writes or reads trails `n` (the
/// encoder is one entry ahead).
fn step_has_counterexample(lag: u128, slack: u128) -> bool {
    let mut g = Aig::new();
    let n = BitVec::input(&mut g, BITS);
    // Table states: from the smallest first dynamic code (6) to full (4096).
    let low = bv::uge(&mut g, &n, &constant(7));
    let high = bv::ule(&mut g, &n, &constant(4096));
    let before = bv::sub(&mut g, &n, &constant(1 + lag));
    let after = bv::sub(&mut g, &n, &constant(lag));
    let width = reference_width(&mut g, &before);
    let expected = reference_width(&mut g, &after);
    let got = bump(&mut g, &n, &width, slack);
    let same = bv::eq(&mut g, &got, &expected);
    let in_range = g.and(low, high);
    let violation = g.and(in_range, !same);
    satisfiable(&g, violation)
}

#[test]
fn decoder_width_step_is_right_in_every_table_state() {
    assert!(!step_has_counterexample(0, 0));
    // Negative control: the #23224 bug, one code early, is caught.
    assert!(step_has_counterexample(0, u128::MAX));
}

#[test]
fn encoder_width_step_is_right_in_every_table_state() {
    assert!(!step_has_counterexample(1, 1));
    // Negative control: using the decoder's threshold widens too soon.
    assert!(step_has_counterexample(1, 0));
}

#[test]
fn encoder_buffer_length_needs_64_bits_and_no_more_than_35() {
    let mut g = Aig::new();
    let w = BitVec::input(&mut g, 64);
    let h = BitVec::input(&mut g, 64);
    let side = BitVec::constant(64, 65535);
    let w_ok = bv::ule(&mut g, &w, &side);
    let h_ok = bv::ule(&mut g, &h, &side);
    let sides_ok = g.and(w_ok, h_ok);
    let pixels = bv::mul(&mut g, &w, &h);
    let bytes = bv::shl_const(&pixels, 2);
    let small = bv::ult(&mut g, &bytes, &BitVec::constant(64, 1 << 35));
    let violation = g.and(sides_ok, !small);
    assert!(!satisfiable(&g, violation));
    // Why the comparison is not made in a 32-bit `usize`.
    let past_32 = bv::ugt(&mut g, &bytes, &BitVec::constant(64, u128::from(u32::MAX)));
    let wraps = g.and(sides_ok, past_32);
    assert!(satisfiable(&g, wraps));
}

#[test]
fn accepted_decoder_dimensions_cannot_overflow_32_bits() {
    let mut g = Aig::new();
    let w = BitVec::input(&mut g, 64);
    let h = BitVec::input(&mut g, 64);
    let side = BitVec::constant(64, 131070);
    let pixels = bv::mul(&mut g, &w, &h);
    let w_ok = bv::ule(&mut g, &w, &side);
    let h_ok = bv::ule(&mut g, &h, &side);
    let limit = BitVec::constant(64, image_codec_gif::MAX_PIXELS as u128);
    let count_ok = bv::ule(&mut g, &pixels, &limit);
    let accepted = g.and_all(&[w_ok, h_ok, count_ok]);
    let bytes = bv::shl_const(&pixels, 2);
    let fits = bv::ule(&mut g, &bytes, &BitVec::constant(64, u128::from(u32::MAX)));
    let violation = g.and(accepted, !fits);
    assert!(!satisfiable(&g, violation));
    // The hypotheses are not vacuous.
    assert!(satisfiable(&g, accepted));
}
