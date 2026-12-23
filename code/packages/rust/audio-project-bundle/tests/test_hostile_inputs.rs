//! Zero-CVE hostile-input test suite for `audio-project-bundle` (`AUD10`).
//!
//! Covers:
//! - **CWE-22**: Path traversal (`..`, `.`), UNC paths, Windows drive prefixes,
//!   NTFS Alternate Data Streams (`:`), NUL/control bytes, Windows reserved
//!   device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`), trailing
//!   dots/spaces, overlong paths/segments, and symlink/junction bundle metadata.
//! - **CWE-20 / CWE-400 / CWE-674**: `> MAX_MANIFEST_BYTES`, `> MAX_ASSETS`,
//!   `> MAX_JOURNAL_ENTRIES`, `> MAX_JSON_DEPTH`, duplicate JSON keys, trailing
//!   garbage, `NaN`/`Inf`, lone UTF-16 surrogates, unknown fields.
//! - **CWE-345**: Corrupted journal CRC32C / SHA-256 / chain hash / sequence
//!   gaps / tail truncation, and clip content/binding tampering.
//! - **CWE-1333 / CWE-20**: Malformed CMX 3600 EDL & Audacity label inputs.
//! - **WorkBudget / CWE-789**: Budget exhaustion, `MAX_ALLOC_BYTES` enforcement,
//!   and strict non-rollback on `Err`.

use audio_project_bundle::{
    format_audacity_labels, parse_audacity_labels, parse_cmx3600_edl, parse_json_budgeted,
    serialize_canonical_json_budgeted, validate_alloc_budget_u64, validate_asset_budget_u64,
    validate_edl_label_bounds_u64, validate_journal_step_u64, validate_manifest_bytes_u64,
    validate_path_bounds_u64, validate_relative_path, validate_work_budget_u64,
    verify_asset_bytes, verify_chain_step_u64, AssetKind, AssetRef, AudacityLabel,
    AutosaveJournal, BundleError, EdlFrameRate, JournalOpKind, JsonNumber, JsonValue,
    ProjectManifest, RecoveryStopReason, WorkBudget, MAX_ALLOC_BYTES, MAX_ASSETS, MAX_EDL_BYTES,
    MAX_EDL_EVENTS, MAX_EDL_LINE_BYTES, MAX_JOURNAL_ENTRIES, MAX_JSON_DEPTH,
    MAX_JSON_STRING_BYTES, MAX_LABELS, MAX_LABEL_BYTES, MAX_LABEL_TEXT_BYTES, MAX_MANIFEST_BYTES,
    MAX_PATH_BYTES, MAX_PATH_SEGMENTS, MAX_SEGMENT_BYTES, MAX_WORK_BUDGET, SCHEMA_VERSION,
};

