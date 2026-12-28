//! # `ig1_lead`: the glue between the generic `vga-timing` brick and the shader array (G1-06)
//!
//! The brick counts in **canonical** VGA coordinates `(h', v')` and knows nothing about
//! shaders. Everything Ingot-G1 needs on top of it is here (spec section 4.6): the slot number,
//! the group-start and display-load strobes, the *lead* by one group, the shader's `X`, `Y`, `F`,
//! the registered `grp` and `frm` strobes and the synchronised `hold`.
//!
//! ## The lead, in one picture
//!
//! A group of 16 clocks is *computed* while the previous group is *displayed*, so the group a
//! lane computes at canonical clock `h'` is the one the beam reaches 16 - (h' mod 16) clocks
//! later:
//!
//! ```text
//!   h' :   ... 768..783    784..799     0..15      16..31    ...
//!   group computed:   48        0 (next line)  1         2
//!   group displayed:  47        49             0         1          (display of g is at 16g..16g+15)
//!
//!   g  = (h'[9:4] + 1) mod 50        one group ahead of h'[9:4]; 49 wraps to 0
//!   pre = (h'[9:4] == 49)            the pre-roll: h' in 784..799, computing the NEXT line's group 0
//! ```
//!
//! ## What each output is
//!
//! ```text
//!   t        = h'[3:0]                      slot number = ROM address (the top wires it to uio[3:0])
//!   nstart   = OR(t)                        0 exactly in slot 0:   start = NOT nstart
//!   dload    = AND(t)                       1 exactly in slot 15
//!   g        = pre ? 0 : h'[9:4] + 1        6 bits
//!   x_k      = (g << log2 lanes) | k        the lane k's X, W bits (zero above g's six bits)
//!   y        = ((pre ? v'+1 : v') >> 1) mod 2^W, and 0 when pre AND v' = 524 (the next line is 0)
//!   f        : W-bit counter, +1 at the clock after (h', v') = (783, 524) unless hold_s;
//!              that is 16 clocks before the canonical frame start, when the pre-roll of line 0
//!              begins, so a frame is drawn with one f
//!   grp      = registered dload              high during slot 0 (uio[4])
//!   frm      = registered (h' = 783 AND v' = 524)   high for one clock at h' = 784, v' = 524, which
//!              is stored h = v = 0 of spec section 4.4; it ignores hold (uio[5])
//!   hold_s   = 2-flop synchroniser of the hold pin
//! ```
//!
//! `(v' + 1) >> 1` is `v'[9:1]` plus `v'[0]`, so the 9-bit incrementer of the spec shrinks to
//! `W` bits (only the low `W` bits of `y` are seen) with carry-in `pre AND v'[0]`. The one
//! wrap that matters is `v' = 524` (an even value, so the incrementer adds nothing): the next
//! line is line 0, so `y` is forced to 0 there.
//!
//! The counters `f` and the strobes are `DFF_R`, asynchronous reset to 0, like every other flop.

use hnl_bricks_comb::{equals_const, half_adder};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The shape of the glue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeadCfg {
    /// GPU lanes (2 or 4): sets the lane-select width and the `X` encoding.
    pub lanes: usize,
    /// Datapath width: the width of `x`, `y` and `f`.
    pub width: usize,
}

impl LeadCfg {
    /// The recommended G1: 4 lanes of 8 bits.
    pub const G1: LeadCfg = LeadCfg { lanes: 4, width: 8 };

    /// `log2(lanes)`: 2 for four lanes, 1 for two.
    pub fn lane_bits(&self) -> usize {
        if self.lanes == 4 {
            2
        } else {
            1
        }
    }

    /// Check the shape (2 or 4 lanes, `W` even in 4..=8; the group number has six bits and the
    /// spec allows 4 or 8). A failure is a sticky build error.
    pub fn validate(&self, b: &mut NetlistBuilder) -> bool {
        if (self.lanes != 2 && self.lanes != 4)
            || self.width < 4
            || self.width > 8
            || self.width & 1 == 1
        {
            b.fail(BuildError::BadParameter(format!(
                "ig1 lead: lanes {} width {} (lanes 2 or 4, width even and in 4..=8)",
                self.lanes, self.width
            )));
            return false;
        }
        true
    }
}

/// What the glue produces.
#[derive(Clone, Debug)]
pub struct Lead {
    /// `NOT start`: 0 exactly in slot 0.
    pub nstart: Sig,
    /// `t == 0`.
    pub start: Sig,
    /// `t == 15`.
    pub dload: Sig,
    /// `X` of each lane, `W` bits.
    pub x: Vec<Bus>,
    /// `Y`, `W` bits (one wire bus).
    pub y: Bus,
    /// `F`, `W` bits (one wire bus: the counter's flops).
    pub f: Bus,
    /// Registered group-start strobe, high in slot 0.
    pub grp: Sig,
    /// Registered frame strobe, high at `(h', v') = (784, 524)`.
    pub frm: Sig,
}

