//! Hostile inputs to `check` and `gen`: malformed hex (the Nib inputs), malformed JSON,
//! hostile assembler sources.  Every case must be a clean `Err`, never a panic.

mod common;
use common::{committed, sources_only};
use ingot4_golden::{check, generate, GoldenError, MemStore, Store, MAX_FILE_BYTES};

fn corrupt(file: &str, bytes: &[u8]) -> MemStore {
    let mut m = committed();
    m.write(file, bytes).unwrap();
    m
}

fn drifted(m: &MemStore) -> bool {
    matches!(check(m), Err(GoldenError::Drift { .. }))
}

#[test]
fn the_committed_corpus_passes_check() {
    let lines = check(&committed()).unwrap();
    assert_eq!(lines.len(), 9);
    assert_eq!(lines[0].name, "G1");
}

// ---- malformed hex (a Nib `.hex` is an INPUT: decode + canonical-form errors) -----------

/// Every way a committed Nib `.hex` can be damaged ends in a clean `Err` from both `check`
/// and `gen`, and `gen` writes nothing.
#[test]
fn hostile_malformed_hex_files_are_errors_not_panics() {
    let good = String::from_utf8(committed().files["G1.hex"].clone()).unwrap();
    let cases: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b":".to_vec(),
        b"not hex at all".to_vec(),
        b":0000000".to_vec(),
        b":ZZ00000001FF\n".to_vec(),
        good.replace(":0C", ":0D").into_bytes(), // wrong record length
        good.replacen('5', "6", 1).into_bytes(), // bad checksum
        good.as_bytes()[..good.len() / 2].to_vec(), // truncated mid-record
        good.replace('\n', "\r\n").into_bytes(), // different line endings
        good.to_lowercase().into_bytes(),        // decodable, non-canonical
        format!("{good}{good}").into_bytes(),    // duplicated
        format!("\n{good}").into_bytes(),        // stray leading blank line
        format!("{good}\n").into_bytes(),        // stray trailing blank line
        format!("  {good}").into_bytes(),        // leading blanks
        b":00000005FB\n".to_vec(),               // unsupported record type
    ];
    for (i, bytes) in cases.iter().enumerate() {
        let m = corrupt("G1.hex", bytes);
        let e = check(&m).unwrap_err();
        assert!(
            matches!(
                e,
                GoldenError::BadHex { .. }
                    | GoldenError::Drift { .. }
                    | GoldenError::BadImage { .. }
            ),
            "hex case {i}: {e:?}"
        );
        let mut g = sources_only();
        g.write("G1.hex", bytes).unwrap();
        assert!(generate(&mut g).is_err(), "gen hex case {i}");
        assert!(!g.files.contains_key("G1.expect.json"), "nothing written");
    }
}

/// A decodable but non-canonical file is `Drift`, never accepted and never rewritten.
#[test]
fn hostile_a_non_canonical_but_decodable_hex_is_drift_and_gen_keeps_it() {
    let good = String::from_utf8(committed().files["G1.hex"].clone()).unwrap();
    let lower = good.to_lowercase();
    assert_ne!(lower, good);
    let m = corrupt("G1.hex", lower.as_bytes());
    let e = check(&m).unwrap_err();
    assert!(
        matches!(&e, GoldenError::Drift { file, detail }
            if file == "G1.hex" && detail.contains("not canonical")),
        "{e:?}"
    );
    let mut g = sources_only();
    g.write("G1.hex", lower.as_bytes()).unwrap();
    assert!(matches!(generate(&mut g), Err(GoldenError::Drift { .. })));
    assert_eq!(
        g.files["G1.hex"],
        lower.as_bytes(),
        "never silently rewritten"
    );
}

