//! # ingotg1-netlist: Ingot-G1 blocks as netlist generators
//!
//! Ingot-G1 is the four-lane beam-racing GPU of `code/specs/GPU00-ingot-g1.md`. This crate
//! holds its gate-level blocks, written on the chip-generic [`hnl_builder`] kit and checked
//! against the executable ISA model in the sibling crate `ingotg1-isa`. So far:
//!
//! | slice | block | what it is |
//! |---|---|---|
//! | G1-02 | [`mask`], [`done_gate`], [`done_next`], [`lane_mask`] | the chip-local mask unit `ig1_mask`: `moff`, forcing at slot 0, `CMP`/`MSET`/`MNOT`, `done_eff` and write-enable gating |
//!
//! ```text
//!   shared (one per chip)                      per lane (one per lane)
//!   done, start --> done_gate --> done_eff, go  moff, we, out, cmp, cond, mset, mnot
//!   end ----------> done_next --> done'         --> lane_mask --> moff', wr_en, out_en
//! ```
//!
//! Every function takes the builder by `&mut` and **never panics**: a bad width or an
//! exhausted budget becomes the builder's sticky error, returned by `NetlistBuilder::finish()`.
//!
//! ## What "checked" means here
//!
//! The words used are the evidence words of the spec's section 7: a check is **exhaustive**
//! when it enumerates every input of the block's port list (the tests assert that the
//! enumerated count equals `2^inputs`), and the sabotage controls show the check has teeth:
//! a deliberately broken netlist must fail it. Nothing in this crate claims more than that.
//!
//! ```
//! use hnl_builder::NetlistBuilder;
//! use ingotg1_netlist::{mask, mask_inputs_from, MASK_INPUTS};
//!
//! // The whole unit, 13 cells: ten one-bit inputs in, the next mask and the write enables out.
//! let mut b = NetlistBuilder::new("demo");
//! let s: [_; 10] = std::array::from_fn(|k| b.input_bit(MASK_INPUTS[k]));
//! let o = mask(&mut b, &mask_inputs_from(&s), None);
//! b.output_sig("moff_next", o.lane.moff_next);
//! let netlist = b.finish().expect("valid build");
//! assert!(netlist.validate().ok());
//! ```

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
mod mask;

pub use mask::{
    done_gate, done_next, lane_mask, mask, mask_inputs_from, mask_module, mask_outputs_to_vec,
    DoneGate, LaneMask, MaskFault, MaskInputs, MaskOut, MaskUnitInputs, MASK_INPUTS, MASK_OUTPUTS,
};
