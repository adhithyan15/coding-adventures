//! # The corpus: committed `.nib` programs and how they are described
//!
//! The corpus has three parts.
//!
//! * **Harvested programs**, committed as plain `.nib` files under
//!   `corpus/run/` (programs the oracle accepts and runs) and `corpus/refuse/`
//!   (programs the oracle refuses).  Their metadata is in `corpus/manifest.tsv`,
//!   *not* in the files, because several refusal programs are exact byte
//!   sequences (a source that begins with a byte-order mark, one containing a
//!   NUL) that a comment header would change.  Origins: every program of
//!   NIB00 that is a positive test or a worked value (the N1 to N11 tables, the
//!   accepted-programs table, Examples 1 to 5), every example of the refusal
//!   catalogue, the reproducer of each bug #21472 to #21480, and the hostile
//!   audit's probe families.
//! * **Generated edge programs** (`edge.rs`), mirrored as files in
//!   `corpus/edge/` so that they can be read, and checked byte for byte against
//!   the generator so that the files cannot drift from the code.
//! * **Synthetic programs** too large to commit (a million-deep nesting, a
//!   1 MB garbage file), built in memory (`synthetic`).
//!
//! `while`, `*` and `/` are not in v1 (N13), so no *run* program uses them; a
//! program that does is a **refusal** row (E25), where the frontend is required
//! to say no.
//!
//! ## What the metadata means
//!
//! * `family` is the row of the per-backend feature table the program belongs to.
//! * `features` are finer tags (`paren-var`, `shift`, `void-call`, ...) that the
//!   defect rules of `defects.rs` use to attribute a failure to a known issue.
//! * `expect-refusal` is the catalogue id the oracle gives; for a refusal row it
//!   is the id a conforming frontend must report (matching it is not yet required
//!   of the current frontend, see #21481 and #21486; the row records the class).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The oracle accepts and finishes the program: compare `(r, S)`.
    Run,
    /// The oracle refuses the program: the frontend must refuse it cleanly.
    Refuse,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub family: String,
    pub features: BTreeSet<String>,
    /// The catalogue id the oracle gives, for a refusal row.
    pub expect_refusal: Option<String>,
    pub origin: String,
    pub src: String,
}

/// The directory holding `corpus/` and the result files.
pub fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("nib_conformance")
}

fn split_features(s: &str) -> BTreeSet<String> {
    s.split_whitespace().map(str::to_string).collect()
}

/// Every manifest row, with its file read.
fn harvested() -> Vec<Entry> {
    let dir = data_dir().join("corpus");
    let manifest = std::fs::read_to_string(dir.join("manifest.tsv")).expect("corpus/manifest.tsv");
    let mut out = Vec::new();
    for line in manifest.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 6, "manifest row needs 6 columns: {line:?}");
        let path = dir.join(cols[0]);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let src = String::from_utf8(bytes).unwrap_or_else(|_| panic!("{} is not UTF-8", path.display()));
        let kind = match cols[1] {
            "run" => Kind::Run,
            "refuse" => Kind::Refuse,
            k => panic!("bad kind {k:?} in manifest"),
        };
        let id = Path::new(cols[0]).file_stem().expect("stem").to_string_lossy().into_owned();
        out.push(Entry {
            id,
            kind,
            family: cols[2].to_string(),
            features: split_features(cols[3]),
            expect_refusal: (!cols[4].is_empty()).then(|| cols[4].to_string()),
            origin: cols[5].to_string(),
            src,
        });
    }
    out
}

/// The edge programs as corpus entries.
fn edge() -> Vec<Entry> {
    super::edge::programs()
        .into_iter()
        .map(|p| Entry {
            id: p.id,
            kind: Kind::Run,
            family: p.family.to_string(),
            features: p.features.iter().map(|s| s.to_string()).collect(),
            expect_refusal: None,
            origin: p.origin,
            src: p.src,
        })
        .collect()
}

/// Programs too large to commit.  Each is a refusal row: the rule it tests is a
/// *limit* or a pathological input, and the requirement is "refuse (or, for a
/// limit, finish correctly) and never crash or hang".
fn synthetic() -> Vec<Entry> {
    let mut out = Vec::new();
    let mut add = |id: &str, expect: &str, origin: &str, src: String| {
        out.push(Entry {
            id: id.to_string(),
            kind: Kind::Refuse,
            family: "refusal".into(),
            features: BTreeSet::new(),
            expect_refusal: Some(expect.to_string()),
            origin: origin.to_string(),
            src,
        });
    };
    // NIB00 E27: `return`, 1,000,000 `(`, `0`, 1,000,000 `)`, `;`.
    add(
        "synthetic-e27-million-parens",
        "nib.E27-limit",
        "NIB00 refusal catalogue E27 (1,000,000 nested parentheses)",
        format!("fn main() -> u8 {{ return {}0{}; }}", "(".repeat(1_000_000), ")".repeat(1_000_000)),
    );
    add(
        "synthetic-garbage-1mb",
        "nib.E26-syntax",
        "hostile audit probe m_garbage_1mb (1 MB of bytes that are not Nib)",
        "\u{7}$%^&*".repeat(150_000),
    );
    add(
        "synthetic-identifier-100k",
        "nib.E27-limit",
        "hostile audit probe m_long_ident_100k (a 100,000 character identifier)",
        format!("fn main() -> u8 {{ let {}: u8 = 1; return 1; }}", "a".repeat(100_000)),
    );
    add(
        "synthetic-3000-duplicate-functions",
        "nib.E11-duplicate-global",
        "hostile audit probe m_many_fns_dup_20k, cut to 3,000 copies of one function (the oracle's limit is 4096 functions, which would be E27 first)",
        "fn f() { } ".repeat(3_000),
    );
    out
}

/// The whole corpus, sorted by id.
pub fn load() -> Vec<Entry> {
    let mut all = harvested();
    all.extend(edge());
    all.extend(synthetic());
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let mut seen = BTreeSet::new();
    for e in &all {
        assert!(seen.insert(e.id.clone()), "duplicate corpus id {}", e.id);
    }
    all
}

/// Every `.nib` file under `corpus/run` and `corpus/refuse`, as manifest-style
/// relative paths, to check the manifest against the disk.
pub fn nib_files_on_disk() -> BTreeSet<String> {
    let dir = data_dir().join("corpus");
    let mut out = BTreeSet::new();
    for sub in ["run", "refuse"] {
        for e in std::fs::read_dir(dir.join(sub)).expect("corpus subdirectory").flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "nib") {
                out.insert(format!("{sub}/{}", p.file_name().expect("name").to_string_lossy()));
            }
        }
    }
    out
}

/// The paths the manifest lists.
pub fn manifest_paths() -> BTreeSet<String> {
    let manifest = std::fs::read_to_string(data_dir().join("corpus").join("manifest.tsv")).expect("manifest");
    manifest
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').next().unwrap_or("").to_string())
        .collect()
}