/// A bad checksum and a non-hex line are `BadHex`, with the file named.
#[test]
fn hostile_undecodable_hex_is_bad_hex_naming_the_file() {
    let good = String::from_utf8(committed().files["G1.hex"].clone()).unwrap();
    for bytes in [
        good.replacen('5', "6", 1).into_bytes(),
        b"not hex at all".to_vec(),
        b":ZZ00000001FF\n".to_vec(),
    ] {
        let e = check(&corrupt("G1.hex", &bytes)).unwrap_err();
        assert!(
            matches!(&e, GoldenError::BadHex { file, .. } if file == "G1.hex"),
            "{e:?}"
        );
        assert!(e.to_string().starts_with("G1.hex: unusable Intel HEX: "));
    }
}

/// Origin must be 0 and the image contiguous: a program placed at 0x10, or with a hole, is
/// rejected even though the record checksums are fine.
#[test]
fn hostile_wrong_origin_and_gapped_images_are_rejected() {
    let image = intel_4004_packager::decode_hex(
        &String::from_utf8(committed().files["G1.hex"].clone()).unwrap(),
    )
    .unwrap()
    .binary;
    let shifted = intel_4004_packager::encode_hex(&image, 0x10).unwrap();
    let e = check(&corrupt("G1.hex", shifted.as_bytes())).unwrap_err();
    assert!(
        matches!(&e, GoldenError::BadHex { message, .. } if message.contains("origin is 16")),
        "{e:?}"
    );
    // A hole: 16 bytes at 0 and 16 bytes at 0x20 (the decoder would zero-fill 0x10..0x20).
    let a = intel_4004_packager::encode_hex(&[0x50; 16], 0).unwrap();
    let b = intel_4004_packager::encode_hex(&[0x50; 16], 0x20).unwrap();
    let gapped = format!("{}{}", a.replace(":00000001FF\n", ""), b);
    let e = check(&corrupt("G1.hex", gapped.as_bytes())).unwrap_err();
    assert!(
        matches!(&e, GoldenError::Drift { detail, .. } if detail.contains("not canonical")),
        "{e:?}"
    );
}

/// An empty file, an EOF-only file and a too-large image are `BadImage`.
#[test]
fn hostile_empty_and_oversized_images_are_bad_images() {
    for bytes in [b"".to_vec(), b":00000001FF\n".to_vec(), b"\n\n".to_vec()] {
        let e = check(&corrupt("G1.hex", &bytes)).unwrap_err();
        assert!(matches!(e, GoldenError::BadImage { len: 0, .. }), "{e:?}");
    }
    // 4097 bytes, perfectly canonical: one over the 4 KiB ROM.
    let big = intel_4004_packager::encode_hex(&vec![0u8; 4097], 0).unwrap();
    assert!(big.len() < MAX_FILE_BYTES);
    let e = check(&corrupt("G1.hex", big.as_bytes())).unwrap_err();
    assert!(
        matches!(e, GoldenError::BadImage { len: 4097, .. }),
        "{e:?}"
    );
}

/// Non-UTF-8 bytes in a `.hex` are refused before decoding.
#[test]
fn hostile_non_utf8_hex_is_refused() {
    let e = check(&corrupt("G1.hex", &[0xFF, 0xFE, 0x00, 0x80])).unwrap_err();
    assert_eq!(e, GoldenError::NotUtf8("G1.hex".into()));
}

/// Hostile text in a `.hex` (control characters, bidi overrides, a long line) is escaped and
/// capped when it is echoed in an error: the message is safe to print.
#[test]
fn hostile_hex_text_is_escaped_in_error_messages() {
    for hostile in [
        "\u{1b}[2J\u{202e}x".to_string(),
        format!(":{}", "\u{1b}".repeat(60_000)),
        "$(rm -rf /)".to_string(),
        "\0\0\0".to_string(),
        "(".repeat(60_000),
    ] {
        let e = check(&corrupt("G1.hex", hostile.as_bytes())).unwrap_err();
        let shown = e.to_string();
        assert!(matches!(e, GoldenError::BadHex { .. }), "{shown}");
        assert!(
            shown.chars().all(|c| c == ' ' || c.is_ascii_graphic()),
            "raw control or non-ASCII character in {shown:?}"
        );
        assert!(shown.len() < 400, "{} bytes", shown.len());
    }
}

