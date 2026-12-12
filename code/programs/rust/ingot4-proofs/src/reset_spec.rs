//! # Reset, as a claim of its own (VER18 5.3, first form)
//!
//! A `step-equiv` claim says what one clock does *when `rst` is 0 and when it is 1*, but only the
//! step claim's own specification says what "reset" means, and that specification was written
//! next to the netlist's own comments. A **`reset` claim** says it once, directly, over the
//! thing a simulator cannot see:
//!
//! ```text
//!   for ALL states s (reachable or not) and every input i with rst(i) = 1:
//!       d(s, i)  =  init            (the next state is the documented initial value)
//! ```
//!
//! A simulator powers a design up at 0 and holds reset for a clock; a block whose reset does
//! not actually clear a flop looks fine there, because the flop was already 0. The claim
//! quantifies over *every* state, so a flop that survives the reset clock is a counterexample
//! (see `hw-proof/tests/reset.rs`, "the sticky halted reset bug").
//!
//! ## What the initial value is
//!
//! Every sequential block here resets to **all zero**:
//!
//! * PF46 section 5: `PC = 0`, `ACC = 0`, `CY = 0`, `R0..R15 = 0`, and the stack entries and
//!   pointer cleared (PF46d section 7: "reset clears ... the stack entries and its pointer";
//!   the register file reset clears all 64 bits).
//! * The netlist generators (`ingot4-netlist` `pc.rs`, `acc.rs`, `stack.rs`, `regs.rs`) build
//!   every storage bit as an async-reset flop with reset value 0.
//!
//! So `init` is all zero for every flop, flop order, and **no flop is a don't-care**: the
//! engine would in any case refuse a non-empty don't-care set (`HW10`; it needs a `refine`
//! claim that does not exist yet), and none is needed. The claim is only worth having if it is
//! checked against the netlist, which is what `prove` does: it asks for a state `s` where one
//! reset clock leaves some flop at 1 (and a flop whose reset path was removed is exactly that).
//!
//! ## Where `rst` is
//!
//! The predicate `Rst(i)` reads input bits only; [`RstAt`] names the *port index* of the `rst`
//! input of each block. The index is checked against the netlist's own port names in
//! `tests/reset_inv.rs`, so a reordered port list cannot silently make `Rst` read another pin.
//! The same predicate object is given to the reset claim, to the invariant that cites it as its
//! base, and to the step claim stated under that invariant, so the three digests agree (VER18
//! 8.8: a citation whose `rst` differs from the cited claim's is refused).

use hw_proof::{BvDomain, Pred, SpecIo};

/// `Rst(i) = i[port]`: the reset input is input port number `port` of the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RstAt(pub usize);

impl Pred for RstAt {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[self.0].clone()
    }
}

/// The port index of `rst` in the program counter (`load_val load en clk rst`).
pub const PC_RST: RstAt = RstAt(4);
/// The port index of `rst` in the accumulator (`d acc_we cy_d cy_we clk rst`).
pub const ACC_RST: RstAt = RstAt(5);
/// The port index of `rst` in the return stack (`push pop din clk rst`).
pub const STACK_RST: RstAt = RstAt(4);
/// The port index of `rst` in the register file (`clk rst we0 ...`).
pub const REGS_RST: RstAt = RstAt(1);

/// The documented initial state of a block with `flops` flops: all zero (PF46 section 5 and
/// PF46d section 7; see the module documentation).
pub fn zero_init(flops: usize) -> Vec<bool> {
    vec![false; flops]
}
