//! Loading the ordered environment chain (VER32 3.7, rules E1 to E6).
//!
//! # The idea
//!
//! A proof is checked against an *environment*: the declarations of every file before it.
//! The environment is not whatever the proof's author imports; it is the exact ordered list
//! the signed sign-off fixes (E1), and each file must name **all and only** the files before
//! it as its `import` lines (E2). So a chain is a line, never a diamond, and "which file is
//! loaded twice" cannot arise.
//!
//! ```text
//!   prelude ── adl ── (library) ── model ── (axioms) ── proof ── claim
//!   └──────────── signed base (E1, E6) ────────────────┘
//! ```
//!
//! # What [`load_chain`] does, in order, for each file
//!
//! 1. resolve its digest to bytes and **verify the SHA-256** (E5; [`crate::resolver`]);
//! 2. check that a base file is on the allow-list, if one was given (E4): the entry binds the
//!    file's role as well as its digest;
//! 3. call the trusted reader with the correct [`FileClass`] and [`GateInputs`]: the imports
//!    it must have are the lowercase hex of every digest before it (E2, R-IMP-1), and no
//!    feature is allowed (the kernel implements none yet);
//! 4. fold its digest into the environment digests (8.3).
//!
//! It stops at the first failure and returns *no environment*: the reader's environment is
//! consumed by value, so a half-loaded chain cannot be used by mistake.
//!
//! Unsigned `proof` and `claim` bytes share one gate-owned allowance. The loader charges each
//! resolved file length before passing it to the PIF reader; signed base files are excluded.
//! This limits accepted wire bytes, not transient resolver buffers, decoded memory, or CPU.
//!
//! The base environment digest is folded over the signed base only (everything before the
//! proof side); the full digest continues over every proof-side file and the claim. The
//! signature binds the first, the certificate records the second (E3, E6).

use crate::control::{check_shape, ChainEntry, Role};
use crate::digest::Digest;
use crate::error::CheckError;
use crate::printcheck::check_reviewed_file;
use crate::registry::Registry;
use crate::resolver::Resolver;
use lean_kernel::pif::{read, Accepted, GateInputs, Goal};
use lean_kernel::{Environment, Expr, ExprStore, Name};
use std::collections::{BTreeSet, HashSet};

/// Default aggregate byte allowance for unsigned `proof` plus `claim` files (VER32 7).
pub const DEFAULT_MAX_UNSIGNED_CHAIN_BYTES: u64 = 64 << 20;

/// What the gate hands the loader besides the chain itself.
#[derive(Default)]
pub struct LoadOptions<'a> {
    /// E4: digests the gate allows in the **base** chain. `None` means "not checked", and the
    /// report says so.
    pub allow: Option<&'a BTreeSet<(Role, Digest)>>,
    /// R-VER-1: `logic` versions the gate's pin file has withdrawn (gate configuration; an empty
    /// list withdraws none).
    pub withdrawn_logic: Vec<u32>,
    /// R-GOL-4 (gate-fed): the constants that occur in the goal terms of the claims, taken
    /// from the goals list. Proof-side and claim files are read with it.
    pub goal_constants: HashSet<Name>,
    /// R-AX-1 (gate-fed): the axiom registry the claim file's axioms are matched against.
    /// `None` rejects every axiom of a claim file.
    pub registry: Option<&'a Registry>,
    /// Optional lower gate limit for unsigned proof-side and claim bytes. `None` uses the
    /// default, and a larger value cannot raise it. Input files and certificates do not set it.
    pub max_unsigned_chain_bytes: Option<u64>,
}

/// One file of the chain, as accepted.
pub struct LoadedFile {
    pub role: Role,
    pub digest: Digest,
    /// The environment digest *before* this file: its "environment prefix" (VER32 1.4 A2).
    pub prefix: Digest,
    /// The producer's profile (id, label): reported, never trusted.
    pub profile: (String, String),
    /// Every declaration the kernel accepted from this file, in file order.
    pub decls: Vec<Accepted>,
    /// Every goal record of this file.
    pub goals: Vec<Goal>,
}

/// A fully loaded chain.
pub struct Loaded {
    /// The environment after the whole chain.
    pub env: Environment,
    pub files: Vec<LoadedFile>,
    /// Folded over the base chain (what the signature binds).
    pub base_environment: Digest,
    /// Folded over the base chain, proof side and claim file (what the certificate records).
    pub environment: Digest,
}

