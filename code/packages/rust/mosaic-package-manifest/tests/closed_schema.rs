//! # The closed schema, table by table and edit by edit
//!
//! The roster of tables and keys is read from the table in **UI29 §4.2.1**
//! (a unit test in the crate holds the code to the same table), and every
//! test goes through the public `parse`, so a new TOML reader underneath
//! must pass them unchanged.
//!
//! | what | test |
//! |---|---|
//! | every documented key of a table is accepted | `<table>::accepts_every_documented_key` |
//! | an unknown key in a table is refused, with the suggestion | `<table>::refuses_an_unknown_key` |
//! | every single-character mistake in every key is refused | `every_single_edit_of_every_key_is_refused_or_is_another_key` |
//! | the same, sampled with arbitrary Unicode | `property_random_single_edits` |
//! | hostile input gives a typed, bounded error | `fault_*` |

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use mosaic_package_manifest::{parse, parse_path, ManifestError};
use std::collections::BTreeSet;

const SPEC: &str = include_str!("../../../../specs/UI29-primitive-kernel.md");

/// A manifest using every key the spec lists, except inside the open
/// `[dependencies]` table.
const FULL: &str = r#"
[package]
name = "probe"
version = "0.1.0"
description = "every documented key"
license = "MIT"

[components]
exports = ["Probe"]

[dependencies]
mosaic-pkg-grid = "0.1.0"

[styles]
token_palette = "tokens/theme.json"
version = 2

[app]
initial-window-width = 800
initial-window-height = 600
display-name = "Probe"
bundle-identifier = "dev.example.probe"

[[app.layouts]]
variant = "compact"
size-class = "compact"
pointer = "coarse"
hover = "none"
orientation = "portrait"
color-scheme = "dark"
reduced-motion = "reduce"

[host_assets]

[[host_assets.files]]
backend = "react"
source = "host/a.ts"
target = "src/a.ts"

[[host_assets.dependencies]]
backend = "compose"
coordinate = "org.example:lib:1.0"

[host_effects]

[[host_effects.files]]
backend = "qt"
source = "host/a.h"
target = "a.h"

[[host_effects.handlers]]
backend = "qt"
include = "a.h"
install = "installA"
kinds = ["files.save"]

[kernel]
version = "1"

[contracts]
warrant = "1"
missing = []
"#;

/// `(table, keys)` rows of the spec; `""` is the top level.
fn roster() -> Vec<(&'static str, Vec<&'static str>)> {
    fn ticked(cell: &str) -> Vec<&str> {
        cell.split('`').skip(1).step_by(2).collect()
    }
    let rows: Vec<_> = SPEC
        .split("<!-- manifest-schema:begin -->")
        .nth(1)
        .and_then(|rest| rest.split("<!-- manifest-schema:end -->").next())
        .expect("UI29 has the marked schema table")
        .lines()
        .filter(|line| line.starts_with('|'))
        .skip(2)
        .filter(|line| !line.contains("| open table |"))
        .map(|line| {
            let cells: Vec<&str> = line.split('|').collect();
            let table = ticked(cells[1]).first().copied().unwrap_or("");
            (table, ticked(cells[3]))
        })
        .collect();
    assert_eq!(rows.len(), 14, "a row was added or lost: update the tests");
    rows
}

fn keys_of(table: &str) -> Vec<&'static str> {
    roster()
        .into_iter()
        .find(|(name, _)| *name == table)
        .expect("a documented table")
        .1
}

/// The header line that opens `table` in `FULL`.
fn header_of(table: &str) -> String {
    let single = format!("\n[{table}]\n");
    if FULL.contains(&single) {
        single
    } else {
        format!("\n[[{table}]]\n")
    }
}

/// The keys `FULL` writes in `table`, whether as `key = value` or as a
/// sub-table header.
fn keys_written_in(table: &str) -> BTreeSet<String> {
    let mut current = String::new();
    let mut keys = BTreeSet::new();
    for line in FULL.lines() {
        if line.starts_with('[') {
            current = line.trim_matches(|c| c == '[' || c == ']').to_string();
            let (parent, child) = current.rsplit_once('.').unwrap_or(("", &current));
            if parent == table {
                keys.insert(child.to_string());
            }
        } else if current == table {
            if let Some((key, _)) = line.split_once(" = ") {
                keys.insert(key.to_string());
            }
        }
    }
    keys
}

