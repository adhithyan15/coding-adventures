//! # A strict machine for the textual CIL we ship (LANG110, CLR)
//!
//! `iir-to-cil-bytecode`'s `il_text.rs` writes a `.il` text file. Real `ilasm`
//! turns it into an assembly and real `dotnet` runs it. This crate is an
//! independent second reader of that same text: it loads it, type-checks it,
//! and interprets it, so a developer without .NET can still *run* what ships.
//!
//! ```text
//!   .il text ──> load ──> Module ──> run(host, limits) ──> Report
//!                 │                        │
//!             LoadError          Completed | Threw | Fault | Limit | Unmodelled
//! ```
//!
//! ## The three rules that make it evidence
//!
//! 1. **Nothing unchecked runs.** [`load`] parses *and* verifies; only it can
//!    make a [`Module`], and only a `Module` can run.
//! 2. **Nothing is guessed.** An instruction, directive, type or library call
//!    outside the tables is [`LoadError::Unmodelled`]. There is no catch-all.
//! 3. **No shared code.** The crate has no dependencies at all. It was written
//!    from ECMA-335 (Partition II for the grammar, Partition III for the
//!    instructions and §1.8 for verification), not from the back end.
//!
//! A pass here means "our reading of ECMA-335 and of the .NET library computes
//! the expected answer". The `real/dotnet` column is still what checks that
//! reading (LANG110 §1.4).

#![forbid(unsafe_code)]

mod ast;
mod error;
mod float_text;
mod interp;
mod lex;
mod parse;
mod shims;
mod verify;

pub use error::{LoadCode, LoadError};
pub use float_text::dotnet_round_trip;
pub use interp::{ByteInput, ByteOutput, Fault, Host, LimitKind, Limits, Outcome, Report};
pub use parse::FORMS;
pub use shims::shim_names;

/// A loaded and verified module. The only thing that can be run.
#[derive(Debug)]
pub struct Module(ast::Module);

/// Parse and verify a `.il` source.
///
/// # Errors
///
/// [`LoadError::Rejected`] when `ilasm` or a verifier should refuse the text,
/// and [`LoadError::Unmodelled`] when the machine does not know a construct.
pub fn load(source: &str) -> Result<Module, LoadError> {
    let module = parse::parse(source)?;
    verify::verify(&module)?;
    Ok(Module(module))
}

impl Module {
    /// Run the `.entrypoint` method. Every limit is supplied by the caller.
    pub fn run(&self, host: Host<'_>, limits: Limits) -> Report {
        interp::run(&self.0, host, limits)
    }
}