/// Load `chain` through `resolver`. Check its shape before resolving any file so a malformed
/// role after the proof side cannot be read or folded as signed base data.
pub fn load_chain(
    resolver: &Resolver,
    chain: &[ChainEntry],
    opts: &LoadOptions,
) -> Result<Loaded, CheckError> {
    check_shape(chain)?;
    let mut env = Environment::new();
    let mut files: Vec<LoadedFile> = Vec::with_capacity(chain.len());
    let mut state = Digest::env_start();
    let mut base_environment = state;
    let mut prior: Vec<String> = Vec::with_capacity(chain.len());
    let mut prior_ids = std::collections::HashSet::new();
    let unsigned_limit = effective_unsigned_limit(opts.max_unsigned_chain_bytes);
    let mut unsigned_bytes = 0;
    for (index, entry) in chain.iter().enumerate() {
        let bytes = resolver.resolve(&entry.digest)?;
        charge_unsigned_bytes(
            &mut unsigned_bytes,
            entry.role,
            index,
            bytes.len(),
            unsigned_limit,
        )?;
        let is_signed_base = !matches!(entry.role, Role::Proof | Role::Claim);
        let is_claim = entry.role == Role::Claim;
        if is_signed_base
            && opts
                .allow
                .is_some_and(|a| !a.contains(&(entry.role, entry.digest)))
        {
            return Err(CheckError::NotAllowListed {
                index,
                digest: entry.digest.hex(),
            });
        }
        // A2: a registered statement matches only under the environment prefix it was
        // registered in, so the registry predicate is built per file with that file's prefix.
        let prefix_now = state;
        let registry_check = |name: &Name, ps: &[Name], ty: Expr, st: &ExprStore| {
            opts.registry
                .is_some_and(|r| r.matches_term(name, ps, ty, st, &prefix_now))
        };
        let gate = GateInputs {
            expected_imports: prior.clone(),
            class: entry.role.class(),
            withdrawn_logic: opts.withdrawn_logic.clone(),
            prior_claim_ids: prior_ids.clone(),
            goal_constants: if matches!(entry.role, Role::Proof | Role::Claim) {
                opts.goal_constants.clone()
            } else {
                HashSet::new()
            },
            axiom_registry: if is_claim {
                Some(&registry_check)
            } else {
                None
            },
            ..GateInputs::default()
        };
        let role = entry.role.word();
        let report =
            read(env, &bytes, &gate).map_err(|error| CheckError::Read { index, role, error })?;
        env = report.env;
        // Files a person reviews are read through the printer: `parse(print(F)) = F`, and the
        // decoded file must agree with what the kernel accepted (VER32 N5).
        if !matches!(entry.role, Role::Claim | Role::Library | Role::Proof) {
            check_reviewed_file(&bytes, &env, &report.decls).map_err(|e| CheckError::Printer {
                subject: format!("file {index} ({role})"),
                why: format!("{e:?}"),
            })?;
        }
        let prefix = state;
        state = state.fold(&entry.digest);
        if is_signed_base {
            base_environment = state;
        }
        prior.push(entry.digest.hex());
        prior_ids.extend(report.goals.iter().map(|g| g.claim_id.clone()));
        files.push(LoadedFile {
            role: entry.role,
            digest: entry.digest,
            prefix,
            profile: report.profile,
            decls: report.decls,
            goals: report.goals,
        });
    }
    let loaded = Loaded {
        env,
        files,
        base_environment,
        environment: state,
    };
    // Goal constants are checked after all proof-side and claim declarations have been read,
    // even when the caller supplied no goals list (or an incomplete one). Also reject any
    // non-claim goal records before this public API returns an environment.
    crate::goals::validate_loaded_goal_boundary(&loaded)?;
    Ok(loaded)
}

/// Configuration can make the gate stricter but cannot raise its fixed default.
fn effective_unsigned_limit(configured: Option<u64>) -> u64 {
    configured
        .unwrap_or(DEFAULT_MAX_UNSIGNED_CHAIN_BYTES)
        .min(DEFAULT_MAX_UNSIGNED_CHAIN_BYTES)
}

/// Charge one resolved file against the aggregate policy. The cumulative check is deliberately
/// in the loader, before `read`; the resolver has already returned a per-file buffer.
fn charge_unsigned_bytes(
    charged: &mut u64,
    role: Role,
    index: usize,
    len: usize,
    limit: u64,
) -> Result<(), CheckError> {
    if !matches!(role, Role::Proof | Role::Claim) {
        return Ok(());
    }
    let attempted = u128::from(*charged) + len as u128;
    if attempted > u128::from(limit) {
        return Err(CheckError::UnsignedChainBytesExceeded {
            index,
            role: role.word(),
            attempted,
            limit,
        });
    }
    *charged = attempted as u64;
    Ok(())
}

