//! Accumulator and carry flag: the five flops every arithmetic opcode ends in.
//!
//! ```text
//!   d[4] ──► MUX2 ─► DFF_R ─► acc[4]        (4 + 4 cells)
//!   acc_we selects d, else holds
//!
//!   cy_d ──► MUX2 ─► DFF_R ─► cy            (1 + 1 cells)
//!   cy_we selects cy_d, else holds
//! ```
//!
//! Each flop has a write-enable multiplexer in front (`MUX2` choosing between
//! "hold" and "new value"), so a flop only changes when its enable is 1.  The
//! reset input is **asynchronous and active high** and clears both to 0, the
//! architectural reset state (`ACC = 0`, `CY = 0`).  Ten cells in total.

use hnl_builder::{Bus, NetlistBuilder, Sig};

use crate::{one, NIBBLE};

/// Inline accumulator + carry.  `d` is the 4-bit accumulator input.  Returns
/// `(acc, cy)`.
pub fn acc_cy(
    b: &mut NetlistBuilder,
    d: &Bus,
    acc_we: Sig,
    cy_d: Sig,
    cy_we: Sig,
    clk: Sig,
    rst: Sig,
) -> (Bus, Sig) {
    if !(b.check_eq("accumulator d", NIBBLE, d.len()) && b.budget(Some(2 * NIBBLE + 2))) {
        return (Vec::new(), b.placeholder());
    }
    let acc = b.reg_we(d, acc_we, clk, rst);
    let cy = b.reg_we(&one(cy_d), cy_we, clk, rst);
    let cy = cy.first().copied().unwrap_or_else(|| b.placeholder());
    (acc, cy)
}

/// Defines module `ingot4_acc_cy`: inputs `d[4]`, `acc_we`, `cy_d`, `cy_we`,
/// `clk`, `rst`; outputs `acc[4]`, `cy`.
pub fn acc_cy_module(b: &mut NetlistBuilder) -> String {
    let name = "ingot4_acc_cy".to_string();
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let d = m.input("d", NIBBLE);
            let acc_we = m.input_bit("acc_we");
            let cy_d = m.input_bit("cy_d");
            let cy_we = m.input_bit("cy_we");
            let clk = m.input_bit("clk");
            let rst = m.input_bit("rst");
            let (acc, cy) = acc_cy(m, &d, acc_we, cy_d, cy_we, clk, rst);
            m.output_bus("acc", &acc);
            m.output_sig("cy", cy);
        });
    });
    name
}

/// Instance form of [`acc_cy`].
#[allow(clippy::too_many_arguments)]
pub fn acc_cy_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    d: &Bus,
    acc_we: Sig,
    cy_d: Sig,
    cy_we: Sig,
    clk: Sig,
    rst: Sig,
) -> (Bus, Sig) {
    let m = acc_cy_module(b);
    let o = b.instance(
        inst,
        &m,
        &[
            ("d", d),
            ("acc_we", &one(acc_we)),
            ("cy_d", &one(cy_d)),
            ("cy_we", &one(cy_we)),
            ("clk", &one(clk)),
            ("rst", &one(rst)),
        ],
    );
    (b.out_bus(&o, "acc"), b.out_sig(&o, "cy"))
}
