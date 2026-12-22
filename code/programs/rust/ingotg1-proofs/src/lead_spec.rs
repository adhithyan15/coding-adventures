//! # The glue between the timing brick and the shader array (obligation P6b)
//!
//! `ig1_lead` (GPU00 section 4.6) turns the brick's canonical counters `(h, v)` into everything the
//! shader array needs. It is checked as **three pieces**, cut from the module the chip ships by
//! [`crate::cutnet`] at the three nets where the pieces meet (`tick_raw`, `dload`, `hold_s`), so
//! that no enumerated cut is wider than 2^20:
//!
//! ```text
//!   (h, v) --> [ decode  (comb, 2^20) ] --> nstart start dload x0..x3 y  tick_raw
//!                                                             |            |
//!                    dload, tick_raw, hold, rst --> [ strobes (4 flops, 2^8) ] --> grp frm hold_s
//!                    tick_raw, hold_s, rst      --> [ f counter (8 flops, 2^11) ] --> f
//! ```
//!
//! ## The decode (a combinational claim, `domain: full`)
//!
//! ```text
//!   t     = h[3:0]                       start = (t == 0)    nstart = NOT start    dload = (t == 15)
//!   hi    = h[9:4]                       pre   = (hi == 49)  h in 784..799: computing the NEXT line
//!   g     = pre ? 0 : hi + 1  (6 bits)   one group ahead; 49 wraps to 0
//!   x_k   = 4*g + k           (8 bits)   lane k's X
//!   ve    = pre ? v + 1 : v              the next line while pre-rolling
//!   y     = (ve >> 1) mod 256, and 0 when pre AND v == 524 (the next line is line 0)
//!   tick_raw = (h == 783) AND (v == 524) the f increment point and the frame strobe
//! ```
//!
//! ## What is, and is not, in the specification text (a divergence note)
//!
//! Section 4.6 writes `g = (h' + 16) >> 4 mod 50` and `y_comp = ((h' >= 784) ? (v' + 1) mod 525
//! : v') >> 1`. Those are exact on the **reachable** counters (`h' < 800`, `v' < 525`) and say
//! nothing about the 224 values of `h` and 499 values of `v` the 10-bit counters could hold
//! and never do (the brick's next-state is total: an unreachable `h` goes to 0 in one clock, an
//! unreachable `v >= 525` wraps to 0 at the next line end, spec 7.5). The netlist is a circuit
//! and has an answer there, and an enumeration over all 2^20 inputs needs the specification to have one too, so this file states the
//! **total** function: the section 4.6 formulas on the reachable counters, and, above them,
//! `g = hi + 1` modulo 64, `pre` only for `h` in 784..=799, and `v + 1` without the modulo.
//! [`lead_native`] spells the section 4.6 formulas literally for the reachable counters and
//! the extension separately, and `tests/specs.rs` checks that the two agree with the section's
//! formulas on all 800 x 525 reachable pairs. Section 4.6 is amended to say so.
//!
//! ## The f counter and the strobes (step claims)
//!
//! ```text
//!   f counter:  f' = rst ? 0 : f + (tick_raw AND NOT hold_s)            8 bits, mod 256
//!   strobes:    grp' = rst ? 0 : dload      frm' = rst ? 0 : tick_raw
//!               hold_a' = rst ? 0 : hold    hold_s' = rst ? 0 : hold_a
//!               outputs grp, frm, hold_s    (as the effective state, async reset)
//! ```
//!
//! `frm` is `tick_raw` registered **without** the hold term: it ignores `hold` (spec 4.6).
//!
//! ## What the strobes row is worth (it is nearly definitional, and says so)
//!
//! The strobe cut has **0 cells and 4 flops**: `tick_raw` and `dload` are cut at the `D` pins
//! of `frm` and `grp`, so the next state of those two flops *is* a free input, and the
//! specification above restates a wire. "Exhaustive over 256 cases" is the whole input space
//! of a netlist with no logic in it, and is not evidence of much by itself. What the row
//! really contributes is the following, and nothing more:
//!
//! 1. the **flop kinds and the reset**: all four flops are `DFF_R` and reset to 0 (the
//!    `rst`-mux of the specification above);
//! 2. the **hold chain**: `hold -> hold_a -> hold_s`, two flops in series, no logic between;
//! 3. the **structural checks** of [`crate::blocks::LeadCuts::of`], run before any claim: the
//!    `dload` output of the glue is the `D` pin of `grp` (so `grp` is registered from `t == 15`,
//!    not from some other strobe) and `tick_raw`, the `D` pin of `frm`, lies in the decode logic
//!    alone (so `frm` ignores `hold`: a `frm` fed through the hold gate would make the cone of
//!    the decode piece reach the synchroniser, and the cut is refused);
//! 4. the **decode claim** on the same two nets: `dload` and `tick_raw` are what
//!    [`LeadDecodeSpec`] says (`t == 15` and `h == 783 AND v == 524`), checked on the decode
//!    piece, which is where the logic is.
//!
//! The named controls of these claims are in `tests/sabotage.rs`: `FIgnoresHold` is rejected by
//! the f-counter claim, `GrpFromStart` and `FrmRespectsHold` by the structural checks (3).

