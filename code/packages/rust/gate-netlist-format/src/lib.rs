//! # Gate Netlist Format (HNL)
//!
//! The HNL (Hardware NetList) is the canonical netlist format that sits
//! *below* the HIR and *above* the physical layout. It is the language of
//! the synthesis pipeline:
//!
//! ```text
//! HIR  →  (synthesis)  →  HNL[GENERIC]  →  (tech-mapping)  →  HNL[STDCELL]
//!                                                                 │
//!                                         asic-floorplan  ◄───────┘
//!                                         asic-placement
//!                                         asic-routing
//!                                         gdsii-writer
//! ```
//!
//! ## Two levels
//!
//! A netlist can be at one of two levels:
//!
//! - **GENERIC** — instances name built-in cells (`AND2`, `OR2`, `DFF`, …).
//!   These are technology-independent primitives, the output of `synthesis`.
//! - **STDCELL** — instances name real library cells (`sky130_fd_sc_hd__and2_1`).
//!   The output of `tech-mapping`. These correspond 1-to-1 with physical
//!   standard cells in a silicon process.
//!
//! ## JSON schema (`format: "HNL"`, `version: "0.1.0"`)
//!
//! ```json
//! {
//!   "format": "HNL", "version": "0.1.0", "level": "generic", "top": "adder4",
//!   "modules": {
//!     "adder4": {
//!       "ports": [{"name":"a","dir":"input","width":4}, ...],
//!       "nets":  [{"name":"_n0","width":1}, ...],
//!       "instances": [{"name":"xor_0","type":"XOR2",
//!                      "connections":{"A":{"net":"a","bits":[0]},
//!                                     "B":{"net":"b","bits":[0]},
//!                                     "Y":{"net":"_n0","bits":[0]}}}]
//!     }
//!   }
//! }
//! ```

#![forbid(unsafe_code)]

pub(crate) mod analysis;
/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
pub mod cells;
mod diag;
mod flatten;
mod json;
pub mod netlist;

pub use cells::{CellTypeSig, BUILTIN_CELL_TYPES};
pub use diag::{MAX_DIAGNOSTICS, MAX_DIAGNOSTICS_PER_RULE};
pub use json::{JsonError, JsonNumber, JsonValue};
pub use netlist::{
    Direction, Instance, Level, Module, Net, NetSlice, Netlist, NetlistError, NetlistStats, Port,
    ValidationReport, MAX_FLAT_BITS, MAX_FLAT_BYTES, MAX_FLAT_CELLS, MAX_FLAT_WORK, MAX_HIER_DEPTH,
    MAX_JSON_BYTES, MAX_JSON_CONTAINERS, MAX_JSON_DEPTH, MAX_MESSAGE_CHARS, MAX_MODULES,
    MAX_NAME_LEN, MAX_PARAMS_PER_INSTANCE, MAX_PARAMS_TOTAL, MAX_TOTAL_BITS, MAX_WIDTH,
};
