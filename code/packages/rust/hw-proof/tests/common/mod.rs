//! Shared test designs and specifications: hand-built with `hnl-builder`, converted by
//! `hnl_flat::from_netlist` (the HNL -> HNLF path of VER18 3.2), then imported by `hnl-aig`
//! inside `hw_proof::prove`.
#![allow(dead_code)]

pub mod toy;

use gate_netlist_format::Netlist;
use hnl_builder::{NetlistBuilder, Sig};
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BvDomain, Pred, Spec, SpecIo, SpecOut};

pub fn flat(nl: Netlist) -> FlatNetlist {
    from_netlist(&nl).expect("from_netlist")
}

/// A full adder written differently from `bit_blaster::bv::add`: the carry is the majority
/// `ab | ac | bc` and the sum is a three-input XOR cell, so the miter does not collapse.
fn full_adder(b: &mut NetlistBuilder, x: Sig, y: Sig, c: Sig) -> (Sig, Sig) {
    let s = b.cell("XOR3", &[x, y, c]);
    let xy = b.and(x, y);
    let xc = b.and(x, c);
    let yc = b.and(y, c);
    let cout = b.or_n(&[xy, xc, yc]);
    (s, cout)
}

/// A `w`-bit ripple adder: inputs a, b (w bits), cin; outputs sum (w bits), cout.
pub fn adder(w: usize) -> FlatNetlist {
    let mut b = NetlistBuilder::new("adder");
    let a = b.input("a", w);
    let x = b.input("b", w);
    let cin = b.input_bit("cin");
    let mut carry = cin;
    let mut sum = Vec::new();
    for k in 0..w {
        let (s, c) = full_adder(&mut b, a[k], x[k], carry);
        sum.push(s);
        carry = c;
    }
    b.output_bus("sum", &sum);
    b.output_sig("cout", carry);
    flat(b.finish().expect("adder builds"))
}

/// The adder built the way `bit-blaster` builds it (xor, and, or): after import it is the same
/// AIG as the specification's, so the miter collapses by structural hashing.
pub fn adder_bv_style(w: usize) -> FlatNetlist {
    let mut b = NetlistBuilder::new("adder");
    let a = b.input("a", w);
    let x = b.input("b", w);
    let cin = b.input_bit("cin");
    let mut carry = cin;
    let mut sum = Vec::new();
    for k in 0..w {
        let half = b.xor(a[k], x[k]);
        sum.push(b.xor(half, carry));
        let both = b.and(a[k], x[k]);
        let prop = b.and(carry, half);
        carry = b.or(both, prop);
    }
    b.output_bus("sum", &sum);
    b.output_sig("cout", carry);
    flat(b.finish().expect("adder builds"))
}

/// `y = s ? b : a` over `w` bits.
pub fn mux(w: usize) -> FlatNetlist {
    let mut bl = NetlistBuilder::new("mux");
    let a = bl.input("a", w);
    let x = bl.input("b", w);
    let s = bl.input_bit("s");
    let y = bl.mux_bus(&a, &x, s);
    bl.output_bus("y", &y);
    flat(bl.finish().expect("mux builds"))
}

/// The mod-3 counter of VER18 3.8: `clk`, `rst` in; `q` (2 bits, the effective state) out.
pub fn counter() -> FlatNetlist {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.nor(q1, q0);
    let d1 = b.buf(q0);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("counter builds"))
}

/// The mod-3 counter with one more input, `spare`, that nothing reads (`sabotaged`: with the
/// `OR2` of [`counter_or`]). A second variable input is what lets two reset predicates differ
/// while both are honest: `rst`, and the narrower `rst & spare`.
pub fn counter_spare(sabotaged: bool) -> FlatNetlist {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let _spare = b.input_bit("spare");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = if sabotaged {
        b.or(q1, q0)
    } else {
        b.nor(q1, q0)
    };
    let d1 = b.buf(q0);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("counter builds"))
}

