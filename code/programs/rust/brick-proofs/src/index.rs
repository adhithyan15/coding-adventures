//! # Directory-driven registration: the generated index (ING05 section 3.2, slice K3)
//!
//! **Adding a brick edits no shared file except lines that merge cleanly.**  Each brick is one
//! source file in `brick-proofs/src/bricks/` and one model file in `brick-models/src/models/`.
//! Rust needs a `mod` line per file, so each directory has a small **generated index**
//! (`mod.rs`): one `pub mod <file>;` line per file and, for the bricks, one registry line.
//!
//! ```text
//!   src/bricks/ripple_adder.rs      <- the brick           (a new file: never conflicts)
//!   src/bricks/mod.rs               <- the index           (two sorted lines per brick)
//!
//!   pub mod ripple_adder;                                  line 1: declares the file
//!   ...
//!   Box::new(ripple_adder::Brick),                         line 2: registers the brick
//! ```
//!
//! `brick-proofs index` rewrites both indexes from the directory listing; `index --check` (also
//! run by `conform`) fails when a directory and its index disagree **as sets** (order is not
//! compared, because `.gitattributes` marks the index `merge=union`, which keeps both sides' added
//! lines in whatever order git finds them).  So a merge of two branches that each added a brick
//! needs no hand work, and when it does leave the index unsorted, `index` sorts it again.
//!
//! A file name must be a Rust module name that is also a safe kit name: `[a-z][a-z0-9_]*`, at most
//! 64 bytes.  `mod.rs` is the index; every other entry must be a regular `.rs` file or the
//! listing is refused (a stray file in the directory is a refusal, not silently ignored).

use std::collections::BTreeSet;

/// Which index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `brick-models/src/models/mod.rs`: `pub mod` lines only.
    Models,
    /// `brick-proofs/src/bricks/mod.rs`: `pub mod` lines and the registry.
    Bricks,
}

/// Why an index and its directory disagree, or why a listing is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexError {
    /// A directory entry is not a `[a-z][a-z0-9_]*.rs` file name.
    BadName(String),
    /// A file has no `pub mod` line in the index.
    Unlisted(String),
    /// The index names a file that is not in the directory.
    Dangling(String),
    /// A brick has its `pub mod` line but no registry line, or the other way round.
    HalfListed(String),
    /// The index lists a name twice.
    Twice(String),
    /// The index holds a line the generator would not write.
    Foreign(usize),
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IndexError::BadName(n) => write!(f, "`{n}` is not a [a-z][a-z0-9_]*.rs file name"),
            IndexError::Unlisted(n) => write!(f, "{n}.rs has no line in the index"),
            IndexError::Dangling(n) => write!(f, "the index names {n}, which is not a file"),
            IndexError::HalfListed(n) => {
                write!(f, "{n} has a `pub mod` line or a registry line, not both")
            }
            IndexError::Twice(n) => write!(f, "the index lists {n} twice"),
            IndexError::Foreign(l) => write!(f, "index line {l} is not one the generator writes"),
        }
    }
}

impl std::error::Error for IndexError {}

