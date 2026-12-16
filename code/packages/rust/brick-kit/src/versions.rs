//! # `brick-versions.lock`: a netlist change must bump the version (ING05 sections 2.2 and 2.6)
//!
//! A brick's `version` is a promise: *same version, same behaviour*. The promise is only as
//! good as its enforcement, and the cheapest enforcement is a committed table of what each
//! version was the last time anyone looked:
//!
//! ```text
//! brick-versions 1
//! brick-version regfile v1 params read_ports=1;regs=16;width=4;write_ports=2 module-sha hnlf-sha256:2048...
//! brick-version ripple-adder v1 params width=4 module-sha hnlf-sha256:b447...
//! ```
//!
//! [`check_versions`] compares the committed table with the **current** table (the registry's
//! parameter sets, each built and digested) and fails when:
//!
//! | situation | refusal |
//! |---|---|
//! | same `(name, vN, params)`, different `module-sha` | [`VersionsError::ShaChangedWithoutBump`]: the netlist changed and the version did not |
//! | the table's version of a brick is *higher* than the registered one | [`VersionsError::VersionRegressed`] |
//! | a current row the table lacks (a new parameter set, or a bumped version) | [`VersionsError::Unrecorded`]: rewrite the table |
//! | a table row no current row matches (a retired parameter set or version) | [`VersionsError::Stale`]: rewrite the table |
//!
//! [`check_transition`] compares the table at the merge base with the head, which is what
//! makes the rule bite when a change edits a builder *and* regenerates the table.
//!
//! "Rewrite the table" is deliberate friction: a bump is a decision, and the diff of this file
//! in the pull request is where a reviewer sees that a brick's netlist changed and that the
//! version moved with it. [`render_versions`] writes the table.
//!
//! A pure refactor that leaves the netlist byte-identical changes no digest and so nothing
//! here. A comment edit in the *builder* is likewise invisible: only the netlist is hashed.
//! (A comment edit in a file a proof receipt hashes with `include_str!` is a different matter,
//! and changes that receipt.)
//!
//! ```
//! use brick_kit::versions::{check_versions, VersionRow, VersionsError};
//!
//! let sha = |c: char| format!("hnlf-sha256:{}", c.to_string().repeat(64));
//! let committed = [VersionRow::new("ripple-adder", 1, "width=4", &sha('a')).unwrap()];
//!
//! // Same version, same netlist: fine.
//! assert!(check_versions(&committed, &committed).is_ok());
//!
//! // Same version, DIFFERENT netlist: the check that this module exists for.
//! let edited = [VersionRow::new("ripple-adder", 1, "width=4", &sha('b')).unwrap()];
//! assert!(matches!(
//!     check_versions(&committed, &edited),
//!     Err(VersionsError::ShaChangedWithoutBump(_))
//! ));
//!
//! // Bump the version and the table must be rewritten before the check is green.
//! let bumped = [VersionRow::new("ripple-adder", 2, "width=4", &sha('b')).unwrap()];
//! assert!(matches!(
//!     check_versions(&committed, &bumped),
//!     Err(VersionsError::Unrecorded(_))
//! ));
//! assert!(check_versions(&bumped, &bumped).is_ok());
//! ```

use crate::key::module_sha_grammar;
use hw_proof::brick::{self, BrickError, BrickTag};
use std::fmt;

/// The header line of the table.
pub const HEADER: &str = "brick-versions 1";

/// The most bytes a table may hold.
pub const MAX_VERSIONS_BYTES: usize = 4 << 20;

/// The most rows a table may hold.
pub const MAX_VERSION_ROWS: usize = 16384;

/// One row of the table: what version `N` of `name` at `params` hashed to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersionRow {
    /// Kebab-case brick name.
    pub name: String,
    /// The version.
    pub version: u32,
    /// Canonical params.
    pub params: String,
    /// `hnlf-sha256:<hex>` of the module as top.
    pub module_sha: String,
}

impl VersionRow {
    /// A validated row.
    pub fn new(
        name: &str,
        version: u32,
        params: &str,
        module_sha: &str,
    ) -> Result<VersionRow, BrickError> {
        BrickTag::new(name, version, params, None)?;
        module_sha_grammar(module_sha)?;
        Ok(VersionRow {
            name: name.to_string(),
            version,
            params: params.to_string(),
            module_sha: module_sha.to_string(),
        })
    }

