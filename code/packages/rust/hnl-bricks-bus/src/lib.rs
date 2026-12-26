//! # hnl-bricks-bus: bus bricks
//!
//! The family of bricks that sit on a chip's internal buses.  ING05 section 3 plans
//! `rom-port-chip`, `ram-reg-chip` and more.  So far it holds the **`cbus4` protocol monitor** and
//! the two structural checks that go with it (slice B-cbus), and the **address decoders**
//! `port-decoder` and `mmio-decoder` (slice B5).
//!
//! ```text
//!   master (core) ── src_strobe src cm_rom cm_ram opa wdata exec ──► slaves (ROM port, RAM)
//!        ▲                                                             │
//!        └───────────────────────── rdata (the OR of them) ◄──────────┘
//!                                        │
//!                             cbus4 monitor watches all of it
//! ```
//!
//! The signals and their meaning are **owned by ING04 section 5.2**; this crate only checks them.
//!
//! Dependency direction: `gate-netlist-format` <- `hnl-builder` <- `hnl-bricks-bus`.  The
//! checks read a `hnl-flat` netlist.  Like every builder crate it never looks at a model of its
//! own bricks (the models live in `brick-models`, ING05 2.7).

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;

mod check;
mod decoder;
mod monitor;

pub use check::*;
pub use decoder::*;
pub use monitor::*;
