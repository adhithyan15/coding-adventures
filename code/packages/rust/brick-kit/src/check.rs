//! # Checking a lock against the chip and the brick receipts (ING05 section 2.5, steps 1 to 3)
//!
//! A chip's `check` re-verifies each lock line, **failing closed at every step**. This module
//! is steps 1 and 2 and the emission of step 3; step 4 (the weakest link) is the report's.
//!
//! ```text
//!   lock line ---> step 0  the brick is registered at this version and params
//!             ---> step 1  the chip's module has the digest the lock pins
//!             ---> step 2  the brick receipt has the claim, and the claim is what it should be
//!             ---> step 3  emit the brick-cite line
//! ```
//!
//! It is a pure function: **bytes in, verdict out**. The chip's netlist is reached through a
//! closure that answers "what is the module-as-top digest of module `M`?", and the receipts
//! are passed as text. The caller (the proofs program) reads files; this crate does not.
//!
//! ## Step 0: the brick is registered, and the module is its module
//!
//! The lock line's key must resolve in the registry (name, current version, registered
//! parameter set) and its `module` must be the module name the registration gives that
//! parameter set. Every row of the claim is held to the same name by
//! [`crate::Registry::compare_claim`].
//!
//! ## Step 1: the module is the one that was calibrated
//!
//! The chip is rebuilt by the caller; for each lock line the module `M` is found by name and
//! converted module-as-top, and its `hnlf-sha256` must equal the lock's `module-sha`.
//! **Closure contract.** `module_sha` is the caller's, and the module `M` must be *reachable
//! from the chip's top* (a module that is defined but never instantiated is not in the chip);
//! this crate cannot see netlists, so K3's `brick-proofs` enforces that when it builds the
//! closure. A module that is missing, or whose bytes changed by one cell, fails here, and nothing about
//! the brick's receipt is read to excuse it.
//!
//! ## Step 2: the claim is there, complete, and is what the brick is declared to be
//!
//! Every brick receipt is read and verified first ([`hw_proof::brick::verify_claims`]): the
//! claim lists everything its kind requires and its `claim-sha` is the digest of exactly the
//! listed rows. Then the citation is held against the claim ([`hw_proof::brick::verify_cite`]):
//! the key has a claim; the lock's `claim-sha` and `module-sha` are the claim's; what the lock
//! relies on is a subset of the claim, closed under row cites and including the kind's
//! minimum. Finally the claim is held against the **registration**
//! ([`crate::Registry::compare_claim`]): its kind and its declared invariants. That last check
//! is why this crate exists: a receipt cannot say that a reset row or an invariant is *missing*,
//! only the registration can.
//!
//! Two bricks may not be claimed twice across the receipts offered: a citation must not be
//! satisfiable by whichever file comes first.

use crate::key::BrickKey;
use crate::lock::Lock;
use crate::registry::{Mismatch, Registry};
use hw_proof::brick::{
    self, BrickError, BrickKind, BrickReceipt, CiteLine, VerifiedClaim, MAX_BRICK_RECEIPTS,
};
use std::collections::BTreeSet;
use std::fmt;

/// Why a lock line fails. `line` is the 1-based line of the lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// Step 0: the brick, version or params in the line are not registered.
    Registration {
        /// The lock line.
        line: usize,
        /// What did not match.
        mismatch: Mismatch,
    },
    /// Step 1: the chip has no module of that name.
    ModuleMissing {
        /// The lock line.
        line: usize,
        /// The module the lock names.
        module: String,
    },
    /// Step 1: the module's digest is not the one the lock pins.
    ModuleSha {
        /// The lock line.
        line: usize,
        /// The module.
        module: String,
        /// What the chip's module hashes to.
        found: String,
    },
    /// Step 2: a brick receipt is malformed, or too many receipts were offered.
    Receipt(BrickError),
    /// Step 2: one brick key is claimed in two of the offered receipts.
    DuplicateClaim(String),
    /// Step 2: the claim for the line fails (no claim, wrong digest, missing obligation, reliance
    /// outside the claim, not closed, below the minimum).
    Claim {
        /// The lock line.
        line: usize,
        /// The refusal from `hw_proof::brick`.
        error: BrickError,
    },
    /// Step 2: the claim is not what the registration declares (kind, invariants).
    Declared {
        /// The lock line.
        line: usize,
        /// What differs.
        mismatch: Mismatch,
    },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::Registration { line, mismatch } => {
                write!(f, "bricks.lock line {line}: not registered: {mismatch}")
            }
            CheckError::ModuleMissing { line, module } => {
                write!(f, "bricks.lock line {line}: the chip has no module {module}")
            }
            CheckError::ModuleSha {
                line,
                module,
                found,
            } => write!(
                f,
                "bricks.lock line {line}: module {module} digests to {found}, not the pinned module-sha"
            ),
            CheckError::Receipt(e) => write!(f, "brick receipt: {e}"),
            CheckError::DuplicateClaim(k) => {
                write!(f, "the brick key {k} is claimed in two brick receipts")
            }
            CheckError::Claim { line, error } => write!(f, "bricks.lock line {line}: {error}"),
            CheckError::Declared { line, mismatch } => write!(
                f,
                "bricks.lock line {line}: the claim differs from its registration: {mismatch}"
            ),
        }
    }
}