/// `Rst(i) = input 1 & input 2`: on [`counter_spare`], `rst & spare`; on [`latch`],
/// `rst & in`. A reset claim under it is true where the claim under `rst` is, and says less.
pub struct RstAndNext;

impl Pred for RstAndNext {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.and(&io.inputs[1], &io.inputs[2])
    }
}

/// The mod-3 counter with the sabotage of VER18 5.5: `NOR2(q1,q0)` replaced by `OR2(q1,q0)`,
/// so state 1 goes to 3 and the invariant `!(q1 & q0)` is not preserved.
pub fn counter_or() -> FlatNetlist {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.or(q1, q0);
    let d1 = b.buf(q0);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("counter builds"))
}

/// VER18 5.3's sticky `halted`: inputs `clk`, `rst`, `hlt`; `halted` is set by `hlt` and stays
/// set. `with_reset = false`: a plain `DFF` with `D = OR2(halted, hlt)` and **no reset path**, so
/// a simulator that powers up at 0 and is reset sees nothing wrong. `true`: `DFF_R`.
pub fn sticky(with_reset: bool) -> FlatNetlist {
    let mut b = NetlistBuilder::new("sticky");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let hlt = b.input_bit("hlt");
    let halted = b.wire("halted");
    let d = b.or(halted, hlt);
    if with_reset {
        b.dff_r_into(d, clk, rst, halted);
    } else {
        b.dff_into(d, clk, halted);
    }
    b.output_sig("halted", halted);
    flat(b.finish().expect("sticky builds"))
}

/// `Rst(i) = rst`: input port 1 in the designs above.
pub struct RstInput;

impl Pred for RstInput {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// `P(s) = !(q1 & q0)` named for the invariant tests (same as [`NotThree`]).
/// `P(s) = !(q0 & !q1)`: "the counter is not in state 1" (true but not preserved by the
/// counter, a wrong invariant: 0 goes to 1).
pub struct NotOne;

impl Pred for NotOne {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let q0 = d.bit(&io.state, 0);
        let q1 = d.bit(&io.state, 1);
        let nq1 = d.not(&q1);
        let one = d.and(&q0, &nq1);
        d.not(&one)
    }
}

/// `x' = y`, `y' = 0` (flops `x`, `y`, both `DFF_R` on `rst`). `!x` is true after reset but not
/// inductive (0,1 -> 1,0); `!x and !y` is.
pub fn shift_zero() -> FlatNetlist {
    let mut b = NetlistBuilder::new("shift_zero");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let x = b.wire("x");
    let y = b.wire("y");
    let zero = b.konst(false);
    b.dff_r_into(y, clk, rst, x);
    b.dff_r_into(zero, clk, rst, y);
    b.output_bus("q", &vec![x, y]);
    flat(b.finish().expect("shift_zero builds"))
}

/// `x' = !x`, `y' = !x`: from `!x and !y` the next state is `x = y = 1`, which violates both
/// conjuncts at once, and each conjunct is "supported" by the other on the next state.
pub fn circular() -> FlatNetlist {
    let mut b = NetlistBuilder::new("circular");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let x = b.wire("x");
    let y = b.wire("y");
    let nx = b.not(x);
    b.dff_r_into(nx, clk, rst, x);
    b.dff_r_into(nx, clk, rst, y);
    b.output_bus("q", &vec![x, y]);
    flat(b.finish().expect("circular builds"))
}

/// A 2-bit up counter that wraps (0 1 2 3 0 ..), reset to 0: `!(q1 & q0)` holds for the first
/// three states after reset and then fails, and is not inductive.
pub fn up4() -> FlatNetlist {
    let mut b = NetlistBuilder::new("up4");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.not(q0);
    let d1 = b.xor(q1, q0);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("up4 builds"))
}