fn accepts_every_documented_key(table: &str) {
    let documented: BTreeSet<String> = keys_of(table).iter().map(|k| k.to_string()).collect();
    assert_eq!(keys_written_in(table), documented, "FULL must use each key");
    parse(FULL).expect("every documented key is accepted");
}

/// Add `line` to `table` in `FULL` and expect exactly this refusal.
fn refuses_an_unknown_key(table: &str, typo: &str, meant: &str) {
    let source = if table.is_empty() {
        format!("{typo} = 1\n{FULL}")
    } else {
        let header = header_of(table);
        FULL.replacen(&header, &format!("{header}{typo} = 1\n"), 1)
    };
    assert_ne!(source, FULL);
    let error = parse(&source).expect_err("an unknown key is refused");
    assert_eq!(
        error,
        ManifestError::UnknownKey {
            table: table.to_string(),
            key: typo.to_string(),
            suggestion: Some(meant.to_string()),
        }
    );
    let message = error.to_string();
    assert!(
        message.contains(typo) && message.contains(meant),
        "{message}"
    );
}

macro_rules! per_table {
    ($($module:ident: $table:literal, $typo:literal => $meant:literal;)*) => {
        $(mod $module {
            #[test]
            fn accepts_every_documented_key() {
                super::accepts_every_documented_key($table);
            }
            #[test]
            fn refuses_an_unknown_key() {
                super::refuses_an_unknown_key($table, $typo, $meant);
            }
        })*
        const TABLES_TESTED: &[&str] = &[$($table),*];
    };
}

per_table! {
    top_level: "", "stlyes" => "styles";
    package: "package", "licence" => "license";
    components: "components", "exprots" => "exports";
    styles: "styles", "token-palette" => "token_palette";
    app: "app", "display_name" => "display-name";
    app_layouts: "app.layouts", "colour-scheme" => "color-scheme";
    host_assets: "host_assets", "flies" => "files";
    host_assets_files: "host_assets.files", "sorce" => "source";
    host_assets_dependencies: "host_assets.dependencies", "cordinate" => "coordinate";
    host_effects: "host_effects", "handler" => "handlers";
    host_effects_files: "host_effects.files", "tagret" => "target";
    host_effects_handlers: "host_effects.handlers", "Kinds" => "kinds";
    kernel: "kernel", "verison" => "version";
    contracts: "contracts", "mising" => "missing";
}

#[test]
fn every_documented_table_has_the_two_tests() {
    let documented: Vec<&str> = roster().into_iter().map(|(table, _)| table).collect();
    assert_eq!(documented, TABLES_TESTED);
}

/// With nothing close, the message lists what the table does hold; a key that
/// belongs to another table is refused like any other.
#[test]
fn a_key_of_another_table_is_refused_and_the_real_keys_listed() {
    let source = FULL.replace("\n[components]\n", "\n[components]\nlicense = \"MIT\"\n");
    assert_eq!(
        parse(&source).expect_err("refused").to_string(),
        "`[components]` has no key `license`; its keys are `exports`"
    );
}

// ---------------------------------------------------------------------------
// Typo mutation (UI94 §4.1), for this one file kind
// ---------------------------------------------------------------------------

const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_ .é";

#[derive(Debug, Clone, Copy)]
enum Edit {
    Insert(usize, char),
    Delete(usize),
    Substitute(usize, char),
    Transpose(usize),
    FlipCase(usize),
    DashUnderscore(usize),
}

/// `key` after one edit. Positions past the end are clamped, so every edit of
/// every key is defined.
fn apply(key: &str, edit: Edit) -> String {
    let mut c: Vec<char> = key.chars().collect();
    let last = c.len() - 1;
    match edit {
        Edit::Insert(i, new) => c.insert(i.min(c.len()), new),
        Edit::Delete(i) => {
            c.remove(i.min(last));
        }
        Edit::Substitute(i, new) => c[i.min(last)] = new,
        Edit::Transpose(i) => {
            if last > 0 {
                c.swap(i.min(last - 1), i.min(last - 1) + 1);
            }
        }
        Edit::FlipCase(i) => {
            let at = &mut c[i.min(last)];
            *at = if at.is_ascii_lowercase() {
                at.to_ascii_uppercase()
            } else {
                at.to_ascii_lowercase()
            };
        }
        Edit::DashUnderscore(i) => {
            let at = &mut c[i.min(last)];
            *at = match *at {
                '-' => '_',
                '_' => '-',
                other => other,
            };
        }
    }
    c.into_iter().collect()
}

