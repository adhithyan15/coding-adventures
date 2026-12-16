//! # The brick key and its canonical parameters (ING05 sections 2.2 and 2.3)
//!
//! A brick claim is named by a four-part key:
//!
//! ```text
//!   BrickKey = ( name, version, params, module-sha )
//! ```
//!
//! Think of a gauge block in a machine shop. The `name` says what kind of block it is, the
//! `version` is the revision of the drawing, `params` are its dimensions, and `module-sha` is
//! its serial number: the digest of the exact netlist that was calibrated. Change any of the
//! four and you are holding a different block.
//!
//! The grammars (what a name, a version, a `params` string and a digest may look like) are
//! owned by [`hw_proof::brick`], the reader K1b wrote, and **this module calls them rather than
//! writing them again**: a lock line the kit accepts is then a line the receipt readers accept.
//!
//! ## Canonical parameters
//!
//! `params` is a string of `key=value` pairs, keys sorted, joined by `;`. [`Params`] builds it
//! so a caller cannot get the order wrong:
//!
//! ```
//! use brick_kit::Params;
//!
//! let p = Params::new()
//!     .int("width", 4)
//!     .int("regs", 16)
//!     .int("write_ports", 2)
//!     .int("read_ports", 1);
//! // Keys are sorted, whatever order they were added in.
//! assert_eq!(
//!     p.canonical().unwrap(),
//!     "read_ports=1;regs=16;width=4;write_ports=2"
//! );
//! ```
//!
//! **Every builder parameter appears, including the ones at their default.** Were a defaulted
//! parameter left out, adding it later (at its old default) would leave the string unchanged
//! while the builder's interface changed under it. With the parameter always present, adding
//! one *changes* the string, so the key changes, and that is a `version` bump rather than a
//! silent edit.
//!
//! ## The slug
//!
//! Row ids carry a short id-safe form of the params, the *slug*
//! (`read_ports=1;regs=16;width=4;write_ports=2` becomes
//! `readports1regs16width4writeports2`). Dropping punctuation can make two different strings
//! collide (`ab=1` and `a=b1` are both `ab1`), which is why [`crate::Registry`] checks every
//! registered parameter set of a brick for equal slugs and refuses the registration.

use hw_proof::brick::{self, BrickError, BrickTag, CiteLine, ClaimLine};
use std::fmt;

/// Whether `s` is `hnlf-sha256:` and 64 lower-case hex digits: an HNLF identity, the form a
/// `module-sha` takes in every receipt line.
///
/// ```
/// let ok = format!("hnlf-sha256:{}", "ab".repeat(32));
/// assert!(brick_kit::module_sha_grammar(&ok).is_ok());
/// assert!(brick_kit::module_sha_grammar("hnlf-sha256:abc").is_err());
/// assert!(brick_kit::module_sha_grammar(&ok.to_uppercase()).is_err());
/// ```
pub fn module_sha_grammar(s: &str) -> Result<(), BrickError> {
    probe("v1", s).map(|_| ())
}

/// `N` of a `v<N>` word, by the receipt readers' own rule (a plain number from 1 that fits
/// `u32`).
///
/// ```
/// assert_eq!(brick_kit::key::version_word("v12").unwrap(), 12);
/// assert!(brick_kit::key::version_word("v012").is_err());
/// assert!(brick_kit::key::version_word("v0").is_err());
/// ```
pub fn version_word(w: &str) -> Result<u32, BrickError> {
    let sha = format!("hnlf-sha256:{}", "0".repeat(64));
    probe(w, &sha)
}

/// Read a throwaway citation line with `version` and `module_sha` words in place, so the
/// grammar applied is exactly `hw_proof::brick`'s and cannot drift from it. A word with a
/// space or a non-printable byte could change the *shape* of the line, so it is refused first.
fn probe(version: &str, module_sha: &str) -> Result<u32, BrickError> {
    if version
        .bytes()
        .chain(module_sha.bytes())
        .any(|b| !b.is_ascii_graphic())
    {
        return Err(BrickError::Version("an empty or unprintable word"));
    }
    let line = format!(
        "probe probe {version} params k=1 module m module-sha {module_sha} claim-sha sha256:{} relies gate/brick/probe/k1/miter",
        "0".repeat(64)
    );
    CiteLine::parse_with_verb(&line, "probe").map(|c| c.version)
}

/// The key of one brick claim: `(name, version, params, module-sha)`.
///
/// Ordering is the field order, which is how receipts order their `brick-claim` lines (by
/// name, then version, then params).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BrickKey {
    /// Kebab-case brick name.
    pub name: String,
    /// The `N` of `vN`, at least 1.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// `hnlf-sha256:<hex>` of the module as top.
    pub module_sha: String,
}

impl BrickKey {
    /// A validated key: the name, version and params pass the grammars of
    /// [`hw_proof::brick`], and the digest has the shape of an HNLF identity.
    ///
    /// ```
    /// use brick_kit::BrickKey;
    /// let sha = format!("hnlf-sha256:{}", "0".repeat(64));
    /// let key = BrickKey::new("ripple-adder", 1, "width=4", &sha).unwrap();
    /// assert_eq!(key.slug(), "width4");
    /// assert_eq!(key.claim_prefix(), "gate/brick/ripple-adder/width4");
    /// assert_eq!(
    ///     key.row_id("miter").unwrap(),
    ///     "gate/brick/ripple-adder/width4/miter"
    /// );
    /// // A version of 0, a loose name or an unsorted params string is refused.
    /// assert!(BrickKey::new("ripple-adder", 0, "width=4", &sha).is_err());
    /// assert!(BrickKey::new("Ripple", 1, "width=4", &sha).is_err());
    /// assert!(BrickKey::new("ripple-adder", 1, "b=1;a=2", &sha).is_err());
    /// ```
    pub fn new(
        name: &str,
        version: u32,
        params: &str,
        module_sha: &str,
    ) -> Result<BrickKey, BrickError> {
        BrickTag::new(name, version, params, None)?;
        module_sha_grammar(module_sha)?;
        Ok(BrickKey {
            name: name.to_string(),
            version,
            params: params.to_string(),
            module_sha: module_sha.to_string(),
        })
    }