/// `x' = x | in`, `x` reset by `rst` (ports `clk`, `rst`, `in`): `!x` is inductive only under
/// the environment `!in`.
pub fn latch() -> FlatNetlist {
    let mut b = NetlistBuilder::new("latch");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let inp = b.input_bit("in");
    let x = b.wire("x");
    let d = b.or(x, inp);
    b.dff_r_into(d, clk, rst, x);
    b.output_sig("x", x);
    flat(b.finish().expect("latch builds"))
}

/// The mod-3 counter with `q1`'s reset path removed: a plain `DFF` that holds its value
/// (`D = q1`). (A plain `DFF` whose `D` reads a reset flop, as the real `q1` does, would still
/// be cleared: it loads the reset flop's *effective* output, VER18 3.5.)
pub fn counter_no_reset_on_q1() -> FlatNetlist {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.nor(q1, q0);
    let d1 = b.buf(q1);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_into(d1, clk, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("counter builds"))
}

/// `!state[k]`.
pub struct StateLow(pub usize);

impl Pred for StateLow {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let b = d.bit(&io.state, self.0);
        d.not(&b)
    }
}

/// `!input port k` (1 bit).
pub struct InputLow(pub usize);

impl Pred for InputLow {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.not(&io.inputs[self.0])
    }
}

/// The constant predicate.
pub struct Const(pub bool);

impl Pred for Const {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> D::V {
        d.constant(1, u128::from(self.0))
    }
}

/// `!(q1 & q0)` written as a mux, a different structure for the same function as
/// [`NotThree`] (so its structural digest differs).
pub struct NotThreeMux;

impl Pred for NotThreeMux {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let q0 = d.bit(&io.state, 0);
        let q1 = d.bit(&io.state, 1);
        let nq1 = d.not(&q1);
        let one = d.constant(1, 1);
        d.mux(&q0, &nq1, &one)
    }
}

// ------------------------------------------------------------------ specs --

/// `{cout, sum} = a + b + cin`, the integer sum, written with `add` on zero-extended values.
pub struct AdderSpec {
    pub w: usize,
    /// Off-by-one in the carry-in handling (a wrong specification).
    pub bug: bool,
}

impl Spec for AdderSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let zero = d.constant(1, 0);
        let a = d.concat(&zero, &io.inputs[0]);
        let b = d.concat(&zero, &io.inputs[1]);
        let high = d.constant(self.w, 0);
        let c = d.concat(&high, &io.inputs[2]);
        let c = if self.bug { d.not(&c) } else { c };
        let t = d.add(&a, &b);
        let t = d.add(&t, &c);
        let sum = d.slice(&t, self.w - 1, 0);
        let cout = d.bit(&t, self.w);
        SpecOut {
            outputs: vec![sum, cout],
            next: None,
        }
    }
}

pub struct MuxSpec;

impl Spec for MuxSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let y = d.mux(&io.inputs[2], &io.inputs[1], &io.inputs[0]);
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

/// The counter, one clock: ports are `clk` (clock, reads 0) and `rst`; state `q = (q0, q1)`.
/// The successor is the mod-3 count, written with comparisons and muxes (not the netlist's
/// NOR/BUF recipe). State 3 is "undefined" for the specification and returns to 0; the
/// netlist sends 3 to 2, so the claim needs the invariant `q != 3`.
pub struct CounterSpec;

impl Spec for CounterSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let rst = io.inputs[1].clone();
        let q = io.state.clone();
        let zero2 = d.constant(2, 0);
        let one = d.constant(2, 1);
        let two = d.constant(2, 2);
        let is0 = d.eq(&q, &zero2);
        let is1 = d.eq(&q, &one);
        let after1 = d.mux(&is1, &two, &zero2);
        let succ = d.mux(&is0, &one, &after1);
        let next = d.mux(&rst, &zero2, &succ);
        let q_eff = d.mux(&rst, &zero2, &q);
        SpecOut {
            outputs: vec![q_eff],
            next: Some(next),
        }
    }
}

/// `Inv(s) = !(q1 & q0)`.
pub struct NotThree;

