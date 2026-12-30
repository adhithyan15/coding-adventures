//! # The closed schema: which tables and keys a manifest may hold
//!
//! UI29 §4.2.1. A manifest is written by hand, so the likeliest mistake in
//! one is a typo, and a TOML reader's natural response to a key it does not
//! know is to skip it. Skipping is how `[dependancies]` comes to mean "no
//! dependencies". So the format is **closed**: [`SCHEMA`] lists every table
//! and key there is, and everything else is an error that says what was
//! probably meant.
//!
//! ## Why this is its own module
//!
//! The crate is due to drop `toml` and `serde` for an in-repo reader. The
//! rule must survive that, so it is written here against plain strings:
//!
//! ```text
//!   TableSchema::check_key("licence")   ->  Err(UnknownKey { suggestion: "license" })
//! ```
//!
//! Only [`check_document`], at the bottom, knows the shape of the parsed
//! document. A new reader rewrites that one function and keeps the rest.
//!
//! The closest-name function is private and small. A shared
//! `mosaic-diagnostics` crate is planned (UI94 B1); when it lands, this crate
//! should use its function and delete [`closest`] and [`distance`].

use crate::ManifestError;

/// How a table appears in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// `[name]`, holding only the listed keys.
    Table,
    /// `[[name]]`, each entry holding only the listed keys.
    ArrayOfTables,
    /// `[name]`, whose keys the author chooses (`[dependencies]`: the keys are
    /// package names, checked by their own rule).
    Open,
}

/// One table of the format.
#[derive(Debug)]
pub(crate) struct TableSchema {
    /// Dotted path from the top of the file; `""` is the top level.
    pub path: &'static str,
    pub shape: Shape,
    pub keys: &'static [&'static str],
}

const fn table(path: &'static str, keys: &'static [&'static str]) -> TableSchema {
    TableSchema {
        path,
        shape: Shape::Table,
        keys,
    }
}

const fn entries(path: &'static str, keys: &'static [&'static str]) -> TableSchema {
    TableSchema {
        path,
        shape: Shape::ArrayOfTables,
        keys,
    }
}

/// **The one list.** Every table and key a manifest may hold. A key that is
/// itself a table has its own row here, at `parent.key`.
///
/// A test compares this with the table in UI29 §4.2.1, so add a key there
/// first.
pub(crate) const SCHEMA: &[TableSchema] = &[
    table(
        "",
        &[
            "package",
            "components",
            "dependencies",
            "styles",
            "app",
            "host_assets",
            "host_effects",
            "kernel",
            "contracts",
        ],
    ),
    table("package", &["name", "version", "description", "license"]),
    table("components", &["exports"]),
    TableSchema {
        path: "dependencies",
        shape: Shape::Open,
        keys: &[],
    },
    table("styles", &["token_palette", "version"]),
    table(
        "app",
        &[
            "initial-window-width",
            "initial-window-height",
            "display-name",
            "bundle-identifier",
            "layouts",
        ],
    ),
    entries(
        "app.layouts",
        &[
            "variant",
            "size-class",
            "pointer",
            "hover",
            "orientation",
            "color-scheme",
            "reduced-motion",
        ],
    ),
    table("host_assets", &["files", "dependencies"]),
    entries("host_assets.files", &["backend", "source", "target"]),
    entries("host_assets.dependencies", &["backend", "coordinate"]),
    table("host_effects", &["files", "handlers"]),
    entries("host_effects.files", &["backend", "source", "target"]),
    entries(
        "host_effects.handlers",
        &["backend", "include", "install", "kinds"],
    ),
    table("kernel", &["version"]),
    table("contracts", &["warrant", "missing"]),
];

/// The schema of the table at `path`, if the format has one there.
pub(crate) fn lookup(path: &str) -> Option<&'static TableSchema> {
    SCHEMA.iter().find(|schema| schema.path == path)
}

impl TableSchema {
    /// The closed-schema rule: `key` is one of this table's keys, or an error
    /// carrying the key it was probably meant to be.
    pub(crate) fn check_key(&self, key: &str) -> Result<(), ManifestError> {
        if self.shape == Shape::Open || self.keys.contains(&key) {
            return Ok(());
        }
        Err(ManifestError::UnknownKey {
            table: self.path.to_string(),
            key: key.to_string(),
            suggestion: closest(key, self.keys).map(str::to_string),
        })
    }
}

/// The longest key a suggestion is sought for. The longest real key is 21
/// characters; without a cap, `len / 3` would let a 100,000-character key
/// "resemble" anything, after comparing it against everything.
const MAX_SUGGESTED_FROM: usize = 64;

/// The candidate nearest to `word`, if it is within `max(1, len / 3)` edits.
/// On a tie, the earlier candidate (schema order) wins.
fn closest<'a>(word: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let written: Vec<char> = word.chars().take(MAX_SUGGESTED_FROM + 1).collect();
    if written.len() > MAX_SUGGESTED_FROM {
        return None;
    }
    let allowed = (written.len() / 3).max(1);
    candidates
        .iter()
        .map(|&candidate| (distance(&written, candidate), candidate))
        .filter(|&(edits, _)| edits <= allowed)
        .min_by_key(|&(edits, _)| edits)
        .map(|(_, candidate)| candidate)
}

