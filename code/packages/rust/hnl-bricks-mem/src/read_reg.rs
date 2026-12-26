//! `read-reg`: the register of a synchronous read (ING05 4.1, slice B2).
//!
//! A memory with a *synchronous* read does not answer the address you are showing now; it answers
//! the address you showed at the last clock edge.  Something has to remember that address (or the
//! word that came back), and this is it: one bus of flip-flops with an enable.  It is the only
//! **brick** in the cut family: the memory beyond a `rom-cut` is not ours (contract
//! `brick-proofs/contracts/rom-cut.md`).
//!
//! ```text
//!        d[w] ──► ┌──────────────┐
//!        en ────► │  register w  ├──► q[w]
//!        clk ───► │  (DFF_R)     │
//!        rst ───► └──────────────┘
//! ```
//!
//! ## Truth table (one rising edge of `clk`)
//!
//! | rst | en | next q       |
//! |-----|----|--------------|
//! |  1  |  x | 0, at once   |
//! |  0  |  0 | q (holds)    |
//! |  0  |  1 | d            |
//!
//! ## Timing
//!
//! ```text
//!   clk  _|‾|_|‾|_|‾|_|‾|_
//!   en   ___|‾‾‾|__________
//!   d    ---< A >----------
//!   q    0 0 0 0 A A A A A      (captured at the edge that saw en = 1, not before)
//! ```
//!
//! Structurally this is [`register`](crate::register) under another name.  It has its own module
//! name (`read_reg_w<w>`) and its own claim because a chip cites *this* role, and the claim says
//! what a synchronous read may assume about it.
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `en`, `d[w]`.  Output: `q[w]`.

use crate::register;
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The widest `read-reg` (an address or a data word of a 64 Ki x 16 memory).
pub const READ_REG_MAX_WIDTH: usize = 16;

fn module_name(width: usize) -> String {
    format!("read_reg_w{width}")
}

/// Record a typed error on `b` when `width` is out of range.
fn check(b: &mut NetlistBuilder, width: usize) -> bool {
    let ok = (1..=READ_REG_MAX_WIDTH).contains(&width);
    if !ok {
        b.fail(BuildError::BadParameter(format!(
            "read_reg: width must be 1 to {READ_REG_MAX_WIDTH}"
        )));
    }
    ok
}

/// Build `read-reg` inline.  `None`, with the reason recorded on `b`, if `d` is not 1 to
/// [`READ_REG_MAX_WIDTH`] bits.
pub fn read_reg(b: &mut NetlistBuilder, d: &Bus, en: Sig, clk: Sig, rst: Sig) -> Option<Bus> {
    if !check(b, d.len()) {
        return None;
    }
    Some(register(b, d, en, clk, rst))
}

/// Defines the module for `width` (once) and returns its name.  A bad width records a failure on
/// `b` and still returns the name.
pub fn read_reg_module(b: &mut NetlistBuilder, width: usize) -> String {
    let name = module_name(width);
    b.define_once(&name, |b| {
        if check(b, width) {
            b.define_module(&name, move |m| {
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let en = m.input_bit("en");
                let d = m.input("d", width);
                if let Some(q) = read_reg(m, &d, en, clk, rst) {
                    m.output_bus("q", &q);
                }
            });
        }
    });
    name
}

/// Instance form of [`read_reg`].
pub fn read_reg_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    d: &Bus,
    en: Sig,
    clk: Sig,
    rst: Sig,
) -> Option<Bus> {
    let m = read_reg_module(b, d.len());
    if !b.is_ok() {
        return None;
    }
    let (clk, rst, en) = (vec![clk], vec![rst], vec![en]);
    let o = b.instance(
        inst,
        &m,
        &[("clk", &clk), ("rst", &rst), ("en", &en), ("d", d)],
    );
    Some(b.out_bus(&o, "q"))
}