impl Pred for NotThree {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let q0 = d.bit(&io.state, 0);
        let q1 = d.bit(&io.state, 1);
        let both = d.and(&q0, &q1);
        d.not(&both)
    }
}

/// `Env(i) = !rst`.
pub struct NoReset;

impl Pred for NoReset {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.not(&io.inputs[1])
    }
}

/// A bad environment: reads the state.
pub struct ReadsState;

impl Pred for ReadsState {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.bit(&io.state, 0)
    }
}

/// A contradictory environment: `rst & !rst`.
pub struct Contradiction;

impl Pred for Contradiction {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let r = io.inputs[1].clone();
        let n = d.not(&r);
        d.and(&r, &n)
    }
}

// ---------------------------------------------------------------- helpers --

use hnl_aig::import;
use hw_proof::{Code, Failure};

/// The outputs of `net` at one primary-input point (`i` bits in AIG-input order), via the AIG
/// evaluator, as bits in port order.
pub fn impl_outputs(net: &FlatNetlist, i: &[bool], s: &[bool]) -> Vec<bool> {
    let cut = import(net).expect("imports");
    let w = |bits: &[bool]| -> Vec<u64> { bits.iter().map(|&b| if b { !0 } else { 0 }).collect() };
    let st = cut.step64(&w(i), &w(s)).expect("step");
    st.o.iter().map(|x| x & 1 == 1).collect()
}

/// `value` of `bits[lo..lo+n]`, LSB first.
pub fn field(bits: &[bool], lo: usize, n: usize) -> u64 {
    (0..n).fold(0, |acc, k| acc | (u64::from(bits[lo + k]) << k))
}

/// The ground truth for a `w`-bit adder netlist: does it equal `a + b + cin` everywhere?
pub fn adder_is_correct(net: &FlatNetlist, w: usize) -> bool {
    for p in 0..(1u64 << (2 * w + 1)) {
        let i: Vec<bool> = (0..2 * w + 1).map(|k| (p >> k) & 1 == 1).collect();
        let (a, b, c) = (field(&i, 0, w), field(&i, w, w), field(&i, 2 * w, 1));
        let o = impl_outputs(net, &i, &[]);
        let want = a + b + c;
        if field(&o, 0, w) != want & ((1 << w) - 1) || field(&o, w, 1) != want >> w {
            return false;
        }
    }
    true
}

pub fn finding(f: &Failure) -> Option<Code> {
    f.code()
}

/// `y = a ^ b` over 1-bit inputs.
pub fn xor2() -> FlatNetlist {
    let mut b = NetlistBuilder::new("xor2");
    let x = b.input_bit("a");
    let y = b.input_bit("b");
    let o = b.xor(x, y);
    b.output_sig("y", o);
    flat(b.finish().unwrap())
}

/// Written like the netlist: the same AIG, so the miter collapses by structural hashing.
pub struct XorSame;