use crate::blocks::LeadCuts;
use crate::cutnet::port_index;
use hnl_flat::FlatNetlist;
use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The decode piece: inputs `h[10]`, `v[10]`; outputs, in order, `nstart start dload x0 x1 x2 x3 y
/// tick_raw`.
#[derive(Clone, Copy, Debug, Default)]
pub struct LeadDecodeSpec;

fn eq_const<D: BvDomain>(d: &mut D, v: &D::V, width: usize, value: u128) -> D::V {
    let c = d.constant(width, value);
    d.eq(v, &c)
}

impl Spec for LeadDecodeSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (h, v) = (&io.inputs[0], &io.inputs[1]);
        let t = d.slice(h, 3, 0);
        let start = eq_const(d, &t, 4, 0);
        let nstart = d.not(&start);
        let dload = eq_const(d, &t, 4, 15);
        // g: the next group number, six bits, with 49 wrapping to 0.
        let hi = d.slice(h, 9, 4);
        let pre = eq_const(d, &hi, 6, 49);
        let one6 = d.constant(6, 1);
        let hi_plus = d.add(&hi, &one6);
        let zero6 = d.constant(6, 0);
        let g = d.mux(&pre, &zero6, &hi_plus);
        let mut outputs = vec![nstart, start, dload];
        // x_k = {g, k}: g above a two-bit lane number.
        for k in 0..4u128 {
            let kk = d.constant(2, k);
            outputs.push(d.concat(&g, &kk));
        }
        // y: the next line's row while pre-rolling, halved, low eight bits.
        let v11 = {
            let z = d.constant(1, 0);
            d.concat(&z, v)
        };
        let one11 = d.constant(11, 1);
        let v_next = d.add(&v11, &one11);
        let ve = d.mux(&pre, &v_next, &v11);
        let half = d.slice(&ve, 8, 1);
        let last = eq_const(d, v, 10, 524);
        let wrap = d.and(&pre, &last);
        let zero8 = d.constant(8, 0);
        outputs.push(d.mux(&wrap, &zero8, &half));
        // tick_raw: the clock at which the pre-roll of line 0 of the next frame begins.
        let h783 = eq_const(d, h, 10, 783);
        outputs.push(d.and(&h783, &last));
        SpecOut {
            outputs,
            next: None,
        }
    }
}

/// The decode as plain integers: the section 4.6 formulas on the reachable counters, and the
/// documented extension above them. Order of [`LeadDecodeSpec`]'s outputs.
pub fn lead_model(h: u64, v: u64) -> [u64; 9] {
    let t = h & 15;
    let reachable_h = h < 800;
    // g: section 4.6, `(h' + 16) >> 4 mod 50`; above the reachable counters, `hi + 1 mod 64`.
    let g = if reachable_h {
        ((h + 16) >> 4) % 50
    } else {
        ((h >> 4) + 1) & 63
    };
    // pre: section 4.6, `h' >= 784`, on the reachable counters; false above them.
    let pre = (784..800).contains(&h);
    let v_next = if pre {
        if v == 524 {
            0
        } else {
            v + 1
        }
    } else {
        v
    };
    let y = (v_next >> 1) & 255;
    let x = |k: u64| (g << 2) | k;
    [
        u64::from(t != 0),
        u64::from(t == 0),
        u64::from(t == 15),
        x(0),
        x(1),
        x(2),
        x(3),
        y,
        u64::from(h == 783 && v == 524),
    ]
}

/// The native-integer form of the decode.
pub fn lead_native(io: &NativeIo) -> NativeOut {
    NativeOut {
        outputs: lead_model(io.inputs[0] & 1023, io.inputs[1] & 1023).to_vec(),
        next: 0,
    }
}

/// The f counter piece. Inputs (by port name): `rst`, `tick_raw`, `hold_s`; state: `f[8]`.
#[derive(Clone, Copy, Debug)]
pub struct FcntSpec {
    rst: usize,
    tick: usize,
    hold_s: usize,
}

impl FcntSpec {
    /// Resolve the ports of the cut.
    pub fn new(net: &FlatNetlist) -> Result<FcntSpec, String> {
        Ok(FcntSpec {
            rst: port_index(net, "rst")?,
            tick: port_index(net, "tick_raw")?,
            hold_s: port_index(net, "hold_s")?,
        })
    }
}