/// A module name: `[a-z][a-z0-9_]*`, at most 64 bytes.
pub fn module_name_ok(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && n.as_bytes()[0].is_ascii_lowercase()
        && n.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The module names of a directory listing (file names), refusing anything that is not a module
/// file.  `mod.rs` is the index and is skipped.
pub fn modules_of(files: &[String]) -> Result<BTreeSet<String>, IndexError> {
    let mut out = BTreeSet::new();
    for f in files {
        if f == "mod.rs" {
            continue;
        }
        let Some(stem) = f.strip_suffix(".rs").filter(|s| module_name_ok(s)) else {
            return Err(IndexError::BadName(f.clone()));
        };
        out.insert(stem.to_string());
    }
    Ok(out)
}

const MODELS_HEADER: &str = "//! The model files of this crate, one per brick.  **Generated** by `brick-proofs index` from the\n//! directory listing: one `pub mod` line per file, sorted.  Do not edit by hand; add a file and\n//! run the command (or add the one line: `.gitattributes` merges this file with `merge=union`).\n\n";

const BRICKS_HEADER: &str = "//! The bricks of this program, one file each.  **Generated** by `brick-proofs index` from the\n//! directory listing: one `pub mod` line and one registry line per file, sorted.  Do not edit by\n//! hand; add a file and run the command (or add the two lines: `.gitattributes` merges this file\n//! with `merge=union`, so two branches that each add a brick do not conflict).\n\nuse crate::kit::BrickProof;\n\n";

const BRICKS_OPEN: &str = "\n/// Every brick, in file-name order.\n#[rustfmt::skip]\npub fn all() -> Vec<Box<dyn BrickProof>> {\n    vec![\n";

const BRICKS_CLOSE: &str = "    ]\n}\n";

/// The text of the index of `names` (sorted, no repeats).
pub fn render(kind: Kind, names: &BTreeSet<String>) -> String {
    let mut out = String::new();
    out.push_str(match kind {
        Kind::Models => MODELS_HEADER,
        Kind::Bricks => BRICKS_HEADER,
    });
    for n in names {
        out.push_str(&format!("pub mod {n};\n"));
    }
    if kind == Kind::Bricks {
        out.push_str(BRICKS_OPEN);
        for n in names {
            out.push_str(&format!("        Box::new({n}::Brick),\n"));
        }
        out.push_str(BRICKS_CLOSE);
    }
    out
}

/// The names an index lists: `(pub mod lines, registry lines)`.  Every line of the index is
/// either part of what [`render`] writes around the names or one of the two name lines; any other
/// line is [`IndexError::Foreign`].  The fixed header and footer are matched line by line, so an
/// index with a hand-added `use` or function is refused rather than half-understood.
pub fn parse(kind: Kind, text: &str) -> Result<(Vec<String>, Vec<String>), IndexError> {
    let fixed: BTreeSet<&str> = match kind {
        Kind::Models => MODELS_HEADER.lines().collect(),
        Kind::Bricks => [BRICKS_HEADER, BRICKS_OPEN, BRICKS_CLOSE]
            .iter()
            .flat_map(|s| s.lines())
            .collect(),
    };
    let (mut mods, mut regs) = (Vec::new(), Vec::new());
    for (i, line) in text.lines().enumerate() {
        if let Some(n) = line
            .strip_prefix("pub mod ")
            .and_then(|r| r.strip_suffix(';'))
            .filter(|n| module_name_ok(n))
        {
            mods.push(n.to_string());
        } else if let Some(n) = line
            .strip_prefix("        Box::new(")
            .and_then(|r| r.strip_suffix("::Brick),"))
            .filter(|n| kind == Kind::Bricks && module_name_ok(n))
        {
            regs.push(n.to_string());
        } else if !(line.is_empty() || fixed.contains(line)) {
            return Err(IndexError::Foreign(i + 1));
        }
    }
    Ok((mods, regs))
}

/// Check an index against the directory's module names: the same set, each name once, and for the
/// bricks both lines.  Order is not compared.
pub fn check(kind: Kind, text: &str, dir: &BTreeSet<String>) -> Result<(), IndexError> {
    let (mods, regs) = parse(kind, text)?;
    let listed: BTreeSet<&String> = mods.iter().collect();
    if let Some(n) = first_repeat(&mods).or_else(|| first_repeat(&regs)) {
        return Err(IndexError::Twice(n));
    }
    if kind == Kind::Bricks {
        let reg: BTreeSet<&String> = regs.iter().collect();
        if let Some(n) = listed.symmetric_difference(&reg).next() {
            return Err(IndexError::HalfListed((*n).clone()));
        }
    }
    if let Some(n) = dir.iter().find(|n| !listed.contains(n)) {
        return Err(IndexError::Unlisted(n.clone()));
    }
    if let Some(n) = listed.iter().find(|n| !dir.contains(**n)) {
        return Err(IndexError::Dangling((*n).clone()));
    }
    Ok(())
}

fn first_repeat(names: &[String]) -> Option<String> {
    let mut seen = BTreeSet::new();
    names.iter().find(|n| !seen.insert(*n)).cloned()
}
