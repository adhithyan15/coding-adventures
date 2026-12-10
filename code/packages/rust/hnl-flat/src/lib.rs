//! # hnl-flat: HNLF, the canonical flat netlist format
//!
//! HNLF is a flat, integer-indexed, line-based text format for a synchronous
//! gate-level circuit. It is the file that simulation, hardware proofs and
//! fabrication are *bound to*: a netlist value has **exactly one** valid byte
//! encoding, so `SHA-256(file)` names the design, cited as
//! `hnlf-sha256:<hex>`.
//!
//! The normative description is `code/specs/hnl-flat-format.md`. This crate
//! is slice 1 of it: the value model, [`read`], [`write()`], [`identity`] and a
//! reference model of the cycle semantics ([`Machine`]). The conversions
//! to and from HNL JSON (spec section 5) are a later slice.
//!
//! ```text
//!   hostile bytes --read(limits)--> FlatNetlist --write--> canonical bytes
//!                                        |                       |
//!                                        +--- validate           +--- identity()
//! ```
//!
//! ## A taste of the format
//!
//! The 2-bit counter with asynchronous reset and enable (spec 2.2):
//!
//! ```text
//! hnlf 1 counter2 3 3 1 2 2 3 2     header: top PI IB PO OB F C N
//! i clk 1                           input ports (ids 2, 3, 4)
//! i rst 1
//! i en 1
//! o q 2 5 6                         output q, 2 bits, reading ids 5 and 6
//! f DFF_R 7 2 3                     flop: D=7, CLK=2, R=3     (Q id 5)
//! f DFF_R 9 2 3                     flop: D=9, CLK=2, R=3     (Q id 6)
//! c XOR2 5 4                        cell id 7 = q0 ^ en
//! c AND2 5 4                        cell id 8 = q0 & en
//! c XOR2 6 8                        cell id 9 = q1 ^ t
//! n 5 q 0                           symbols: id 5 is q[0], id 6 is q[1]
//! n 6 q 1
//! end
//! ```
//!
//! ## What the crate promises
//!
//! * **Hostile-input safe.** `read` checks every count against limits and
//!   against the file size *before* it allocates, makes one forward pass,
//!   uses no recursion (including in its sorts), stops at the first error,
//!   and never echoes more than 32 escaped bytes of input.
//! * **One spelling.** `write(read(b)) == b` and `read(write(x)) == x`.
//! * **Zero third-party dependencies** and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod capabilities;
mod error;
mod lex;
mod model;
mod read;
mod sim;
mod sort;
mod validate;
mod write;

pub use capabilities::PureCapabilities;
pub use error::{escape_token, ErrorKind, HnlfError, MAX_ECHO};
pub use model::{
    Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, Limits, OutputPort, Symbol,
    MAX_HEADER_LEN,
};
pub use read::read;
pub use sim::{Machine, MachineError};
pub use write::{identity, read_with_identity, write};
