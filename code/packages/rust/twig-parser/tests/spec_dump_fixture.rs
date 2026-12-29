//! `twig.spec.json` in the tracked VS Code extension is current.
//!
//! The extension generator's tests rebuild
//! `code/packages/typescript/twig-vscode` from that file, so that they need no
//! Rust toolchain.  This test is the other half of the chain: when the lexer or
//! parser grammar changes, the file has to follow, and then the generator's
//! test makes the extension follow too (issue #24165).
//!
//! To refresh it:
//!
//! ```text
//! cargo run -p twig-parser --bin twig-spec-dump \
//!     > ../typescript/twig-vscode/twig.spec.json
//! ```

use std::process::Command;

use serde_json::Value;

const TRACKED: &str = include_str!("../../../typescript/twig-vscode/twig.spec.json");

#[test]
fn tracked_language_spec_matches_twig_spec_dump() {
    let output = Command::new(env!("CARGO_BIN_EXE_twig-spec-dump"))
        .output()
        .expect("run twig-spec-dump");
    assert!(output.status.success(), "twig-spec-dump failed");

    let dumped: Value = serde_json::from_slice(&output.stdout).expect("dump is JSON");
    let tracked: Value = serde_json::from_str(TRACKED).expect("tracked file is JSON");
    assert_eq!(
        dumped, tracked,
        "twig.spec.json is stale; see the top of this file"
    );
}