#[test]
fn hostile_cwe22_path_traversal_unc_drive_ads_nul_and_windows_device_matrix() {
    let mut budget = WorkBudget::new();

    let mut bad_paths: Vec<String> = vec![
        String::new(),
        ".".into(),
        "..".into(),
        "../secret.wav".into(),
        "audio/../secret.wav".into(),
        "audio/./take.wav".into(),
        "/etc/passwd".into(),
        "/".into(),
        "audio/".into(),
        "audio//take.wav".into(),
        r"\windows\system32".into(),
        r"\\server\share\clip.wav".into(),
        r"..\clip.wav".into(),
        r"audio\take.wav".into(),
        "C:".into(),
        "C:clip.wav".into(),
        r"C:\audio\clip.wav".into(),
        "C:/audio/clip.wav".into(),
        "clip.wav:Zone.Identifier".into(),
        "audio:stream/clip.wav".into(),
        "clip\0.wav".into(),
        "audio/\x01bad.wav".into(),
        "audio/\x7fbad.wav".into(),
        "audio/clip\n.wav".into(),
        "audio/clip\t.wav".into(),
        "audio/bad*name.wav".into(),
        "audio/bad?name.wav".into(),
        "audio/bad\"name.wav".into(),
        "audio/bad<name.wav".into(),
        "audio/bad>name.wav".into(),
        "audio/bad|name.wav".into(),
        " leading.wav".into(),
        "audio/foo. ".into(),
        "CON .wav".into(),
        "audio/trailing ".into(),
        "audio/trailing.".into(),
        "audio/con.".into(),
        "audio/con.wav".into(),
        "PRN".into(),
        "aux.txt".into(),
        "audio/NUL.wav".into(),
        "audio/sub/nul.tar.gz".into(),
    ];

    for n in 1..=9 {
        bad_paths.push(format!("COM{n}"));
        bad_paths.push(format!("audio/com{n}.wav"));
        bad_paths.push(format!("LPT{n}"));
        bad_paths.push(format!("audio/lpt{n}.flac"));
    }

    // Over MAX_PATH_BYTES, MAX_SEGMENT_BYTES, MAX_PATH_SEGMENTS.
    bad_paths.push("a".repeat(MAX_PATH_BYTES + 1));
    bad_paths.push("a".repeat(MAX_SEGMENT_BYTES + 1));
    bad_paths.push(vec!["s"; MAX_PATH_SEGMENTS + 1].join("/"));

    for p in &bad_paths {
        assert!(
            validate_relative_path(p, &mut budget).is_err(),
            "hostile path unexpectedly accepted: {p:?}"
        );
    }

    // Valid lookalikes containing dots/device substrings are allowed.
    for ok in [
        "audio/console.wav",
        "audio/v1.2.take_01-final.wav",
        "audio/aux_bus.wav",
        "takes/my clip 01.wav",
    ] {
        assert!(
            validate_relative_path(ok, &mut budget).is_ok(),
            "valid path unexpectedly rejected: {ok:?}"
        );
    }

    // Symlink / junction markers in manifest or asset metadata rejected.
    let asset = AssetRef::from_bytes(
        "c1",
        AssetKind::AudioPcm,
        "audio/c1.wav",
        b"pcm",
        &mut budget,
    )
    .unwrap();
    let hex_digest = asset
        .to_json_value()
        .as_object()
        .unwrap()
        .get("content_sha256")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    for bad_kind in ["symlink", "junction", "hardlink", "reparse", "device"] {
        let json = format!(
            r#"{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,"assets":[{{"asset_id":"c1","kind":"{bad_kind}","rel_path":"audio/c1.wav","byte_len":3,"content_sha256":"{hex_digest}"}}]}}"#
        );
        assert!(matches!(
            ProjectManifest::from_json_bytes(json.as_bytes(), &mut budget),
            Err(BundleError::PathViolation { .. })
        ));
    }

    let symlink_flag_manifest = format!(
        r#"{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,"is_symlink":true,"assets":[]}}"#
    );
    assert!(matches!(
        ProjectManifest::from_json_bytes(symlink_flag_manifest.as_bytes(), &mut budget),
        Err(BundleError::PathViolation { .. })
    ));

    let symlink_target_asset = format!(
        r#"{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,"assets":[{{"asset_id":"c1","kind":"audio_pcm","rel_path":"audio/c1.wav","byte_len":3,"content_sha256":"{hex_digest}","symlink_target":"/etc/passwd"}}]}}"#
    );
    assert!(matches!(
        ProjectManifest::from_json_bytes(symlink_target_asset.as_bytes(), &mut budget),
        Err(BundleError::PathViolation { .. })
    ));
}

