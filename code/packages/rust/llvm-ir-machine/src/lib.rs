//! # llvm-ir-machine — a strict machine for the LLVM IR we print (LANG110 M5)
//!
//! `iir-to-llvm` writes textual IR. Until now the only thing that ran it was
//! a real `clang`, which a developer's machine may not have and which
//! compiles most undefined behaviour into something that happens to work.
//! This crate runs the same text and stops at the first thing LLVM does not
//! define.
//!
//! ```text
//!  .ll text ──load──▶ Loaded ──run(entry, args, host, limits)──▶ Report
//!              │                                                  │
//!          LoadError: rejected | unmodelled | limit      Returned | Aborted | Trapped
//!                                                        Ub | Limit | Unmodelled
//! ```
//!
//! Loading parses the whole module and checks types, block structure, `phi`
//! edges, call signatures and SSA dominance for every function, so code that
//! no input reaches is still checked (SM07).
//!
//! The subset is what the back end emits, and nothing else: see [`FORMS`] and
//! [`shims::SHIMS`]. Anything outside it is *unmodelled*, never guessed.
//!
//! ```
//! use llvm_ir_machine::{load, Host, Limits, Outcome, UbKind};
//! let ll = "target triple = \"x86_64-unknown-linux-gnu\"\n\
//!           define i64 @main() {\n  %q = sdiv i64 1, 0\n  ret i64 %q\n}\n";
//! let (mut stdin, mut out, mut err): (&[u8], Vec<u8>, Vec<u8>) = (b"", Vec::new(), Vec::new());
//! let report = load(ll).unwrap().run(
//!     "main",
//!     &[],
//!     Host { stdin: &mut stdin, stdout: &mut out, stderr: &mut err },
//!     Limits { steps: 100, memory: 1 << 20, frames: 8 },
//! );
//! assert_eq!(report.outcome, Outcome::Ub(UbKind::DivideByZero));
//! ```
//!
//! The crate has no dependencies and no `unsafe` (SM05, SM20): it shares no
//! code with the back end it checks, and every effect goes through [`Host`].

#![forbid(unsafe_code)]

mod error;
mod forms;
mod interp;
mod ir;
mod lex;
mod memory;
mod parse;
pub mod shims;
mod types;
mod verify;

use std::io::{Read, Write};

pub use error::{LoadCode, LoadError, Poison, UbKind};
pub use forms::FORMS;
pub use parse::PINNED_TRIPLE;

/// How much text the loader accepts (SM18).
#[derive(Debug, Clone, Copy)]
pub struct LoadLimits {
    /// Bytes of text.
    pub text: usize,
    /// Body lines in the whole module.
    pub instructions: usize,
    pub functions: usize,
    /// Steps of the dominator computation, over the whole module.
    pub dominator_work: u64,
}

impl Default for LoadLimits {
    fn default() -> Self {
        LoadLimits { text: 4 << 20, instructions: 1 << 17, functions: 4096, dominator_work: 1 << 26 }
    }
}

/// A run's budgets. There is no default: the composition root chooses.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Instructions, plus a charge for bulk library work.
    pub steps: u64,
    /// Bytes of modelled memory.
    pub memory: u64,
    /// Call depth.
    pub frames: usize,
}

/// The injected byte streams (SM16).
pub struct Host<'h> {
    pub stdin: &'h mut dyn Read,
    pub stdout: &'h mut dyn Write,
    pub stderr: &'h mut dyn Write,
}

/// A budget that ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Steps,
    /// The memory ceiling, reached by anything but the program's heap: a
    /// global, a frame's registers, an `alloca`, the machine's bookkeeping,
    /// or a size the host cannot provide.
    Memory,
    /// The memory ceiling, reached by an allocator-shim request. This machine
    /// never collects (SM30), so it says nothing about a back end that does.
    /// It names the charge that failed, not what filled the ceiling: a heap
    /// that leaves no room for the next frame ends in [`Limit::Memory`].
    Heap,
    Frames,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The entry function returned this word (0 for `void`, except for a
    /// `void @main`, which is [`UbKind::NoExitStatus`]).
    Returned(u64),
    /// `abort()`. The trap kind, if the program named one, is on `stderr`.
    Aborted,
    /// `llvm.trap`: a platform fault that names no kind.
    Trapped,
    /// Undefined behaviour, or an observed poison value (SM14).
    Ub(UbKind),
    Limit(Limit),
    /// The run needed something this machine does not model.
    Unmodelled(String),
    /// An injected stream failed.
    HostError(String),
}

/// An [`Outcome`], and where it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub outcome: Outcome,
    pub function: String,
    /// The line of the last instruction started, or 0.
    pub line: u32,
    pub steps: u64,
}

/// A module that passed every load check. Only this can be run (SM04).
#[derive(Debug)]
pub struct Loaded {
    module: ir::Module,
}

/// Load `text` under the default [`LoadLimits`].
pub fn load(text: &str) -> Result<Loaded, LoadError> {
    load_with_limits(text, LoadLimits::default())
}

/// Parse and check the whole module.
pub fn load_with_limits(text: &str, limits: LoadLimits) -> Result<Loaded, LoadError> {
    let module = parse::parse(text, &limits)?;
    verify::verify(&module, limits.dominator_work)?;
    Ok(Loaded { module })
}

impl Loaded {
    /// The instruction forms this module uses, for the form-coverage test.
    pub fn forms(&self) -> std::collections::BTreeSet<&'static str> {
        let blocks = self.module.functions.iter().flat_map(|f| &f.blocks);
        blocks.flat_map(|b| &b.insts).map(|i| forms::form_name(&i.op)).collect()
    }

    /// Run `entry` with integer arguments.
    pub fn run(&self, entry: &str, args: &[u64], host: Host<'_>, limits: Limits) -> Report {
        match self.module.functions.iter().position(|f| f.name == entry) {
            Some(f) => interp::run(&self.module, f, args, host, limits),
            None => Report {
                outcome: Outcome::Unmodelled(format!("no function @{entry}")),
                function: entry.to_string(),
                line: 0,
                steps: 0,
            },
        }
    }
}
