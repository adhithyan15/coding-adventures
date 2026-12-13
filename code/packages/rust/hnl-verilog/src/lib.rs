//! # hnl-verilog: structural Verilog from an HNLF netlist
//!
//! [`write_verilog`] turns a [`hnl_flat::FlatNetlist`] into one Verilog-2001
//! `module` made of `assign` lines, `reg`/`wire` declarations and one
//! `always @(posedge ...)` block per flip-flop. The normative description is
//! `code/specs/hnl-verilog.md`; this crate is slice 1 of issue #20809.
//!
//! ```text
//!   FlatNetlist --validate_with(limits)--> checked value
//!        |                                      |
//!        |                         fixed templates, fixed order
//!        |                                      v
//!        +------- identity() ------> header + module text (one spelling)
//! ```
//!
//! ## A taste of the output
//!
//! The 2-bit counter of the HNLF spec (section 2.2), with asynchronous reset
//! and enable:
//!
//! ```
//! use hnl_flat::{read, Limits};
//! use hnl_verilog::write_verilog;
//!
//! let hnlf = b"hnlf 1 counter2 3 3 1 2 2 3 2\ni clk 1\ni rst 1\ni en 1\no q 2 5 6\n\
//!              f DFF_R 7 2 3\nf DFF_R 9 2 3\nc XOR2 5 4\nc AND2 5 4\nc XOR2 6 8\n\
//!              n 5 q 0\nn 6 q 1\nend\n";
//! let net = read(hnlf, &Limits::default()).unwrap();
//! let text = write_verilog(&net).unwrap();
//! assert!(text.contains("module \\counter2 (\n"));
//! assert!(text.contains("  always @(posedge \\clk or posedge \\rst )\n"));
//! assert!(text.contains("  assign \\q = {\\q#1 , \\q#0 };\n"));
//! ```
//!
//! ## What the crate promises
//!
//! * **One spelling.** Equal values and equal options give equal bytes: no
//!   hash map is iterated, no clock or environment is read. The output can be
//!   committed and compared byte for byte.
//! * **Every name escaped, no collisions.** Every identifier is a Verilog
//!   escaped identifier. Names the writer makes up contain `#` or `@`, which
//!   no HNLF name can, so a hostile port called `wire`, `n12` or `a.b$c`
//!   cannot change the meaning of the text (spec section 3).
//! * **Bounded.** The netlist is checked against [`hnl_flat::Limits`] before
//!   any output, and the output against `WriteOptions::max_bytes` while it is
//!   produced. A failure is a [`VerilogError`], never a panic.
//! * **Opt-in hazard check.** `WriteOptions::strict_async` refuses any
//!   asynchronous `R`/`S` that is not a tie, an input bit, or a `BUF`/`NOT`
//!   chain from one input bit (spec 2.2). Off by default.
//! * **No recursion, no `unsafe`, no third-party dependency.** The only
//!   dependency is `hnl-flat`.
//!
//! ## What the crate does *not* claim
//!
//! It writes Verilog. The tests read the text back with the repository's own
//! Verilog parser and simulate it against `hnl_flat::Machine`. An external
//! equivalence vote (Verilator lint, Yosys) is slice 2; until then the honest
//! words are "written", "read back" and "simulated".

#![forbid(unsafe_code)]

pub mod capabilities;
mod emit;
mod error;
mod names;
mod options;
mod strict;

pub use capabilities::PureCapabilities;
pub use emit::{write_verilog, write_verilog_with};
pub use error::{Hazard, VerilogError};
pub use options::{WriteOptions, MAX_BYTES_CEILING, MAX_BYTES_DEFAULT};

/// The version token on the first line of every file, `// hnl-verilog 1`.
pub const FORMAT_VERSION: u32 = 1;