#[test]
fn hostile_json_bounds_duplicate_keys_trailing_garbage_and_non_finite() {
    let mut budget = WorkBudget::new();

    // > MAX_MANIFEST_BYTES rejected before scanning.
    let huge = vec![b' '; MAX_MANIFEST_BYTES + 1];
    assert!(matches!(
        parse_json_budgeted(&huge, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_MANIFEST_BYTES",
            ..
        })
    ));

    // > MAX_JSON_DEPTH rejected iteratively without stack overflow.
    let too_deep = format!(
        "{}0{}",
        "[".repeat(MAX_JSON_DEPTH + 1),
        "]".repeat(MAX_JSON_DEPTH + 1)
    );
    assert!(matches!(
        parse_json_budgeted(too_deep.as_bytes(), &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_JSON_DEPTH",
            ..
        })
    ));
    // Exactly MAX_JSON_DEPTH succeeds.
    let exact_deep = format!(
        "{}0{}",
        "[".repeat(MAX_JSON_DEPTH),
        "]".repeat(MAX_JSON_DEPTH)
    );
    let parsed_deep = parse_json_budgeted(exact_deep.as_bytes(), &mut budget).unwrap();
    let ser_deep = serialize_canonical_json_budgeted(&parsed_deep, &mut budget).unwrap();
    assert_eq!(ser_deep, exact_deep.as_bytes());

    // Serializer also rejects > MAX_JSON_DEPTH.
    let mut nested = JsonValue::Number(JsonNumber::Int(1));
    for _ in 0..=MAX_JSON_DEPTH {
        nested = JsonValue::Array(vec![nested]);
    }
    assert!(matches!(
        serialize_canonical_json_budgeted(&nested, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_JSON_DEPTH",
            ..
        })
    ));

    // Duplicate keys (both top-level and nested).
    assert!(matches!(
        parse_json_budgeted(br#"{"a":1,"a":2}"#, &mut budget),
        Err(BundleError::DuplicateKey { .. })
    ));
    assert!(matches!(
        parse_json_budgeted(br#"{"outer":{"k":1,"k":2}}"#, &mut budget),
        Err(BundleError::DuplicateKey { .. })
    ));

    // Trailing garbage.
    assert!(matches!(
        parse_json_budgeted(br#"{"a":1} trailing"#, &mut budget),
        Err(BundleError::MalformedJson { .. })
    ));
    assert!(matches!(
        parse_json_budgeted(br#"[1,2] 3"#, &mut budget),
        Err(BundleError::MalformedJson { .. })
    ));

    // NaN / Inf / malformed numbers / lone surrogates / trailing commas.
    for bad_json in [
        &b""[..],
        b"   ",
        b"NaN",
        b"Infinity",
        b"-Infinity",
        b"[1, NaN]",
        b"1e500",
        b"01",
        b"+1",
        b".5",
        b"1.",
        b"1e",
        b"[1,]",
        br#"{"a":1,}"#,
        br#""\uD800""#,
        br#""\uDC00""#,
        br#""\uD800\u0041""#,
        b"\"raw\nnewline\"",
    ] {
        assert!(
            parse_json_budgeted(bad_json, &mut budget).is_err(),
            "bad JSON unexpectedly accepted: {:?}",
            String::from_utf8_lossy(bad_json)
        );
    }

    // Serializer rejects NaN/Inf.
    for non_fin in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(serialize_canonical_json_budgeted(
            &JsonValue::Number(JsonNumber::Float(non_fin)),
            &mut budget
        )
        .is_err());
    }

    // Oversized JSON string (> MAX_JSON_STRING_BYTES).
    let huge_str = format!("\"{}\"", "x".repeat(MAX_JSON_STRING_BYTES + 1));
    assert!(matches!(
        parse_json_budgeted(huge_str.as_bytes(), &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_JSON_STRING_BYTES",
            ..
        })
    ));

    // > MAX_ASSETS via manifest check and Warrant op.
    assert!(matches!(
        validate_asset_budget_u64(MAX_ASSETS as u64, 1),
        Err(BundleError::LimitExceeded {
            limit: "MAX_ASSETS",
            ..
        })
    ));
    let mut manifest = ProjectManifest::new("Big", 48_000, EdlFrameRate::Fps30, 1).unwrap();
    for i in 0..MAX_ASSETS {
        manifest.assets.push(
            AssetRef::new(
                format!("a{i:05}"),
                AssetKind::Metadata,
                &format!("meta/f{i:05}.bin"),
                0,
                [0u8; 32],
                &mut budget,
            )
            .unwrap(),
        );
    }
    let extra = AssetRef::new(
        "extra",
        AssetKind::Metadata,
        "meta/extra.bin",
        0,
        [0u8; 32],
        &mut budget,
    )
    .unwrap();
    assert!(matches!(
        manifest.add_asset(extra, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_ASSETS",
            ..
        })
    ));

    // Asset byte verification fails on any mismatch.
    let real_asset = AssetRef::from_bytes(
        "real",
        AssetKind::AudioPcm,
        "audio/real.wav",
        b"hello",
        &mut budget,
    )
    .unwrap();
    assert!(matches!(
        verify_asset_bytes(&real_asset, b"hellx", &mut budget),
        Err(BundleError::ChecksumMismatch { .. })
    ));
    assert!(matches!(
        verify_asset_bytes(&real_asset, b"hello!", &mut budget),
        Err(BundleError::ChecksumMismatch { .. })
    ));
}