#[test]
fn hostile_oversized_hex_is_refused_by_the_size_cap() {
    let m = corrupt("G1.hex", &vec![b':'; MAX_FILE_BYTES + 1]);
    assert!(matches!(check(&m), Err(GoldenError::TooLarge { .. })));
}

// ---- malformed JSON -------------------------------------------------------------

#[test]
fn hostile_malformed_json_files_are_drift_not_panics() {
    let good = String::from_utf8(committed().files["G3.expect.json"].clone()).unwrap();
    let cases: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"{".to_vec(),
        b"null".to_vec(),
        b"[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[".to_vec(),
        b"{\"name\": \"G3\",}".to_vec(),
        good.replace("\"steps\": 15", "\"steps\": 16").into_bytes(), // valid JSON, wrong value
        good.replace("\"halted\": true", "\"halted\": false")
            .into_bytes(),
        good.replace("6, 6", "6, 7").into_bytes(),
        good.trim_end().as_bytes().to_vec(), // missing final newline
        "{\"name\": \"\u{0}\"}".as_bytes().to_vec(),
        vec![0x80; 100],
    ];
    for (i, bytes) in cases.iter().enumerate() {
        let m = corrupt("G3.expect.json", bytes);
        assert!(drifted(&m), "json case {i}");
    }
}

#[test]
fn drift_reports_the_first_differing_byte() {
    let m = corrupt("G3.expect.json", b"{ }");
    let Err(GoldenError::Drift { file, detail }) = check(&m) else {
        panic!()
    };
    assert_eq!(file, "G3.expect.json");
    assert!(detail.contains("byte"));
    // A strict prefix reports lengths instead.
    let full = committed().files["G3.expect.json"].clone();
    let m = corrupt("G3.expect.json", &full[..full.len() - 1]);
    let Err(GoldenError::Drift { detail, .. }) = check(&m) else {
        panic!()
    };
    assert!(detail.contains("committed"));
}

// ---- missing and hostile sources -------------------------------------------------

#[test]
fn hostile_missing_files_are_reported() {
    for file in ["G1.hex", "G1.expect.json", "U1.asm", "U1.hex"] {
        let mut m = committed();
        m.files.remove(file);
        assert_eq!(check(&m).unwrap_err(), GoldenError::Missing(file.into()));
    }
    assert!(matches!(
        generate(&mut MemStore::default()),
        Err(GoldenError::Missing(_))
    ));
}

/// The `.nib` sources are no longer read: with none present, `check` and `gen` still pass.
#[test]
fn the_nib_sources_are_not_read() {
    let mut m = committed();
    assert!(m.files.keys().all(|k| !k.ends_with(".nib")));
    assert_eq!(check(&m).unwrap().len(), 9);
    generate(&mut m).unwrap();
}

/// Hostile *content* in a Nib input slot never reaches an executor and never panics:
/// whatever text is committed as `G1.hex`, `gen` ends in a typed error and writes nothing.
#[test]
fn hostile_hex_inputs_are_clean_errors() {
    let hostile: Vec<Vec<u8>> = vec![
        b"fn main() { $(rm -rf /) }".to_vec(),
        b":".to_vec(),
        b"\0\0\0".to_vec(),
        "fn main() { let \u{202e}a: u4 = 5; }".as_bytes().to_vec(),
        "(".repeat(60_000).into_bytes(),
        format!(":{}", "a".repeat(60_000)).into_bytes(),
    ];
    for (i, src) in hostile.iter().enumerate() {
        let mut m = sources_only();
        m.write("G1.hex", src).unwrap();
        let r = generate(&mut m);
        assert!(
            matches!(
                r,
                Err(GoldenError::BadHex { .. } | GoldenError::Drift { .. })
            ),
            "input case {i}: {r:?}"
        );
        assert!(!m.files.contains_key("G1.expect.json"));
    }
}