/// `a + cin` modulo `2^len`: a chain of half adders whose last stage keeps only the sum (the
/// carry out of the top bit is never read here, and `hnl_bricks_comb::incrementer` would leave
/// that `AND2` driving nothing: three dead cells in the chip).
fn increment(b: &mut NetlistBuilder, a: &Bus, cin: Sig) -> Bus {
    let mut carry = cin;
    let mut sum = Vec::with_capacity(a.len());
    for (i, &ai) in a.iter().enumerate() {
        if i + 1 == a.len() {
            sum.push(b.xor(ai, carry));
        } else {
            let (s, c) = half_adder(b, ai, carry);
            sum.push(s);
            carry = c;
        }
    }
    sum
}

/// Inline glue. `h` and `v` are the brick's 10-bit counters; `hold` is the raw pin.
pub fn lead(
    b: &mut NetlistBuilder,
    cfg: &LeadCfg,
    h: &Bus,
    v: &Bus,
    hold: Sig,
    clk: Sig,
    rst: Sig,
) -> Option<Lead> {
    let w = cfg.width;
    let ok = cfg.validate(b)
        && b.check_eq("ig1 lead h", 10, h.len())
        && b.check_eq("ig1 lead v", 10, v.len())
        && b.budget(Some(60 * w + 160));
    if !ok {
        return None;
    }

    // ---- slot strobes
    let t: Bus = h[..4].to_vec();
    let nstart = b.cell("OR4", &t);
    let start = b.not(nstart);
    let dload = b.cell("AND4", &t);
    let grp = b.dff_r(dload, clk, rst);

    // ---- g = (h'[9:4] + 1) mod 50
    let hi: Bus = h[4..].to_vec();
    let pre = equals_const(b, &hi, 49);
    let one = b.konst(true);
    let inc = increment(b, &hi, one);
    let npre = b.not(pre);
    let g: Bus = inc.iter().map(|&s| b.and(s, npre)).collect();

    // ---- x_k = (g << lane_bits) | k, W bits, zero above the six bits of g
    let lg = cfg.lane_bits();
    let zero = b.konst(false);
    let x: Vec<Bus> = (0..cfg.lanes)
        .map(|k| {
            let bits: Bus = (0..w)
                .map(|i| {
                    if i < lg {
                        b.konst((k >> i) & 1 == 1)
                    } else {
                        g.get(i - lg).copied().unwrap_or(zero)
                    }
                })
                .collect();
            bits
        })
        .collect();

    // ---- y: ((pre ? v+1 : v) >> 1), low W bits, forced to 0 for pre AND v == 524
    let v_odd_pre = b.and(pre, v[0]);
    let ve: Bus = v[1..=w].to_vec();
    let ye = increment(b, &ve, v_odd_pre);
    let v_last = equals_const(b, v, 524);
    let wrap = b.and(pre, v_last);
    let keep = b.not(wrap);
    let y = b.wires("y", w);
    for (&src, &dst) in ye.iter().zip(&y) {
        b.cell_into("AND2", &[src, keep], dst);
    }

    // ---- f and the frame strobes
    let h_783 = equals_const(b, h, 783);
    let tick_raw = b.and(h_783, v_last);
    let frm = b.dff_r(tick_raw, clk, rst);
    let hold_a = b.dff_r(hold, clk, rst);
    let hold_s = b.dff_r(hold_a, clk, rst);
    let go_on = b.not(hold_s);
    let tick = b.and(tick_raw, go_on);
    let f = b.wires("f", w);
    let f_next = increment(b, &f, tick);
    b.dff_r_bus_into(&f_next, clk, rst, &f);

    Some(Lead {
        nstart,
        start,
        dload,
        x,
        y,
        f,
        grp,
        frm,
    })
}

/// The name of the module [`lead_module`] defines.
pub fn lead_module_name(cfg: &LeadCfg) -> String {
    format!("ig1_lead_l{}_w{}", cfg.lanes, cfg.width)
}

/// Defines module `ig1_lead_l{lanes}_w{W}`. Inputs: `h[10]`, `v[10]`, `hold`, `clk`, `rst`.
/// Outputs: `nstart`, `start`, `dload`, `grp`, `frm`, `x0`..`x{lanes-1}` (`W` bits each), `y[W]`,
/// `f[W]`. Returns its name; an invalid `cfg` is a build error and defines nothing.
pub fn lead_module(b: &mut NetlistBuilder, cfg: &LeadCfg) -> String {
    let name = lead_module_name(cfg);
    let cfg = *cfg;
    if !cfg.validate(b) {
        return name;
    }
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let h = m.input("h", 10);
            let v = m.input("v", 10);
            let hold = m.input_bit("hold");
            let clk = m.input_bit("clk");
            let rst = m.input_bit("rst");
            if let Some(l) = lead(m, &cfg, &h, &v, hold, clk, rst) {
                m.output_sig("nstart", l.nstart);
                m.output_sig("start", l.start);
                m.output_sig("dload", l.dload);
                m.output_sig("grp", l.grp);
                m.output_sig("frm", l.frm);
                for (k, x) in l.x.iter().enumerate() {
                    m.output_bus(&format!("x{k}"), x);
                }
                m.output_bus("y", &l.y);
                m.output_bus("f", &l.f);
            }
        });
    });
    name
}
