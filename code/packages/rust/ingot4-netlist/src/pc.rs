//! The program counter, generic over its width `W`.
//!
//! ```text
//!   rst load en │ next pc
//!   ────────────┼─────────────────────────────
//!    1   x   x  │ 0 (asynchronously)
//!    0   1   x  │ load_val   (jumps beat counting)
//!    0   0   1  │ pc + 1 (mod 2^W)
//!    0   0   0  │ pc          (hold: HALTED, or an unused clock)
//! ```
//!
//! `W` flops, a half-adder incrementer (whose carry-in *is* `en`, so holding
//! costs nothing; `2 W - 1` cells, the top carry is not built) and `W` load
//! muxes: **4 W - 1 cells**.  `W = 8` is the
//! Tiny Tapeout profile and `W = 12` the architectural width; both are tested.
//! The width is taken from `load_val` and must be `1..=`[`MAX_PC_WIDTH`].
//!
//! The jump *target* (`JUN`/`JMS` address, `JCN` page+offset, stack top) is
//! chosen by the caller and presented as `load_val`.

use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

use crate::one;

/// Widest program counter this crate will build: a 16-bit address space is
/// already 16 times the architectural 4004's.  Wider requests are refused with
/// [`BuildError::WidthTooLarge`], never built.
pub const MAX_PC_WIDTH: usize = 16;

/// Validate an address width `1..=MAX_PC_WIDTH` for `what`.
pub(crate) fn check_addr_width(b: &mut NetlistBuilder, what: &str, w: usize) -> bool {
    if !b.is_ok() {
        return false;
    }
    if w == 0 {
        b.fail(BuildError::ZeroWidth(what.to_string()));
    } else if w > MAX_PC_WIDTH {
        b.fail(BuildError::WidthTooLarge {
            what: what.to_string(),
            width: w,
            max: MAX_PC_WIDTH,
        });
    }
    b.is_ok()
}

/// What a program counter produces.
#[derive(Clone, Debug)]
pub struct PcOut {
    /// The current PC (the flops), `W` bits.
    pub q: Bus,
    /// `pc + en`, the sequential next value, `W` bits.  With `en = 1` this is
    /// `pc + 1`: exactly the **return address** `JMS` must push (the address
    /// after the two-byte `JMS` when it executes in its second clock) and the
    /// page source for `JCN`; it costs no extra cells, it is the incrementer's
    /// own output.
    pub next: Bus,
}

/// Inline program counter; its width is `load_val.len()`.
///
/// The incrementer is written out here rather than taken from the kit's
/// `up_counter`, because the kit's version also computes the carry out of the
/// top bit, which a program counter never uses: one dead cell per instance.
/// Bit `i` of `pc + en` is `q[i] XOR c[i]` with `c[0] = en` and
/// `c[i+1] = q[i] AND c[i]` (a half-adder chain; the last carry is dropped).
pub fn pc(b: &mut NetlistBuilder, load_val: &Bus, load: Sig, en: Sig, clk: Sig, rst: Sig) -> PcOut {
    let w = load_val.len();
    if !check_addr_width(b, "pc width", w) || !b.budget(w.checked_mul(4)) {
        return PcOut {
            q: Vec::new(),
            next: Vec::new(),
        };
    }
    let q = b.wires("pc_q", w);
    let mut carry = en;
    let mut inc = Vec::with_capacity(w);
    for (i, &qi) in q.iter().enumerate() {
        inc.push(b.xor(qi, carry));
        if i + 1 < w {
            carry = b.and(qi, carry);
        }
    }
    let d = b.mux_bus(&inc, load_val, load);
    b.dff_r_bus_into(&d, clk, rst, &q);
    PcOut { q, next: inc }
}

/// Defines module `ingot4_pc_w{w}` (ports `load_val[w]`, `load`, `en`, `clk`,
/// `rst`; outputs `q[w]`, `next[w]`) after checking `w`.  Returns its name (empty on error).
pub fn pc_module(b: &mut NetlistBuilder, w: usize) -> String {
    if !check_addr_width(b, "pc width", w) {
        return String::new();
    }
    let name = format!("ingot4_pc_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let lv = m.input("load_val", w);
            let load = m.input_bit("load");
            let en = m.input_bit("en");
            let clk = m.input_bit("clk");
            let rst = m.input_bit("rst");
            let o = pc(m, &lv, load, en, clk, rst);
            m.output_bus("q", &o.q);
            m.output_bus("next", &o.next);
        });
    });
    name
}

/// Instance form of [`pc`].
pub fn pc_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    load_val: &Bus,
    load: Sig,
    en: Sig,
    clk: Sig,
    rst: Sig,
) -> PcOut {
    let m = pc_module(b, load_val.len());
    if m.is_empty() {
        return PcOut {
            q: Vec::new(),
            next: Vec::new(),
        };
    }
    let o = b.instance(
        inst,
        &m,
        &[
            ("load_val", load_val),
            ("load", &one(load)),
            ("en", &one(en)),
            ("clk", &one(clk)),
            ("rst", &one(rst)),
        ],
    );
    PcOut {
        q: b.out_bus(&o, "q"),
        next: b.out_bus(&o, "next"),
    }
}
