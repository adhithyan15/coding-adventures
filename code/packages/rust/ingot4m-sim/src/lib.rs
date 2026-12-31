//! # ingot4m-sim
//!
//! A **behavioural model of the whole Ingot-4M microcontroller** (ING04 section 11): the
//! Ingot-4X core, its on-die ROM, one RAM chip, the input pins you can set, the output pins,
//! and a log of every pin change. It is written separately from any netlist, so that the M1
//! top (issue #21614) can be checked against it clock by clock.
//!
//! ```text
//!                    +------------------- Ingot-4M ------------------+
//!   RDR pins (4) --->| sync2 --> RDR                                 |
//!   TEST pin     --->| sync2 --> JCN bit 0       core (46 + HLT)     |
//!                    |           ROM <= 256 bytes                    |
//!                    |           1 RAM chip: 4 x (16 + 4) nibbles    |
//!                    |           WRR latch ----------------------------> ROM port (4)
//!                    |           WMP latch ----------------------------> RAM port (4)
//!                    +-----------------------------------------------+
//! ```
//!
//! ## Where the instruction semantics come from
//!
//! They are **not written again here**. `intel4004-simulator` is one of the two oracles ING04
//! defines the instruction set by (section 1), it has all 46 instructions, its registers are
//! public, and it already takes the next-page reading of finding F1 that the spec settled.
//! `ingot4-isa` cannot serve: it has only Ingot-4's 21 opcodes, with no RAM or ports. So this
//! crate wraps the simulator and adds what a microcontroller has that a CPU oracle does not
//! (see [`Ingot4m::step`] for the five places where behaviour differs).
//!
//! ## An example: read a button and light a lamp
//!
//! ```
//! use ingot4m_sim::{demos, Ingot4m, Pin};
//!
//! let mut chip = Ingot4m::new(&demos::button())?;
//! chip.set_rdr_bit(0, true)?; // press the button on input pin 0
//! chip.run(8)?; // two trips round the loop
//! assert_eq!(chip.output(Pin::RomPortOut), Some(1));
//! # Ok::<(), ingot4m_sim::SimError>(())
//! ```
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`chip`] | [`Ingot4m`], the microcontroller |
//! | [`pins`] | [`Pin`], [`PinChange`], the synchroniser and the log |
//! | [`demos`] | the demo ROM images of ING04 section 11.1 |
//! | [`error`] | [`SimError`] |

#![forbid(unsafe_code)]

/// Compiles and runs the README's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

pub mod chip;
pub mod demos;
pub mod error;
pub mod pins;

pub use chip::{
    Config, Ingot4m, PortWiring, RunOutcome, Snapshot, StepReport, ROM_BYTES, UNUSED_TEST_LEVEL,
};
pub use error::SimError;
pub use pins::{InputSync, Pin, PinChange, PIN_LOG_CAPACITY};
