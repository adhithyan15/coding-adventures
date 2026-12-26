//! # hnl-flat-votes: the external Yosys vote on the HNL flattener
//!
//! The flattener (`hnl_flat::from_netlist`, which calls `Netlist::flatten`) is in the trusted base
//! of every hardware claim that relates an HNLF file to its HNL source: the open assumption
//! `tcb.hnl.from-netlist-correct` (VER18 section 9.2).  `hnl-flat-check` removes the trust for a
//! given netlist by a second, independent reading of the specification.  This program is a
//! different kind of witness: an **outside tool**.
//!
//! ```text
//!   HNL source (hierarchical) --hier::write_hier-->  hier.v   one Verilog module per HNL module
//!        |                                              |
//!        |                                  Yosys: proc, hierarchy, flatten      <- Yosys flattens
//!        |                                              |
//!        +--from_netlist--> FlatNetlist --hnl-verilog--> flat.v   one module        <- we flattened
//!                                                       |
//!                                  equiv_make, equiv_simple, equiv_induct, equiv_status -assert
//! ```
//!
//! The words are "checked" and "agree"; the vote is an external witness and raises no rung of the
//! evidence ladder.  What it can show: for these designs, Yosys's own flattening of the
//! hierarchical source and the repository's flattening followed by the repository's Verilog
//! writer are sequentially equivalent, by induction over the matched flip-flop state with no
//! initial-state constraint.  What it cannot show: that the Verilog writers (this program's
//! hierarchical one and `hnl-verilog`) are right where they agree on a mistake, or that Yosys is.
//!
//! The structure follows `hnl-verilog-votes`: `gen` writes every file the tool reads, `votes.sh` runs
//! the tool, `record` stores the outcomes with the SHA-256 of every file, and `check` (CI, no
//! Yosys) regenerates everything in memory and fails unless the committed record matches byte for
//! byte.

#![forbid(unsafe_code)]

pub mod cli;
pub mod corpus;
pub mod hier;
pub mod plan;
pub mod record;
