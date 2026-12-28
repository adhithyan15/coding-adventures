//! The standard modules compile (SAFEX20 §7.5, SAFEX22).
//!
//! `safex-std` is written in SafeX and built on this crate, so a rule here
//! that is too strict breaks it, and nothing in this crate's own tests would
//! say so. A copy of its module text is kept under `tests/fixtures/safex-std`
//! (taken from `safex-std` as it stands; copy it again when it changes), and
//! every built-in in it is compiled two ways with the **default** budgets:
//!
//! - alone, over the whole text;
//! - as a list, at every separator that is safe to split it at.

mod support;

use safex_lang::{compile_with, MemoryLoader, Modules, Options, Parameters};

const MODULES: [(&str, &str); 10] = [
    ("colour", include_str!("fixtures/safex-std/colour.safex")),
    ("email", include_str!("fixtures/safex-std/email.safex")),
    (
        "hostname",
        include_str!("fixtures/safex-std/hostname.safex"),
    ),
    ("ipv4", include_str!("fixtures/safex-std/ipv4.safex")),
    ("mime", include_str!("fixtures/safex-std/mime.safex")),
    ("number", include_str!("fixtures/safex-std/number.safex")),
    ("rfc3339", include_str!("fixtures/safex-std/rfc3339.safex")),
    ("semver", include_str!("fixtures/safex-std/semver.safex")),
    ("url", include_str!("fixtures/safex-std/url.safex")),
    ("uuid", include_str!("fixtures/safex-std/uuid.safex")),
];

/// Every built-in: its module, its name, and whether it captures (a
/// capturing snippet cannot be repeated).
const BUILT_INS: &[(&str, &str, bool)] = &[
    ("ipv4", "ipv4_address", false),
    ("uuid", "uuid", false),
    ("uuid", "versioned_uuid", false),
    ("colour", "hex_colour", false),
    ("email", "email_address", true),
    ("email", "email_address_text", false),
    ("email", "dot_atom_email_address", true),
    ("email", "dot_atom_email_address_text", false),
    ("rfc3339", "full_date", true),
    ("rfc3339", "full_date_text", false),
    ("rfc3339", "full_time", true),
    ("rfc3339", "full_time_text", false),
    ("rfc3339", "date_time", true),
    ("rfc3339", "date_time_text", false),
    ("semver", "semantic_version", true),
    ("semver", "semantic_version_text", false),
    ("number", "unsigned_integer", false),
    ("number", "integer", false),
    ("number", "decimal_number", false),
    ("number", "json_number", false),
    ("hostname", "host_name", false),
    ("url", "http_url", true),
    ("url", "http_url_text", false),
    ("mime", "mime_type", true),
    ("mime", "mime_type_text", false),
];

/// The separators a list is commonly split at.
const SEPARATORS: [&str; 9] = [
    ",",
    ", ",
    ";",
    " ",
    "\\t",
    "\\n",
    "\\u{D}",
    "\\u{D}\\n",
    "|",
];

/// Which of them are safe for `name`: no item can hold the separator
/// (`safex-std`'s README, "Splitting an accepted list").
fn safe(name: &str, separator: &str) -> bool {
    match name {
        "mime_type_text" => matches!(separator, "\\n" | "\\u{D}" | "\\u{D}\\n"),
        // `, ` holds a space, which no URL holds.
        "http_url_text" => !matches!(separator, "," | ";"),
        "email_address_text" | "dot_atom_email_address_text" => separator != "|",
        _ => true,
    }
}

/// Compile `item` of `module`, and give the codes of every diagnostic.
fn codes(module: &str, item: &str, body: &str) -> Vec<String> {
    let mut loader = MemoryLoader::new();
    for (name, text) in MODULES {
        loader
            .insert(&format!("safex-std/{name}"), text)
            .expect("a good name");
    }
    let source = format!(
        "safex 1\nuse {item} from \"safex-std/{module}\"\n\npattern p:\n    whole text\n    {body}\n"
    );
    let result = compile_with(
        &source,
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&loader),
    );
    match result {
        Ok(pattern) => pattern
            .warnings
            .iter()
            .map(|d| d.code.as_str().to_owned())
            .collect(),
        Err(diagnostics) => diagnostics
            .0
            .iter()
            .map(|d| d.code.as_str().to_owned())
            .collect(),
    }
}

/// A list check that refused, or that did not finish.
fn bad(code: &str) -> bool {
    code == "SFX-AMBIG-004" || code.starts_with("SFX-LIM-")
}

/// What the copies under `tests/fixtures/safex-std` held when they were last
/// taken, in `shasum -a 256` form.
const MANIFEST: &str = include_str!("fixtures/safex-std.sha256");

/// A fixture edited in place would make this file test text that `safex-std`
/// does not have.
#[test]
fn the_fixtures_match_their_manifest() {
    let now: String = MODULES
        .iter()
        .map(|(name, text)| {
            let hex = coding_adventures_sha256::sha256_hex(text.as_bytes());
            format!("{hex}  {name}.safex\n")
        })
        .collect();
    assert_eq!(
        now, MANIFEST,
        "tests/fixtures/safex-std has drifted from tests/fixtures/safex-std.sha256. \
         The fixtures are copies of the safex-std module text: do not edit them \
         here. Copy them again from safex-std, then record the new hashes with \
         `cd tests/fixtures/safex-std && shasum -a 256 *.safex > ../safex-std.sha256`."
    );
}

#[test]
fn every_built_in_compiles_alone() {
    let mut failures = Vec::new();
    for &(module, name, captures) in BUILT_INS {
        let body = if captures {
            format!("capture value: {name}")
        } else {
            name.to_owned()
        };
        let got = codes(module, name, &body);
        if got.iter().any(|c| bad(c) || !c.ends_with("-W")) {
            failures.push(format!("{name}: {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn lists_of_each_built_in_compile_at_each_safe_separator() {
    let mut failures = Vec::new();
    for &(module, name, captures) in BUILT_INS {
        if captures {
            continue;
        }
        for separator in SEPARATORS.iter().filter(|s| safe(name, s)) {
            let body = format!("{name}, repeated, separated by \"{separator}\"");
            let got = codes(module, name, &body);
            // A list may carry SFX-LIM-007-W, which says only that the
            // runtime's own analysis of harmless splits did not run.
            if got
                .iter()
                .any(|c| !c.ends_with("-W") || c == "SFX-AMBIG-004")
            {
                failures.push(format!("{name} at {separator:?}: {got:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
