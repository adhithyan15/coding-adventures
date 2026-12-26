//! Mismatches that are already being fixed (IC19 section 7, "must only shrink").
//!
//! ```text
//! case-id <TAB> check <TAB> verdict <TAB> https://... (the fixing pull request or issue)
//! ```
//!
//! A row does not skip anything: the case still runs. It only says which
//! failure is expected. A row that no longer happens is **stale** and fails the
//! run, so fixing a decoder forces the rows out.

use std::collections::BTreeMap;

use gallery_corpus::manifest::valid_id;

use crate::run::CheckKind;
use crate::verdict::Verdict;

/// Most bytes of a known list.
pub const MAX_KNOWN_BYTES: usize = 1 << 18;
/// Most rows.
pub const MAX_KNOWN_ROWS: usize = 4096;

/// Why a list was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownError {
    /// Over [`MAX_KNOWN_BYTES`] or [`MAX_KNOWN_ROWS`].
    TooLarge,
    /// Not UTF-8.
    NotUtf8,
    /// A row is malformed, names a passing verdict, or has no link.
    Row { line: usize },
    /// Two rows for one case and check.
    Duplicate { line: usize },
}

impl std::fmt::Display for KnownError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => f.write_str("known list too large"),
            Self::NotUtf8 => f.write_str("known list is not UTF-8"),
            Self::Row { line } => write!(f, "known list line {line}: bad row"),
            Self::Duplicate { line } => write!(f, "known list line {line}: duplicate"),
        }
    }
}

impl std::error::Error for KnownError {}

/// Expected failures, keyed by case and check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownList {
    rows: BTreeMap<(String, CheckKind), (Verdict, String)>,
}

impl KnownList {
    /// Parses a list. Empty lines and `#` comments are ignored.
    pub fn parse(bytes: &[u8]) -> Result<Self, KnownError> {
        if bytes.len() > MAX_KNOWN_BYTES {
            return Err(KnownError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| KnownError::NotUtf8)?;
        let mut rows = BTreeMap::new();
        for (line, content) in (1..).zip(text.lines()) {
            if content.is_empty() || content.starts_with('#') {
                continue;
            }
            let columns: Vec<&str> = content.split('\t').collect();
            let &[case, check, verdict, link] = columns.as_slice() else {
                return Err(KnownError::Row { line });
            };
            let parsed = CheckKind::parse(check).zip(Verdict::parse(verdict));
            let Some((check, verdict)) = parsed.filter(|(_, v)| v.is_failure()) else {
                return Err(KnownError::Row { line });
            };
            // Inconclusive is a broken run, not a decoder bug: never expected.
            if verdict == Verdict::Inconclusive || !valid_id(case) || !link.starts_with("https://")
            {
                return Err(KnownError::Row { line });
            }
            if rows.len() >= MAX_KNOWN_ROWS {
                return Err(KnownError::TooLarge);
            }
            let key = (case.to_string(), check);
            if rows.insert(key, (verdict, link.to_string())).is_some() {
                return Err(KnownError::Duplicate { line });
            }
        }
        Ok(Self { rows })
    }

    /// The expected verdict and link for this case and check.
    pub fn expected(&self, case: &str, check: CheckKind) -> Option<(Verdict, &str)> {
        self.rows
            .get(&(case.to_string(), check))
            .map(|(verdict, link)| (*verdict, link.as_str()))
    }

    /// Every row's key.
    pub fn keys(&self) -> impl Iterator<Item = (&str, CheckKind)> {
        self.rows
            .keys()
            .map(|(case, check)| (case.as_str(), *check))
    }

    /// Number of rows.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}
