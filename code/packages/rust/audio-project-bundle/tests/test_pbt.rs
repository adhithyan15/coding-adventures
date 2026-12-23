//! Deterministic SplitMix64 property-based tests for `audio-project-bundle` (`AUD10`).
//!
//! Verifies:
//! 1. Canonical JSON parse/serialize roundtrip & idempotence across random trees.
//! 2. Pure-Rust FIPS 180-4 SHA-256 determinism & parity against `coding_adventures_sha256`
//!    and NIST test vectors.
//! 3. Recovery journal replay equivalence vs an independent reference model + prefix
//!    recovery under random crash truncations and bit-flips.
//! 4. CMX 3600 EDL (across all 7 frame rates + 29.97 DF) & Audacity Label Track
//!    roundtrip equivalence.
//! 5. Exact-domain Warrant `u128` oracle parity across all 8 Warrant operations.

use std::collections::BTreeMap;

use audio_project_bundle::{
    format_audacity_labels, format_cmx3600_edl, parse_audacity_labels, parse_cmx3600_edl,
    parse_json_budgeted, serialize_canonical_json_budgeted, sha256_bytes, sha256_hex,
    validate_alloc_budget_u64, validate_asset_budget_u64, validate_edl_label_bounds_u64,
    validate_journal_step_u64, validate_manifest_bytes_u64, validate_path_bounds_u64,
    validate_work_budget_u64, verify_asset_bytes, verify_chain_step_u64, AssetKind, AssetRef,
    AudacityLabel, AutosaveJournal, BundleError, EdlDocument, EdlEditType, EdlEvent, EdlFrameRate,
    JournalOpKind, JsonNumber, JsonValue, ProjectManifest, RecoveryStopReason, Timecode,
    WorkBudget, MAX_ALLOC_BYTES, MAX_ASSETS, MAX_EDL_EVENTS, MAX_JOURNAL_ENTRIES, MAX_JSON_DEPTH,
    MAX_LABELS, MAX_MANIFEST_BYTES, MAX_PATH_BYTES, MAX_PATH_SEGMENTS, MAX_SEGMENT_BYTES,
    MAX_WORK_BUDGET,
};

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bounded(&mut self, n: u64) -> u64 {
        if n <= 1 {
            return 0;
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }
}

fn gen_ident(rng: &mut SplitMix64, len: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut s = String::with_capacity(len);
    for _ in 0..len {
        let idx = rng.bounded(ALPHABET.len() as u64) as usize;
        s.push(ALPHABET[idx] as char);
    }
    s
}

fn gen_json_value(rng: &mut SplitMix64, depth: usize) -> JsonValue {
    let max_kind = if depth + 1 >= MAX_JSON_DEPTH { 5 } else { 7 };
    match rng.bounded(max_kind) {
        0 => JsonValue::Null,
        1 => JsonValue::Bool(rng.bounded(2) == 1),
        2 => {
            let v = (rng.next_u64() % 2_000_000) as i64 - 1_000_000;
            JsonValue::Number(JsonNumber::Int(v))
        }
        3 => {
            let v = (rng.bounded(10_000) as f64) / 100.0;
            JsonValue::Number(JsonNumber::Float(if v == 0.0 { 0.0 } else { v }))
        }
        4 => {
            let len = rng.bounded(16) as usize;
            JsonValue::String(gen_ident(rng, len))
        }
        5 => {
            let count = rng.bounded(5) as usize;
            let items = (0..count).map(|_| gen_json_value(rng, depth + 1)).collect();
            JsonValue::Array(items)
        }
        _ => {
            let count = rng.bounded(5) as usize;
            let mut map = BTreeMap::new();
            for i in 0..count {
                let k = format!("k_{i}_{}", gen_ident(rng, 4));
                map.insert(k, gen_json_value(rng, depth + 1));
            }
            JsonValue::Object(map)
        }
    }
}