impl Spec for XorSame {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let y = d.xor(&io.inputs[0], &io.inputs[1]);
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

/// Written differently: `a ? !b : b` (a different AIG, so the miter does not fold).
pub struct XorMux;

impl Spec for XorMux {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let nb = d.not(&io.inputs[1]);
        let y = d.mux(&io.inputs[0], &nb, &io.inputs[1]);
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

/// `Env(i) = a & b`: pins both inputs.
pub struct BothOne;

impl Pred for BothOne {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.and(&io.inputs[0], &io.inputs[1])
    }
}

/// The native-integer form of the `w`-bit adder: `a + b + cin` as machine integers.
pub fn adder_native(w: usize) -> impl Fn(&hw_proof::NativeIo) -> hw_proof::NativeOut {
    move |io| {
        let t = io.inputs[0] + io.inputs[1] + io.inputs[2];
        hw_proof::NativeOut {
            outputs: vec![t & ((1 << w) - 1), t >> w],
            next: 0,
        }
    }
}

/// `Env(i) = !cin`: restricts the adder to carry-in 0.
pub struct CinZero;

impl hw_proof::Pred for CinZero {
    fn eval<D: hw_proof::BvDomain>(&self, d: &mut D, io: &hw_proof::SpecIo<D::V>) -> D::V {
        d.not(&io.inputs[2])
    }
}

// ------------------------------------------------- checked entry points --
//
// Every suite calls the engine through these wrappers (they shadow the crate's functions of
// the same names through `use common::*`). Each one looks at the `Failure` it is about to hand
// back and panics if its `Display` carries a forbidden word (VER18 8.6): so every message any
// test of any suite provokes is checked, not only the ones a single test lists.

use hw_proof::control::{ConjOutcome, ControlOutcome, PredicateDigests};
use hw_proof::enumerate::EnumResult;
use hw_proof::labels::forbidden_word_in;
use hw_proof::{Calibration, Claim, Generated, Job, Limits, Mutation, Report};

/// Pass `r` through, after checking the message of a failure.
pub fn clean<T>(r: Result<T, Failure>) -> Result<T, Failure> {
    if let Err(e) = &r {
        let m = e.to_string();
        assert_eq!(
            forbidden_word_in(&m),
            None,
            "a failure message carries a forbidden word: {m}"
        );
    }
    r
}

pub fn prove(claim: &Claim<'_>, net: &FlatNetlist, limits: &Limits) -> Result<Report, Failure> {
    clean(hw_proof::prove(claim, net, limits))
}

pub fn calibrate(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<Calibration, Failure> {
    clean(hw_proof::calibrate(claim, net, limits))
}

pub fn obligation_cnf(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<cdcl_sat::Cnf, Failure> {
    clean(hw_proof::obligation_cnf(claim, net, limits))
}

pub fn gen(chip: &str, limits: &Limits, jobs: &[Job<'_>]) -> Result<Generated, Failure> {
    clean(hw_proof::gen(chip, limits, jobs))
}

pub fn check(
    chip: &str,
    limits: &Limits,
    jobs: &[Job<'_>],
    committed: &str,
) -> Result<Generated, Failure> {
    clean(hw_proof::check(chip, limits, jobs, committed))
}

pub fn enumerate(
    claim: &Claim<'_>,
    cut: &hnl_aig::CutAig,
    enum_bits: u32,
    flip: Option<usize>,
    probe: Option<u64>,
) -> Result<EnumResult, Failure> {
    clean(hw_proof::enumerate::enumerate(
        claim, cut, enum_bits, flip, probe,
    ))
}

/// The reference a stand-alone control run compares its rebuilt predicates with: the digests
/// of the claim built on `cut` (what `prove` takes from the miter it solved).
pub fn reference(claim: &Claim<'_>, cut: &hnl_aig::CutAig) -> PredicateDigests {
    hw_proof::control::predicate_digests(claim, cut, &Limits::default()).expect("the claim builds")
}

/// `control::first_kill` with the reference taken from `original`.
pub fn first_kill(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    original: &hnl_aig::CutAig,
    candidates: &[Mutation],
    limits: &Limits,
) -> Result<ControlOutcome, Failure> {
    let r = clean(hw_proof::control::predicate_digests(
        claim, original, limits,
    ))?;
    clean(hw_proof::control::first_kill(
        claim, net, original, candidates, &r, limits,
    ))
}

/// `control::conj_controls` with the reference taken from `cut`.
pub fn conj_controls(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &hnl_aig::CutAig,
    limits: &Limits,
) -> Result<ConjOutcome, Failure> {
    let r = clean(hw_proof::control::predicate_digests(claim, cut, limits))?;
    clean(hw_proof::control::conj_controls(
        claim, net, cut, &r, limits,
    ))
}

/// `state[k]`.
pub struct StateHigh(pub usize);

impl Pred for StateHigh {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.bit(&io.state, self.0)
    }
}
