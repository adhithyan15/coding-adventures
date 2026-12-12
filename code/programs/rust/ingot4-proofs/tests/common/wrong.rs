//! Wrong specifications, for the tests that hand the engine a specification that is not the
//! chip's and expect it to be refused. They live here, not in the library, so the specifications
//! the receipt is made from have no wrong form in them.
//!
//! Each one is the correct specification with one rule changed. Where the change is small it
//! wraps the correct specification (evaluating it, then replacing one value); the others
//! restate the block.
#![allow(dead_code)]

use hw_proof::{BvDomain, Spec, SpecIo, SpecOut};
use ingot4_proofs::acc_spec::AccSpec;
use ingot4_proofs::alu_spec::AluSpec;
use ingot4_proofs::pc_spec::flop_order;
use ingot4_proofs::regs_spec::{RegsLayout, RegsSpec};
use ingot4_proofs::stack_spec::{Field, StackLayout, StackSpec};

/// Bits `positions[0]`, `positions[1]`, ... of `v` as one value, bit 0 first.
fn gather<D: BvDomain>(d: &mut D, v: &D::V, positions: &[usize]) -> D::V {
    let mut out = d.bit(v, positions[0]);
    for &p in &positions[1..] {
        let b = d.bit(v, p);
        out = d.concat(&b, &out);
    }
    out
}

/// A program counter where counting beats loading: it counts when `en` is set and loads only
/// otherwise (PF46 6.4 and the header of `pc.rs` say a load wins).
#[derive(Clone, Copy, Debug)]
pub struct PcCountBeatsLoad {
    pub w: usize,
}

impl Spec for PcCountBeatsLoad {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (load_val, en, rst) = (&io.inputs[0], &io.inputs[2], &io.inputs[4]);
        let order = flop_order(self.w);
        let pos: Vec<usize> = (0..self.w)
            .map(|b| order.iter().position(|&x| x == b).unwrap())
            .collect();
        let state_pc = gather(d, &io.state, &pos);
        let zero = d.constant(self.w, 0);
        let q = d.mux(rst, &zero, &state_pc);
        let one = d.constant(self.w, 1);
        let plus1 = d.add(&q, &one);
        let inc = d.mux(en, &plus1, &q);
        let chosen = d.mux(en, &inc, load_val);
        let next_pc = d.mux(rst, &zero, &chosen);
        let next = gather(d, &next_pc, &order);
        SpecOut {
            outputs: vec![q, inc],
            next: Some(next),
        }
    }
}

/// An accumulator + carry whose carry is written on every clock (`cy_we` ignored).
#[derive(Clone, Copy, Debug)]
pub struct AccIgnoresCyWe;

impl Spec for AccIgnoresCyWe {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let mut out = AccSpec.eval(d, io);
        let next = out.next.take().unwrap();
        let acc = d.slice(&next, 3, 0);
        let zero = d.constant(1, 0);
        let cy = d.mux(&io.inputs[5], &zero, &io.inputs[2]); // rst ? 0 : cy_d
        out.next = Some(d.concat(&cy, &acc));
        out
    }
}

/// A stack where pop beats push: with both asserted it pops and writes nothing.
#[derive(Clone, Copy, Debug)]
pub struct StackPopBeatsPush {
    pub w: usize,
}

impl Spec for StackPopBeatsPush {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let right = StackSpec::new(self.w).eval(d, io);
        // The same clock with push forced low is the pop-only clock.
        let mut pop_only_io = io.clone();
        pop_only_io.inputs[0] = d.constant(1, 0);
        let pop_only = StackSpec::new(self.w).eval(d, &pop_only_io);
        let both = d.and(&io.inputs[0], &io.inputs[1]);
        let next = d.mux(
            &both,
            pop_only.next.as_ref().unwrap(),
            right.next.as_ref().unwrap(),
        );
        SpecOut {
            outputs: right.outputs,
            next: Some(next),
        }
    }
}

/// A stack whose `top` output reads slot `p` instead of slot `p - 1`.
#[derive(Clone, Copy, Debug)]
pub struct StackTopIsSlotPtr {
    pub w: usize,
}

impl Spec for StackTopIsSlotPtr {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let mut out = StackSpec::new(self.w).eval(d, io);
        let lay = StackLayout::new(self.w);
        let at = |f: Field| lay.owner.iter().position(|&x| x == f).unwrap();
        let n = lay.owner.len();
        let zero_state = d.constant(n, 0);
        let q = d.mux(&io.inputs[4], &zero_state, &io.state);
        let entry = |d: &mut D, i: usize| {
            let pos: Vec<usize> = (0..self.w).map(|b| at(Field::Entry(i, b))).collect();
            gather(d, &q, &pos)
        };
        let (e0, e1, e2) = (entry(d, 0), entry(d, 1), entry(d, 2));
        let p = gather(d, &q, &[at(Field::Ptr(0)), at(Field::Ptr(1))]);
        // PF46 slots s0 = e1, s1 = e2, s2 = e0; the wrong top is s[p] (p = 3 reads s2).
        let (k0, k1) = (d.constant(2, 0), d.constant(2, 1));
        let (is0, is1) = (d.eq(&p, &k0), d.eq(&p, &k1));
        let t = d.mux(&is1, &e2, &e0);
        out.outputs[0] = d.mux(&is0, &e1, &t);
        out
    }
}

/// A register file where port 0 wins a same-register write.
#[derive(Clone, Copy, Debug)]
pub struct RegsPort0Wins {
    pub regs: usize,
    pub width: usize,
}

impl Spec for RegsPort0Wins {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let mut out = RegsSpec::new(self.regs, self.width).eval(d, io);
        let lay = RegsLayout::new(self.regs, self.width);
        let a = self.regs.trailing_zeros() as usize;
        let (rst, we0, wa0, wd0) = (&io.inputs[1], &io.inputs[2], &io.inputs[3], &io.inputs[4]);
        let (we1, wa1) = (&io.inputs[5], &io.inputs[6]);
        let n = lay.owner.len();
        let zero_state = d.constant(n, 0);
        let correct = out.next.take().unwrap();
        // Only a register both ports hit differs: the correct spec gives it port 1's data, the
        // wrong one port 0's.
        let bits: Vec<D::V> = lay
            .owner
            .iter()
            .enumerate()
            .map(|(k, &(r, b))| {
                let at = d.constant(a, r as u128);
                let h0 = {
                    let m = d.eq(wa0, &at);
                    d.and(we0, &m)
                };
                let h1 = {
                    let m = d.eq(wa1, &at);
                    d.and(we1, &m)
                };
                let both = d.and(&h0, &h1);
                let d0 = d.bit(wd0, b);
                let c = d.bit(&correct, k);
                d.mux(&both, &d0, &c)
            })
            .collect();
        let mut next = bits[0].clone();
        for b in &bits[1..] {
            next = d.concat(b, &next);
        }
        out.next = Some(d.mux(rst, &zero_state, &next));
        out
    }
}

/// An ALU whose carry-out for op `op` is inverted (every other op is right).
#[derive(Clone, Copy, Debug)]
pub struct AluFlipsCarry {
    pub op: u8,
}

impl Spec for AluFlipsCarry {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let mut out = AluSpec.eval(d, io);
        let k = d.constant(4, u128::from(self.op));
        let hit = d.eq(&io.inputs[0], &k);
        let flipped = d.not(&out.outputs[1]);
        out.outputs[1] = d.mux(&hit, &flipped, &out.outputs[1]);
        out
    }
}