#[test]
fn hostile_journal_corruption_truncation_sequence_and_limits() {
    let mut budget = WorkBudget::new();
    let mut journal = AutosaveJournal::new();
    for i in 0..5 {
        journal
            .append(
                JournalOpKind::AddLabel,
                format!("{i}.0\t{}.5\tMark {i}\n", i).into_bytes(),
                &mut budget,
            )
            .unwrap();
    }
    let encoded = journal.encode_bytes(&mut budget).unwrap();

    // Flip 1 byte in the payload of entry 3 (the 4th entry).
    let mut tampered_payload = encoded.clone();
    let last_byte = tampered_payload.len() - 3;
    tampered_payload[last_byte] ^= 0x01;
    assert!(matches!(
        AutosaveJournal::verify_bytes_strict(&tampered_payload, &mut budget),
        Err(BundleError::ChecksumMismatch { seq: 4 })
    ));
    let rec = AutosaveJournal::recover_from_bytes(&tampered_payload, &mut budget).unwrap();
    assert_eq!(rec.entries.len(), 4);
    assert_eq!(rec.stop_reason, RecoveryStopReason::CorruptEntryAt { seq: 4 });

    // Corrupt header magic / version.
    let mut bad_magic = encoded.clone();
    bad_magic[0] = b'X';
    assert!(AutosaveJournal::recover_from_bytes(&bad_magic, &mut budget).is_err());

    // Sequence gap inside frame 2 (offset: 6 header + 2*(81+payload)).
    let mut bad_seq = encoded.clone();
    let e0_len = 81 + journal.entries()[0].payload.len();
    let e1_off = 6 + e0_len;
    bad_seq[e1_off] ^= 0x01; // mutates seq=1 -> 0
    assert!(matches!(
        AutosaveJournal::verify_bytes_strict(&bad_seq, &mut budget),
        Err(BundleError::SequenceError {
            expected: 1,
            actual: 0
        })
    ));
    let rec_seq = AutosaveJournal::recover_from_bytes(&bad_seq, &mut budget).unwrap();
    assert_eq!(rec_seq.entries.len(), 1);
    assert_eq!(
        rec_seq.stop_reason,
        RecoveryStopReason::SequenceErrorAt {
            expected: 1,
            actual: 0
        }
    );

    // > MAX_JOURNAL_ENTRIES guard.
    assert!(matches!(
        validate_journal_step_u64(
            MAX_JOURNAL_ENTRIES as u64,
            MAX_JOURNAL_ENTRIES as u64,
            MAX_JOURNAL_ENTRIES as u64
        ),
        Err(BundleError::LimitExceeded {
            limit: "MAX_JOURNAL_ENTRIES",
            ..
        })
    ));
}