fn single_edits(key: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for i in 0..=key.chars().count() {
        for new in ALPHABET.chars() {
            out.insert(apply(key, Edit::Insert(i, new)));
            out.insert(apply(key, Edit::Substitute(i, new)));
        }
        out.insert(apply(key, Edit::Delete(i)));
        out.insert(apply(key, Edit::Transpose(i)));
        out.insert(apply(key, Edit::FlipCase(i)));
        out.insert(apply(key, Edit::DashUnderscore(i)));
    }
    out.remove(key);
    out
}

/// A manifest holding only `written` in `table`. The schema is checked before
/// anything else, so nothing more is needed.
fn only(table: &str, written: &str) -> String {
    let line = format!("\"{written}\" = 1\n");
    match table {
        "" => line,
        "app.layouts"
        | "host_assets.files"
        | "host_assets.dependencies"
        | "host_effects.files"
        | "host_effects.handlers" => format!("[[{table}]]\n{line}"),
        _ => format!("[{table}]\n{line}"),
    }
}

/// Is `written`, a mistake for `key`, refused with `key` suggested?
fn refused_as_a_typo_of(table: &str, key: &str, written: &str) -> bool {
    parse(&only(table, written))
        == Err(ManifestError::UnknownKey {
            table: table.to_string(),
            key: written.to_string(),
            suggestion: Some(key.to_string()),
        })
}

#[test]
fn every_single_edit_of_every_key_is_refused_or_is_another_key() {
    let (mut refused, mut another_key) = (0usize, Vec::new());
    for (table, keys) in roster() {
        for key in &keys {
            for written in single_edits(key) {
                if keys.contains(&written.as_str()) {
                    another_key.push(format!("{table}: {key} -> {written}"));
                } else {
                    assert!(
                        refused_as_a_typo_of(table, key, &written),
                        "[{table}] {key:?} written {written:?}: {:?}",
                        parse(&only(table, &written))
                    );
                    refused += 1;
                }
            }
        }
    }
    println!(
        "{refused} edits refused; {} landed on another key: {another_key:?}",
        another_key.len()
    );
    // The exact figure: no key of any table is one slip from another.
    assert_eq!(another_key, Vec::<String>::new());
    assert!(refused > 20_000, "{refused}");
}