    /// The key a `brick-claim` line states (already validated by its reader).
    pub fn of_claim(c: &ClaimLine) -> BrickKey {
        BrickKey {
            name: c.name.clone(),
            version: c.version,
            params: c.params.clone(),
            module_sha: c.module_sha.clone(),
        }
    }

    /// The key a citation or lock line states (already validated by its reader).
    pub fn of_cite(c: &CiteLine) -> BrickKey {
        BrickKey {
            name: c.name.clone(),
            version: c.version,
            params: c.params.clone(),
            module_sha: c.module_sha.clone(),
        }
    }

    /// The id component of the params ([`hw_proof::brick::slug`]).
    pub fn slug(&self) -> String {
        // The params were validated at construction, so the slug exists.
        brick::slug(&self.params).unwrap_or_default()
    }

    /// `gate/brick/<name>/<slug>`: the prefix of every row id of this claim.
    pub fn claim_prefix(&self) -> String {
        format!("{}{}/{}", brick::ID_FAMILY, self.name, self.slug())
    }

    /// The id of one obligation row: `<claim_prefix>/<obligation>`, checked against the id
    /// grammar of the brick family (no empty, `.` or `..` segment, at most 16 segments) and
    /// the words a receipt never contains.
    pub fn row_id(&self, obligation: &str) -> Result<String, BrickError> {
        let id = format!("{}/{obligation}", self.claim_prefix());
        brick::brick_id_grammar(&id)?;
        let chars_ok = !obligation.is_empty()
            && obligation
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'-'));
        if !chars_ok || hw_proof::labels::forbidden_word_in_id(&id).is_some() {
            return Err(BrickError::IdFamily(crate::echo(&id)));
        }
        Ok(id)
    }
}

impl fmt::Display for BrickKey {
    /// `<name> v<N> params <p> module-sha <h>`, the words of a lock line's key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} v{} params {} module-sha {}",
            self.name, self.version, self.params, self.module_sha
        )
    }
}

/// A builder's parameters, collected in any order and rendered canonically.
///
/// Values are one of the three kinds the grammar allows: a decimal integer ([`Params::int`]),
/// a boolean as `0` or `1` ([`Params::flag`]), a lowercase enum token ([`Params::token`]), or a
/// blob digest ([`Params::blob`]). Nothing is checked until [`Params::canonical`], which
/// refuses a repeated key, a bad key and a bad value.
#[derive(Clone, Debug, Default)]
pub struct Params {
    pairs: Vec<(String, String)>,
}

impl Params {
    /// No parameters yet.
    pub fn new() -> Params {
        Params::default()
    }

    fn with(mut self, key: &str, value: String) -> Params {
        self.pairs.push((key.to_string(), value));
        self
    }

    /// An integer parameter, printed in decimal with no leading zeros.
    pub fn int(self, key: &str, value: u64) -> Params {
        self.with(key, value.to_string())
    }

    /// A boolean parameter, printed `0` or `1`.
    ///
    /// ```
    /// let p = brick_kit::Params::new().flag("signed", true).flag("sat", false);
    /// assert_eq!(p.canonical().unwrap(), "sat=0;signed=1");
    /// ```
    pub fn flag(self, key: &str, value: bool) -> Params {
        self.with(key, u8::from(value).to_string())
    }

    /// An enum parameter: a lowercase token `[a-z][a-z0-9_]*`.
    pub fn token(self, key: &str, value: &str) -> Params {
        self.with(key, value.to_string())
    }

    /// A blob parameter: the digest of a canonical encoding (see [`crate::blob`]).
    pub fn blob(self, key: &str, blob: &crate::Blob) -> Params {
        self.with(key, blob.param_value())
    }

    /// The canonical string, or the refusal of [`hw_proof::brick::canonical_params`].
    ///
    /// ```
    /// use brick_kit::Params;
    /// // A repeated key is refused rather than silently keeping one of the two values.
    /// assert!(Params::new().int("w", 1).int("w", 2).canonical().is_err());
    /// // So is a value outside the grammar.
    /// assert!(Params::new().token("mode", "Fast").canonical().is_err());
    /// ```
    pub fn canonical(&self) -> Result<String, BrickError> {
        // Each key and value is checked **on its own** before the pairs are joined: `;` and `=`
        // are the joiners, so a key `a=1;b` or a value `a;z=c` would otherwise print as two
        // pairs and two different parameter sets would share one string.
        for (k, v) in &self.pairs {
            if k.contains([';', '=']) || v.contains([';', '=']) {
                return Err(BrickError::Params("a key or value holds `;` or `=`"));
            }
            brick::params_grammar(&format!("{k}={v}"))?;
        }
        let pairs: Vec<(&str, &str)> = self
            .pairs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        brick::canonical_params(&pairs)
    }
}