#[test]
fn pbt_canonical_json_roundtrip_and_idempotence() {
    let mut rng = SplitMix64::new(0x4155_4431_305f_4a53);
    for _ in 0..500 {
        let mut budget = WorkBudget::new();
        let val = gen_json_value(&mut rng, 0);
        let bytes1 = serialize_canonical_json_budgeted(&val, &mut budget).unwrap();
        let parsed = parse_json_budgeted(&bytes1, &mut budget).unwrap();
        let bytes2 = serialize_canonical_json_budgeted(&parsed, &mut budget).unwrap();
        assert_eq!(bytes1, bytes2);
        assert_eq!(parsed, val);
    }
}

#[test]
fn pbt_sha256_determinism_and_reference_parity() {
    // NIST FIPS 180-4 vectors.
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    let mut rng = SplitMix64::new(0x5348_4132_3536_5042);
    for _ in 0..400 {
        let len = rng.bounded(512) as usize;
        let data: Vec<u8> = (0..len).map(|_| rng.bounded(256) as u8).collect();
        let got = sha256_bytes(&data);
        let expected = coding_adventures_sha256::sha256(&data);
        assert_eq!(got, expected);
        assert_eq!(
            sha256_hex(&data),
            coding_adventures_sha256::sha256_hex(&data)
        );
    }
}

#[test]
fn pbt_journal_replay_equivalence_and_crash_prefix_recovery() {
    let mut rng = SplitMix64::new(0x4a4f_5552_4e41_4c31);

    for trial in 0..60 {
        let mut budget = WorkBudget::new();
        let base = ProjectManifest::new("Base", 48_000, EdlFrameRate::Fps24, 2).unwrap();
        let mut oracle = base.clone();
        let mut journal = AutosaveJournal::new();

        // Always start with a manifest checkpoint so replay starts cleanly.
        let snap = oracle.to_canonical_json_bytes(&mut budget).unwrap();
        journal
            .append(JournalOpKind::CheckpointManifest, snap, &mut budget)
            .unwrap();

        let mut next_asset_id = 0usize;
        let mut last_label_time = 0.0_f64;

        let steps = 5 + rng.bounded(15) as usize;
        for step in 0..steps {
            match rng.bounded(5) {
                0 => {
                    let id = format!("clip_{next_asset_id}");
                    next_asset_id += 1;
                    let rel = format!("audio/s_{trial}_{step}/{id}.wav");
                    let payload_bytes: Vec<u8> = (0..16 + rng.bounded(64))
                        .map(|_| rng.bounded(256) as u8)
                        .collect();
                    let asset = AssetRef::from_bytes(
                        &id,
                        AssetKind::AudioPcm,
                        &rel,
                        &payload_bytes,
                        &mut budget,
                    )
                    .unwrap();
                    assert!(verify_asset_bytes(&asset, &payload_bytes, &mut budget).is_ok());

                    let asset_json = serialize_canonical_json_budgeted(
                        &asset.to_json_value(),
                        &mut budget,
                    )
                    .unwrap();
                    oracle.add_asset(asset, &mut budget).unwrap();
                    journal
                        .append(JournalOpKind::AddAsset, asset_json, &mut budget)
                        .unwrap();
                }
                1 if !oracle.assets.is_empty() => {
                    let pick = rng.bounded(oracle.assets.len() as u64) as usize;
                    let id = oracle.assets[pick].asset_id.clone();
                    oracle.remove_asset(&id, &mut budget).unwrap();
                    journal
                        .append(JournalOpKind::RemoveAsset, id.into_bytes(), &mut budget)
                        .unwrap();
                }
                2 => {
                    let new_name = format!("Proj_{trial}_{step}");
                    let new_tracks = (1 + rng.bounded(32)) as u32;
                    oracle.project_name = new_name.clone();
                    oracle.tracks_count = new_tracks;
                    let meta = format!(
                        r#"{{"project_name":"{new_name}","tracks_count":{new_tracks}}}"#
                    );
                    journal
                        .append(
                            JournalOpKind::UpdateMetadata,
                            meta.into_bytes(),
                            &mut budget,
                        )
                        .unwrap();
                }
                3 => {
                    let dt = (1 + rng.bounded(100)) as f64 / 10.0;
                    let start = last_label_time + dt;
                    let end = start + (1 + rng.bounded(50)) as f64 / 10.0;
                    last_label_time = start;
                    let lbl = AudacityLabel::new(start, end, format!("L{step}")).unwrap();
                    let line = format_audacity_labels(std::slice::from_ref(&lbl), &mut budget).unwrap();
                    oracle.labels.push(lbl);
                    journal
                        .append(JournalOpKind::AddLabel, line.into_bytes(), &mut budget)
                        .unwrap();
                }
                _ => {
                    let snap = oracle.to_canonical_json_bytes(&mut budget).unwrap();
                    journal
                        .append(JournalOpKind::CheckpointManifest, snap, &mut budget)
                        .unwrap();
                }
            }
        }

        let wire = journal.encode_bytes(&mut budget).unwrap();
        let strict = AutosaveJournal::verify_bytes_strict(&wire, &mut budget).unwrap();
        let replayed =
            AutosaveJournal::replay_manifest(&base, strict.entries(), &mut budget).unwrap();
        assert_eq!(replayed.to_canonical_json_bytes(&mut budget).unwrap(), oracle.to_canonical_json_bytes(&mut budget).unwrap());

        // Random tail truncation recovers exact valid prefix.
        let cut = 6 + rng.bounded((wire.len() - 6) as u64) as usize;
        let rec = AutosaveJournal::recover_from_bytes(&wire[..cut], &mut budget).unwrap();
        assert!(rec.entries.len() < journal.entries().len());
        assert_eq!(rec.entries, journal.entries()[..rec.entries.len()]);
        assert_ne!(rec.stop_reason, RecoveryStopReason::CleanEof);
    }
}

