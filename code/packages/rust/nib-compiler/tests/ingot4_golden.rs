//! The Ingot-4 golden corpus: every Nib program compiles to its committed image.
//!
//! # What this guards
//!
//! `code/specs/data/ingot4/golden/` holds the programs the Ingot-4 CPU (spec
//! PF46d) is checked against.  Each program `Gn` comes as three files:
//!
//! | file              | what it is                                         |
//! |-------------------|----------------------------------------------------|
//! | `Gn.nib`          | the Nib source a person reads                      |
//! | `Gn.expect.json`  | the ROM image (`"image"`, hex) and the final state |
//! | `Gn.hex`          | the same image as Intel HEX                        |
//!
//! The gate-level CPU in `ingot4-netlist` runs the committed *image*; it never
//! compiles Nib itself.  So something must check that the image really is
//! what this compiler makes from the source, or the source and the bytes can
//! drift apart and the corpus would describe a program nobody runs.  That
//! something is this test.
//!
//! # Why the check lives here and not in `ingot4-netlist`
//!
//! It used to be a test in `ingot4-netlist`, through a dev-dependency on this
//! crate.  This crate sits on the frozen Route A of LANG106 (it lowers through
//! `compiler-ir` and `ir-to-intel-4004-compiler`), and the freeze gate
//! (`code/scripts/compiler_ir_freeze.py`) forbids new dependents of Route A,
//! dev-dependencies included.  Moving the check into the compiler keeps it
//! without making the CPU package a new Route-A dependent: the netlist reads
//! bytes, the compiler vouches for them.  When Nib moves to Route B this test
//! moves with the compiler.
//!
//! `U1` has no Nib source (it is hand-written assembly, `U1.asm`: the carry
//! instructions Nib cannot express), so it is not in the list.

use nib_compiler::compile_source;
use std::path::PathBuf;

/// The programs with a Nib source, in corpus order.
const NIB_PROGRAMS: [&str; 8] = ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7"];

/// `code/specs/data/ingot4/golden`, found from this crate's own directory
/// (`code/packages/rust/nib-compiler`), so the test runs from any cwd.
fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../specs/data/ingot4/golden")
}

/// The value of the `"image"` key in an `expect.json`.
///
/// A tiny scan instead of a JSON parser, so this test adds no dependency to a
/// frozen crate: find the key, skip to the colon, take the next quoted string.
/// The corpus writes the image as plain lowercase hex, so a string with no
/// escapes is all that needs handling; anything else fails loudly.
fn image_field(json: &str, name: &str) -> String {
    let key = json
        .find("\"image\"")
        .unwrap_or_else(|| panic!("{name}.expect.json: no \"image\" key"));
    let after_key = &json[key + "\"image\"".len()..];
    let colon = after_key
        .find(':')
        .unwrap_or_else(|| panic!("{name}.expect.json: no ':' after \"image\""));
    let value = after_key[colon + 1..].trim_start();
    let body = value
        .strip_prefix('"')
        .unwrap_or_else(|| panic!("{name}.expect.json: \"image\" is not a string"));
    let end = body
        .find('"')
        .unwrap_or_else(|| panic!("{name}.expect.json: unterminated \"image\""));
    body[..end].to_string()
}

/// Hex text (two digits a byte, either case) to bytes.
fn hex_bytes(hex: &str, name: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2), "{name}: odd-length image hex");
    (0..hex.len() / 2)
        .map(|i| {
            u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
                .unwrap_or_else(|e| panic!("{name}: bad image hex at byte {i}: {e}"))
        })
        .collect()
}

#[test]
fn the_ingot4_nib_sources_compile_to_the_committed_images() {
    for name in NIB_PROGRAMS {
        let dir = golden_dir();
        let src = std::fs::read_to_string(dir.join(format!("{name}.nib")))
            .unwrap_or_else(|e| panic!("{name}.nib: {e}"));
        let expect = std::fs::read_to_string(dir.join(format!("{name}.expect.json")))
            .unwrap_or_else(|e| panic!("{name}.expect.json: {e}"));
        let committed = hex_bytes(&image_field(&expect, name), name);
        let compiled = compile_source(&src).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            compiled.binary, committed,
            "{name}: compile != committed image"
        );
    }
}

#[test]
fn the_image_scan_reads_the_image_key_and_nothing_else() {
    // Negative controls for the hand-rolled scan: if it ever picked up the
    // wrong string the main test could pass on bytes that are not the image.
    assert_eq!(image_field(r#"{"image": "50c0"}"#, "t"), "50c0");
    assert_eq!(image_field(r#"{"steps": 3, "image":"ab"}"#, "t"), "ab");
    assert_eq!(hex_bytes("50C0", "t"), vec![0x50, 0xc0]);
    assert!(std::panic::catch_unwind(|| image_field(r#"{"steps": 3}"#, "t")).is_err());
    assert!(std::panic::catch_unwind(|| image_field(r#"{"image": 5}"#, "t")).is_err());
    assert!(std::panic::catch_unwind(|| hex_bytes("abc", "t")).is_err());
    assert!(std::panic::catch_unwind(|| hex_bytes("zz", "t")).is_err());
}
