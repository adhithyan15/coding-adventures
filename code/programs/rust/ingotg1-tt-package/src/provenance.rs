//! # `PROVENANCE` and `PROVENANCE.sha256`
//!
//! The package is copied into a separate Tiny Tapeout project repository.  Two files say where
//! it came from, so that the copy can be checked there:
//!
//! * `PROVENANCE.sha256`: the SHA-256 of **every other file** of the package, in the format
//!   `sha256sum --check --strict` reads.
//! * `PROVENANCE`: the source repository, commit, branch and generator.  `checks/regen.sh`
//!   fetches that commit and runs `check` against the copied files.
//!
//! A commit cannot name itself, so the package committed in coding-adventures carries the
//! placeholder `OWNER-TODO`.  Whoever syncs the copy stamps it:
//!
//! ```text
//!   cargo run -- gen --out DIR --source-commit <40 hex> --source-ref main
//! ```
//!
//! `check` accepts a `PROVENANCE` whose two stamped values are well formed, and still compares
//! the whole file byte for byte with what those values render to.

/// The stamp of the committed, not yet synced, package.
pub const UNSTAMPED: &str = "OWNER-TODO";

/// The two values a sync fills in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// A full commit id, or [`UNSTAMPED`].
    pub commit: String,
    /// `main` or a `claude/...` branch, or [`UNSTAMPED`].
    pub reference: String,
}

impl Default for Stamp {
    fn default() -> Self {
        Stamp {
            commit: UNSTAMPED.to_string(),
            reference: UNSTAMPED.to_string(),
        }
    }
}

fn is_commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_ref(s: &str) -> bool {
    s == "main"
        || s.strip_prefix("claude/").is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
}

impl Stamp {
    /// A stamp for a sync.  Refuses anything but a full lower-case commit id and `main` or a
    /// `claude/` branch (the same forms `checks/regen.sh` accepts).
    pub fn new(commit: &str, reference: &str) -> Result<Stamp, String> {
        if !is_commit(commit) {
            return Err("--source-commit must be 40 lower-case hex digits".to_string());
        }
        if !is_ref(reference) {
            return Err("--source-ref must be main or a claude/ branch".to_string());
        }
        Ok(Stamp {
            commit: commit.to_string(),
            reference: reference.to_string(),
        })
    }

    /// The stamp an existing `PROVENANCE` carries; anything malformed counts as unstamped (and
    /// the byte comparison then fails).
    pub fn read(text: &str) -> Stamp {
        let value = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
        };
        match (value("source_commit"), value("source_ref")) {
            (Some(c), Some(r)) => Stamp::new(c, r).unwrap_or_default(),
            _ => Stamp::default(),
        }
    }

    /// The text of `PROVENANCE`.
    pub fn render(&self) -> String {
        format!(
            "# Where the generated files of this repository come from.
#
# Every file listed in PROVENANCE.sha256 is written by the ingotg1-tt-package
# generator in the coding-adventures repository, which is the source of truth.
# Do not edit those files here: change the generator there and sync again.
# The checks workflow (.github/workflows/checks.yaml) verifies the hashes and
# regenerates the files from the commit below to confirm they match.
# source_commit and source_ref read OWNER-TODO until the first sync stamps them.
source_repository=https://github.com/adhithyan15/coding-adventures
source_commit={}
source_ref={}
generator=code/programs/rust/ingotg1-tt-package
",
            self.commit, self.reference
        )
    }
}

/// Lower-case hex SHA-256 of `bytes` (the digest the HNLF identity uses).
pub fn sha256_hex(bytes: &[u8]) -> String {
    hnl_flat::identity(bytes)
        .trim_start_matches("hnlf-sha256:")
        .to_string()
}

/// `PROVENANCE.sha256` for these files, sorted by name.
pub fn hashes(files: &[(String, Vec<u8>)]) -> String {
    let mut lines: Vec<(&str, String)> = files
        .iter()
        .map(|(n, b)| (n.as_str(), sha256_hex(b)))
        .collect();
    lines.sort();
    lines.iter().map(|(n, h)| format!("{h}  {n}\n")).collect()
}