#[test]
fn hostile_edl_and_audacity_interchange_inputs() {
    let mut budget = WorkBudget::new();

    // Malformed EDLs.
    for bad_edl in [
        "001 R1 A1 C 24:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:60:00:00 00:60:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:00:00:24 00:00:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:00:05:00 00:00:04:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:05:00 00:00:04:00\n",
        "001 R1 A1 C 00:00:00;00 00:00:01;00 00:00:00;00 00:00:01;00\n", // ';' in non-drop
        "002 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n001 R1 A1 C 00:00:01:00 00:00:02:00 00:00:01:00 00:00:02:00\n", // decreasing event
        "FCM: DROP FRAME\n001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n", // DF at 24fps
    ] {
        assert!(
            parse_cmx3600_edl(bad_edl, EdlFrameRate::Fps24, &mut budget).is_err(),
            "bad EDL accepted: {bad_edl}"
        );
    }

    // 29.97 DF rejects dropped frames 00:01:00;00 and 00:01:00;01.
    let bad_df = "FCM: DROP FRAME\n001 R1 A1 C 00:01:00;00 00:01:01;00 00:00:00;00 00:00:01;00\n";
    assert!(parse_cmx3600_edl(bad_df, EdlFrameRate::Fps29_97, &mut budget).is_err());

    // Overlong EDL line and > MAX_EDL_BYTES and > MAX_EDL_EVENTS.
    let long_line = format!("TITLE: {}\n", "A".repeat(MAX_EDL_LINE_BYTES + 1));
    assert!(matches!(
        parse_cmx3600_edl(&long_line, EdlFrameRate::Fps24, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_EDL_LINE_BYTES",
            ..
        })
    ));
    let huge_edl = " ".repeat(MAX_EDL_BYTES + 1);
    assert!(matches!(
        parse_cmx3600_edl(&huge_edl, EdlFrameRate::Fps24, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_EDL_BYTES",
            ..
        })
    ));
    assert!(matches!(
        validate_edl_label_bounds_u64(MAX_EDL_EVENTS as u64 + 1, 0),
        Err(BundleError::LimitExceeded {
            limit: "MAX_EDL_EVENTS",
            ..
        })
    ));

    // Malformed Audacity label tracks.
    for bad_lbl in [
        "NaN\t1.0\tA\n",
        "0.0\tInf\tA\n",
        "-0.1\t1.0\tA\n",
        "-0.0\t1.0\tA\n",
        "2.0\t1.0\tInverted\n",
        "2.0\t3.0\tFirst\n1.0\t2.0\tDecreasing\n",
        "0.0\t1.0\tExtra\tTab\n",
        "0.0\t1.0\n",
        "0.0\t1.0\tBad\x00Null\n",
    ] {
        assert!(
            parse_audacity_labels(bad_lbl, &mut budget).is_err(),
            "bad label track accepted: {bad_lbl:?}"
        );
    }

    let huge_lbl_text = format!("0.0\t1.0\t{}\n", "x".repeat(MAX_LABEL_TEXT_BYTES + 1));
    assert!(matches!(
        parse_audacity_labels(&huge_lbl_text, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_LABEL_TEXT_BYTES",
            ..
        })
    ));
    let huge_lbl_file = " ".repeat(MAX_LABEL_BYTES + 1);
    assert!(matches!(
        parse_audacity_labels(&huge_lbl_file, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_LABEL_BYTES",
            ..
        })
    ));
    // Streaming label limit check without pre-allocating 64 MiB of `\n` slices.
    let too_many_labels = "0.0\t1.0\tx\n".repeat(MAX_LABELS + 1);
    assert!(matches!(
        parse_audacity_labels(&too_many_labels, &mut budget),
        Err(BundleError::LimitExceeded {
            limit: "MAX_LABELS",
            ..
        })
    ));
    assert!(AudacityLabel::new(f64::NAN, 1.0, "x").is_err());
    assert!(format_audacity_labels(
        &[AudacityLabel {
            start_sec: 1.0,
            end_sec: 0.5,
            text: "bad".into()
        }],
        &mut budget
    )
    .is_err());
}

