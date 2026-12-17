//! # The registration: what a brick *is declared to be* (ING05 sections 2.2 and 2.3)
//!
//! A receipt can only say what its own rows say. If a generator quietly dropped a reset row or
//! an invariant, the claim built from the remaining rows would look complete: a digest of an
//! incomplete list is still a perfectly good digest. The check that catches this needs a
//! second source of truth, written down *before* any proving and by someone other than the
//! generator: the **registration**. It is a brick's declaration of
//!
//! * its `name` and current `version`,
//! * its `kind` (`comb` or `seq`),
//! * the **invariants** it promises to prove (only a `seq` brick has any),
//! * every registered **parameter set**, each with the name of the module the builder emits.
//!
//! ```
//! use brick_kit::{Registration, Registry};
//! use hw_proof::BrickKind;
//!
//! let mut registry = Registry::new();
//! registry
//!     .register(
//!         Registration::new("mod3-counter", 1, BrickKind::Seq)
//!             .invariant("inv") // rows `<P>/inv/base` and `<P>/inv/step`
//!             .param_set("states=3", "mod3_counter_s3"),
//!     )
//!     .unwrap();
//! assert_eq!(registry.get("mod3-counter").unwrap().version, 1);
//! ```
//!
//! ## What registration refuses
//!
//! The registry is built once, at start-up, from the builders' own tables, and **fails closed**:
//! a registration that could make two claims share an id, or two bricks share a netlist, is
//! refused whole and leaves the registry unchanged.
//!
//! | refusal | why |
//! |---|---|
//! | grammar of the name, version, params | the receipt readers would refuse the lines later |
//! | the same name twice | one current version per brick |
//! | a brick with no parameter set | nothing to claim |
//! | the same params twice | one key, one claim |
//! | **equal slugs for different params** | row ids `gate/brick/<name>/<slug>/...` would collide: two claims would write the same row ids |
//! | one module name for two parameter sets, in any brick | a builder would share one netlist between two claims (section 2.3) |
//! | invariants on a `comb` brick; a repeated or malformed invariant | the declaration must be one the rows can satisfy |
//!
//! ## What registration is compared with
//!
//! [`Registry::compare_claim`] holds a verified `brick-claim` against its registration: same
//! version, same `kind`, and exactly the declared invariants (no fewer, no more).
//! (and that every row of the claim is about the registered module of that parameter set).
//! [`Registry::compare_receipt`] does the same for a whole brick receipt and also demands a
//! claim for every registered parameter set of the bricks it covers.

use crate::key::BrickKey;
use crate::names::module_name_grammar;
use crate::versions::VersionRow;
use hw_proof::brick::{self, BrickError, BrickKind, BrickSpec, BrickTag, VerifiedClaim};
use hw_proof::receipt::RowKind;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The most parameter sets one brick may register.
pub const MAX_PARAM_SETS: usize = 256;

/// The most invariants one brick may declare. A claim lists at most 64 ids, and each invariant
/// is two of them (`base`, `step`) beside the other rows.
pub const MAX_INVARIANTS: usize = 16;

/// One registered parameter set: canonical params and the module the builder emits for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamSet {
    /// Canonical params ([`hw_proof::brick::params_grammar`]).
    pub params: String,
    /// The module name the builder gives this parameter set.
    pub module: String,
}

/// What a brick declares about itself. Build with [`Registration::new`] and the chained
/// setters; nothing is checked until [`Registry::register`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    /// Kebab-case name.
    pub name: String,
    /// The current version, at least 1.
    pub version: u32,
    /// Combinational or sequential.
    pub kind: BrickKind,
    /// Declared invariants, each the part of a row id between the claim prefix and
    /// `/base` or `/step` (`inv` for `<P>/inv/base` and `<P>/inv/step`). Empty for `comb`.
    pub invariants: Vec<String>,
    /// Every registered parameter set.
    pub sets: Vec<ParamSet>,
}

