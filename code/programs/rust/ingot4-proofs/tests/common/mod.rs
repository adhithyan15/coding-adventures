//! Shared helpers: independent evaluation of a netlist (the AIG evaluator, 64 patterns a word)
//! against a plain-integer model, so a test never trusts the engine's own verdict about a
//! sabotaged netlist.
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