    fn key(&self) -> String {
        crate::echo(&format!(
            "{} v{} params {}",
            self.name, self.version, self.params
        ))
    }

    fn render(&self) -> String {
        format!(
            "brick-version {} v{} params {} module-sha {}",
            self.name, self.version, self.params, self.module_sha
        )
    }
}

/// Why a table is refused, or why it no longer describes the bricks. A line number is 1-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionsError {
    /// The file as a whole: not UTF-8, empty, too large, no header, no final newline.
    File(&'static str),
    /// A line is malformed (the line number, the reason).
    Line(usize, &'static str),
    /// A line fails a grammar of `hw_proof::brick` (the line number, the refusal).
    Brick(usize, BrickError),
    /// A line is not strictly after the one before it by `(name, version, params)`.
    Order(usize),
    /// The netlist of a version changed and the version did not (the key).
    ShaChangedWithoutBump(String),
    /// The table records a higher version of the brick than the registration (the key).
    VersionRegressed(String),
    /// The current table has a row the committed table lacks (the key).
    Unrecorded(String),
    /// The committed table has a row the current table lacks (the key).
    Stale(String),
    /// The current rows hold a key twice (the key).
    DuplicateCurrent(String),
    /// The committed table holds a key twice (the key).
    DuplicateCommitted(String),
    /// There are no current rows: an empty build cannot vouch for anything.
    EmptyCurrent,
    /// The highest version of a brick went down between the base and the head (the key of the
    /// head row, or the brick).
    MaxVersionDecreased(String),
    /// A `(name, version)` that was retired before the base comes back in the head (the key).
    RetiredVersionReturned(String),
}

impl fmt::Display for VersionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VersionsError::File(m) => write!(f, "brick-versions.lock: {m}"),
            VersionsError::Line(n, m) => write!(f, "brick-versions.lock line {n}: {m}"),
            VersionsError::Brick(n, e) => write!(f, "brick-versions.lock line {n}: {e}"),
            VersionsError::Order(n) => write!(
                f,
                "brick-versions.lock line {n}: rows are strictly ascending by (name, version, params)"
            ),
            VersionsError::ShaChangedWithoutBump(k) => write!(
                f,
                "{k}: the module-sha changed but the version did not; bump the version and rewrite brick-versions.lock"
            ),
            VersionsError::VersionRegressed(k) => write!(
                f,
                "{k}: brick-versions.lock records a higher version of this brick"
            ),
            VersionsError::Unrecorded(k) => write!(
                f,
                "{k}: not in brick-versions.lock; rewrite the table"
            ),
            VersionsError::Stale(k) => write!(
                f,
                "{k}: in brick-versions.lock but no longer registered; rewrite the table"
            ),
            VersionsError::DuplicateCurrent(k) => {
                write!(f, "{k}: the current rows hold this key twice")
            }
            VersionsError::DuplicateCommitted(k) => {
                write!(f, "{k}: brick-versions.lock holds this key twice")
            }
            VersionsError::EmptyCurrent => {
                write!(f, "there are no current rows to compare with brick-versions.lock")
            }
            VersionsError::MaxVersionDecreased(k) => write!(
                f,
                "{k}: the highest version of this brick went down since the base"
            ),
            VersionsError::RetiredVersionReturned(k) => write!(
                f,
                "{k}: a version retired before the base is back; versions only go up"
            ),
        }
    }
}

impl std::error::Error for VersionsError {}

/// Write the table: the header, then each row in ascending `(name, version, params)` order.
/// Rows are validated and a key twice is refused.
pub fn render_versions(rows: &[VersionRow]) -> Result<String, VersionsError> {
    if rows.len() > MAX_VERSION_ROWS {
        return Err(VersionsError::File("too many rows"));
    }
    let mut sorted = rows.to_vec();
    sorted.sort();
    let mut out = format!("{HEADER}\n");
    for (i, r) in sorted.iter().enumerate() {
        VersionRow::new(&r.name, r.version, &r.params, &r.module_sha)
            .map_err(|e| VersionsError::Brick(i + 2, e))?;
        if i > 0 && same_key(&sorted[i - 1], r) {
            return Err(VersionsError::DuplicateCurrent(r.key()));
        }
        out.push_str(&r.render());
        out.push('\n');
    }
    Ok(out)
}

