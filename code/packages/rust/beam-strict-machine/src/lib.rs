//! # A strict machine for the `.beam` files we ship (LANG110, BEAM)
//!
//! `iir-to-beam` writes a `.beam` file and real `erl` runs it. This crate is an
//! independent second reader of those same bytes: it parses the chunks, checks
//! the code and interprets it, so a developer without Erlang can still *run*
//! what ships.
//!
//! ```text
//!   .beam bytes ──> load ──> Module ──> run(entry, args, host, limits) ──> Report
//!                    │                     │
//!                LoadError     Returned | Raised | Fault | Unmodelled | Limit
//!
//!   load = chunks (IFF -> AtU8, Code, ImpT, ExpT, LitT ...)
//!        + decode (compact terms -> instructions)
//!        + link   (labels, calls, imports against the shim table)
//!        + verify (register, frame and heap dataflow)
//! ```
//!
//! ## Why a checker at all
//!
//! `erl` does not run the compiler's validator on a `.beam` file it loads. A
//! module that reads a dead register, or builds a list cell on heap it never
//! reserved, loads fine and misbehaves only when a garbage collection happens
//! to run at the wrong moment. The [`load`] step here refuses such a module
//! every time.
//!
//! ## The three rules that make it evidence
//!
//! 1. **Nothing unchecked runs.** Only [`load`] makes a [`Module`], and only a
//!    `Module` can run.
//! 2. **Nothing is guessed.** An opcode, operand tag, chunk, literal term or
//!    library function outside the tables is `Unmodelled`. There is no
//!    catch-all.
//! 3. **No shared code.** The crate has no dependencies. It was written from the
//!    `.beam` file layout and the Erlang reference manual, and checked against
//!    OTP 27.
//!
//! A pass here means "our reading of BEAM computes the expected answer". The
//! `real/erl` differential is what checks that reading (LANG110 §1.4).

#![forbid(unsafe_code)]

mod chunks;
mod decode;
mod error;
mod etf;
mod interp;
mod limits;
mod load;
mod shims;
mod term;
mod verify;
mod zlib;

pub use decode::{FORMS, Form};
pub use error::{LoadCode, LoadError, LoadLimit};
pub use interp::{ByteInput, ByteOutput, Fault, Host, IoFailed, LimitKind, Limits, Outcome, Report, Value};
pub use limits::LoadLimits;
pub use load::Module;
pub use shims::{ShimRow, Use, SHIMS, PLATFORM_RELEASE, SHIM_TABLE_SHA256};

/// Parse, link and check a module within [`LoadLimits::DEFAULT`].
///
/// # Errors
///
/// As [`load_with_limits`].
pub fn load(bytes: &[u8]) -> Result<Module, LoadError> {
    load_with_limits(bytes, LoadLimits::DEFAULT)
}

/// Parse, link and check a module, charging what that costs to `limits`.
///
/// # Errors
///
/// [`LoadError::Rejected`] when the bytes are wrong (including where real `erl`
/// would load them and fail later), [`LoadError::Unmodelled`] when the machine
/// does not know a construct, and [`LoadError::Limit`] when the module needs
/// more than `limits` allow.
pub fn load_with_limits(bytes: &[u8], limits: LoadLimits) -> Result<Module, LoadError> {
    load::load(bytes, limits)
}