impl Registration {
    /// A registration with no invariants and no parameter sets yet.
    pub fn new(name: &str, version: u32, kind: BrickKind) -> Registration {
        Registration {
            name: name.to_string(),
            version,
            kind,
            invariants: Vec::new(),
            sets: Vec::new(),
        }
    }

    /// Declare an invariant (see [`Registration::invariants`]).
    pub fn invariant(mut self, invariant: &str) -> Registration {
        self.invariants.push(invariant.to_string());
        self
    }

    /// Register a parameter set and the module the builder emits for it.
    pub fn param_set(mut self, params: &str, module: &str) -> Registration {
        self.sets.push(ParamSet {
            params: params.to_string(),
            module: module.to_string(),
        });
        self
    }
}

/// Why a registration is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    /// A name, version, params string or module name fails its grammar.
    Brick(BrickError),
    /// The brick name is already registered.
    DuplicateBrick(String),
    /// A brick registers no parameter set, or more than [`MAX_PARAM_SETS`].
    ParamSetCount(String),
    /// The same params string is registered twice for one brick (brick, params).
    DuplicateParams(String, String),
    /// Two different params of one brick have the same slug (brick, first, second, slug).
    SlugCollision(String, String, String, String),
    /// One module name serves two parameter sets (the module, the two keys as
    /// `<brick> <params>`).
    DuplicateModule(String, String, String),
    /// A `comb` brick declares invariants.
    InvariantsOnComb(String),
    /// A declared invariant is repeated, malformed, or there are more than
    /// [`MAX_INVARIANTS`] (the reason).
    Invariant(&'static str),
    /// A parameter set has no module digest to put in the versions table (the module).
    NoDigest(String),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::Brick(e) => write!(f, "registration: {e}"),
            RegistryError::DuplicateBrick(n) => write!(f, "registration: {n} is registered twice"),
            RegistryError::ParamSetCount(n) => {
                write!(f, "registration: {n} needs 1 to {MAX_PARAM_SETS} parameter sets")
            }
            RegistryError::DuplicateParams(n, p) => {
                write!(f, "registration: {n} registers the params {p} twice")
            }
            RegistryError::SlugCollision(n, a, b, s) => write!(
                f,
                "registration: {n}: the params {a} and {b} have the same slug {s}, so their row ids would collide"
            ),
            RegistryError::DuplicateModule(m, a, b) => write!(
                f,
                "registration: the module name {m} serves both {a} and {b}"
            ),
            RegistryError::InvariantsOnComb(n) => {
                write!(f, "registration: {n} is combinational and declares invariants")
            }
            RegistryError::Invariant(m) => write!(f, "registration: invariant: {m}"),
            RegistryError::NoDigest(m) => {
                write!(f, "registration: no module digest for module {m}")
            }
        }
    }
}

impl std::error::Error for RegistryError {}

impl From<BrickError> for RegistryError {
    fn from(e: BrickError) -> Self {
        RegistryError::Brick(e)
    }
}

