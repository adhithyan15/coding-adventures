//! # ingot4-netlist: the six Ingot-4 CPU blocks as netlist generators
//!
//! Ingot-4 is our own 4-bit CPU (spec PF46): the 21-opcode subset of the
//! Intel 4004 that the Nib compiler emits, executed one byte per clock.  This
//! crate holds **six block generators** written on the chip-generic
//! [`hnl_builder`] kit, each verified *on its own* against the
//! `intel4004-gatelevel` oracle, and the **top level** ([`build_top`], spec
//! PF46d) that wires them into the whole CPU (fetch phase, instruction register,
//! `HALTED`, pins).  [`TopCpu`] runs that CPU on the HNL simulator, feeding it
//! bytes from a ROM slice.
//!
//! ```text
//!                 phase, opcode byte
//!                        │
//!                  ┌─────▼─────┐  alu_op, b_imm, acc_we, cy_we, xch_we, fim_we,
//!                  │  decoder  ├─ push, ret, jump, jcn, halt, next_phase
//!                  └─────┬─────┘
//!        ┌───────────────┼──────────────────────────────┐
//!        ▼               ▼                              ▼
//!  ┌───────────┐   ┌───────────┐  result, cy_out  ┌────────────┐
//!  │ regfile   │──►│    ALU    ├─────────────────►│ ACC + CY   │
//!  │ 16 × 4    │ b │ (4-bit)   │◄─────────────────┤ (5 flops)  │
//!  └───────────┘   └───────────┘     a = ACC      └────────────┘
//!        PC (W flops + incrementer)  ◄──►  return stack (3 × W)
//! ```
//!
//! Each block comes in the three forms the kit uses everywhere:
//!
//! | form | example | what it does |
//! |---|---|---|
//! | inline | [`alu`] | appends the gates straight into the caller's builder |
//! | module | [`alu_module`] | defines (once) an HNL module and returns its name |
//! | instance | [`alu_inst`] | defines the module if needed and instantiates it |
//!
//! ## Error handling
//!
//! Every function takes the builder by `&mut`.  **Nothing here panics**: a bad
//! width, a wrong-width bus, an out-of-range parameter or an exhausted budget is
//! recorded as the builder's *sticky error* (the first one wins; every later
//! call becomes inert) and is returned by `NetlistBuilder::finish()`.  Blocks
//! return an empty bus and a placeholder signal after a failure.
//!
//! Bit order everywhere: **LSB first** (`bus[0]` is bit 0).
//!
//! ```
//! use hnl_builder::NetlistBuilder;
//! use ingot4_netlist::{alu, alu_op};
//!
//! // ADD with an inline ALU: ACC + Rn + CY, written as a netlist.
//! let mut b = NetlistBuilder::new("add_demo");
//! let a = b.input("a", 4);
//! let x = b.input("b", 4);
//! let cy = b.input_bit("cy");
//! let op = b.konst_bus(u64::from(alu_op::ADD), 4);
//! let out = alu(&mut b, &op, &a, &x, cy);
//! b.output_bus("result", &out.result);
//! b.output_sig("cy_out", out.cy_out);
//! let netlist = b.finish().expect("valid build");
//! assert!(netlist.validate().ok());
//! ```

#![forbid(unsafe_code)]

mod acc;
mod alu;
/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;
mod decoder;
mod pc;
mod regs;
mod stack;
mod top;
mod topsim;

pub use acc::{acc_cy, acc_cy_inst, acc_cy_module};
pub use alu::{alu, alu_inst, alu_module, alu_op, AluOut};
pub use decoder::{decode, decode_inst, decode_module, jcn_taken, jcn_taken_module, Decoded};
pub use pc::{pc, pc_inst, pc_module, PcOut, MAX_PC_WIDTH};
pub use regs::{regfile, regfile_inst, regfile_module, RegWrite, REGFILE_CFG};
pub use stack::{
    return_stack, return_stack_inst, return_stack_module, return_stack_n, MAX_STACK_DEPTH,
    STACK_DEPTH,
};

pub use top::{block_counts, build_top, inst, top, Count, TopCounts, PROFILE_WIDTHS};
pub use topsim::{CpuState, Retired, RunEnd, RunSummary, TopCpu, TopError};

use hnl_builder::{Bus, Sig};

/// Width of the accumulator, the registers and the ALU: one nibble.
pub const NIBBLE: usize = 4;

/// A one-bit bus (internal helper for instance connections).
pub(crate) fn one(s: Sig) -> Bus {
    vec![s]
}
