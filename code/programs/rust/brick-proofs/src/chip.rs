//! # `conform --chip <lock>`: the chip's side of the citation (ING05 sections 2.5 and 2.14)
//!
//! A brick cannot list who uses it (that would make the kit depend on every chip).  So the check
//! runs from the **chip**: given the chip's `bricks.lock`, for each line it asks, in this order,
//!
//! ```text
//!   0  is the brick registered at this version and parameter set, and is the line's module the
//!      module the builder emits for it?                                       not-registered
//!   1  does the chip have that module, and is its digest the pinned one?     module-missing, module-changed
//!   2  does the brick's receipt hold the claim, complete, with the pinned     claim-not-current,
//!      claim-sha, and is the claim what the registration declares?            declared-mismatch
//!   3  is the brick *validated* (every row of `conform`)?                     brick-not-validated
//! ```
//!
//! Steps 0 to 2 are `brick_kit::check_lock`, which this module only calls and renames.  Step 1 needs
//! the chip's netlist, and the kit has none: the chip's own proofs program rebuilds its netlist and
//! passes a **closure** `module name -> module-as-top digest` (`None` if the chip has no such
//! module).  A chip that *inlines* the brick has no module of that name, so the closure answers
//! `None` and the failure is `module-missing`: only the instance form can be cited (2.1).
//!
//! Every failure is a [`ChipReason`] with a name, like the brick side.  The lock is untrusted text
//! (CWE-502): a malformed one is `lock-malformed`, never a panic.

use crate::conform::{conform_among, Ctx};
use crate::io;
use crate::kit::{self, BrickProof};
use brick_kit::{check_lock, parse_lock, CheckError};
use std::collections::BTreeSet;
use std::fmt;

/// Why a chip's lock does not conform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChipReason {
    /// The lock file is not a lock.
    LockMalformed(String),
    /// Step 0: a line names a brick, version, parameter set or module that is not registered.
    NotRegistered(String),
    /// Step 1: the chip has no module of that name.
    ModuleMissing(String),
    /// Step 1: the chip's module digest is not the pinned one.
    ModuleChanged(String),
    /// Step 2: a brick's receipt cannot be read.
    ReceiptUnavailable(String),
    /// Step 2: the receipt has no such claim, or its digest or reliance differs from the lock's.
    ClaimNotCurrent(String),
    /// Step 2: the claim is not what the registration declares.
    DeclaredMismatch(String),
    /// Step 3: the brick fails `conform` (the names of its failures).
    BrickNotValidated(String),
}

impl ChipReason {
    /// The stable name.
    pub fn name(&self) -> &'static str {
        match self {
            ChipReason::LockMalformed(_) => "lock-malformed",
            ChipReason::NotRegistered(_) => "not-registered",
            ChipReason::ModuleMissing(_) => "module-missing",
            ChipReason::ModuleChanged(_) => "module-changed",
            ChipReason::ReceiptUnavailable(_) => "receipt-unavailable",
            ChipReason::ClaimNotCurrent(_) => "claim-not-current",
            ChipReason::DeclaredMismatch(_) => "declared-mismatch",
            ChipReason::BrickNotValidated(_) => "brick-not-validated",
        }
    }

    fn detail(&self) -> &str {
        match self {
            ChipReason::LockMalformed(d)
            | ChipReason::NotRegistered(d)
            | ChipReason::ModuleMissing(d)
            | ChipReason::ModuleChanged(d)
            | ChipReason::ReceiptUnavailable(d)
            | ChipReason::ClaimNotCurrent(d)
            | ChipReason::DeclaredMismatch(d)
            | ChipReason::BrickNotValidated(d) => d,
        }
    }
}

impl fmt::Display for ChipReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name(), self.detail())
    }
}

/// The outcome of `conform --chip`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChipReport {
    /// The first failure of steps 0 to 2 (`check_lock` stops at the first), then every brick that
    /// is not validated.
    pub failures: Vec<ChipReason>,
    /// The `brick-cite` lines the chip's receipt gets, one per lock line (step 3 of 2.5); empty
    /// when a step failed, because there is no way to render one for an unchecked lock.
    pub cite_lines: Vec<String>,
}

impl ChipReport {
    /// Whether the lock conforms.
    pub fn conforms(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Run `conform --chip` on the lock `lock` of a chip whose module digests `module_sha` answers.
///
/// Brick receipts are read from `ctx.program_dir/receipts/<brick>.txt`.
pub fn conform_chip(
    bricks: &[Box<dyn BrickProof>],
    ctx: &Ctx,
    lock: &[u8],
    module_sha: &dyn Fn(&str) -> Option<String>,
) -> ChipReport {
    let mut report = ChipReport::default();
    let lock = match parse_lock(lock) {
        Ok(l) => l,
        Err(e) => {
            report
                .failures
                .push(ChipReason::LockMalformed(e.to_string()));
            return report;
        }
    };
    let refs: Vec<&dyn BrickProof> = bricks.iter().map(|b| b.as_ref()).collect();
    let registry = match kit::registry(&refs) {
        Ok(r) => r,
        Err(e) => {
            report.failures.push(ChipReason::NotRegistered(format!(
                "the kit's registry: {e}"
            )));
            return report;
        }
    };
    // The receipts of the bricks the lock names (one file each, read once).
    let names: BTreeSet<&str> = lock.lines().iter().map(|l| l.name.as_str()).collect();
    let mut texts = Vec::new();
    for n in &names {
        if !bricks.iter().any(|b| b.name() == *n) {
            continue; // check_lock reports it as not registered
        }
        match io::read_text(&ctx.receipt_path(n)) {
            Ok(t) => texts.push(t),
            Err(e) => {
                report.failures.push(ChipReason::ReceiptUnavailable(e));
                return report;
            }
        }
    }
    let receipts: Vec<&str> = texts.iter().map(String::as_str).collect();
    match check_lock(&lock, &registry, module_sha, &receipts) {
        Ok(checked) => report.cite_lines = checked.into_iter().map(|c| c.cite_line).collect(),
        Err(e) => {
            let text = e.to_string();
            report.failures.push(match e {
                CheckError::Registration { .. } => ChipReason::NotRegistered(text),
                CheckError::ModuleMissing { .. } => ChipReason::ModuleMissing(text),
                CheckError::ModuleSha { .. } => ChipReason::ModuleChanged(text),
                CheckError::Declared { .. } => ChipReason::DeclaredMismatch(text),
                CheckError::Receipt(_)
                | CheckError::DuplicateClaim(_)
                | CheckError::Claim { .. } => ChipReason::ClaimNotCurrent(text),
            });
            return report;
        }
    }
    for b in bricks.iter().filter(|b| names.contains(b.name())) {
        let r = conform_among(b.as_ref(), &refs, ctx);
        if !r.validated() {
            let which: Vec<&str> = r.failures.iter().map(|f| f.name()).collect();
            report.failures.push(ChipReason::BrickNotValidated(format!(
                "{} fails {}",
                b.name(),
                which.join(", ")
            )));
        }
    }
    if !report.conforms() {
        report.cite_lines.clear();
    }
    report
}

/// The module digests of every registered module of `bricks`, for a command line that has no chip
/// netlist: `module name -> digest` of the brick's own module-as-top.  (A chip's proofs program
/// passes its own closure instead.)
pub fn registered_modules(bricks: &[Box<dyn BrickProof>]) -> Vec<(String, String)> {
    bricks
        .iter()
        .filter_map(|b| kit::module_digests(b.as_ref()).ok())
        .flatten()
        .collect()
}