/// Why a claim does not match its registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mismatch {
    /// The brick name is not registered.
    UnknownBrick(String),
    /// The claim is for another version than the registered one (name, registered, claimed).
    Version(String, u32, u32),
    /// The claim's params are not a registered parameter set (key).
    UnknownParams(String),
    /// The claim's kind differs from the registered kind (key, registered, claimed).
    Kind(String, BrickKind, BrickKind),
    /// A declared invariant has no rows in the claim (key, invariant).
    MissingInvariant(String, String),
    /// The claim has invariant rows the registration does not declare (key, invariant).
    UndeclaredInvariant(String, String),
    /// The module differs from the registered one (key, registered, found): in a lock line,
    /// or in a row of a claim.
    Module(String, String, String),
    /// A registered parameter set of a brick the receipt covers has no claim (name, params).
    MissingParamSet(String, String),
    /// A receipt holds no claim.
    Empty,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = |k: &BrickKind| match k {
            BrickKind::Comb => "comb",
            BrickKind::Seq => "seq",
        };
        match self {
            Mismatch::UnknownBrick(n) => write!(f, "{n} is not a registered brick"),
            Mismatch::Version(n, reg, got) => {
                write!(f, "{n} is registered at v{reg}, the claim is v{got}")
            }
            Mismatch::UnknownParams(k) => write!(f, "{k} is not a registered parameter set"),
            Mismatch::Kind(k, reg, got) => write!(
                f,
                "{k} is registered as {} but its claim says {}",
                word(reg),
                word(got)
            ),
            Mismatch::MissingInvariant(k, i) => write!(
                f,
                "{k} declares the invariant {i} but the claim has no rows for it"
            ),
            Mismatch::UndeclaredInvariant(k, i) => write!(
                f,
                "{k}: the claim has invariant rows {i} that the registration does not declare"
            ),
            Mismatch::Module(k, reg, got) => write!(
                f,
                "{k} is registered as module {reg} but the module here is {got}"
            ),
            Mismatch::MissingParamSet(n, p) => {
                write!(
                    f,
                    "{n} registers the params {p} but the receipt has no claim for it"
                )
            }
            Mismatch::Empty => write!(f, "the receipt holds no brick-claim"),
        }
    }
}

impl std::error::Error for Mismatch {}

/// The registered bricks, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    bricks: BTreeMap<String, Registration>,
}

