//! # ingotg1-netlist: Ingot-G1 blocks as netlist generators
//!
//! Ingot-G1 is the four-lane beam-racing GPU of `code/specs/GPU00-ingot-g1.md`. This crate
//! holds its gate-level blocks, written on the chip-generic [`hnl_builder`] kit and tested
//! against the executable ISA model in the sibling crate `ingotg1-isa`. So far:
//!
//! | slice | block | what it is |
//! |---|---|---|
//! | G1-02 | [`mask`], [`done_gate`], [`done_next`], [`lane_mask`] | the chip-local mask unit `ig1_mask`: `moff`, forcing at slot 0, `CMP`/`MSET`/`MNOT`, `done_eff` and write-enable gating |
//! | G1-04 | [`lane_alu`], [`lane`], [`lane_module`] | the lane datapath: the width-parametric ALU `ig1_lane_alu` and `ig1_lane` (register file, ALU, `RDS` mux, compare, colour registers `c` and `d`, this lane's mask unit) |
//! | G1-05 | [`decode`], [`front`] | the shader decoder `ig1_decoder`, generated from the ISA opcode table, plus the `ir` capture and the `done` flop (`ig1_front`) |
//!
//! ```text
//!   rom_data[7:0] --> [ir: 8 x DFF_R] --ir--> ig1_decoder --> class lines (shared, one decoder)
//!                                                 ^   |
//!                              go = NOT done_eff  |   +--> we out cmp mset mnot end   (gated by go)
//!                                                 |
//!   start --> ig1_mask / done_gate --> done_eff --+       ig1_mask (one per lane) turns the
//!             [done: DFF_R] <-- done_next                  gated lines + cond into moff', wr_en, out_en
//! ```
//!
//! Every function takes the builder by `&mut` and **never panics**: a bad width or an
//! exhausted budget becomes the builder's sticky error, returned by `NetlistBuilder::finish()`.
//!
//! ## What the evidence words mean here
//!
//! The words used are the evidence words of the spec's section 7 (`tested < bounded <
//! exhaustive < checked`; **checked** is the SAT/DRAT rung and is not reached here). A test is
//! **exhaustive** when it enumerates every input of the block's port list (the tests assert that
//! the enumerated count equals `2^inputs`), and **tested** when it runs random and directed
//! vectors. The sabotage controls show each test has teeth: a deliberately broken netlist must
//! fail it. Nothing in this crate claims more than that.
//!
//! ```
//! use hnl_builder::NetlistBuilder;
//! use ingotg1_netlist::decode;
//!
//! // MSET is byte 0xE4: with go = 1 only the `mset` line rises.
//! let mut b = NetlistBuilder::new("demo");
//! let byte = b.input("byte", 8);
//! let go = b.input_bit("go");
//! let d = decode(&mut b, &byte, go);
//! b.output_sig("mset", d.mset);
//! let netlist = b.finish().expect("valid build");
//! assert!(netlist.validate().ok());
//! ```

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
mod decoder;
mod front;
mod lane;
mod lane_alu;
mod lead;
mod mask;
mod top;

pub use decoder::{
    decode, decoder_module, line_names, product_terms, Decoded, DECODER_CELLS, DECODER_INPUTS,
    DECODER_SINGLE_PORTS,
};
pub use front::{front, front_module, Front};
pub use lane::{
    lane, lane_id_const, lane_module, lane_module_name, LaneCfg, LaneCtl, LaneFault, LaneInputs,
    LaneOut, COLOUR_BITS,
};
pub use lane_alu::{
    alu_op, lane_alu, lane_alu_module, lane_alu_module_name, AluFault, AluOut, MIN_WIDTH,
};
pub use lead::{lead, lead_module, lead_module_name, Lead, LeadCfg};
pub use mask::{
    done_gate, done_next, lane_mask, mask, mask_inputs_from, mask_module, mask_outputs_to_vec,
    DoneGate, LaneMask, MaskFault, MaskInputs, MaskOut, MaskUnitInputs, MASK_INPUTS, MASK_OUTPUTS,
};
pub use top::{build_top, pin, TopGpu, SLOTS, UO_BITS, UO_COLOUR_BIT};
