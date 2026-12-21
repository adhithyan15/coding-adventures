//! # ingotg1-verilog-votes: the Verilog and Yosys spike of Ingot-G1 (GPU00 slice G1-07)
//!
//! `code/specs/GPU00-ingot-g1.md` section 6.5 says that Yosys `stat` on the Verilog that
//! `hnl-verilog` writes decides the real area number, before any per-configuration proof.
//! This program is that spike, built exactly like its Ingot-4 precedent
//! (`code/programs/rust/hnl-verilog-votes`): the tools are not in CI, so the work is split in
//! two halves that meet in a committed record.
//!
//! ```text
//!   LOCAL (votes.sh, needs yosys + verilator)             CI (no tool)
//!   -----------------------------------------             ------------
//!   ingotg1-verilog-votes gen --out W                     ingotg1-verilog-votes check
//!     W/<name>/tt_um_ingot_g1.v  the writer's Verilog       regenerates the same bytes in
//!     W/<name>.allowed.txt       derived lint allow-list    memory, hashes them, re-derives
//!     W/<name>.vars              counts the script asserts  every number the netlist fixes,
//!   votes.sh runs Verilator and Yosys on them               and compares with results/*.json
//!   ingotg1-verilog-votes record --work W                   and allowed/*.txt byte for byte
//!     results/<name>.json        hashes, versions, figures
//! ```
//!
//! If `ingotg1-netlist`, the `hnl-flat` converter or the `hnl-verilog` writer changes, the
//! bytes change, `check` fails, and the record must be refreshed by rerunning `votes.sh` where
//! the tools are installed.  A record can never silently describe bytes that are no longer
//! produced.  What `check` cannot do is tell whether a recorded figure was measured honestly;
//! it guarantees only that it was recorded for exactly these bytes and is consistent with the
//! facts the netlist fixes.
//!
//! The words used are "checked", "agree" and "disagree".  These are external votes; they raise
//! no evidence rung.
//!
//! | Module | Role |
//! |---|---|
//! | [`design`] | the two designs (`g1` = `(4, 8)`, `g1_2l` = `(2, 8)`), their Verilog, and the facts derived from the netlist |
//! | [`record`] | the committed record, the units (gate-equivalents) and the staleness check |
//! | [`cli`] | `gen`, `record`, `check`, `list` |

#![forbid(unsafe_code)]

pub mod cli;
pub mod design;
pub mod record;

pub use cli::{check, default_allowed, default_results, gen, list, record_results, run, Failed};
