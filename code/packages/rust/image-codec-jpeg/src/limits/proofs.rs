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
//! A plane is largest for the component with the largest factors, and never
//! more than `(width + 31) * (height + 31)` samples, since an MCU is at most
//! 32 pixels across. The proofs use that bound, so they cover every layout.
//!
//! What they give:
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

struct Model {
    aig: Aig,
    width: BitVec,
    height: BitVec,
    pixels: BitVec,
    rgba_len: BitVec,
    /// The bound `(width + 31) * (height + 31)` on any plane.
    plane: BitVec,
}

fn model() -> Model {
    let mut aig = Aig::new();
    let width = BitVec::input(&mut aig, 16);
    let height = BitVec::input(&mut aig, 16);
    let (w, t) = (bv::zext(&width, BITS - 16), bv::zext(&height, BITS - 16));
    let pixels = bv::mul(&mut aig, &w, &t);
    let four = BitVec::constant(BITS, 4);
    let rgba_len = bv::mul(&mut aig, &pixels, &four);
    let padding = BitVec::constant(BITS, 31);
    let wide = bv::add(&mut aig, &w, &padding);
    let tall = bv::add(&mut aig, &t, &padding);
    let plane = bv::mul(&mut aig, &wide, &tall);
    Model {
        aig,
        width,
        height,
        pixels,
        rgba_len,
        plane,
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
    let mut m = model();
    let bound = (1u64 << 36) - 1;
    let rgba = at_most(&mut m.aig, &m.rgba_len, bound);
    let plane = at_most(&mut m.aig, &m.plane, bound);
    let all = m.aig.and(rgba, plane);
    assert!(!satisfiable(&m.aig, !all));
}

#[test]
fn on_32_bits_a_frame_whose_rgba_fits_has_planes_that_fit() {
    let max = i32::MAX as u64;
    let mut m = model();
    let premise = at_most(&mut m.aig, &m.rgba_len, max);
    let claim = at_most(&mut m.aig, &m.plane, max);
    let broken = m.aig.and(premise, !claim);
    assert!(!satisfiable(&m.aig, broken));
    // Negative control: without the premise there are frames that do not
    // fit, so the proof above is not vacuous.
    assert!(satisfiable(&m.aig, !claim));
}

#[test]
fn the_default_cap_keeps_every_buffer_within_32_bits() {
    let cap = DecodeLimits::default().max_pixels as u64;
    let mut m = model();
    let premise = at_most(&mut m.aig, &m.pixels, cap);
    let rgba = at_most(&mut m.aig, &m.rgba_len, 4 * cap);
    let plane = at_most(&mut m.aig, &m.plane, i32::MAX as u64);
    let claim = m.aig.and(rgba, plane);
    let broken = m.aig.and(premise, !claim);
    assert!(!satisfiable(&m.aig, broken));
}

#[test]
fn the_circuit_bounds_what_the_function_computes() {
    let unlimited = DecodeLimits {
        max_pixels: usize::MAX,
        ..DecodeLimits::default()
    };
    let samples = [1u16, 2, 7, 8, 9, 15, 16, 17, 33, 255, 4096, 65534, 65535];
    let m = model();
    let layouts: Vec<Sampling> = (0..=u8::MAX).filter_map(Sampling::from_byte).collect();
    for width in samples {
        for height in samples {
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
            for &max in &layouts {
                // 32-bit hosts refuse the largest of these.
                if let Ok(frame) = FrameLayout::plan(width, height, max, &unlimited) {
                    assert_eq!(value(&m.rgba_len), frame.rgba_len as u64);
                    assert!(frame.plane_len(max) as u64 <= value(&m.plane));
                }
            }
        }
    }
}

/// CWE-131 (wrong buffer size). Every 8x8 block the decoder writes lies
/// inside its component's plane: for all four factors each way and every MCU
/// count below 16, there is no MCU and block whose last sample is past
/// `plane_len`.
///
/// The solver sees the two formulas, `decoder::block_origin` and
/// `FrameLayout::plane_len`; the loop below holds that model to the code.
#[test]
fn cwe_131_every_block_lies_inside_its_plane() {
    const SMALL: usize = 4;
    for (h, v) in (1..=4u128).flat_map(|h| (1..=4u128).map(move |v| (h, v))) {
        let mut aig = Aig::new();
        let input = |aig: &mut Aig, bits| {
            let value = BitVec::input(aig, bits);
            bv::zext(&value, 24 - bits)
        };
        let wide = input(&mut aig, SMALL);
        let tall = input(&mut aig, SMALL);
        let row = input(&mut aig, SMALL);
        let column = input(&mut aig, SMALL);
        let block_row = input(&mut aig, 2);
        let block_column = input(&mut aig, 2);
        let constant = |x: u128| BitVec::constant(24, x);
        let below = |aig: &mut Aig, a: &BitVec, b: &BitVec| {
            let one = BitVec::constant(24, 1);
            let next = bv::add(aig, a, &one);
            bv::ule(aig, &next, b)
        };

        let stride = bv::mul(&mut aig, &wide, &constant(8 * h));
        let line = bv::mul(&mut aig, &row, &constant(v));
        let line = bv::add(&mut aig, &line, &block_row);
        // The last of the block's eight lines.
        let line = bv::mul(&mut aig, &line, &constant(8));
        let line = bv::add(&mut aig, &line, &constant(7));
        let start = bv::mul(&mut aig, &line, &stride);
        let across = bv::mul(&mut aig, &column, &constant(h));
        let across = bv::add(&mut aig, &across, &block_column);
        let across = bv::mul(&mut aig, &across, &constant(8));
        let across = bv::add(&mut aig, &across, &constant(8));
        let end = bv::add(&mut aig, &start, &across);
        let lines = bv::mul(&mut aig, &tall, &constant(8 * v));
        let plane = bv::mul(&mut aig, &stride, &lines);

        let premise = [
            below(&mut aig, &row, &tall),
            below(&mut aig, &column, &wide),
            below(&mut aig, &block_row, &constant(v)),
            below(&mut aig, &block_column, &constant(h)),
        ]
        .into_iter()
        .fold(Edge::TRUE, |all, edge| aig.and(all, edge));
        let inside = bv::ule(&mut aig, &end, &plane);
        let broken = aig.and(premise, !inside);
        assert!(!satisfiable(&aig, broken), "{h}x{v}");
        // Negative control: the premise is satisfiable, and without the
        // bound on the MCU row there is a block outside.
        assert!(satisfiable(&aig, premise));
        assert!(satisfiable(&aig, !inside));

        // The model and the code agree on the last block of small frames.
        let sampling = Sampling {
            h: h as usize,
            v: v as usize,
        };
        for (wide, tall) in [(1, 1), (2, 3), (15, 15)] {
            let stride = wide * sampling.h * 8;
            let origin = crate::decoder::block_origin(
                (tall - 1, wide - 1),
                (sampling.v - 1, sampling.h - 1),
                sampling,
                stride,
            );
            let side = |mcus: usize, factor: usize| u16::try_from(mcus * factor * 8).unwrap();
            let layout = FrameLayout::plan(
                side(wide, sampling.h),
                side(tall, sampling.v),
                sampling,
                &DecodeLimits::default(),
            )
            .unwrap();
            assert_eq!(origin + 7 * stride + 8, layout.plane_len(sampling));
        }
    }
}