impl Spec for FcntSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (rst, tick, hold_s) = (
            &io.inputs[self.rst],
            &io.inputs[self.tick],
            &io.inputs[self.hold_s],
        );
        let zero8 = d.constant(8, 0);
        let f = d.mux(rst, &zero8, &io.state);
        let go = d.not(hold_s);
        let inc = d.and(tick, &go);
        let inc8 = {
            let z = d.constant(7, 0);
            d.concat(&z, &inc)
        };
        let sum = d.add(&f, &inc8);
        let next = d.mux(rst, &zero8, &sum);
        SpecOut {
            outputs: vec![f],
            next: Some(next),
        }
    }
}

/// The native form of the f counter, for the port order of the cut it was built for.
pub fn fcnt_native(spec: FcntSpec) -> impl Fn(&NativeIo) -> NativeOut {
    move |io| {
        let (rst, tick, hold_s) = (
            io.inputs[spec.rst] & 1,
            io.inputs[spec.tick] & 1,
            io.inputs[spec.hold_s] & 1,
        );
        let f = if rst == 1 { 0 } else { io.state & 255 };
        let next = if rst == 1 {
            0
        } else {
            (f + (tick & (1 - hold_s))) & 255
        };
        NativeOut {
            outputs: vec![f],
            next,
        }
    }
}

/// The strobe registers: `grp`, `frm` and the two-flop `hold` synchroniser. Inputs (by port
/// name): `hold`, `rst`, `dload`, `tick_raw`; state: the four flops, in the cut's flop order.
#[derive(Clone, Copy, Debug)]
pub struct StrobeSpec {
    hold: usize,
    rst: usize,
    dload: usize,
    tick: usize,
    grp: usize,
    frm: usize,
    hold_a: usize,
    hold_s: usize,
}

impl StrobeSpec {
    /// Resolve the ports and the flop positions of the cut.
    pub fn new(cuts: &LeadCuts) -> Result<StrobeSpec, String> {
        let net = &cuts.strobes.net;
        let at = |orig: usize| {
            cuts.strobes
                .flop_of(orig)
                .ok_or_else(|| format!("flop {orig} is not in the strobe cut"))
        };
        Ok(StrobeSpec {
            hold: port_index(net, "hold")?,
            rst: port_index(net, "rst")?,
            dload: port_index(net, "dload")?,
            tick: port_index(net, "tick_raw")?,
            grp: at(cuts.grp)?,
            frm: at(cuts.frm)?,
            hold_a: at(cuts.hold_a)?,
            hold_s: at(cuts.hold_s)?,
        })
    }
}

impl Spec for StrobeSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let rst = &io.inputs[self.rst];
        let zero4 = d.constant(4, 0);
        let q = d.mux(rst, &zero4, &io.state);
        let bit = |d: &mut D, k: usize| d.bit(&q, k);
        let (grp, frm, hold_a, hold_s) = (
            bit(d, self.grp),
            bit(d, self.frm),
            bit(d, self.hold_a),
            bit(d, self.hold_s),
        );
        // The next value of each flop, then put back in flop order.
        let mut nxt: Vec<Option<D::V>> = vec![None; 4];
        nxt[self.grp] = Some(io.inputs[self.dload].clone());
        nxt[self.frm] = Some(io.inputs[self.tick].clone());
        nxt[self.hold_a] = Some(io.inputs[self.hold].clone());
        nxt[self.hold_s] = Some(hold_a.clone());
        let zero1 = d.constant(1, 0);
        let mut v = nxt[0].clone().unwrap_or_else(|| zero1.clone());
        for s in &nxt[1..] {
            let b = s.clone().unwrap_or_else(|| zero1.clone());
            v = d.concat(&b, &v);
        }
        let next = d.mux(rst, &zero4, &v);
        SpecOut {
            outputs: vec![grp, frm, hold_s],
            next: Some(next),
        }
    }
}

/// The native form of the strobe registers.
pub fn strobe_native(spec: StrobeSpec) -> impl Fn(&NativeIo) -> NativeOut {
    move |io| {
        let rst = io.inputs[spec.rst] & 1;
        let q = if rst == 1 { 0 } else { io.state & 15 };
        let b = |k: usize| (q >> k) & 1;
        let mut next = 0u64;
        if rst == 0 {
            next |= (io.inputs[spec.dload] & 1) << spec.grp;
            next |= (io.inputs[spec.tick] & 1) << spec.frm;
            next |= (io.inputs[spec.hold] & 1) << spec.hold_a;
            next |= b(spec.hold_a) << spec.hold_s;
        }
        NativeOut {
            outputs: vec![b(spec.grp), b(spec.frm), b(spec.hold_s)],
            next,
        }
    }
}
