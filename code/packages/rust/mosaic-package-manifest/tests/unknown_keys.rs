//! # A misspelled table or key is refused, by name
//!
//! `mosaic-package.toml` is a **closed** format (UI29 §4.2.1): every table and
//! every key it may hold is listed, and anything else is an error. Without
//! that, a typo is not a mistake the author hears about. `[dependancies]`
//! parsed as a package with *no dependencies*; `exprots = []` next to a
//! correct `exports` list was simply dropped.
//!
//! These probes each parsed without complaint before the schema was closed.
//! They use only `parse` and the error's text, so they stay valid when the
//! TOML reader underneath is replaced.

use mosaic_package_manifest::parse;

/// A minimal valid manifest; each probe adds one mistake to it.
const BASE: &str = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
license = \"MIT\"\n[components]\nexports = [\"Probe\"]\n[kernel]\nversion = \"1\"\n";

/// `BASE` with `line` added as the first line under `header`.
fn under(header: &str, line: &str) -> String {
    assert!(BASE.contains(header));
    BASE.replacen(header, &format!("{header}\n{line}"), 1)
}

/// Parse `source`, which must be refused with a message holding every part.
fn refused(source: &str, parts: &[&str]) {
    let message = match parse(source) {
        Ok(_) => panic!("accepted a manifest with a mistake:\n{source}"),
        Err(error) => error.to_string(),
    };
    for part in parts {
        assert!(message.contains(part), "`{part}` missing from: {message}");
    }
}

#[test]
fn base_is_valid() {
    parse(BASE).expect("base manifest");
}

#[test]
fn misspelled_top_level_table() {
    refused(
        &format!("{BASE}[dependancies]\nmosaic-pkg-grid = \"0.1.0\"\n"),
        &["`[dependancies]`", "did you mean `[dependencies]`?"],
    );
}

#[test]
fn unknown_top_level_key() {
    refused(
        &format!("kernal = 1\n{BASE}"),
        &["did you mean `[kernel]`?"],
    );
}

#[test]
fn package_licence() {
    refused(
        &under("[package]", "licence = \"x\""),
        &["`[package]` has no key `licence`; did you mean `license`?"],
    );
}

#[test]
fn components_exprots() {
    refused(
        &under("[components]", "exprots = []"),
        &["`[components]` has no key `exprots`; did you mean `exports`?"],
    );
}

#[test]
fn kernel_table() {
    refused(
        &under("[kernel]", "verison = \"1\""),
        &["`[kernel]` has no key `verison`; did you mean `version`?"],
    );
}

#[test]
fn styles_table() {
    refused(
        &format!("{BASE}[styles]\ntoken-palette = \"t.json\"\n"),
        &["`[styles]`", "did you mean `token_palette`?"],
    );
}

#[test]
fn app_table() {
    refused(
        &format!("{BASE}[app]\ndisplay_name = \"T\"\n"),
        &["`[app]`", "did you mean `display-name`?"],
    );
}

#[test]
fn app_layouts_table() {
    refused(
        &format!("{BASE}[[app.layouts]]\nvariant = \"compact\"\nsise-class = \"compact\"\n"),
        &["`[[app.layouts]]`", "did you mean `size-class`?"],
    );
}

#[test]
fn host_assets_table() {
    refused(
        &format!("{BASE}[host_assets]\nfile = []\n"),
        &["`[host_assets]`", "did you mean `files`?"],
    );
}

#[test]
fn host_assets_files_table() {
    refused(
        &format!(
            "{BASE}[[host_assets.files]]\nbackend = \"react\"\nsource = \"a.ts\"\n\
             target = \"a.ts\"\ntraget = \"b.ts\"\n"
        ),
        &["`[[host_assets.files]]`", "did you mean `target`?"],
    );
}

#[test]
fn host_assets_dependencies_table() {
    refused(
        &format!(
            "{BASE}[[host_assets.dependencies]]\nbackend = \"compose\"\n\
             coordinate = \"a:b:1\"\ncoordinates = \"c:d:2\"\n"
        ),
        &[
            "`[[host_assets.dependencies]]`",
            "did you mean `coordinate`?",
        ],
    );
}

#[test]
fn host_effects_table() {
    refused(
        &format!("{BASE}[host_effects]\nhandler = []\n"),
        &["`[host_effects]`", "did you mean `handlers`?"],
    );
}

#[test]
fn host_effects_files_table() {
    refused(
        &format!(
            "{BASE}[host_effects]\nhandlers = [{{ backend = \"qt\", install = \"f\" }}]\n\
             files = [{{ backend = \"qt\", source = \"a.h\", target = \"a.h\", targt = \"b.h\" }}]\n"
        ),
        &["`[[host_effects.files]]`", "did you mean `target`?"],
    );
}

#[test]
fn host_effects_handlers_table() {
    refused(
        &format!(
            "{BASE}[host_effects]\n\
             handlers = [{{ backend = \"qt\", install = \"f\", includ = \"a.h\" }}]\n"
        ),
        &["`[[host_effects.handlers]]`", "did you mean `include`?"],
    );
}

/// A table written as an array used to be read by position: `["1"]` was a
/// valid `[kernel]`, with no key names to check at all.
#[test]
fn a_table_written_as_an_array_is_refused() {
    let source = format!(
        "kernel = [\"1\"]\n{}",
        BASE.replace("[kernel]\nversion = \"1\"\n", "")
    );
    refused(&source, &["`[kernel]` must be a table"]);
}

#[test]
fn an_entry_written_as_an_array_is_refused() {
    refused(
        &format!("{BASE}[host_assets]\nfiles = [[\"react\", \"a.ts\", \"a.ts\"]]\n"),
        &["`[[host_assets.files]]` must be an array of tables"],
    );
}

/// The error for an enormous key, or value, stays short.
#[test]
fn error_text_is_bounded() {
    let huge = "k".repeat(200_000);
    for source in [
        under("[package]", &format!("{huge} = 1")),
        format!("{BASE}[{huge}]\n"),
        under("[package]", &format!("name = {huge}")),
        BASE.replace("\"Probe\"", &format!("\"{huge}!\"")),
    ] {
        let message = parse(&source).expect_err("refused").to_string();
        assert!(message.len() <= 1100, "{} bytes", message.len());
    }
}

/// A key cannot close its own quotes and write the rest of the message.
#[test]
fn a_key_cannot_forge_a_suggestion() {
    let source = under("[package]", "\"x`; did you mean `name\" = 1");
    let message = parse(&source).expect_err("refused").to_string();
    // The only backticks are the message's own, around our names.
    let ours = message.replace("\\u{60}", "");
    assert!(!ours.contains("did you mean `name`"), "{message}");
    assert!(
        message.contains("x\\u{60}; did you mean \\u{60}name"),
        "{message}"
    );
}

/// No message carries a raw control character from the file.
#[test]
fn error_text_has_no_raw_control_characters() {
    let esc = "\u{1b}[2J";
    for source in [
        // A syntax error echoes the offending line.
        under("[package]", &format!("oops {esc}")),
        BASE.replace("\"probe\"", "\"a\\u001b[2J\\nforged\""),
        BASE.replace("\"Probe\"", "\"a\\u001b[2J\\rforged\""),
        under("[package]", "\"a\\u001bb\" = 1"),
        format!("{BASE}[dependencies]\nb = \"\\u001b\\nforged\"\n"),
    ] {
        let message = parse(&source).expect_err("refused").to_string();
        assert!(
            !message
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t'),
            "{message:?}"
        );
        assert!(!message.contains("\nforged"), "{message:?}");
    }
}