#[test]
fn property_random_single_edits() {
    let rows = roster();
    let verdict = check_property(
        0x0031_7970_6f73,
        &PbtOptions {
            num_tests: 2_000,
            ..PbtOptions::default()
        },
        move |rng| {
            let (table, keys) = &rows[rng.bounded(rows.len() as u64) as usize];
            let key = keys[rng.bounded(keys.len() as u64) as usize];
            let at = rng.bounded(key.len() as u64 + 1) as usize;
            // Any character TOML lets a quoted key hold, not only ASCII.
            let new = char::from_u32(0x21 + rng.bounded(0x2_0000) as u32)
                .filter(|c| !c.is_control() && !matches!(c, '"' | '\\'))
                .unwrap_or('x');
            let edit = match rng.bounded(6) {
                0 => Edit::Insert(at, new),
                1 => Edit::Delete(at),
                2 => Edit::Substitute(at, new),
                3 => Edit::Transpose(at),
                4 => Edit::FlipCase(at),
                _ => Edit::DashUnderscore(at),
            };
            Ok((*table, keys.clone(), key, apply(key, edit)))
        },
        |(table, keys, key, written)| {
            keys.contains(&written.as_str()) || refused_as_a_typo_of(table, key, written)
        },
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

// ---------------------------------------------------------------------------
// Faults: what a damaged or hostile file does
// ---------------------------------------------------------------------------

fn syntax_error(source: &str) -> String {
    match parse(source) {
        Err(error @ ManifestError::TomlSyntax(_)) => error.to_string(),
        other => panic!("expected a syntax error, got {other:?}"),
    }
}

/// A file cut off at every byte boundary never panics, and no prefix is
/// accepted with something silently missing from what was written: cut inside
/// the last required table, it is refused.
#[test]
fn fault_truncated_at_every_byte() {
    let kernel = FULL.find("[kernel]").unwrap();
    for end in 0..FULL.trim_end().len() {
        if let Some(prefix) = FULL.get(..end) {
            let result = parse(prefix);
            if end < kernel + "[kernel]\nversion = \"1\"".len() {
                assert!(result.is_err(), "accepted the first {end} bytes");
            }
        }
    }
}

#[test]
fn fault_duplicate_table_and_key() {
    let table = syntax_error(&format!("{FULL}[package]\nname = \"other\"\n"));
    assert!(table.contains("duplicate key"), "{table}");
    let key =
        syntax_error(&FULL.replace("license = \"MIT\"", "license = \"MIT\"\nlicense = \"x\""));
    assert!(key.contains("duplicate key"), "{key}");
}

/// A huge key or value gives a short, typed error, and no suggestion.
#[test]
fn fault_huge_key_and_line() {
    let huge = "k".repeat(1 << 20);
    let error = parse(&format!("{huge} = 1\n")).expect_err("refused");
    assert!(
        matches!(
            error,
            ManifestError::UnknownKey {
                suggestion: None,
                ..
            }
        ),
        "{}",
        &error.to_string()
    );
    assert!(error.to_string().len() <= 1024);
    // The reason a syntax error gives survives cutting its quoted line.
    let message = syntax_error(&format!("name = \"{huge}\n"));
    assert!(message.len() <= 1024, "{}", message.len());
    assert!(message.contains("string"), "{message}");
}

/// Nesting far past any real manifest, parsed on a 1 MiB stack.
#[test]
fn fault_deep_nesting_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let n = 20_000;
            for source in [
                format!("a = {}{}", "[".repeat(n), "]".repeat(n)),
                format!("a = {}{}", "{a=".repeat(n), "}".repeat(n)),
                format!("{}a = 1", "a.".repeat(n)),
                format!("[{}a]", "a.".repeat(n)),
                format!("[package]\n{}a = 1", "a.".repeat(n)),
            ] {
                let message = parse(&source).expect_err("refused").to_string();
                assert!(message.len() <= 1024);
            }
            // Just under the limit reaches the reader, and must survive it.
            for source in [
                format!("a = {}{}", "[".repeat(16), "]".repeat(16)),
                format!("a = {}1{}", "{a=".repeat(16), "}".repeat(16)),
            ] {
                assert!(matches!(
                    parse(&source),
                    Err(ManifestError::UnknownKey { .. })
                ));
            }
        })
        .expect("thread")
        .join()
        .expect("no panic");
}

