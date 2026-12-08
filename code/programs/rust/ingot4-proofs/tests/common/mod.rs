//! Shared helpers: evaluation of a netlist by the AIG evaluator (64 patterns a word) against a
//! plain-integer model, so a test never trusts the engine's own verdict about a sabotaged
//! netlist. The *netlist* side is independent of the engine's proof; the models are not
//! independent of the specifications: they are the specifications' own native forms
//! (`alu_model`, `pc_native`, `acc_native`, ...). The independent anchor for the sequential
//! blocks is the table of literal vectors in `tests/seq.rs`, worked by hand from PF46.
#![allow(dead_code)]

use hnl_aig::import;
use hnl_flat::FlatNetlist;
use hw_proof::mutate::{apply, catalogue};
use hw_proof::{Claim, Code, Failure, Limits};
use ingot4_proofs::alu_spec::alu_model;
use ingot4_proofs::decoder_spec::decoder_model;
use ingot4_proofs::jcn_spec::jcn_model;

/// A block's number of input bits and its model: pattern (bit k = input bit k) to the packed
/// output bits (output bit k = bit k).
pub struct Model {
    pub n_in: usize,
    pub f: fn(u64) -> u64,
}

pub fn alu_packed(p: u64) -> u64 {
    let (r, c) = alu_model(p & 15, (p >> 4) & 15, (p >> 8) & 15, (p >> 12) & 1);
    r | (c << 4)
}

pub fn decoder_packed(p: u64) -> u64 {
    let o = decoder_model(p & 255, (p >> 8) & 1);
    o.iter().enumerate().fold(0, |acc, (k, &v)| {
        // alu_op is 4 bits wide, every other line is one bit.
        let shift = if k == 0 { 0 } else { 3 + k };
        acc | (v << shift)
    })
}

fn jcn_packed(p: u64) -> u64 {
    jcn_model(p & 15, (p >> 4) & 1, (p >> 5) & 1, (p >> 6) & 1)
}

pub const ALU: Model = Model {
    n_in: 13,
    f: alu_packed,
};
pub const DECODER: Model = Model {
    n_in: 9,
    f: decoder_packed,
};
pub const JCN: Model = Model {
    n_in: 7,
    f: jcn_packed,
};

/// The packed outputs of `net` at one pattern, by the AIG evaluator.
pub fn eval_at(net: &FlatNetlist, bits: &[bool]) -> u64 {
    let cut = import(net).expect("imports");
    let w: Vec<u64> = bits.iter().map(|&b| if b { !0 } else { 0 }).collect();
    let st = cut.step64(&w, &[]).expect("step");
    st.o.iter()
        .enumerate()
        .fold(0, |acc, (k, x)| acc | ((x & 1) << k))
}

/// Does `net` equal the model on **every** pattern? (64 lanes at a time.)
pub fn matches_model(net: &FlatNetlist, m: &Model) -> bool {
    let cut = import(net).expect("imports");
    let total = 1u64 << m.n_in;
    let mut base = 0;
    while base < total {
        let words: Vec<u64> = (0..m.n_in)
            .map(|k| {
                (0..64u64)
                    .filter(|l| (((base + l) >> k) & 1) == 1)
                    .fold(0u64, |acc, l| acc | (1 << l))
            })
            .collect();
        let st = cut.step64(&words, &[]).expect("step");
        for l in 0..64u64.min(total - base) {
            let got =
                st.o.iter()
                    .enumerate()
                    .fold(0u64, |acc, (k, x)| acc | (((x >> l) & 1) << k));
            if got != (m.f)(base + l) {
                return false;
            }
        }
        base += 64;
    }
    true
}

/// The pattern number of a counterexample's input bits.
pub fn pattern(bits: &[bool]) -> u64 {
    bits.iter()
        .enumerate()
        .fold(0, |p, (k, &b)| p | (u64::from(b) << k))
}

/// What a sweep over every one-edit mutation of a block found.
#[derive(Debug, Default)]
pub struct Sweep {
    pub caught: usize,
    pub equivalent: usize,
    pub total: usize,
    /// The mutants the engine accepted (the equivalent ones), as `Debug` text, for the tests
    /// that list and explain them.
    pub accepted: Vec<String>,
}