/// The hex decoder is third-party-ish (not ours to edit); if it ever panics on hostile text
/// the panic must come back as a typed error.  Feed it a battery of odd bytes and require
/// only that every outcome is an `Err` and none unwinds out of `check`.
#[test]
fn hostile_decoder_battery_never_unwinds() {
    let mut cases: Vec<String> = vec![
        ":FFFFFFFF".into(),
        ":00FFFF00FF\n".into(),
        ":02FFFF00AABB99\n".into(),
        ":\u{149}".into(),
        ":\u{390}00".into(),
        ":ÿÿÿÿÿ".into(),
    ];
    cases.push(format!(":10FFF000{}00\n", "AA".repeat(16)));
    for (i, c) in cases.iter().enumerate() {
        assert!(
            check(&corrupt("G1.hex", c.as_bytes())).is_err(),
            "case {i}: {c:?}"
        );
    }
}

/// OBSERVED: an EOF-only `.hex` decodes to an empty image, so the failure is `BadImage`
/// (length 0), not a decode error.
#[test]
fn observed_an_empty_hex_image_is_a_bad_image() {
    let mut m = sources_only();
    m.write("G1.hex", b":00000001FF\n").unwrap();
    let e = generate(&mut m).unwrap_err();
    assert!(matches!(e, GoldenError::BadImage { len: 0, .. }), "{e:?}");
}

#[test]
fn hostile_non_utf8_and_oversized_inputs_are_refused() {
    let mut m = sources_only();
    m.write("G1.hex", &[0xFF, 0xFE, 0xFD]).unwrap();
    assert_eq!(
        generate(&mut m).unwrap_err(),
        GoldenError::NotUtf8("G1.hex".into())
    );
    let mut m = sources_only();
    m.write("G1.hex", &vec![b' '; MAX_FILE_BYTES + 1]).unwrap();
    assert!(matches!(
        generate(&mut m),
        Err(GoldenError::TooLarge { .. })
    ));
    let mut m = sources_only();
    m.write("U1.asm", &[0xFF, 0xFE]).unwrap();
    assert_eq!(
        generate(&mut m).unwrap_err(),
        GoldenError::NotUtf8("U1.asm".into())
    );
}

#[test]
fn hostile_assembler_input_for_u1_is_a_clean_error() {
    // The last four make `intel-4004-assembler` itself panic (a `u8` overflow in
    // `2 * parse_pair`; slicing a line by its *upper-cased* length, which differs
    // for U+0149 and U+0390).  `compile` must turn each into a typed error.
    let panicking = ["SRC P200", "FIN P130", "\u{149}", "\u{390}"];
    for src in ["", "BOGUS 1", "ORG", "LDM 99\nHLT", "JUN nowhere"]
        .into_iter()
        .chain(panicking)
    {
        let mut m = sources_only();
        m.write("U1.asm", src.as_bytes()).unwrap();
        let r = generate(&mut m);
        assert!(r.is_err(), "{src:?} -> {r:?}");
        assert!(!m.files.contains_key("U1.hex"), "{src:?}: nothing written");
    }
    for src in panicking {
        let mut m = sources_only();
        m.write("U1.asm", src.as_bytes()).unwrap();
        let e = generate(&mut m).unwrap_err();
        assert!(
            matches!(&e, GoldenError::Compile { name, message }
                if name == "U1" && message.contains("intel-4004-assembler panicked")),
            "{src:?}: {e:?}"
        );
        // The real panic text comes through, not the "unknown panic" fallback
        // (passing `&Box<dyn Any>` instead of `&*box` silently gave that).
        let GoldenError::Compile { message, .. } = &e else {
            unreachable!()
        };
        assert!(!message.contains("unknown panic"), "{src:?}: {message}");
        let c = corrupt("U1.asm", src.as_bytes());
        assert!(matches!(check(&c), Err(GoldenError::Compile { .. })));
    }
    // The two slice panics carry std's own wording, so the message is pinned.
    for src in ["\u{149}", "\u{390}"] {
        let mut m = sources_only();
        m.write("U1.asm", src.as_bytes()).unwrap();
        let e = generate(&mut m).unwrap_err();
        assert!(e.to_string().contains("byte index"), "{src:?}: {e}");
    }
    // The ŉ case from the review is exactly the two bytes C5 89.
    assert_eq!("\u{149}".as_bytes(), [0xC5, 0x89]);
}