/// Edit distance counting insert, delete, substitute and *swap of two
/// neighbours* as one edit each (optimal string alignment). The swap matters:
/// `naem` is one slip of the fingers, not two, and four letters allow one.
///
/// Three rows of the usual table are enough, since a swap looks back two.
fn distance(a: &[char], b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut before_last = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let substitute = last[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            row[j] = substitute.min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before_last[j - 2] + 1);
            }
        }
        before_last = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

// ---------------------------------------------------------------------------
// The one part that knows the parsed document's shape
// ---------------------------------------------------------------------------

/// Refuse any table or key the schema does not list.
///
/// The walk follows [`SCHEMA`], not the document: it only descends into
/// tables that have a row, so its depth is at most the schema's (three),
/// however deeply the file nests.
pub(crate) fn check_document(document: &toml::Table) -> Result<(), ManifestError> {
    let top = lookup("").expect("the schema has a top-level row");
    check_table(top, document)
}

fn check_table(schema: &TableSchema, contents: &toml::Table) -> Result<(), ManifestError> {
    for (key, value) in contents {
        schema.check_key(key)?;
        let path = if schema.path.is_empty() {
            key.clone()
        } else {
            format!("{}.{key}", schema.path)
        };
        let Some(child) = lookup(&path) else {
            continue;
        };
        // A table written some other way has no key names to check, and
        // serde would read an array as a table by position. Refuse it.
        let wrong_shape = || ManifestError::NotATable {
            table: path.clone(),
            array: child.shape == Shape::ArrayOfTables,
        };
        if child.shape == Shape::ArrayOfTables {
            for entry in value.as_array().ok_or_else(wrong_shape)? {
                check_table(child, entry.as_table().ok_or_else(wrong_shape)?)?;
            }
        } else {
            check_table(child, value.as_table().ok_or_else(wrong_shape)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The spec's own statement of the schema, so the two cannot drift.
    const SPEC: &str = include_str!("../../../../specs/UI29-primitive-kernel.md");

    /// The names written in backticks in one Markdown cell.
    fn ticked(cell: &str) -> Vec<&str> {
        cell.split('`').skip(1).step_by(2).collect()
    }

    #[test]
    fn the_schema_is_the_table_in_ui29_4_2_1() {
        let rows: Vec<(String, Shape, Vec<&str>)> = SPEC
            .split("<!-- manifest-schema:begin -->")
            .nth(1)
            .and_then(|rest| rest.split("<!-- manifest-schema:end -->").next())
            .expect("UI29 has the marked schema table")
            .lines()
            .filter(|line| line.starts_with('|'))
            .skip(2) // header and separator
            .map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                let path = ticked(cells[1]).first().copied().unwrap_or("");
                let shape = match cells[2] {
                    "table" => Shape::Table,
                    "array of tables" => Shape::ArrayOfTables,
                    "open table" => Shape::Open,
                    other => panic!("unknown shape in the spec: {other}"),
                };
                (path.to_string(), shape, ticked(cells[3]))
            })
            .collect();
        let code: Vec<(String, Shape, Vec<&str>)> = SCHEMA
            .iter()
            .map(|t| (t.path.to_string(), t.shape, t.keys.to_vec()))
            .collect();
        assert_eq!(rows, code, "UI29 4.2.1 and SCHEMA differ");
    }

    /// A key whose value is a table needs a row of its own, or the walk would
    /// not look inside it. Every key is therefore either a row, or listed here
    /// as holding a plain value: forgetting both fails.
    #[test]
    fn every_key_is_a_table_with_a_row_or_a_listed_value() {
        const VALUES: &str = "package.name package.version package.description package.license \
            components.exports styles.token_palette styles.version \
            app.initial-window-width app.initial-window-height app.display-name \
            app.bundle-identifier app.layouts.variant app.layouts.size-class \
            app.layouts.pointer app.layouts.hover app.layouts.orientation \
            app.layouts.color-scheme app.layouts.reduced-motion \
            host_assets.files.backend host_assets.files.source host_assets.files.target \
            host_assets.dependencies.backend host_assets.dependencies.coordinate \
            host_effects.files.backend host_effects.files.source host_effects.files.target \
            host_effects.handlers.backend host_effects.handlers.include \
            host_effects.handlers.install host_effects.handlers.kinds kernel.version \
            contracts.warrant contracts.missing";
        let values: BTreeSet<&str> = VALUES.split_whitespace().collect();
        let mut seen = BTreeSet::new();
        for schema in SCHEMA {
            for key in schema.keys {
                let path = if schema.path.is_empty() {
                    key.to_string()
                } else {
                    format!("{}.{key}", schema.path)
                };
                assert_ne!(
                    lookup(&path).is_some(),
                    values.contains(path.as_str()),
                    "{path} must be exactly one of: a table row, a listed value"
                );
                seen.insert(path);
            }
        }
        for schema in SCHEMA.iter().filter(|s| !s.path.is_empty()) {
            assert!(seen.contains(schema.path), "{} is unreachable", schema.path);
        }
    }

    #[test]
    fn layout_keys_are_the_variant_and_the_environment_axes() {
        let mut expected = vec!["variant"];
        expected.extend(crate::layouts::EnvironmentAxis::ALL.map(|axis| axis.key()));
        assert_eq!(lookup("app.layouts").unwrap().keys, expected.as_slice());
    }

    #[test]
    fn every_listed_key_passes_and_an_open_table_passes_anything() {
        for schema in SCHEMA {
            for key in schema.keys {
                schema.check_key(key).expect("listed key");
            }
        }
        lookup("dependencies")
            .unwrap()
            .check_key("anything-at-all")
            .expect("open table");
    }

    #[test]
    fn distance_counts_each_single_edit_once() {
        let of = |a: &str, b: &str| distance(&a.chars().collect::<Vec<_>>(), b);
        assert_eq!(of("name", "name"), 0);
        assert_eq!(of("nme", "name"), 1); // delete
        assert_eq!(of("namee", "name"), 1); // insert
        assert_eq!(of("nbme", "name"), 1); // substitute
        assert_eq!(of("naem", "name"), 1); // swap
        assert_eq!(of("Name", "name"), 1); // case
        assert_eq!(of("", "name"), 4);
        assert_eq!(of("kitten", "sitting"), 3);
    }

    #[test]
    fn the_suggestion_threshold_is_a_third_of_the_length_and_at_least_one() {
        // Four letters allow one edit; six allow two.
        assert_eq!(closest("nxme", &["name"]), Some("name"));
        assert_eq!(closest("nxmx", &["name"]), None);
        assert_eq!(closest("targxx", &["target"]), Some("target"));
        assert_eq!(closest("taxxxx", &["target"]), None);
        // A tie goes to the earlier candidate.
        assert_eq!(closest("ab", &["ac", "ad"]), Some("ac"));
        // Past the cap, nothing is suggested.
        let long = "a".repeat(MAX_SUGGESTED_FROM + 1);
        assert_eq!(closest(&long, &[long.as_str()]), None);
    }
}