#[cfg(test)]
mod budget_tests {
    use super::{
        charge_unsigned_bytes, effective_unsigned_limit, DEFAULT_MAX_UNSIGNED_CHAIN_BYTES,
    };
    use crate::control::Role;
    use crate::error::CheckError;

    #[test]
    fn configuration_can_lower_but_not_raise_the_default() {
        assert_eq!(
            effective_unsigned_limit(None),
            DEFAULT_MAX_UNSIGNED_CHAIN_BYTES
        );
        assert_eq!(effective_unsigned_limit(Some(7)), 7);
        assert_eq!(
            effective_unsigned_limit(Some(DEFAULT_MAX_UNSIGNED_CHAIN_BYTES + 1)),
            DEFAULT_MAX_UNSIGNED_CHAIN_BYTES
        );
    }

    #[test]
    fn signed_base_is_excluded_and_proof_plus_claim_share_one_budget() {
        let mut charged = 0;
        charge_unsigned_bytes(&mut charged, Role::Prelude, 0, 900, 10).unwrap();
        assert_eq!(charged, 0);
        charge_unsigned_bytes(&mut charged, Role::Proof, 1, 6, 10).unwrap();
        assert_eq!(charged, 6);
        assert_eq!(
            charge_unsigned_bytes(&mut charged, Role::Claim, 2, 5, 10),
            Err(CheckError::UnsignedChainBytesExceeded {
                index: 2,
                role: "claim",
                attempted: 11,
                limit: 10,
            })
        );
        assert_eq!(charged, 6, "a rejected charge must not change the budget");
    }
}

/// Configuration can make the gate stricter but cannot raise its fixed default.
fn effective_unsigned_limit(configured: Option<u64>) -> u64 {
    configured
        .unwrap_or(DEFAULT_MAX_UNSIGNED_CHAIN_BYTES)
        .min(DEFAULT_MAX_UNSIGNED_CHAIN_BYTES)
}

/// Charge one resolved file against the aggregate policy. The cumulative check is deliberately
/// in the loader, before `read`; the resolver has already returned a per-file buffer.
fn charge_unsigned_bytes(
    charged: &mut u64,
    role: Role,
    index: usize,
    len: usize,
    limit: u64,
) -> Result<(), CheckError> {
    if !matches!(role, Role::Proof | Role::Claim) {
        return Ok(());
    }
    let attempted = u128::from(*charged) + len as u128;
    if attempted > u128::from(limit) {
        return Err(CheckError::UnsignedChainBytesExceeded {
            index,
            role: role.word(),
            attempted,
            limit,
        });
    }
    *charged = attempted as u64;
    Ok(())
}

#[cfg(test)]
mod budget_tests {
    use super::{
        charge_unsigned_bytes, effective_unsigned_limit, DEFAULT_MAX_UNSIGNED_CHAIN_BYTES,
    };
    use crate::control::Role;
    use crate::error::CheckError;

    #[test]
    fn configuration_can_lower_but_not_raise_the_default() {
        assert_eq!(
            effective_unsigned_limit(None),
            DEFAULT_MAX_UNSIGNED_CHAIN_BYTES
        );
        assert_eq!(effective_unsigned_limit(Some(7)), 7);
        assert_eq!(
            effective_unsigned_limit(Some(DEFAULT_MAX_UNSIGNED_CHAIN_BYTES + 1)),
            DEFAULT_MAX_UNSIGNED_CHAIN_BYTES
        );
    }

    #[test]
    fn signed_base_is_excluded_and_proof_plus_claim_share_one_budget() {
        let mut charged = 0;
        charge_unsigned_bytes(&mut charged, Role::Prelude, 0, 900, 10).unwrap();
        assert_eq!(charged, 0);
        charge_unsigned_bytes(&mut charged, Role::Proof, 1, 6, 10).unwrap();
        assert_eq!(charged, 6);
        assert_eq!(
            charge_unsigned_bytes(&mut charged, Role::Claim, 2, 5, 10),
            Err(CheckError::UnsignedChainBytesExceeded {
                index: 2,
                role: "claim",
                attempted: 11,
                limit: 10,
            })
        );
        assert_eq!(charged, 6, "a rejected charge must not change the budget");
    }
}
