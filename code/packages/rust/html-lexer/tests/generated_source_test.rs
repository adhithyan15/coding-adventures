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
//! and commit both. (The skeleton module was once copied by hand. It drifted:
//! it declared an alphabet its definition lacked, so the TOML alone did not
//! build a machine.)

use state_machine_markup_deserializer::from_states_toml;
use state_machine_source_compiler::to_rust_source;

fn check(toml: &str, generated_path: &str, generated: &str) {
    let definition = from_states_toml(toml).expect("definition parses");
    let source = to_rust_source(&definition).expect("definition compiles");
    if std::env::var_os("HTML_LEXER_REGENERATE").is_some() {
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