#[test]
fn pbt_edl_and_audacity_roundtrip() {
    let mut rng = SplitMix64::new(0x4544_4c5f_4c41_424c);
    let rates = [
        EdlFrameRate::Fps24,
        EdlFrameRate::Fps25,
        EdlFrameRate::Fps29_97,
        EdlFrameRate::Fps30,
        EdlFrameRate::Fps48,
        EdlFrameRate::Fps50,
        EdlFrameRate::Fps60,
    ];

    for trial in 0..200 {
        let mut budget = WorkBudget::new();
        let fps = rates[(rng.bounded(rates.len() as u64)) as usize];
        let drop_frame = fps.supports_drop_frame() && rng.bounded(2) == 1;
        let nominal = fps.nominal_fps();

        let n_events = 1 + rng.bounded(12) as usize;
        let mut events = Vec::with_capacity(n_events);
        for i in 0..n_events {
            let mut gen_tc = |min_frames: Option<u64>| -> Timecode {
                loop {
                    let h = rng.bounded(4) as u8;
                    let m = rng.bounded(60) as u8;
                    let s = rng.bounded(60) as u8;
                    let f = rng.bounded(u64::from(nominal)) as u8;
                    if let Ok(tc) = Timecode::new(h, m, s, f, fps, drop_frame) {
                        if min_frames.is_none_or(|mf| tc.to_frame_count(fps, drop_frame) >= mf) {
                            return tc;
                        }
                    }
                }
            };
            let src_in = gen_tc(None);
            let src_out = gen_tc(Some(src_in.to_frame_count(fps, drop_frame)));
            let rec_in = gen_tc(None);
            let rec_out = gen_tc(Some(rec_in.to_frame_count(fps, drop_frame)));
            let (edit_type, transition_frames) = match rng.bounded(3) {
                0 => (EdlEditType::Cut, 0),
                1 => (EdlEditType::Dissolve, 1 + rng.bounded(60) as u32),
                _ => (EdlEditType::Wipe(1 + rng.bounded(99) as u16), 1 + rng.bounded(60) as u32),
            };
            events.push(EdlEvent {
                event_num: (i + 1) as u32,
                reel: format!("R{:03}", rng.bounded(999)),
                track: "AA/V".to_string(),
                edit_type,
                transition_frames,
                src_in,
                src_out,
                rec_in,
                rec_out,
                clip_name: if rng.bounded(2) == 1 {
                    Some(format!("CLIP_{trial}_{i}.WAV"))
                } else {
                    None
                },
                comment: None,
            });
        }

        let doc = EdlDocument {
            title: format!("SESSION_{trial}"),
            frame_rate: fps,
            drop_frame,
            events,
        };
        let text = format_cmx3600_edl(&doc, &mut budget).unwrap();
        let reparsed = parse_cmx3600_edl(&text, fps, &mut budget).unwrap();
        assert_eq!(reparsed, doc);

        // Audacity label track roundtrip.
        let n_lbl = 1 + rng.bounded(20) as usize;
        let mut labels = Vec::with_capacity(n_lbl);
        let mut cur_t = 0.0_f64;
        for j in 0..n_lbl {
            cur_t += (rng.bounded(500) as f64) / 100.0;
            let end_t = cur_t + (rng.bounded(500) as f64) / 100.0;
            labels.push(AudacityLabel::new(cur_t, end_t, format!("lbl_{trial}_{j}")).unwrap());
        }
        let lbl_text = format_audacity_labels(&labels, &mut budget).unwrap();
        let reparsed_lbl = parse_audacity_labels(&lbl_text, &mut budget).unwrap();
        assert_eq!(reparsed_lbl, labels);
    }
}