/// Unreadable and non-UTF-8 files come back as typed errors from
/// `parse_path`, which reads the file.
#[test]
fn fault_non_utf8_and_unreadable_files() {
    let dir = std::env::temp_dir().join(format!("mosaic-manifest-fault-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("mosaic-package.toml");
    let mut bytes = FULL.as_bytes().to_vec();
    bytes.insert(20, 0xFF);
    std::fs::write(&file, &bytes).unwrap();
    for path in [file.as_path(), dir.as_path(), &dir.join("absent")] {
        let error = parse_path(path).expect_err("refused");
        assert!(
            matches!(&error, ManifestError::TomlSyntax(m) if m.starts_with("io error")),
            "{error}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// Dotted keys nest without a single bracket
// ---------------------------------------------------------------------------
//
// `a.a.a = 1` is three tables. A TOML reader limits one key's parts but not
// their sum, so brackets, braces, headers and dotted keys stacked together
// could still overflow the stack. Each shape below aborted the process.

/// `a.a. ... .a`, `n` parts.
fn dotted(n: usize) -> String {
    vec!["a"; n].join(".")
}

/// `levels` inline tables, each opened by a key of `parts` parts.
fn braces(levels: usize, parts: usize) -> String {
    let key = dotted(parts);
    format!(
        "{}1{}",
        format!("{{ {key} = ").repeat(levels),
        " }".repeat(levels)
    )
}

/// `parse` on a 1 MiB thread must return a short error, not abort.
fn refused_on_a_small_stack(source: String) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let error = parse(&source).expect_err("refused");
            assert!(error.to_string().len() <= 1024);
        })
        .expect("thread")
        .join()
        .expect("no panic");
}

#[test]
fn fault_dotted_header_and_key() {
    refused_on_a_small_stack(format!("[{k}]\n{k} = 1\n", k = dotted(79)));
}

#[test]
fn fault_dotted_keys_inside_inline_tables() {
    refused_on_a_small_stack(format!("x = {}\n", braces(16, 79)));
}

#[test]
fn fault_dotted_header_key_and_inline_tables() {
    let key = dotted(79);
    refused_on_a_small_stack(format!("[{key}]\n{key} = {}\n", braces(16, 79)));
}

#[test]
fn fault_dotted_dependency_in_an_otherwise_valid_manifest() {
    let key = dotted(79);
    let bomb = format!("[dependencies]\n{key} = {}\n", braces(16, 79));
    refused_on_a_small_stack(FULL.replace("[dependencies]\n", &bomb));
}

/// Random mixes of headers, dotted keys, arrays and inline tables, most of
/// them valid TOML: whatever `parse` decides, it returns.
#[test]
fn property_random_nesting_never_aborts() {
    use coding_adventures_test_bootstrap::prng::SplitMix64;

    fn key(rng: &mut SplitMix64) -> String {
        // Mostly short, sometimes as long as the reader allows.
        let parts = match rng.bounded(8) {
            0 => 1 + rng.bounded(79),
            _ => 1 + rng.bounded(4),
        };
        dotted(parts as usize)
    }
    fn value(rng: &mut SplitMix64, depth: u64) -> String {
        match if depth == 0 { 0 } else { rng.bounded(6) } {
            0 => "1.5".into(),
            1 => format!("[{}]", value(rng, depth - 1)),
            2 => format!("[\n  2.5,\n  {},\n]", value(rng, depth - 1)),
            _ => format!("{{ {} = {} }}", key(rng), value(rng, depth - 1)),
        }
    }

    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let verdict = check_property(
                0x646f_7473,
                &PbtOptions {
                    num_tests: 3_000,
                    ..PbtOptions::default()
                },
                |rng| {
                    let header = match rng.bounded(3) {
                        0 => String::new(),
                        1 => format!("[{}]\n", key(rng)),
                        _ => format!("[[{}]]\n", key(rng)),
                    };
                    let depth = rng.bounded(40);
                    Ok(format!("{header}{} = {}\n", key(rng), value(rng, depth)))
                },
                |source| parse(source).is_err(),
                |value, _| (value, 0),
            );
            assert_eq!(verdict, Verdict::Pass);
        })
        .expect("thread")
        .join()
        .expect("no panic");
}

// ---------------------------------------------------------------------------
// `[contracts]` (UI95 §7.1)
// ---------------------------------------------------------------------------

const PACKAGE_ONLY: &str = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\
description = \"d\"\nlicense = \"MIT\"\n[components]\nexports = [\"Probe\"]\n\
[kernel]\nversion = \"1\"\n";

#[test]
fn contracts_are_absent_until_adopted_and_read_when_present() {
    assert_eq!(parse(PACKAGE_ONLY).expect("parses").contracts, None);
    let source = format!("{PACKAGE_ONLY}[contracts]\nwarrant = \"1\"\nmissing = [\"Probe\"]\n");
    let contracts = parse(&source).expect("parses").contracts.expect("adopted");
    assert_eq!(contracts.warrant, "1");
    assert_eq!(contracts.missing, ["Probe"]);
}

#[test]
fn a_malformed_contracts_section_is_refused_with_the_reason() {
    for (body, reason) in [
        ("missing = []\n", "`warrant` must be \"1\""),
        ("warrant = \"2\"\nmissing = []\n", "`warrant` must be \"1\""),
        ("warrant = 1\nmissing = []\n", "`warrant` must be \"1\""),
        ("warrant = \"1\"\n", "`missing` must be an array"),
        (
            "warrant = \"1\"\nmissing = \"Probe\"\n",
            "`missing` must be an array",
        ),
        (
            "warrant = \"1\"\nmissing = [1]\n",
            "`missing` must be an array",
        ),
        (
            "warrant = \"1\"\nmissing = [\"A\", \"A\"]\n",
            "`missing` lists a name twice",
        ),
    ] {
        let error = parse(&format!("{PACKAGE_ONLY}[contracts]\n{body}")).expect_err(body);
        assert!(error.to_string().contains(reason), "{body}: {error}");
    }
}
