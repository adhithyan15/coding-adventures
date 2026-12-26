//! SAT proofs about [`FrameLayout::plan`]'s arithmetic, for **every** 16-bit
//! width and height and all four sampling layouts, not a sample of them.
//!
//! The method: build the same sums as a circuit, ask the solver for inputs
//! that break a claim, and require it to answer "there are none", with a
//! proof that an independent checker (DRAT) accepts.
//!
//! ```text
//!   width, height ──► circuit of plan()'s sums ──► premise AND NOT claim
//!                                                        │
//!                                   cdcl-sat: UNSAT ◄────┘ ──► drat-check
//! ```
//!
//! The circuit is a model, so the last test runs it beside the real function.
//!
//! What the proofs give:
//!
//! 1. the `u64` sums cannot overflow (every value is below 2^36);
//! 2. on a 32-bit target, if the RGBA buffer fits `isize::MAX` then so does
//!    every plane, so comparing RGBA alone is enough;
//! 3. within the default pixel cap every buffer fits a 32-bit `isize`.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::{self, BitVec};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf, SolveResult, Solver};

use super::{DecodeLimits, FrameLayout, Sampling};

/// Wide enough for every intermediate value of 16-bit inputs.
const BITS: usize = 40;

const LAYOUTS: [(usize, usize); 4] = [(1, 1), (2, 1), (1, 2), (2, 2)];

struct Model {
    aig: Aig,
    width: BitVec,
    height: BitVec,
    pixels: BitVec,
    rgba_len: BitVec,
    luma_len: BitVec,
    chroma_len: BitVec,
    scan_bits: BitVec,
}

/// `ceil(value / divisor)` for a power-of-two divisor.
fn ceil_shift(aig: &mut Aig, value: &BitVec, divisor: usize) -> BitVec {
    let shift = divisor.trailing_zeros() as usize;
    let round = BitVec::constant(BITS, divisor as u128 - 1);
    let sum = bv::add(aig, value, &round);
    bv::lshr_const(&sum, shift)
}

fn times(aig: &mut Aig, value: &BitVec, factor: u128) -> BitVec {
    let factor = BitVec::constant(BITS, factor);
    bv::mul(aig, value, &factor)
}

fn model(h: usize, v: usize) -> Model {
    let mut aig = Aig::new();
    let width = BitVec::input(&mut aig, 16);
    let height = BitVec::input(&mut aig, 16);
    let (w, t) = (bv::zext(&width, BITS - 16), bv::zext(&height, BITS - 16));
    let pixels = bv::mul(&mut aig, &w, &t);
    let rgba_len = times(&mut aig, &pixels, 4);
    let mcus_wide = ceil_shift(&mut aig, &w, 8 * h);
    let mcus_tall = ceil_shift(&mut aig, &t, 8 * v);
    let mcus = bv::mul(&mut aig, &mcus_wide, &mcus_tall);
    let chroma_len = times(&mut aig, &mcus, 64);
    let luma_len = times(&mut aig, &chroma_len, (h * v) as u128);
    let scan_bits = times(&mut aig, &mcus, (h * v + 2) as u128 * 2);
    Model {
        aig,
        width,
        height,
        pixels,
        rgba_len,
        luma_len,
        chroma_len,
        scan_bits,
    }
}

fn at_most(aig: &mut Aig, value: &BitVec, limit: u64) -> Edge {
    let limit = BitVec::constant(BITS, u128::from(limit));
    bv::ule(aig, value, &limit)
}

/// Is there any input satisfying `edge`? An "no" is certified.
fn satisfiable(aig: &Aig, edge: Edge) -> bool {
    let mut cnf = Cnf::new(0);
    Tseitin::new().assert_true(aig, edge, &mut cnf);
    let mut solver = Solver::from_cnf_with_proof(&cnf);
    match solver.solve() {
        SolveResult::Sat => true,
        SolveResult::Unsat => {
            let proof = solver.proof().expect("proof logging is on");
            drat_check::check(&write_dimacs(&cnf), &proof.to_drat_text()).expect("DRAT proof");
            false
        }
        SolveResult::Unknown => panic!("the solver gave up"),
    }
}

#[test]
fn no_sum_can_overflow_u64() {
    for (h, v) in LAYOUTS {
        let mut m = model(h, v);
        let bound = (1u64 << 36) - 1;
        let values = [&m.rgba_len, &m.luma_len, &m.chroma_len, &m.scan_bits];
        let fits: Vec<Edge> = values
            .iter()
            .map(|value| at_most(&mut m.aig, value, bound))
            .collect();
        let all = m.aig.and_all(&fits);
        assert!(!satisfiable(&m.aig, !all), "{h}x{v}");
    }
}

#[test]
fn on_32_bits_a_frame_whose_rgba_fits_has_planes_that_fit() {
    let max = i32::MAX as u64;
    for (h, v) in LAYOUTS {
        let mut m = model(h, v);
        let premise = at_most(&mut m.aig, &m.rgba_len, max);
        let luma = at_most(&mut m.aig, &m.luma_len, max);
        let chroma = at_most(&mut m.aig, &m.chroma_len, max);
        let claim = m.aig.and(luma, chroma);
        let broken = m.aig.and(premise, !claim);
        assert!(!satisfiable(&m.aig, broken), "{h}x{v}");
        // Negative control: without the premise there are frames that do not
        // fit, so the proof above is not vacuous.
        assert!(satisfiable(&m.aig, !claim), "{h}x{v}");
    }
}

#[test]
fn the_default_cap_keeps_every_buffer_within_32_bits() {
    let cap = DecodeLimits::default().max_pixels as u64;
    for (h, v) in LAYOUTS {
        let mut m = model(h, v);
        let premise = at_most(&mut m.aig, &m.pixels, cap);
        let rgba = at_most(&mut m.aig, &m.rgba_len, 4 * cap);
        let luma = at_most(&mut m.aig, &m.luma_len, i32::MAX as u64);
        let claim = m.aig.and(rgba, luma);
        let broken = m.aig.and(premise, !claim);
        assert!(!satisfiable(&m.aig, broken), "{h}x{v}");
    }
}

#[test]
fn the_circuit_computes_what_the_function_computes() {
    let unlimited = DecodeLimits {
        max_pixels: usize::MAX,
        ..DecodeLimits::default()
    };
    let samples = [1u16, 2, 7, 8, 9, 15, 16, 17, 255, 4096, 65534, 65535];
    for (h, v) in LAYOUTS {
        let m = model(h, v);
        for width in samples {
            for height in samples {
                let Ok(frame) = FrameLayout::plan(width, height, Sampling { h, v }, &unlimited)
                else {
                    // 32-bit hosts refuse the largest of these.
                    continue;
                };
                let inputs: Vec<bool> = (0..16)
                    .map(|i| width >> i & 1 == 1)
                    .chain((0..16).map(|i| height >> i & 1 == 1))
                    .collect();
                assert_eq!(m.width.width() + m.height.width(), inputs.len());
                let value = |bits: &BitVec| {
                    (0..BITS).fold(0u64, |acc, i| {
                        let bit = bv::extract(bits, i, i).msb();
                        acc | u64::from(m.aig.eval(bit, &inputs)) << i
                    })
                };
                assert_eq!(value(&m.rgba_len), frame.rgba_len as u64);
                assert_eq!(value(&m.luma_len), frame.luma_len as u64);
                assert_eq!(value(&m.chroma_len), frame.chroma_len as u64);
                assert_eq!(value(&m.scan_bits).div_ceil(8), frame.min_scan_bytes as u64);
            }
        }
    }
}