/// One invariant declaration is a `/`-separated path of at most 4 segments of `[a-z][a-z0-9_-]*`.
fn invariant_grammar(inv: &str) -> Result<(), &'static str> {
    let segs: Vec<&str> = inv.split('/').collect();
    let seg_ok = |s: &&str| {
        let b = s.as_bytes();
        !b.is_empty()
            && b[0].is_ascii_lowercase()
            && b.iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
    };
    if segs.len() > 4 || !segs.iter().all(seg_ok) {
        return Err("an invariant is 1 to 4 segments of [a-z][a-z0-9_-]*");
    }
    Ok(())
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Registry {
        Registry::default()
    }

    /// Register one brick, or refuse it and change nothing (see the module docs for the list).
    ///
    /// ```
    /// use brick_kit::{Registration, Registry, RegistryError};
    /// use hw_proof::BrickKind;
    ///
    /// // `ab=1` and `a=b1` are different params with the same slug `ab1`.
    /// let mut registry = Registry::new();
    /// let err = registry
    ///     .register(
    ///         Registration::new("toy", 1, BrickKind::Comb)
    ///             .param_set("ab=1", "toy_x")
    ///             .param_set("a=b1", "toy_y"),
    ///     )
    ///     .unwrap_err();
    /// assert!(matches!(err, RegistryError::SlugCollision(..)));
    /// assert!(registry.get("toy").is_none()); // nothing was kept
    /// ```
    pub fn register(&mut self, reg: Registration) -> Result<(), RegistryError> {
        BrickTag::new(&reg.name, reg.version, "k=1", None)?;
        if self.bricks.contains_key(&reg.name) {
            return Err(RegistryError::DuplicateBrick(reg.name));
        }
        if reg.sets.is_empty() || reg.sets.len() > MAX_PARAM_SETS {
            return Err(RegistryError::ParamSetCount(reg.name));
        }
        // Parameter sets: grammar, uniqueness, slugs.
        let mut slugs: BTreeMap<String, &str> = BTreeMap::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for s in &reg.sets {
            brick::params_grammar(&s.params)?;
            module_name_grammar(&s.module)?;
            if !seen.insert(&s.params) {
                return Err(RegistryError::DuplicateParams(
                    reg.name.clone(),
                    crate::echo(&s.params),
                ));
            }
            let slug = brick::slug(&s.params)?;
            if let Some(first) = slugs.insert(slug.clone(), &s.params) {
                return Err(RegistryError::SlugCollision(
                    reg.name.clone(),
                    crate::echo(first),
                    crate::echo(&s.params),
                    slug,
                ));
            }
        }
        // Module names: unique inside the brick and across the registry.
        let mut modules: BTreeMap<&str, String> = BTreeMap::new();
        for s in &reg.sets {
            let who = format!("{} {}", reg.name, crate::echo(&s.params));
            if let Some(prev) = modules.insert(&s.module, who.clone()) {
                return Err(RegistryError::DuplicateModule(
                    crate::echo(&s.module),
                    prev,
                    who,
                ));
            }
            for other in self.bricks.values() {
                if let Some(o) = other.sets.iter().find(|o| o.module == s.module) {
                    return Err(RegistryError::DuplicateModule(
                        crate::echo(&s.module),
                        format!("{} {}", other.name, crate::echo(&o.params)),
                        who,
                    ));
                }
            }
        }
        // Invariants.
        if reg.kind == BrickKind::Comb && !reg.invariants.is_empty() {
            return Err(RegistryError::InvariantsOnComb(reg.name));
        }
        if reg.invariants.len() > MAX_INVARIANTS {
            return Err(RegistryError::Invariant("at most 16 invariants"));
        }
        let mut inv_seen: BTreeSet<&str> = BTreeSet::new();
        for inv in &reg.invariants {
            invariant_grammar(inv).map_err(RegistryError::Invariant)?;
            if !inv_seen.insert(inv) {
                return Err(RegistryError::Invariant("an invariant is declared twice"));
            }
            // The ids it implies must be ones the receipt readers accept.
            for tail in ["base", "step"] {
                let key = BrickKey::new(
                    &reg.name,
                    reg.version,
                    &reg.sets[0].params,
                    &format!("hnlf-sha256:{}", "0".repeat(64)),
                )?;
                key.row_id(&format!("{inv}/{tail}"))?;
            }
        }
        self.bricks.insert(reg.name.clone(), reg);
        Ok(())
    }

    /// The registration of `name`.
    pub fn get(&self, name: &str) -> Option<&Registration> {
        self.bricks.get(name)
    }

    /// Every registration, in name order.
    pub fn bricks(&self) -> impl Iterator<Item = &Registration> {
        self.bricks.values()
    }

    /// The registration of `name` at exactly `version` with a registered `params`, and that
    /// parameter set.
    pub fn lookup(
        &self,
        name: &str,
        version: u32,
        params: &str,
    ) -> Result<(&Registration, &ParamSet), Mismatch> {
        let key = || crate::echo(&format!("{name} v{version} params {params}"));
        let Some(reg) = self.bricks.get(name) else {
            return Err(Mismatch::UnknownBrick(crate::echo(name)));
        };
        if reg.version != version {
            return Err(Mismatch::Version(crate::echo(name), reg.version, version));
        }
        match reg.sets.iter().find(|s| s.params == params) {
            Some(set) => Ok((reg, set)),
            None => Err(Mismatch::UnknownParams(key())),
        }
    }

    /// The [`BrickSpec`]s `hw_proof::brick::gen_brick` takes (the kind comes from the
    /// registration, never from the rows), one per registered parameter set of `name`.
    pub fn specs(&self, name: &str) -> Vec<BrickSpec> {
        self.bricks.get(name).map_or_else(Vec::new, |r| {
            r.sets
                .iter()
                .map(|s| BrickSpec {
                    name: r.name.clone(),
                    version: r.version,
                    params: s.params.clone(),
                    kind: r.kind,
                })
                .collect()
        })
    }

    /// Hold one verified claim against its registration: the same version and a registered
    /// parameter set, the same kind, and **exactly the declared invariants**.
    ///
    /// The invariants a claim has are read from its *rows* (`invariant-base` and
    /// `invariant-step`), `<P>/<S>/base` and `<P>/<S>/step`, where `P` is the claim prefix; the
    /// claim line lists every such row (K1b's `required_ids`), so a row the generator dropped
    /// is neither a row nor listed, and shows here as [`Mismatch::MissingInvariant`].
    pub fn compare_claim(&self, claim: &VerifiedClaim) -> Result<(), Mismatch> {
        let line = &claim.line;
        let (reg, set) = self.lookup(&line.name, line.version, &line.params)?;
        let key = crate::echo(&line.key());
        // Every row of the claim is about the module the builder emits for this parameter set.
        if let Some(r) = claim.rows.iter().find(|r| r.module != set.module) {
            return Err(Mismatch::Module(
                key,
                crate::echo(&set.module),
                crate::echo(&r.module),
            ));
        }
        if reg.kind != line.kind {
            return Err(Mismatch::Kind(key, reg.kind, line.kind));
        }
        let prefix = format!("{}/", BrickKey::of_claim(line).claim_prefix());
        let mut bases: BTreeSet<String> = BTreeSet::new();
        let mut steps: BTreeSet<String> = BTreeSet::new();
        for r in &claim.rows {
            let (set, tail) = match r.kind {
                Some(RowKind::InvariantBase) => (&mut bases, "/base"),
                Some(RowKind::InvariantStep) => (&mut steps, "/step"),
                _ => continue,
            };
            let rest = r.id.strip_prefix(&prefix).unwrap_or(&r.id);
            set.insert(rest.strip_suffix(tail).unwrap_or(rest).to_string());
        }
        let declared: BTreeSet<&str> = reg.invariants.iter().map(String::as_str).collect();
        for d in &declared {
            if !bases.contains(*d) || !steps.contains(*d) {
                return Err(Mismatch::MissingInvariant(key, crate::echo(d)));
            }
        }
        for found in bases.iter().chain(steps.iter()) {
            if !declared.contains(found.as_str()) {
                return Err(Mismatch::UndeclaredInvariant(key, crate::echo(found)));
            }
        }
        Ok(())
    }

    /// Hold every claim of one brick receipt against the registration
    /// ([`Registry::compare_claim`]), and require a claim for **every registered parameter set**
    /// of each brick the receipt covers (a receipt that silently lost a parameter set is stale).
    pub fn compare_receipt(&self, claims: &[VerifiedClaim]) -> Result<(), Mismatch> {
        if claims.is_empty() {
            return Err(Mismatch::Empty);
        }
        let mut covered: BTreeSet<(&str, &str)> = BTreeSet::new();
        for c in claims {
            self.compare_claim(c)?;
            covered.insert((c.line.name.as_str(), c.line.params.as_str()));
        }
        let names: BTreeSet<&str> = claims.iter().map(|c| c.line.name.as_str()).collect();
        for n in names {
            if let Some(reg) = self.bricks.get(n) {
                if let Some(s) = reg.sets.iter().find(|s| !covered.contains(&(n, &s.params))) {
                    return Err(Mismatch::MissingParamSet(
                        crate::echo(n),
                        crate::echo(&s.params),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The rows the `brick-versions.lock` test compares: one per registered parameter set,
    /// each with the digest `digest_of(module)` returns for the module the builder emitted,
    /// sorted by `(name, version, params)`.
    ///
    /// The digest is the caller's (the proofs program builds each module as a top and hashes
    /// it); this crate does not build netlists.
    pub fn version_rows(
        &self,
        digest_of: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Vec<VersionRow>, RegistryError> {
        let mut rows = Vec::new();
        for reg in self.bricks.values() {
            for s in &reg.sets {
                let Some(sha) = digest_of(&s.module) else {
                    return Err(RegistryError::NoDigest(crate::echo(&s.module)));
                };
                rows.push(VersionRow::new(&reg.name, reg.version, &s.params, &sha)?);
            }
        }
        rows.sort();
        Ok(rows)
    }
}