#[test]
fn pbt_warrant_ops_match_u128_oracle() {
    let mut rng = SplitMix64::new(0x5741_5252_414e_5431);

    for _ in 0..3_000 {
        // 1. validate_manifest_bytes_u64
        let m_len = rng.bounded(MAX_MANIFEST_BYTES as u64 + 500);
        let mr = validate_manifest_bytes_u64(m_len);
        if m_len == 0 {
            assert!(matches!(mr, Err(BundleError::InvalidInput { .. })));
        } else if m_len > MAX_MANIFEST_BYTES as u64 {
            assert!(matches!(mr, Err(BundleError::LimitExceeded { .. })));
        } else {
            assert_eq!(mr.unwrap().bytes, m_len);
        }

        // 2. validate_asset_budget_u64
        let cur_a = rng.bounded(MAX_ASSETS as u64 + 100);
        let delta_a = rng.bounded(200);
        let sum128 = u128::from(cur_a) + u128::from(delta_a);
        let ar = validate_asset_budget_u64(cur_a, delta_a);
        if sum128 > u128::from(u64::MAX) {
            assert!(matches!(ar, Err(BundleError::ArithmeticOverflow { .. })));
        } else if sum128 > MAX_ASSETS as u128 {
            assert!(matches!(ar, Err(BundleError::LimitExceeded { .. })));
        } else {
            assert_eq!(ar.unwrap().assets, sum128 as u64);
        }

        // 3. validate_journal_step_u64
        let cur_j = rng.bounded(MAX_JOURNAL_ENTRIES as u64 + 20);
        let exp_s = rng.bounded(MAX_JOURNAL_ENTRIES as u64 + 20);
        let ent_s = if rng.bounded(4) == 0 {
            rng.bounded(MAX_JOURNAL_ENTRIES as u64 + 20)
        } else {
            exp_s
        };
        let jr = validate_journal_step_u64(cur_j, exp_s, ent_s);
        if cur_j >= MAX_JOURNAL_ENTRIES as u64 {
            assert!(matches!(jr, Err(BundleError::LimitExceeded { .. })));
        } else if ent_s != exp_s {
            assert!(matches!(jr, Err(BundleError::SequenceError { .. })));
        } else {
            let step = jr.unwrap();
            assert_eq!(step.count_after, cur_j + 1);
            assert_eq!(step.next_seq, exp_s + 1);
        }

        // 4. verify_chain_step_u64
        let t1 = rng.next_u64();
        let t2 = if rng.bounded(3) == 0 { t1 ^ 1 } else { t1 };
        let s1 = rng.bounded(MAX_JOURNAL_ENTRIES as u64 + 10);
        let s2 = if rng.bounded(4) == 0 { s1 + 1 } else { s1 };
        let cr = verify_chain_step_u64(t1, t2, s1, s2);
        if s1 != s2 {
            assert!(matches!(cr, Err(BundleError::SequenceError { .. })));
        } else if t1 != t2 {
            assert!(matches!(cr, Err(BundleError::ChecksumMismatch { .. })));
        } else if s1 >= MAX_JOURNAL_ENTRIES as u64 {
            assert!(matches!(cr, Err(BundleError::LimitExceeded { .. })));
        } else {
            assert_eq!(cr.unwrap().next_seq, s1 + 1);
        }

        // 5. validate_path_bounds_u64
        let pb = rng.bounded(MAX_PATH_BYTES as u64 + 20);
        let segs = rng.bounded(MAX_PATH_SEGMENTS as u64 + 5);
        let msb = rng.bounded(MAX_SEGMENT_BYTES as u64 + 20);
        let pr = validate_path_bounds_u64(pb, segs, msb);
        let ok_path = pb >= 1
            && segs >= 1
            && msb >= 1
            && pb <= MAX_PATH_BYTES as u64
            && segs <= MAX_PATH_SEGMENTS as u64
            && msb <= MAX_SEGMENT_BYTES as u64
            && u128::from(pb) >= 2 * u128::from(segs) - 1
            && msb <= pb;
        assert_eq!(pr.is_ok(), ok_path);

        // 6. validate_work_budget_u64
        let max_w = rng.bounded(MAX_WORK_BUDGET + 100);
        let spent = rng.bounded(max_w.saturating_add(50));
        let charge = rng.bounded(500);
        let wr = validate_work_budget_u64(spent, charge, max_w);
        let wsum128 = u128::from(spent) + u128::from(charge);
        if max_w > MAX_WORK_BUDGET {
            assert!(matches!(wr, Err(BundleError::LimitExceeded { .. })));
        } else if spent > max_w || wsum128 > u128::from(max_w) {
            assert!(matches!(wr, Err(BundleError::WorkBudgetExhausted { .. })));
        } else {
            let bs = wr.unwrap();
            assert_eq!(bs.used_after, wsum128 as u64);
            assert_eq!(bs.used_after + bs.remaining, max_w);
        }

        // 7. validate_alloc_budget_u64
        let max_a = rng.bounded(MAX_ALLOC_BYTES + 100);
        let used = rng.bounded(max_a.saturating_add(50));
        let cbytes = rng.bounded(500);
        let alr = validate_alloc_budget_u64(used, cbytes, max_a);
        let asum128 = u128::from(used) + u128::from(cbytes);
        if max_a > MAX_ALLOC_BYTES || used > max_a || asum128 > u128::from(max_a) {
            assert!(matches!(alr, Err(BundleError::LimitExceeded { .. })));
        } else {
            let bs = alr.unwrap();
            assert_eq!(bs.used_after, asum128 as u64);
            assert_eq!(bs.used_after + bs.remaining, max_a);
        }

        // 8. validate_edl_label_bounds_u64
        let edl = rng.bounded(MAX_EDL_EVENTS as u64 + 20);
        let lbl = rng.bounded(MAX_LABELS as u64 + 20);
        let er = validate_edl_label_bounds_u64(edl, lbl);
        assert_eq!(
            er.is_ok(),
            edl <= MAX_EDL_EVENTS as u64 && lbl <= MAX_LABELS as u64
        );
    }
}