/// Mutate `net` one edit at a time (the **whole** catalogue, no cap) and run `claim` on every mutant. Each verdict is judged
/// against an exhaustive evaluation of the mutant, and every counterexample is replayed
/// independently of the engine: the mutant's output at that point must differ from the model.
pub fn sweep(claim: impl Fn() -> Claim<'static>, net: &FlatNetlist, m: &Model) -> Sweep {
    let mutations = catalogue(net, usize::MAX);
    let mut s = Sweep {
        total: mutations.len(),
        ..Sweep::default()
    };
    for mu in &mutations {
        let mutant = apply(net, mu).expect("a netlist edit");
        let truth = matches_model(&mutant, m);
        match hw_proof::prove(&claim(), &mutant, &Limits::default()) {
            Ok(_) => {
                assert!(truth, "{mu:?}: accepted a netlist that is wrong somewhere");
                s.equivalent += 1;
            }
            Err(Failure::Counterexample(c)) => {
                assert!(!truth, "{mu:?}: a counterexample for an equivalent mutant");
                let p = pattern(&c.i);
                assert_ne!(
                    eval_at(&mutant, &c.i),
                    (m.f)(p),
                    "{mu:?}: the counterexample {p} does not replay"
                );
                assert!(!c.groups.is_empty());
                s.caught += 1;
            }
            Err(Failure::Finding {
                code: Code::Hw06, ..
            }) => assert!(truth, "{mu:?}: a failed control hid a wrong netlist"),
            Err(e) => panic!("{mu:?}: unexpected {e}"),
        }
    }
    s
}

// ------------------------------------------------------------ step blocks --

/// A sequential block's one-clock model: AIG input bits `i` and state bits `s` (flop order),
/// each packed LSB first, to `(outputs, next state)`, each packed LSB first.
pub struct StepModel {
    pub n_i: usize,
    pub n_s: usize,
    pub f: Box<dyn Fn(u64, u64) -> (u64, u64)>,
}

fn pack(words: &[u64], lane: u64) -> u64 {
    words
        .iter()
        .enumerate()
        .fold(0, |acc, (k, w)| acc | (((w >> lane) & 1) << k))
}

/// The outputs and next state of `net` at one point, by the AIG evaluator.
pub fn step_eval(net: &FlatNetlist, i: &[bool], s: &[bool]) -> (u64, u64) {
    let cut = import(net).expect("imports");
    let w = |bits: &[bool]| -> Vec<u64> { bits.iter().map(|&b| if b { !0 } else { 0 }).collect() };
    let st = cut.step64(&w(i), &w(s)).expect("step");
    (pack(&st.o, 0), pack(&st.d, 0))
}

/// Does `net` equal the model on every `(i, s)`? (64 lanes at a time.) Only for small blocks.
pub fn matches_step_model(net: &FlatNetlist, m: &StepModel) -> bool {
    let cut = import(net).expect("imports");
    assert_eq!((cut.i.len(), cut.s.len()), (m.n_i, m.n_s));
    let n = m.n_i + m.n_s;
    let total = 1u64 << n;
    let mut base = 0;
    while base < total {
        let words: Vec<u64> = (0..n)
            .map(|k| {
                (0..64u64)
                    .filter(|l| (((base + l) >> k) & 1) == 1)
                    .fold(0u64, |acc, l| acc | (1 << l))
            })
            .collect();
        let (iw, sw) = words.split_at(m.n_i);
        let st = cut.step64(iw, sw).expect("step");
        for l in 0..64u64.min(total - base) {
            let p = base + l;
            let want = (m.f)(p & ((1 << m.n_i) - 1), p >> m.n_i);
            if (pack(&st.o, l), pack(&st.d, l)) != want {
                return false;
            }
        }
        base += 64;
    }
    true
}

/// 4096 pseudo-random `(inputs, state)` points (a fixed xorshift stream): does `net` equal the
/// model on all of them? Evidence for an equivalent mutant of a block too big to enumerate; not
/// a proof (the accepted miter is the proof).
pub fn sampled_equal(net: &FlatNetlist, m: &StepModel) -> bool {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let in_mask = if m.n_i >= 64 { !0 } else { (1u64 << m.n_i) - 1 };
    let st_mask = if m.n_s >= 64 { !0 } else { (1u64 << m.n_s) - 1 };
    (0..4096).all(|_| {
        let (i, s) = (next() & in_mask, next() & st_mask);
        let bits = |v: u64, n: usize| (0..n).map(|k| (v >> k) & 1 == 1).collect::<Vec<_>>();
        step_eval(net, &bits(i, m.n_i), &bits(s, m.n_s)) == (m.f)(i, s)
    })
}

