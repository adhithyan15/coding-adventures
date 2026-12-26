//! LANG110 SM26a: the shim table and its stated semantics are pinned by
//! content, not only by the platform release they describe.
//!
//! A changed row or a changed sentence changes the digest. That is the point:
//! whoever edits either must check the claim against real OTP (the shim
//! differential) and then move [`SHIM_TABLE_SHA256`] on purpose.

use beam_strict_machine::{Use, PLATFORM_RELEASE, SHIMS, SHIM_TABLE_SHA256};
use coding_adventures_sha256::sha256_hex;

const SOURCE: &str = include_str!("../src/shims.rs");

/// The canonical text that is digested: the release, one line per row, then
/// the semantics notes (the module documentation of `shims.rs`).
fn listing(notes: &str) -> String {
    let mut out = format!("release {PLATFORM_RELEASE}\n");
    for row in SHIMS {
        let how = match row.used_as {
            Use::Bif => "gc_bif",
            Use::Ext => "call_ext",
        };
        let state = if row.modelled { "modelled" } else { "unmodelled" };
        out.push_str(&format!("{}:{}/{} {how} {state}\n", row.module, row.name, row.arity));
    }
    for line in notes.lines().filter_map(|l| l.strip_prefix("//!")) {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[test]
fn the_shim_table_is_the_one_that_was_reviewed() {
    let found = sha256_hex(listing(SOURCE).as_bytes());
    assert_eq!(
        found, SHIM_TABLE_SHA256,
        "the shim table or its semantics notes changed: check them against real OTP, then move the pin"
    );
}

/// The negative control: one changed word in the notes moves the digest.
#[test]
fn a_changed_note_changes_the_digest() {
    let edited = SOURCE.replacen("lazily", "eagerly", 1);
    assert_ne!(edited, SOURCE);
    assert_ne!(sha256_hex(listing(&edited).as_bytes()), SHIM_TABLE_SHA256);
}