fn same_key(a: &VersionRow, b: &VersionRow) -> bool {
    (&a.name, a.version, &a.params) == (&b.name, b.version, &b.params)
}

/// Read a `brick-versions.lock`: the header, then one `brick-version <name> v<N> params <p>
/// module-sha <h>` line per row, strictly ascending, each ending in `\n`. Untrusted text,
/// refused with a verdict and never a panic.
pub fn parse_versions(bytes: &[u8]) -> Result<Vec<VersionRow>, VersionsError> {
    if bytes.is_empty() || bytes.len() > MAX_VERSIONS_BYTES {
        return Err(VersionsError::File(
            "the file is empty or larger than 4 MiB",
        ));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(VersionsError::File("the file is not UTF-8"));
    };
    let Some(body) = text.strip_suffix('\n') else {
        return Err(VersionsError::File("the file ends with a newline"));
    };
    let mut lines = body.split('\n');
    if lines.next() != Some(HEADER) {
        return Err(VersionsError::File("the first line is `brick-versions 1`"));
    }
    if body.bytes().filter(|&b| b == b'\n').count() > MAX_VERSION_ROWS {
        return Err(VersionsError::File("too many rows"));
    }
    let mut rows: Vec<VersionRow> = Vec::new();
    for (i, raw) in lines.enumerate() {
        let n = i + 2;
        let w: Vec<&str> = raw.split(' ').collect();
        if raw.len() > brick::MAX_LINE
            || w.iter()
                .any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_graphic()))
        {
            return Err(VersionsError::Line(n, "an empty or unprintable word"));
        }
        if w.len() != 7 || w[0] != "brick-version" || w[3] != "params" || w[5] != "module-sha" {
            return Err(VersionsError::Line(
                n,
                "brick-version <name> v<N> params <p> module-sha <h>",
            ));
        }
        let Some(version) = crate::key::version_word(w[2]).ok() else {
            return Err(VersionsError::Line(n, "the version is v<N>, N from 1"));
        };
        let row =
            VersionRow::new(w[1], version, w[4], w[6]).map_err(|e| VersionsError::Brick(n, e))?;
        if rows.last().is_some_and(|prev| prev >= &row) {
            return Err(VersionsError::Order(n));
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Compare the committed table with the current rows (see the module docs for the table of
/// refusals). Both slices are checked for length (at most `MAX_VERSION_ROWS`) and for
/// duplicate keys; `current` need not be sorted. The row *contents* are not re-validated
/// here: build rows with [`VersionRow::new`] or [`parse_versions`], which enforce the word
/// grammar and field bounds, before calling this.
pub fn check_versions(
    committed: &[VersionRow],
    current: &[VersionRow],
) -> Result<(), VersionsError> {
    if current.is_empty() {
        return Err(VersionsError::EmptyCurrent);
    }
    let table = Index::of(committed, VersionsError::DuplicateCommitted)?;
    let now = Index::of(current, VersionsError::DuplicateCurrent)?;
    for (k, sha) in &now.rows {
        match table.rows.get(k) {
            Some(t) if t != sha => {
                return Err(VersionsError::ShaChangedWithoutBump(key_text(k)));
            }
            Some(_) => {}
            None => {
                if table.max.get(&k.0).is_some_and(|m| *m > k.1) {
                    return Err(VersionsError::VersionRegressed(key_text(k)));
                }
                return Err(VersionsError::Unrecorded(key_text(k)));
            }
        }
    }
    if let Some(k) = table.rows.keys().find(|k| !now.rows.contains_key(*k)) {
        return Err(VersionsError::Stale(key_text(k)));
    }
    Ok(())
}

type RowKey = (String, u32, String);

fn key_text(k: &RowKey) -> String {
    crate::echo(&format!("{} v{} params {}", k.0, k.1, k.2))
}

/// A table indexed once: `(name, version, params) -> sha` and `name -> highest version`, so a
/// comparison is `O(n log n)` and not a scan per row.
struct Index {
    rows: std::collections::BTreeMap<RowKey, String>,
    max: std::collections::BTreeMap<String, u32>,
}

impl Index {
    /// Index `rows` (at most [`MAX_VERSION_ROWS`]); a key twice is `dup(key)`.
    fn of(rows: &[VersionRow], dup: fn(String) -> VersionsError) -> Result<Index, VersionsError> {
        if rows.len() > MAX_VERSION_ROWS {
            return Err(VersionsError::File("too many rows"));
        }
        let mut idx = Index {
            rows: Default::default(),
            max: Default::default(),
        };
        for r in rows {
            let k = (r.name.clone(), r.version, r.params.clone());
            if idx.rows.insert(k.clone(), r.module_sha.clone()).is_some() {
                return Err(dup(key_text(&k)));
            }
            let m = idx.max.entry(r.name.clone()).or_insert(0);
            *m = (*m).max(r.version);
        }
        Ok(idx)
    }
}

/// Compare the table **at the merge base** with the table **at the head** of a change: the
/// check that makes the bump rule bite.
///
/// [`check_versions`] compares the committed table with the *build*, which catches an edit that
/// forgot to regenerate the table. It cannot catch a change that edits a builder **and**
/// regenerates the table in the same commit, because then the table and the build agree. Only a
/// comparison with the table as it was *before* the change can see that the netlist moved. K3's
/// CI feeds this function the table at the merge base (parsed with [`parse_versions`], as the
/// head's is). Until K3 lands the bump rule is enforced by review of the table's diff.
///
/// Refused:
///
/// * the same `(name, vN, params)` with a different `module-sha` (the netlist changed, the
///   version did not): [`VersionsError::ShaChangedWithoutBump`];
/// * a brick whose **highest** version is lower in the head than in the base (v2 back to v1 with
///   another netlist): [`VersionsError::MaxVersionDecreased`];
/// * a head row of a version **below** the base's highest for that brick, which the base did
///   not have (a retired version returning): [`VersionsError::RetiredVersionReturned`].
///
/// New bricks, new parameter sets at the current version, a bump, and the removal of a brick or
/// of retired rows are all allowed. **Removing a whole brick is allowed, and so is an empty
/// head:** a later change could then bring the brick back at `v1` with another digest, reusing a
/// retired `(name, vN)`. A comparison of two tables cannot see across changes; stopping that
/// needs history or an explicit retirement record, a K3 follow-up that is not handled here.
///
/// ```
/// use brick_kit::versions::{check_transition, VersionRow, VersionsError};
/// let sha = |c: char| format!("hnlf-sha256:{}", c.to_string().repeat(64));
/// let row = |v, c| VersionRow::new("adder", v, "width=4", &sha(c)).unwrap();
/// // The change edits the builder AND regenerates the table: same version, new digest.
/// assert!(matches!(
///     check_transition(&[row(1, 'a')], &[row(1, 'b')]),
///     Err(VersionsError::ShaChangedWithoutBump(_))
/// ));
/// // A bump is fine; going back is not.
/// assert!(check_transition(&[row(1, 'a')], &[row(2, 'b')]).is_ok());
/// assert!(matches!(
///     check_transition(&[row(2, 'b')], &[row(1, 'a')]),
///     Err(VersionsError::MaxVersionDecreased(_))
/// ));
/// ```
pub fn check_transition(base: &[VersionRow], head: &[VersionRow]) -> Result<(), VersionsError> {
    let old = Index::of(base, VersionsError::DuplicateCommitted)?;
    let new = Index::of(head, VersionsError::DuplicateCommitted)?;
    for (k, sha) in &new.rows {
        if old.rows.get(k).is_some_and(|b| b != sha) {
            return Err(VersionsError::ShaChangedWithoutBump(key_text(k)));
        }
    }
    for (name, old_max) in &old.max {
        if new.max.get(name).is_some_and(|m| m < old_max) {
            return Err(VersionsError::MaxVersionDecreased(crate::echo(name)));
        }
    }
    for k in new.rows.keys() {
        let base_max = old.max.get(&k.0).copied().unwrap_or(0);
        if k.1 < base_max && !old.rows.contains_key(k) {
            return Err(VersionsError::RetiredVersionReturned(key_text(k)));
        }
    }
    Ok(())
}