/// [`sweep`] for a step block. A verdict other than a counterexample needs the exhaustive
/// ground truth, which is only affordable for small blocks (`exhaustive`); a block too big
/// for it must have every mutant caught, or the test fails.
pub fn sweep_step(
    claim: impl Fn() -> Claim<'static>,
    net: &FlatNetlist,
    m: &StepModel,
    exhaustive: bool,
) -> Sweep {
    let mutations = catalogue(net, usize::MAX);
    let mut s = Sweep {
        total: mutations.len(),
        ..Sweep::default()
    };
    for mu in &mutations {
        let mutant = apply(net, mu).expect("a netlist edit");
        let truth = || {
            assert!(
                exhaustive,
                "{mu:?}: not caught, and too big to judge exhaustively"
            );
            matches_step_model(&mutant, m)
        };
        match hw_proof::prove(&claim(), &mutant, &ingot4_proofs::limits()) {
            Ok(_) => {
                // A small block is judged exhaustively. A big one cannot be: the accepted
                // mutant (a DRAT-checked UNSAT miter) is sampled against the model on a fixed
                // pseudo-random set of points as a sanity check, and the test lists it.
                assert!(
                    if exhaustive {
                        truth()
                    } else {
                        sampled_equal(&mutant, m)
                    },
                    "{mu:?}: accepted a netlist that is wrong somewhere"
                );
                s.equivalent += 1;
                s.accepted.push(format!("{mu:?}"));
            }
            Err(Failure::Counterexample(c)) => {
                let (i, st) = (pattern(&c.i), pattern(&c.s));
                assert_ne!(
                    step_eval(&mutant, &c.i, &c.s),
                    (m.f)(i, st),
                    "{mu:?}: the counterexample does not replay"
                );
                assert!(!c.groups.is_empty());
                s.caught += 1;
            }
            Err(Failure::Finding {
                code: Code::Hw06, ..
            }) => assert!(truth(), "{mu:?}: a failed control hid a wrong netlist"),
            Err(e) => panic!("{mu:?}: unexpected {e}"),
        }
    }
    s
}

/// The program counter's model at width `w`, from the native form of the specification.
pub fn pc_model(w: usize) -> StepModel {
    let native = ingot4_proofs::pc_spec::pc_native(w);
    StepModel {
        n_i: w + 3,
        n_s: w,
        f: Box::new(move |i, s| {
            let mask = (1u64 << w) - 1;
            // AIG inputs: load_val, load, en, rst (the clock is not an input).
            let io = hw_proof::NativeIo {
                inputs: vec![
                    i & mask,
                    (i >> w) & 1,
                    (i >> (w + 1)) & 1,
                    0,
                    (i >> (w + 2)) & 1,
                ],
                state: s,
            };
            let o = native(&io);
            (o.outputs[0] | (o.outputs[1] << w), o.next)
        }),
    }
}

/// The accumulator and carry model.
pub fn acc_model() -> StepModel {
    StepModel {
        n_i: 8,
        n_s: 5,
        f: Box::new(|i, s| {
            // AIG inputs: d, acc_we, cy_d, cy_we, rst.
            let io = hw_proof::NativeIo {
                inputs: vec![
                    i & 15,
                    (i >> 4) & 1,
                    (i >> 5) & 1,
                    (i >> 6) & 1,
                    0,
                    (i >> 7) & 1,
                ],
                state: s,
            };
            let o = ingot4_proofs::acc_spec::acc_native(&io);
            (o.outputs[0] | (o.outputs[1] << 4), o.next)
        }),
    }
}

/// The return stack's model at entry width `w` (the specification's own native form).
pub fn stack_model(w: usize) -> StepModel {
    let native =
        ingot4_proofs::stack_spec::stack_native(ingot4_proofs::stack_spec::StackSpec::new(w));
    StepModel {
        n_i: w + 3,
        n_s: 3 * w + 2,
        f: Box::new(move |i, s| {
            let mask = (1u64 << w) - 1;
            // AIG inputs: push, pop, din, rst (the clock is not an input).
            let io = hw_proof::NativeIo {
                inputs: vec![i & 1, (i >> 1) & 1, (i >> 2) & mask, 0, (i >> (w + 2)) & 1],
                state: s,
            };
            let o = native(&io);
            (o.outputs[0] | (o.outputs[1] << w), o.next)
        }),
    }
}

/// The register file's model for `regs` registers of `width` bits.
pub fn regs_model(regs: usize, width: usize) -> StepModel {
    let a = regs.trailing_zeros() as usize;
    let native =
        ingot4_proofs::regs_spec::regs_native(ingot4_proofs::regs_spec::RegsSpec::new(regs, width));
    StepModel {
        n_i: 3 + 3 * a + 2 * width,
        n_s: regs * width,
        f: Box::new(move |i, s| {
            // AIG inputs: rst, we0, waddr0, wdata0, we1, waddr1, wdata1, raddr0.
            let am = (1u64 << a) - 1;
            let wm = (1u64 << width) - 1;
            let mut at = 0;
            let mut take = |n: usize, mask: u64| {
                let v = (i >> at) & mask;
                at += n;
                v
            };
            let rst = take(1, 1);
            let we0 = take(1, 1);
            let wa0 = take(a, am);
            let wd0 = take(width, wm);
            let we1 = take(1, 1);
            let wa1 = take(a, am);
            let wd1 = take(width, wm);
            let ra = take(a, am);
            let io = hw_proof::NativeIo {
                inputs: vec![0, rst, we0, wa0, wd0, we1, wa1, wd1, ra],
                state: s,
            };
            let o = native(&io);
            (o.outputs[0], o.next)
        }),
    }
}