impl std::error::Error for CheckError {}

/// What a passing lock line says, for the report and for step 3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The key that was checked (the lock's, equal to the claim's).
    pub key: BrickKey,
    /// The kind, from the registration (equal to the claim's).
    pub kind: BrickKind,
    /// How many rows the citation relies on.
    pub relied: usize,
    /// How many rows the claim lists.
    pub listed: usize,
    /// The `brick-cite` line for the chip's receipt (step 3). It exists only for a line that
    /// passed steps 0 to 2: there is no way to obtain one for a lock that was not checked.
    pub cite_line: String,
}

/// Parse and verify every brick receipt; one key may be claimed once across them.
///
/// Returns the verified claims of all of them.
pub fn verify_receipts(receipts: &[&str]) -> Result<Vec<VerifiedClaim>, CheckError> {
    if receipts.len() > MAX_BRICK_RECEIPTS {
        return Err(CheckError::Receipt(BrickError::Receipt(
            "more than 256 brick receipts",
        )));
    }
    let mut all: Vec<VerifiedClaim> = Vec::new();
    let mut keys: BTreeSet<(String, u32, String)> = BTreeSet::new();
    for text in receipts {
        let receipt: BrickReceipt = brick::parse_receipt(text).map_err(CheckError::Receipt)?;
        for v in brick::verify_claims(&receipt).map_err(CheckError::Receipt)? {
            let k = (v.line.name.clone(), v.line.version, v.line.params.clone());
            if !keys.insert(k) {
                return Err(CheckError::DuplicateClaim(crate::echo(&v.line.key())));
            }
            all.push(v);
        }
    }
    Ok(all)
}

/// Run steps 0 to 2 for every line of `lock`, in line order, and stop at the first failure.
///
/// * `registry`: the registrations (kind, version, invariants, parameter sets);
/// * `module_sha`: the digest of the chip's module `M` as top, `None` if the chip has no such
///   module;
/// * `receipts`: the text of every brick receipt the lock may cite.
///
/// Step 1 is run for **every** line before any receipt is read, so a stale module is reported
/// as the stale module that it is.
pub fn check_lock(
    lock: &Lock,
    registry: &Registry,
    module_sha: &dyn Fn(&str) -> Option<String>,
    receipts: &[&str],
) -> Result<Vec<Checked>, CheckError> {
    // Step 0 and step 1, over every line.
    for (i, cite) in lock.lines().iter().enumerate() {
        let line = i + 1;
        let (_, set) = registry
            .lookup(&cite.name, cite.version, &cite.params)
            .map_err(|mismatch| CheckError::Registration { line, mismatch })?;
        // The chip's module is the module the brick's builder emits for this parameter set.
        if set.module != cite.module {
            return Err(CheckError::Registration {
                line,
                mismatch: Mismatch::Module(
                    crate::echo(&format!(
                        "{} v{} params {}",
                        cite.name, cite.version, cite.params
                    )),
                    crate::echo(&set.module),
                    crate::echo(&cite.module),
                ),
            });
        }
        match module_sha(&cite.module) {
            None => {
                return Err(CheckError::ModuleMissing {
                    line,
                    module: crate::echo(&cite.module),
                })
            }
            Some(found) if found != cite.module_sha => {
                return Err(CheckError::ModuleSha {
                    line,
                    module: crate::echo(&cite.module),
                    found: crate::echo(&found),
                })
            }
            Some(_) => {}
        }
    }
    // Step 2.
    let claims = verify_receipts(receipts)?;
    let mut out = Vec::with_capacity(lock.lines().len());
    for (i, cite) in lock.lines().iter().enumerate() {
        let line = i + 1;
        let claim =
            brick::verify_cite(cite, &claims).map_err(|error| CheckError::Claim { line, error })?;
        registry
            .compare_claim(claim)
            .map_err(|mismatch| CheckError::Declared { line, mismatch })?;
        out.push(checked(cite, claim)?);
    }
    Ok(out)
}

fn checked(cite: &CiteLine, claim: &VerifiedClaim) -> Result<Checked, CheckError> {
    // The line was validated when the lock was built, so it renders.
    let cite_line = cite.render().map_err(CheckError::Receipt)?;
    Ok(Checked {
        key: BrickKey::of_cite(cite),
        kind: claim.line.kind,
        relied: cite.relies.len(),
        listed: claim.line.requires.len(),
        cite_line,
    })
}