// ---- semantic sabotage: valid programs with the wrong behaviour --------------------

#[test]
fn sabotage_a_source_that_compiles_but_computes_something_else_is_rejected() {
    // G1 with LDM 6 instead of LDM 5, re-encoded canonically: decodes cleanly, both oracles
    // agree, but the final state is not the recorded PF46 section 10.3 one, so gen refuses
    // and check fails.
    let good = String::from_utf8(committed().files["G1.hex"].clone()).unwrap();
    let mut image = intel_4004_packager::decode_hex(&good).unwrap().binary;
    assert_eq!(image[3], 0xD5);
    image[3] = 0xD6;
    let sabotaged = intel_4004_packager::encode_hex(&image, 0).unwrap();
    let mut m = committed();
    m.write("G1.hex", sabotaged.as_bytes()).unwrap();
    assert!(matches!(check(&m), Err(GoldenError::StateMismatch { .. })));
    assert!(matches!(
        generate(&mut m),
        Err(GoldenError::StateMismatch { .. })
    ));
}

#[test]
fn sabotage_a_program_that_never_halts_is_rejected() {
    // U1 replaced by an infinite loop (JUN 0): both oracles agree and run to the bound.
    let mut m = committed();
    m.write("U1.asm", b"ORG 0x000\nLOOP: JUN LOOP\n").unwrap();
    assert!(matches!(check(&m), Err(GoldenError::NotHalted { .. })));
}

#[test]
fn sabotage_an_unimplemented_opcode_is_a_harness_error() {
    let mut m = committed();
    m.write("U1.asm", b"ORG 0x000\nDAA\nHLT\n").unwrap();
    // DAA is implemented by both oracles but outside the Ingot-4 set; it will run, but
    // the final state then differs from the table.
    assert!(check(&m).is_err());
}

/// 4097 one-byte instructions: the image is larger than the 4 KiB limit.
#[test]
fn hostile_an_assembled_image_over_4_kib_is_a_bad_image() {
    let mut m = sources_only();
    m.write("U1.asm", "NOP\n".repeat(4097).as_bytes()).unwrap();
    let e = generate(&mut m).unwrap_err();
    assert!(
        matches!(e, GoldenError::BadImage { len: 4097, .. }),
        "{e:?}"
    );
}

/// OBSERVED (cpu-lockstep README): 4096 `NOP`s and no `HLT`.  The simulator refuses
/// the fetch past 4 KiB, the gate-level model wraps its 12-bit PC; the oracles
/// disagree, and `gen` reports the divergence instead of writing anything.
#[test]
fn observed_a_program_that_runs_off_the_end_of_rom_is_a_lockstep_divergence() {
    let mut m = sources_only();
    m.write("U1.asm", "NOP\n".repeat(4096).as_bytes()).unwrap();
    let e = generate(&mut m).unwrap_err();
    assert!(matches!(e, GoldenError::Lockstep { .. }), "{e:?}");
    assert!(!m.files.contains_key("U1.hex"));
}

#[test]
fn compile_messages_echoing_hostile_source_are_escaped_before_printing() {
    // The assembler echoes the bad operand back ("Invalid register pair: '..'").
    // An ESC sequence and a bidi override in it must reach the terminal as
    // escapes, never raw (CWE-150): `main` prints this Display text to stderr.
    let hostile = "SRC P2 \u{1b}[2J\u{202e}x";
    let mut m = sources_only();
    m.write("U1.asm", hostile.as_bytes()).unwrap();
    let e = generate(&mut m).unwrap_err();
    let shown = e.to_string();
    assert!(matches!(e, GoldenError::Compile { .. }), "{e:?}");
    assert!(
        !shown.chars().any(|c| c.is_control() || c == '\u{202e}'),
        "raw control or bidi character in {shown:?}"
    );
    // The operand really was echoed, and arrives escaped rather than dropped.
    assert!(shown.starts_with("U1: compile failed: "), "{shown}");
    assert!(shown.contains("\\u{1b}[2J\\u{202e}x"), "{shown}");
}

