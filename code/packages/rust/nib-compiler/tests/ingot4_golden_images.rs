//! # The Ingot-4 golden corpus was compiled by *this* compiler
//!
//! `code/specs/data/ingot4/golden/` holds the Nib programs (G1 to G7, plus
//! G5e) that every Ingot-4 oracle runs: the `intel4004-simulator`, the
//! `intel4004-gatelevel` model and the Ingot-4 gate netlist.  Next to each
//! `<name>.nib` sits `<name>.hex`, the ROM image those oracles execute.
//!
//! Those hardware crates load the committed `.hex` images; they do not
//! compile Nib themselves.  That keeps them off the frozen compiler-IR route
//! (LANG106: no new package may depend on `nib-compiler`, which reaches
//! `compiler-ir`).  The one fact that *does* need the compiler, "the committed
//! image is exactly what `nib-compiler` emits for the committed source",
//! lives here, in the compiler's own test suite.  It moved from
//! `ingot4-netlist/tests/test_top.rs`; it was not dropped.  The Route-B
//! (`lang-aot --emit=intel4004`) replacement, needed before LANG106 Phase 3
//! deletes this crate, is tracked in issue #21114.
//!
//! If this test fails, either the compiler's output changed (regenerate the
//! corpus and re-run the hardware lock-step suites) or someone edited a
//! `.nib` or `.hex` file by hand.
//!
//! ```text
//!   G1.nib ──nib-compiler──▶ bytes ══ must equal ══ G1.hex ──▶ every oracle
//!                 (this test)                       (the hardware crates)
//! ```

use std::path::PathBuf;

/// Every golden program that has Nib source.  `U1` is hand-assembled
/// (`U1.asm`), so the compiler has nothing to say about it.
const COMPILED: [&str; 8] = ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7"];

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../specs/data/ingot4/golden")
}

/// Decode an Intel HEX file into a flat image starting at address 0.
///
/// Intel HEX is a line-oriented text format.  Each record reads
///
/// ```text
///   :LL AAAA TT DD..DD CC
///    │   │    │   │     └ checksum: the two's complement of the byte sum
///    │   │    │   └ LL data bytes
///    │   │    └ record type: 00 data, 01 end of file
///    │   └ 16-bit load address
///    └ byte count
/// ```
///
/// The golden images are small and contiguous, so this reader accepts only
/// what they use: data records that continue exactly where the previous one
/// stopped, then one end-of-file record.  Anything else is an error, not a
/// guess.
fn parse_intel_hex(text: &str) -> Result<Vec<u8>, String> {
    let mut image = Vec::new();
    let mut saw_eof = false;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if saw_eof {
            return Err(format!("line {}: record after end-of-file", n + 1));
        }
        let body = line
            .strip_prefix(':')
            .ok_or_else(|| format!("line {}: missing ':'", n + 1))?;
        // ASCII first: the pairs below are sliced by byte offset, and a
        // multi-byte character would otherwise panic on a char boundary.
        if !body.is_ascii() || body.len() % 2 != 0 || body.len() < 10 {
            return Err(format!("line {}: malformed record", n + 1));
        }
        let bytes = (0..body.len() / 2)
            .map(|i| u8::from_str_radix(&body[2 * i..2 * i + 2], 16))
            .collect::<Result<Vec<u8>, _>>()
            .map_err(|e| format!("line {}: {e}", n + 1))?;
        // The sum of every byte in a record, checksum included, is 0 mod 256.
        if bytes.iter().fold(0u8, |s, b| s.wrapping_add(*b)) != 0 {
            return Err(format!("line {}: bad checksum", n + 1));
        }
        let count = bytes[0] as usize;
        if bytes.len() != count + 5 {
            return Err(format!("line {}: byte count disagrees with length", n + 1));
        }
        let address = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
        match bytes[3] {
            0x00 => {
                if address != image.len() {
                    return Err(format!("line {}: non-contiguous address", n + 1));
                }
                image.extend_from_slice(&bytes[4..4 + count]);
            }
            0x01 => saw_eof = true,
            t => return Err(format!("line {}: unsupported record type {t:02X}", n + 1)),
        }
    }
    if !saw_eof {
        return Err("missing end-of-file record".to_string());
    }
    Ok(image)
}

#[test]
fn the_ingot4_golden_nib_sources_compile_to_the_committed_images() {
    for name in COMPILED {
        let dir = golden_dir();
        let source = std::fs::read_to_string(dir.join(format!("{name}.nib")))
            .unwrap_or_else(|e| panic!("{name}.nib: {e}"));
        let hex = std::fs::read_to_string(dir.join(format!("{name}.hex")))
            .unwrap_or_else(|e| panic!("{name}.hex: {e}"));
        let committed = parse_intel_hex(&hex).unwrap_or_else(|e| panic!("{name}.hex: {e}"));
        let compiled = nib_compiler::compile_source(&source)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .binary;
        assert_eq!(compiled, committed, "{name}: compile != committed image");
    }
}

/// PF46 section 10.3 prints G1's image; pin it so the reader below is known
/// to decode a real file correctly, not just agree with itself.
#[test]
fn the_hex_reader_decodes_g1_to_the_image_printed_in_pf46() {
    let hex = std::fs::read_to_string(golden_dir().join("G1.hex")).unwrap();
    let flat: String = parse_intel_hex(&hex)
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(flat, "500301d5b2d7b3f1a283b4c0");
}

#[test]
fn the_hex_reader_rejects_damaged_files() {
    let good = ":0C000000500301D5B2D7B3F1A283B4C005\n:00000001FF\n";
    assert!(parse_intel_hex(good).is_ok());
    for (bad, why) in [
        (
            ":0C000000500301D5B2D7B3F1A283B4C006\n:00000001FF\n",
            "checksum",
        ),
        ("0C000000500301D5B2D7B3F1A283B4C005\n:00000001FF\n", "':'"),
        (":0C000000500301D5B2D7B3F1A283B4C005\n", "end-of-file"),
        (":00000001FF\n:00000001FF\n", "after end-of-file"),
        (
            ":0C000100500301D5B2D7B3F1A283B4C004\n:00000001FF\n",
            "non-contiguous",
        ),
        (
            ":0D000000500301D5B2D7B3F1A283B4C004\n:00000001FF\n",
            "byte count",
        ),
        (":00000002FE\n:00000001FF\n", "record type"),
        (":0001\n", "malformed"),
        (":0C0000é0500301D5B2D7B3F1A283B4C005\n", "malformed"),
        (":0Z000001FF\n", "invalid digit"),
    ] {
        let err = parse_intel_hex(bad).expect_err(why);
        assert!(err.contains(why), "{why}: got {err}");
    }
}
