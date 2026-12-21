//! # Reset, as a claim of its own (obligation P8; VER18 5.3, first form)
//!
//! GPU00 section 3.5 and 7.7: **every flop of the chip resets to 0**, so the reset image is the
//! all-zero state and the claim is one line (`init = 0`). The deliberate choices that make it so:
//! `moff` is stored inverted (0 means "lane active"), `done` is 0, `ir` is `0x00` (`MOV r0, r0`,
//! a no-op), the counters `h v f` are 0, and the two sync flops store the pulse **active-high**
//! (`hs`, `vs`), with the pins `hsync_n = NOT hs`, `vsync_n = NOT vs`, so the reset image puts
//! both sync pins **high**.
//!
//! ```text
//!   for ALL states s (reachable or not) and every input i with rst_n(i) = 0:
//!       d(s, i) = 0                  all 229 flops of build_top(4, 8)
//! ```
//!
//! The chip's reset pin is active-low (`rst_n`, Tiny Tapeout's name); the netlist inverts it once
//! and feeds the result to every flop's asynchronous reset. The predicate `Rst(i)` is therefore
//! `NOT rst_n`, and [`RstLow`] names the port index of `rst_n`; `tests/top.rs` checks the index
//! against the netlist's port list, so a reordered port list cannot silently make `Rst` read
//! another pin.
//!
//! ## The pins in the reset image (a comb claim on the tied netlist)
//!
//! A reset claim is about the next state. "The sync pins are high in reset" is a statement about
//! the **outputs** of the reset image, which is a different question and the one the section 4.5
//! requirement is really about (a monitor must not see a sync pulse at power-up). So the chip is
//! also cut with every flop tied to 0 ([`crate::blocks::tied_top`]): what is left is the output
//! logic alone, a function of the 19 input bits, and the claim is that it is the constant
//!
//! ```text
//!   uo_out  = 1000_1000 = 0x88   hsync_n (bit 7) = 1, vsync_n (bit 3) = 1, all six colour bits 0
//!   uio_out = 0x00               rom_addr = h[3:0] = 0, grp = 0, frm = 0, bits 7:6 = 0
//!   uio_oe  = 0x3F               six output pins, two input pins
//! ```
//!
//! for **every** value of the inputs (`domain: full`, 2^19 patterns): in the reset image the pins
//! do not depend on `ui_in`, `uio_in`, `rst_n` or `ena`. The native form is the three constants.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// `Rst(i) = NOT i[port]`: the active-low reset pin is input port number `port`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RstLow(pub usize);

impl Pred for RstLow {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.not(&io.inputs[self.0])
    }
}

/// The port index of `rst_n` in `tt_um_ingot_g1` (`ui_in uio_in clk rst_n ena`).
pub const TOP_RST_N: RstLow = RstLow(3);

/// The documented initial state of a block with `flops` flops: all zero.
pub fn zero_init(flops: usize) -> Vec<bool> {
    vec![false; flops]
}

/// The pin values of the reset image: `(uo_out, uio_out, uio_oe)`.
pub const RESET_PINS: (u64, u64, u64) = (0x88, 0x00, 0x3F);

/// The pins of the reset image as a specification: three constants, whatever the inputs.
#[derive(Clone, Copy, Debug, Default)]
pub struct PinsSpec;

impl Spec for PinsSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> SpecOut<D::V> {
        SpecOut {
            outputs: vec![
                d.constant(8, u128::from(RESET_PINS.0)),
                d.constant(8, u128::from(RESET_PINS.1)),
                d.constant(8, u128::from(RESET_PINS.2)),
            ],
            next: None,
        }
    }
}

/// The native form of the pins claim.
pub fn pins_native(_io: &NativeIo) -> NativeOut {
    NativeOut {
        outputs: vec![RESET_PINS.0, RESET_PINS.1, RESET_PINS.2],
        next: 0,
    }
}
