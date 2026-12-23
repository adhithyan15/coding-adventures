//! VER08b runtime capability conformance for `audio-project-bundle`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use audio_project_bundle::{
    format_audacity_labels, format_cmx3600_edl, parse_audacity_labels, parse_cmx3600_edl,
    sha256_hex, validate_alloc_budget_u64, validate_asset_budget_u64,
    validate_edl_label_bounds_u64, validate_journal_step_u64, validate_manifest_bytes_u64,
    validate_path_bounds_u64, validate_relative_path, validate_work_budget_u64,
    verify_asset_bytes, verify_chain_step_u64, AssetKind, AssetRef, AutosaveJournal,
    EdlFrameRate, JournalOpKind, ProjectManifest, WorkBudget,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    Box::new(|| {
        let mut checks = Vec::new();

        checks.push(check(
            "warrant integer ops valid & hostile",
            validate_manifest_bytes_u64(4096).is_ok()
                && validate_manifest_bytes_u64(0).is_err()
                && validate_asset_budget_u64(10, 2)
                    .map(|a| a.assets == 12)
                    .unwrap_or(false)
                && validate_journal_step_u64(5, 5, 5)
                    .map(|j| j.next_seq == 6)
                    .unwrap_or(false)
                && verify_chain_step_u64(99, 99, 4, 4)
                    .map(|c| c.next_seq == 5)
                    .unwrap_or(false)
                && validate_path_bounds_u64(12, 2, 8).is_ok()
                && validate_work_budget_u64(10, 5, 100)
                    .map(|b| b.remaining == 85)
                    .unwrap_or(false)
                && validate_alloc_budget_u64(10, 5, 100)
                    .map(|b| b.remaining == 85)
                    .unwrap_or(false)
                && validate_edl_label_bounds_u64(4, 12) == Ok((4, 12)),
        ));

        let mut budget = WorkBudget::new();
        let clip_bytes = b"RIFF_AUDIO_PAYLOAD_SAMPLE";
        let asset = AssetRef::from_bytes(
            "take_01",
            AssetKind::AudioPcm,
            "audio/takes/take_01.wav",
            clip_bytes,
            &mut budget,
        );
        let asset_ok = asset
            .as_ref()
            .map(|a| verify_asset_bytes(a, clip_bytes, &mut budget).is_ok())
            .unwrap_or(false);

        let path_ok = validate_relative_path("../evil.wav", &mut budget).is_err()
            && validate_relative_path("audio/CON.wav", &mut budget).is_err()
            && validate_relative_path("audio/clean_01.wav", &mut budget).is_ok();

        let manifest_ok = if let Ok(a) = asset {
            let mut m =
                ProjectManifest::new("Runtime Cap Bundle", 48_000, EdlFrameRate::Fps24, 2).unwrap();
            let added = m.add_asset(a, &mut budget).is_ok();
            let json = m.to_canonical_json_bytes(&mut budget);
            let reparsed = json
                .as_ref()
                .ok()
                .and_then(|b| ProjectManifest::from_json_bytes(b, &mut budget).ok());
            added && reparsed.as_ref() == Some(&m)
        } else {
            false
        };

        let mut journal = AutosaveJournal::new();
        let j_ok = journal
            .append(JournalOpKind::AddLabel, b"0.0\t1.0\tIntro\n".to_vec(), &mut budget)
            .is_ok()
            && journal
                .encode_bytes(&mut budget)
                .and_then(|b| AutosaveJournal::verify_bytes_strict(&b, &mut budget))
                .is_ok();

        let edl_txt = "TITLE: CAP\nFCM: NON-DROP FRAME\n001  R1 A1 C 00:00:00:00 00:00:02:00 01:00:00:00 01:00:02:00\n";
        let interchange_ok = parse_cmx3600_edl(edl_txt, EdlFrameRate::Fps24, &mut budget)
            .and_then(|e| format_cmx3600_edl(&e, &mut budget))
            .is_ok()
            && parse_audacity_labels("0.0\t1.0\tA\n", &mut budget)
                .and_then(|l| format_audacity_labels(&l, &mut budget))
                .is_ok()
            && sha256_hex(b"abc")
                == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

        checks.push(check(
            "bundle manifest, path containment, journal & interchange lifecycle",
            asset_ok && path_ok && manifest_ok && j_ok && interchange_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-project-bundle",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
