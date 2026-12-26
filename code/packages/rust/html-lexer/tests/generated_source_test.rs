//! The two checked-in modules are each compiled from a TOML definition by
//! `state-machine-source-compiler`:
//!
//! | definition                        | module                           |
//! |-----------------------------------|----------------------------------|
//! | `html1.lexer.states.toml`         | `src/generated_html1.rs`         |
//! | `html-skeleton.lexer.states.toml` | `src/generated_html_skeleton.rs` |
//!
//! This test keeps each pair in step: edit a TOML file, then regenerate with
//!
//! ```text
//! HTML_LEXER_REGENERATE=1 cargo test -p coding-adventures-html-lexer --test generated_source_test
//! ```
//!
//! and commit both. Only the value `1` regenerates, and a regenerating run is
//! refused when `CI` is set: there it would overwrite the stale module and then
//! pass. (The skeleton module was once copied by hand. It drifted:
//! it declared an alphabet its definition lacked, so the TOML alone did not
//! build a machine.)

use state_machine_markup_deserializer::from_states_toml;
use state_machine_source_compiler::to_rust_source;

/// Decide from the two environment values whether to rewrite the module
/// (`Ok(true)`), compare it (`Ok(false)`), or fail.
fn should_regenerate(request: Option<&str>, ci: Option<&str>) -> Result<bool, &'static str> {
    match (request, ci) {
        (Some("1"), Some(_)) => Err("HTML_LEXER_REGENERATE=1 is refused when CI is set"),
        (Some("1"), None) => Ok(true),
        _ => Ok(false),
    }
}

#[test]
fn only_the_value_1_regenerates_and_never_in_ci() {
    assert_eq!(should_regenerate(None, None), Ok(false));
    assert_eq!(should_regenerate(Some(""), None), Ok(false));
    assert_eq!(should_regenerate(Some("0"), None), Ok(false));
    assert_eq!(should_regenerate(Some("1"), None), Ok(true));
    assert!(should_regenerate(Some("1"), Some("true")).is_err());
    assert!(should_regenerate(Some("1"), Some("")).is_err());
    assert_eq!(should_regenerate(None, Some("true")), Ok(false));
}

fn check(toml: &str, generated_path: &str, generated: &str) {
    let definition = from_states_toml(toml).expect("definition parses");
    let source = to_rust_source(&definition).expect("definition compiles");
    // The one place the environment is read.
    let var = |name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
    let regenerate = should_regenerate(
        var("HTML_LEXER_REGENERATE").as_deref(),
        var("CI").as_deref(),
    )
    .unwrap_or_else(|why| panic!("{why}"));
    if regenerate {
        std::fs::write(generated_path, &source).expect("write the generated module");
        return;
    }
    assert!(
        source == generated,
        "{generated_path} is stale; regenerate it (see this test's header)"
    );
}

#[test]
fn generated_html1_matches_its_definition() {
    check(
        include_str!("../html1.lexer.states.toml"),
        "src/generated_html1.rs",
        include_str!("../src/generated_html1.rs"),
    );
}

#[test]
fn generated_html_skeleton_matches_its_definition() {
    check(
        include_str!("../html-skeleton.lexer.states.toml"),
        "src/generated_html_skeleton.rs",
        include_str!("../src/generated_html_skeleton.rs"),
    );
}
