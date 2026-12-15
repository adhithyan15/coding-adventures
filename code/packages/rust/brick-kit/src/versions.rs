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
        }
    }
}

impl std::error::Error for VersionsError {}

/// Write the table: the header, then each row in ascending `(name, version, params)` order.
/// Rows are validated and a key twice is refused.
pub fn render_versions(rows: &[VersionRow]) -> Result<String, VersionsError> {
    let mut sorted = rows.to_vec();
    sorted.sort();
    if sorted.len() > MAX_VERSION_ROWS {
        return Err(VersionsError::File("too many rows"));
    }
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
        let Some(version) = w[2].strip_prefix('v').and_then(plain_version) else {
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

/// `N` of `vN`: plain decimal digits, no leading zero, from 1, fits `u32`.
fn plain_version(n: &str) -> Option<u32> {
    let b = n.as_bytes();
    let plain = !b.is_empty() && b.iter().all(u8::is_ascii_digit) && (b[0] != b'0');
    if plain {
        n.parse::<u32>().ok()
    } else {
        None
    }
}

/// Compare the committed table with the current rows (see the module docs for the table of
/// refusals). Both are validated; `current` need not be sorted.
pub fn check_versions(
    committed: &[VersionRow],
    current: &[VersionRow],
) -> Result<(), VersionsError> {
    let mut now = current.to_vec();
    now.sort();
    for pair in now.windows(2) {
        if same_key(&pair[0], &pair[1]) {
            return Err(VersionsError::DuplicateCurrent(pair[1].key()));
        }
    }
    for c in &now {
        let exact = committed.iter().find(|t| same_key(t, c));
        match exact {
            Some(t) if t.module_sha != c.module_sha => {
                return Err(VersionsError::ShaChangedWithoutBump(c.key()))
            }
            Some(_) => {}
            None => {
                if committed
                    .iter()
                    .any(|t| t.name == c.name && t.version > c.version)
                {
                    return Err(VersionsError::VersionRegressed(c.key()));
                }
                return Err(VersionsError::Unrecorded(c.key()));
            }
        }
    }
    if let Some(t) = committed
        .iter()
        .find(|t| !now.iter().any(|c| same_key(t, c)))
    {
        return Err(VersionsError::Stale(t.key()));
    }
    Ok(())
}