#[test]
fn a_long_hostile_compile_message_is_capped() {
    // A 60 KiB operand: the stored message stays short whatever the assembler echoes.
    let hostile = format!("SRC P{}", "\u{1b}".repeat(60_000));
    let mut m = sources_only();
    m.write("U1.asm", hostile.as_bytes()).unwrap();
    let e = generate(&mut m).unwrap_err();
    let GoldenError::Compile { message, .. } = &e else {
        panic!("{e:?}")
    };
    // 300 characters of text plus the 14-character "...[truncated]" marker.
    assert!(
        message.chars().count() <= 300 + "...[truncated]".len(),
        "{} chars",
        message.chars().count()
    );
    assert!(message.ends_with("...[truncated]"), "{message}");
}

#[test]
fn printable_passes_only_space_and_visible_ascii() {
    // Review round 3, LOW-B1: a blacklist missed line separators, invisible
    // format characters and tags.  Every one of these must come out escaped.
    use ingot4_golden::printable;
    let sneaky = [
        '\u{1b}',
        '\u{7}',
        '\u{9b}',
        '\u{2028}',
        '\u{2029}',
        '\u{61c}',
        '\u{2060}',
        '\u{2064}',
        '\u{ad}',
        '\u{fff9}',
        '\u{fffb}',
        '\u{e0001}',
        '\u{202e}',
        '\u{200b}',
        '\u{feff}',
        '\u{180e}',
        '\u{34f}',
        '\u{fe0f}',
        '\u{206a}',
        '\n',
        '\r',
        '\t',
    ];
    for c in sneaky {
        let out = printable(&format!("a{c}b"));
        assert!(
            out.chars().all(|o| o == ' ' || o.is_ascii_graphic()),
            "{c:?} -> {out:?}"
        );
        assert!(
            out.starts_with('a') && out.ends_with('b') && out.len() > 2,
            "{out:?}"
        );
    }
    assert_eq!(printable("SRC P200 ok"), "SRC P200 ok");
    assert_eq!(printable("caf\u{e9}"), "caf\\u{e9}");
    assert_eq!(printable(""), "");
    // Exactly at the cap: no marker.  One more: cut and marked.
    assert_eq!(printable(&"x".repeat(300)), "x".repeat(300));
    assert_eq!(
        printable(&"x".repeat(301)),
        format!("{}...[truncated]", "x".repeat(300))
    );
}

/// Security review (INFO): the three-way run fails closed on a program that
/// does not fit the 256-byte W=8 address space.  The W=12 netlist could run
/// it, but skipping the W=8 build would make "both widths agree" a lie, so
/// the whole run is refused as a lock-step error naming the program.
#[test]
fn a_program_too_big_for_the_8_bit_pc_is_refused_not_skipped() {
    let mut image = vec![0u8; 300];
    image[299] = 0x01; // HLT at the end: a valid 4004 program
    let err = ingot4_golden::run_all("big", &image).unwrap_err();
    assert!(
        matches!(&err, GoldenError::Lockstep { name, .. } if name == "big"),
        "{err}"
    );
    // 255 bytes fit: NOPs up to an HLT at 0xFE agree three ways.  (An HLT in
    // the very last byte would not: the 4004 leaves its PC at 0x100 after
    // it, which an 8-bit PC cannot hold.)
    let mut image = vec![0u8; 255];
    image[254] = 0x01;
    let run = ingot4_golden::run_all("fits", &image).expect("fits at W=8 and W=12");
    assert_eq!(run.steps, 255);
}