#[test]
fn hostile_work_budget_exhaustion_and_non_rollback() {
    // Budget limits capped at MAX_WORK_BUDGET and MAX_ALLOC_BYTES.
    assert!(WorkBudget::with_limits(MAX_WORK_BUDGET + 1, 1024).is_err());
    assert!(WorkBudget::with_limits(1024, MAX_ALLOC_BYTES + 1).is_err());

    // Work exhaustion never rolls back previously spent work.
    let mut tight = WorkBudget::with_limits(5, 1024).unwrap();
    assert!(validate_relative_path("a/b.wav", &mut tight).is_ok()); // charges 1 + 1 = 2 work
    let spent_before = tight.spent_work();
    assert!(spent_before >= 2);
    // Next JSON parse needs more work than remaining -> fails closed, spent never drops.
    let err = parse_json_budgeted(br#"{"a":[1,2,3,4,5,6]}"#, &mut tight);
    assert!(matches!(err, Err(BundleError::WorkBudgetExhausted { .. })));
    assert!(tight.spent_work() >= spent_before);

    // Allocation exhaustion never rolls back previously spent alloc_used.
    let mut tight_alloc = WorkBudget::with_limits(100_000, 64).unwrap();
    assert!(parse_json_budgeted(br#""hello""#, &mut tight_alloc).is_ok());
    let alloc_before = tight_alloc.alloc_used();
    assert!(alloc_before > 0);
    let err_alloc = parse_json_budgeted(format!("\"{}\"", "z".repeat(128)).as_bytes(), &mut tight_alloc);
    assert!(matches!(
        err_alloc,
        Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
    assert_eq!(tight_alloc.alloc_used(), alloc_before);

    // Warrant budget helpers fail closed cleanly.
    assert!(matches!(
        validate_manifest_bytes_u64(0),
        Err(BundleError::InvalidInput { .. })
    ));
    assert!(matches!(
        validate_manifest_bytes_u64(MAX_MANIFEST_BYTES as u64 + 1),
        Err(BundleError::LimitExceeded { .. })
    ));
    assert!(matches!(
        validate_path_bounds_u64(10, 20, 1),
        Err(BundleError::InvalidInput { .. })
    ));
    assert!(matches!(
        verify_chain_step_u64(1, 2, 0, 0),
        Err(BundleError::ChecksumMismatch { seq: 0 })
    ));
    assert!(matches!(
        validate_work_budget_u64(u64::MAX, 1, 100),
        Err(BundleError::WorkBudgetExhausted { .. })
    ));
    assert!(matches!(
        validate_alloc_budget_u64(100, 1, 100),
        Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
}

#[test]
fn regression_finding1_upfront_clone_and_incremental_alloc_charging() {
    let mut build_budget = WorkBudget::new();
    let mut big = ProjectManifest::new("BigClone", 48_000, EdlFrameRate::Fps30, 8).unwrap();
    for i in 0..256 {
        let a = AssetRef::from_bytes(
            format!("asset_{i:04}"),
            AssetKind::AudioPcm,
            &format!("audio/takes/take_{i:04}.wav"),
            b"pcm",
            &mut build_budget,
        )
        .unwrap();
        big.add_asset(a, &mut build_budget).unwrap();
    }
    for i in 0..128 {
        big.labels
            .push(AudacityLabel::new(i as f64, (i + 1) as f64, "label".repeat(64)).unwrap());
    }

    // replay_manifest without leading CheckpointManifest charges base clone upfront.
    let mut tiny_replay = WorkBudget::with_limits(100, 512).unwrap();
    let res = AutosaveJournal::replay_manifest(&big, &[], &mut tiny_replay);
    assert!(matches!(
        res,
        Err(BundleError::WorkBudgetExhausted { .. })
            | Err(BundleError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                ..
            })
    ));

    // to_canonical_json_bytes charges asset refs + incremental chunks upfront.
    let mut tiny_ser = WorkBudget::with_limits(100_000, 256).unwrap();
    assert!(matches!(
        big.to_canonical_json_bytes(&mut tiny_ser),
        Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));

    // add_asset and remove_asset charge storage alloc / O(N) shift work.
    let extra = AssetRef::from_bytes(
        "asset_0000_new",
        AssetKind::AudioPcm,
        "audio/new.wav",
        b"pcm",
        &mut build_budget,
    )
    .unwrap();
    let mut tight_add = WorkBudget::with_limits(10_000, 16).unwrap();
    assert!(matches!(
        big.add_asset(extra, &mut tight_add),
        Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
    let mut tight_rm = WorkBudget::with_limits(2, 10_000).unwrap();
    assert!(matches!(
        big.remove_asset("asset_0000", &mut tight_rm),
        Err(BundleError::WorkBudgetExhausted { .. })
    ));

    // format_cmx3600_edl and format_audacity_labels charge incrementally before growing String.
    let mut tight_lbl = WorkBudget::with_limits(10_000, 500).unwrap();
    assert!(matches!(
        format_audacity_labels(&big.labels, &mut tight_lbl),
        Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
    assert!(tight_lbl.alloc_used() > 0 && tight_lbl.alloc_used() <= 500);
}

#[test]
fn regression_finding2_edl_format_injection_smpte_and_audacity_ftz() {
    use audio_project_bundle::{
        format_cmx3600_edl, validate_project_name, EdlDocument, EdlEditType, EdlEvent, Timecode,
        SUBNORMAL_THRESHOLD,
    };

    let mut budget = WorkBudget::new();
    let valid_tc = Timecode::new(0, 0, 0, 0, EdlFrameRate::Fps24, false).unwrap();
    let valid_out = Timecode::new(0, 0, 5, 0, EdlFrameRate::Fps24, false).unwrap();

    // CWE-116: newline/whitespace/control injection in reel, track, or invalid edit/timecode rejected.
    let injected_reel = EdlDocument {
        title: "SAFE".into(),
        frame_rate: EdlFrameRate::Fps24,
        drop_frame: false,
        events: vec![EdlEvent {
            event_num: 1,
            reel: "R1\n002 INJECTED A1 C 00:00:00:00 00:00:05:00 00:00:00:00 00:00:05:00".into(),
            track: "A1".into(),
            edit_type: EdlEditType::Cut,
            transition_frames: 0,
            src_in: valid_tc,
            src_out: valid_out,
            rec_in: valid_tc,
            rec_out: valid_out,
            clip_name: None,
            comment: None,
        }],
    };
    assert!(matches!(
        format_cmx3600_edl(&injected_reel, &mut budget),
        Err(BundleError::MalformedExchange { .. })
    ));

    // Invalid SMPTE timecode (frames=29 at 24fps) rejected by format_cmx3600_edl.
    let bad_tc_doc = EdlDocument {
        title: "BAD_TC".into(),
        frame_rate: EdlFrameRate::Fps24,
        drop_frame: false,
        events: vec![EdlEvent {
            event_num: 1,
            reel: "R1".into(),
            track: "A1".into(),
            edit_type: EdlEditType::Cut,
            transition_frames: 0,
            src_in: valid_tc,
            src_out: Timecode {
                hours: 0,
                minutes: 0,
                seconds: 1,
                frames: 29,
            },
            rec_in: valid_tc,
            rec_out: valid_out,
            clip_name: None,
            comment: None,
        }],
    };
    assert!(matches!(
        format_cmx3600_edl(&bad_tc_doc, &mut budget),
        Err(BundleError::MalformedExchange { .. })
    ));

    // Cut with non-zero transition_frames or event_num > 999_999 rejected.
    let bad_cut = EdlDocument {
        title: "BAD_CUT".into(),
        frame_rate: EdlFrameRate::Fps24,
        drop_frame: false,
        events: vec![EdlEvent {
            event_num: 1_000_000,
            reel: "R1".into(),
            track: "A1".into(),
            edit_type: EdlEditType::Cut,
            transition_frames: 0,
            src_in: valid_tc,
            src_out: valid_out,
            rec_in: valid_tc,
            rec_out: valid_out,
            clip_name: None,
            comment: None,
        }],
    };
    assert!(format_cmx3600_edl(&bad_cut, &mut budget).is_err());

    // Audacity subnormal FTZ timestamps flushed to 0.0 and long finite token roundtrips cleanly.
    let sub_lbl = AudacityLabel::new(1.0e-35, SUBNORMAL_THRESHOLD * 0.5, "tiny").unwrap();
    assert_eq!(sub_lbl.start_sec, 0.0);
    assert_eq!(sub_lbl.end_sec, 0.0);
    let formatted = format_audacity_labels(std::slice::from_ref(&sub_lbl), &mut budget).unwrap();
    let reparsed = parse_audacity_labels(&formatted, &mut budget).unwrap();
    assert_eq!(reparsed, vec![sub_lbl]);

    // > 64-char valid f64 decimal token (e.g. 1e-30 expanded or 120-char decimal) parses cleanly.
    let long_num = format!("0.{}1", "0".repeat(80));
    let long_line = format!("{long_num}\t1.0\tlong_tok\n");
    let parsed_long = parse_audacity_labels(&long_line, &mut budget).unwrap();
    assert_eq!(parsed_long[0].start_sec, 0.0);

    // Silence unused import if validate_project_name tested in finding 4.
    let _ = validate_project_name("ok");
}

#[test]
fn regression_finding3_fail_closed_json_types_asset_binding_and_crc32c() {
    let mut budget = WorkBudget::new();
    let asset = AssetRef::from_bytes("c1", AssetKind::AudioPcm, "audio/c1.wav", b"pcm", &mut budget)
        .unwrap();
    let mut manifest = ProjectManifest::new("Orig", 48_000, EdlFrameRate::Fps24, 2).unwrap();
    manifest.add_asset(asset.clone(), &mut budget).unwrap();
    let valid_json = String::from_utf8(manifest.to_canonical_json_bytes(&mut budget).unwrap()).unwrap();

    // 3a: non-string frame_rate rejected (never defaulted silently to Fps30).
    let bad_fr = valid_json.replace("\"frame_rate\":\"24\"", "\"frame_rate\":[1,2,3]");
    assert!(matches!(
        ProjectManifest::from_json_bytes(bad_fr.as_bytes(), &mut budget),
        Err(BundleError::InvalidInput {
            field: "frame_rate",
            ..
        })
    ));

    // is_symlink:false or non-bool is_symlink rejected with PathViolation.
    let symlink_false = valid_json.replace("\"tracks_count\":2", "\"is_symlink\":false,\"tracks_count\":2");
    assert!(matches!(
        ProjectManifest::from_json_bytes(symlink_false.as_bytes(), &mut budget),
        Err(BundleError::PathViolation { .. })
    ));

    // 3b: missing binding_sha256 rejected in AssetRef::from_json_value; mutated AssetRef rejected in add_asset & to_canonical_json_bytes.
    let content_hex = asset
        .to_json_value()
        .as_object()
        .unwrap()
        .get("content_sha256")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let no_bind = format!(
        r#"{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,"assets":[{{"asset_id":"c1","kind":"audio_pcm","rel_path":"audio/c1.wav","byte_len":3,"content_sha256":"{content_hex}"}}]}}"#
    );
    assert!(matches!(
        ProjectManifest::from_json_bytes(no_bind.as_bytes(), &mut budget),
        Err(BundleError::InvalidInput {
            field: "binding_sha256",
            ..
        })
    ));

    let mut mutated_asset = asset;
    mutated_asset.byte_len = 999_999;
    let mut m2 = ProjectManifest::new("Mut", 48_000, EdlFrameRate::Fps24, 1).unwrap();
    assert!(matches!(
        m2.add_asset(mutated_asset.clone(), &mut budget),
        Err(BundleError::ChecksumMismatch { .. })
    ));
    m2.assets.push(mutated_asset);
    assert!(matches!(
        m2.to_canonical_json_bytes(&mut budget),
        Err(BundleError::ChecksumMismatch { .. })
    ));

    // 3c & 3d: UpdateMetadata type confusion / empty {} rejected; tampered frame_crc32c rejected in replay_manifest & encode_bytes.
    let mut j_empty = AutosaveJournal::new();
    j_empty
        .append(JournalOpKind::UpdateMetadata, b"{}".to_vec(), &mut budget)
        .unwrap();
    assert!(AutosaveJournal::replay_manifest(&manifest, j_empty.entries(), &mut budget).is_err());

    let mut j_bad_type = AutosaveJournal::new();
    j_bad_type
        .append(
            JournalOpKind::UpdateMetadata,
            br#"{"project_name":12345,"tracks_count":-999}"#.to_vec(),
            &mut budget,
        )
        .unwrap();
    assert!(AutosaveJournal::replay_manifest(&manifest, j_bad_type.entries(), &mut budget).is_err());

    let mut j_ok = AutosaveJournal::new();
    j_ok.append(JournalOpKind::AddLabel, b"0.0\t1.0\tA\n".to_vec(), &mut budget)
        .unwrap();
    let mut bad_entries = j_ok.entries().to_vec();
    bad_entries[0].frame_crc32c ^= 0xDEAD_BEEF;
    assert!(matches!(
        AutosaveJournal::replay_manifest(&manifest, &bad_entries, &mut budget),
        Err(BundleError::ChecksumMismatch { seq: 0 })
    ));
}

#[test]
fn regression_finding4_windows_device_aliases_and_unicode_bidi() {
    use audio_project_bundle::{format_cmx3600_edl, validate_project_name, EdlDocument};

    let mut budget = WorkBudget::new();
    for alias in [
        "CONIN$",
        "CONOUT$.txt",
        "audio/CLOCK$",
        "audio/COM\u{00B9}.wav",
        "audio/LPT\u{00B2}.txt",
        "audio/com\u{00B3}",
        "audio/lpt\u{00B9}.flac",
        "audio/take_\u{202E}vaw.exe",
        "audio/\u{FEFF}clip.wav",
        "audio/clip\u{200B}.wav",
        "audio/soft\u{00AD}hyphen.wav",
    ] {
        assert!(
            matches!(
                validate_relative_path(alias, &mut budget),
                Err(BundleError::PathViolation { .. })
            ),
            "device/BIDI path unexpectedly accepted: {alias:?}"
        );
    }

    assert!(validate_project_name("Proj\u{202E}exe").is_err());
    assert!(AudacityLabel::new(0.0, 1.0, "lbl\u{200B}").is_err());
    let bad_edl_doc = EdlDocument {
        title: "TITLE\u{FEFF}".into(),
        frame_rate: EdlFrameRate::Fps24,
        drop_frame: false,
        events: vec![],
    };
    assert!(format_cmx3600_edl(&bad_edl_doc, &mut budget).is_err());
}
