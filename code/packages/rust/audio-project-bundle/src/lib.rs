//! # Audio Project Bundle, Path Containment, Recovery Journal & Interchange (`AUD10`)
//!
//! `audio-project-bundle` provides a pure, headless, self-contained,
//! `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, `"capabilities": []`,
//! zero-regex (`CWE-1333`) project bundle layer operating strictly in memory:
//!
//! - **Canonical JSON Project Manifest (`json`, `manifest`)**: Bounded iterative
//!   RFC 8259 parser/serializer (`MAX_JSON_DEPTH = 32`, `MAX_MANIFEST_BYTES = 16 MiB`,
//!   `MAX_ASSETS = 16_384`), rejecting duplicate keys, trailing garbage, `NaN`/`Inf`,
//!   unknown fields, and symlink/junction bundle metadata.
//! - **SHA-256 Content-Addressed Clip References (`checksum`, `manifest`)**:
//!   Pure-Rust FIPS 180-4 SHA-256 and Castagnoli CRC32C binding `asset_id`,
//!   `byte_len`, `rel_path`, and `content_sha256`.
//! - **Strict Relative Path Containment (`path`, `CWE-22`)**: Rejects `..`, `.`,
//!   leading/trailing `/`, backslashes and UNC paths, Windows drive letters,
//!   NTFS Alternate Data Streams (`:`), Windows reserved device names (`CON`,
//!   `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`), NUL/control characters, and
//!   trailing dots/spaces.
//! - **Checksummed Recovery Journal (`journal`)**: Monotonic sequence numbers
//!   (`<= MAX_JOURNAL_ENTRIES = 65_536`) with SHA-256 + CRC32C entry chaining and
//!   deterministic prefix recovery up to the last intact entry.
//! - **CMX 3600 EDL & Audacity Label Track Interchange (`interchange`)**:
//!   Linear-time zero-regex parsers and formatters with validated SMPTE
//!   timecodes (`24/25/29.97/30/48/50/60` fps) and finite non-decreasing labels.
//! - **Explicit Non-Rollback `WorkBudget` (`budget`)**: Direct `&mut WorkBudget`
//!   charging and cumulative `MAX_ALLOC_BYTES` enforcement.
//! - **Exact-Domain Warrant Operations (`warrant_ops`)**: 8 pure `u64`
//!   operations formalized in `code/specs/audio-project-bundle.warrant`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod budget;
pub mod capabilities;
pub mod checksum;
pub mod error;
pub mod interchange;
pub mod journal;
pub mod json;
pub mod manifest;
pub mod path;
pub mod warrant_ops;

pub use budget::WorkBudget;
pub use capabilities::PureCapabilities;
pub use checksum::{
    crc32c, crc32c_budgeted, decode_hex_digest, encode_hex_lower, sha256_bytes,
    sha256_bytes_budgeted, sha256_hex, sha256_hex_budgeted, Sha256Hasher,
};
pub use error::{
    is_forbidden_control_or_bidi, validate_asset_id, validate_project_name, validate_sample_rate,
    BundleError, MAX_ALLOC_BYTES, MAX_ASSETS, MAX_ASSET_BYTES, MAX_ASSET_ID_BYTES,
    MAX_EDL_BYTES, MAX_EDL_EVENTS, MAX_EDL_LINE_BYTES, MAX_JOURNAL_BYTES, MAX_JOURNAL_ENTRIES,
    MAX_JOURNAL_PAYLOAD_BYTES, MAX_JSON_ARRAY_LEN, MAX_JSON_DEPTH, MAX_JSON_OBJECT_KEYS,
    MAX_JSON_STRING_BYTES, MAX_JSON_TOKENS, MAX_LABELS, MAX_LABEL_BYTES, MAX_LABEL_TEXT_BYTES,
    MAX_LABEL_TIME_SEC, MAX_MANIFEST_BYTES, MAX_PATH_BYTES, MAX_PATH_SEGMENTS,
    MAX_PROJECT_NAME_BYTES, MAX_SAMPLE_RATE_HZ, MAX_SEGMENT_BYTES, MAX_TRACKS, MAX_WORK_BUDGET,
    MIN_SAMPLE_RATE_HZ, SCHEMA_VERSION, SUBNORMAL_THRESHOLD,
};
pub use interchange::{
    format_audacity_labels, format_cmx3600_edl, parse_audacity_labels, parse_cmx3600_edl,
    AudacityLabel, EdlDocument, EdlEditType, EdlEvent, EdlFrameRate, Timecode,
};
pub use journal::{
    AutosaveJournal, JournalEntry, JournalOpKind, JournalRecovery, RecoveryStopReason,
};
pub use json::{parse_json_budgeted, serialize_canonical_json_budgeted, JsonNumber, JsonValue};
pub use manifest::{
    compute_asset_binding_sha256, verify_asset_bytes, AssetKind, AssetRef, ProjectManifest,
};
pub use path::{
    is_windows_reserved_device_name, validate_non_symlink_metadata, validate_relative_path,
    CanonicalRelPath,
};
pub use warrant_ops::{
    validate_alloc_budget_u64, validate_asset_budget_u64, validate_edl_label_bounds_u64,
    validate_journal_step_u64, validate_manifest_bytes_u64, validate_path_bounds_u64,
    validate_work_budget_u64, verify_chain_step_u64, AssetCount, BudgetStep, ChainStep,
    JournalStep, ManifestByteCount, PathBounds,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_manifest_roundtrip_and_order_independence() {
        let mut budget = WorkBudget::new();
        let clip_a = b"RIFF_PCM_CLIP_A";
        let clip_b = b"RIFF_PCM_CLIP_B_LONGER";

        let asset_a = AssetRef::from_bytes(
            "clip_a",
            AssetKind::AudioPcm,
            "audio/takes/clip_a.wav",
            clip_a,
            &mut budget,
        )
        .unwrap();
        let asset_b = AssetRef::from_bytes(
            "clip_b",
            AssetKind::AudioPcm,
            "audio/takes/clip_b.wav",
            clip_b,
            &mut budget,
        )
        .unwrap();

        let mut m1 = ProjectManifest::new("Session 1", 48_000, EdlFrameRate::Fps24, 4).unwrap();
        m1.add_asset(asset_a.clone(), &mut budget).unwrap();
        m1.add_asset(asset_b.clone(), &mut budget).unwrap();

        let mut m2 = ProjectManifest::new("Session 1", 48_000, EdlFrameRate::Fps24, 4).unwrap();
        m2.add_asset(asset_b, &mut budget).unwrap();
        m2.add_asset(asset_a.clone(), &mut budget).unwrap();

        let b1 = m1.to_canonical_json_bytes(&mut budget).unwrap();
        let b2 = m2.to_canonical_json_bytes(&mut budget).unwrap();
        assert_eq!(b1, b2);
        assert_eq!(
            m1.manifest_sha256(&mut budget).unwrap(),
            m2.manifest_sha256(&mut budget).unwrap()
        );

        let parsed = ProjectManifest::from_json_bytes(&b1, &mut budget).unwrap();
        assert_eq!(parsed, m1);
        assert!(verify_asset_bytes(&asset_a, clip_a, &mut budget).is_ok());
    }

    #[test]
    fn journal_append_strict_verify_and_prefix_recovery() {
        let mut budget = WorkBudget::new();
        let mut manifest = ProjectManifest::new("Autosave", 48_000, EdlFrameRate::Fps30, 2).unwrap();
        let snap = manifest.to_canonical_json_bytes(&mut budget).unwrap();

        let asset = AssetRef::from_bytes(
            "vox_1",
            AssetKind::AudioPcm,
            "vocals/take1.wav",
            b"pcm-audio-data",
            &mut budget,
        )
        .unwrap();
        let asset_json =
            serialize_canonical_json_budgeted(&asset.to_json_value(), &mut budget).unwrap();

        let mut j = AutosaveJournal::new();
        j.append(JournalOpKind::CheckpointManifest, snap, &mut budget)
            .unwrap();
        j.append(JournalOpKind::AddAsset, asset_json, &mut budget)
            .unwrap();
        j.append(
            JournalOpKind::AddLabel,
            b"0.5\t1.25\tVerse 1\n".to_vec(),
            &mut budget,
        )
        .unwrap();

        let bytes = j.encode_bytes(&mut budget).unwrap();
        let verified = AutosaveJournal::verify_bytes_strict(&bytes, &mut budget).unwrap();
        let replayed =
            AutosaveJournal::replay_manifest(&manifest, verified.entries(), &mut budget).unwrap();
        assert_eq!(replayed.assets.len(), 1);
        assert_eq!(replayed.labels.len(), 1);

        // Truncate inside the 3rd entry -> strict fails, recover returns first 2 intact entries.
        let truncated = &bytes[..bytes.len() - 5];
        assert!(AutosaveJournal::verify_bytes_strict(truncated, &mut budget).is_err());
        let rec = AutosaveJournal::recover_from_bytes(truncated, &mut budget).unwrap();
        assert_eq!(rec.entries.len(), 2);
        assert_eq!(rec.stop_reason, RecoveryStopReason::TruncatedTail);
        let recovered_manifest =
            AutosaveJournal::replay_manifest(&manifest, &rec.entries, &mut budget).unwrap();
        assert_eq!(recovered_manifest.assets.len(), 1);
        assert!(recovered_manifest.labels.is_empty());

        manifest = recovered_manifest;
        assert_eq!(manifest.get_asset("vox_1").unwrap().byte_len, 14);
    }

    #[test]
    fn edl_and_audacity_roundtrip() {
        let mut budget = WorkBudget::new();
        let edl_text = "TITLE: REEL TEST\nFCM: NON-DROP FRAME\n001  AX1      AA/V C        00:00:00:00 00:00:10:00 01:00:00:00 01:00:10:00\n* FROM CLIP NAME: DRUMS.WAV\n002  AX2      A1   D    024 00:00:10:00 00:00:20:00 01:00:10:00 01:00:20:00\n";
        let edl = parse_cmx3600_edl(edl_text, EdlFrameRate::Fps24, &mut budget).unwrap();
        assert_eq!(edl.events.len(), 2);
        assert_eq!(edl.events[0].clip_name.as_deref(), Some("DRUMS.WAV"));
        let formatted = format_cmx3600_edl(&edl, &mut budget).unwrap();
        let reparsed = parse_cmx3600_edl(&formatted, EdlFrameRate::Fps24, &mut budget).unwrap();
        assert_eq!(edl, reparsed);

        let labels_txt = "0.0\t1.5\tIntro\n1.5\t4.25\tChorus\n";
        let labels = parse_audacity_labels(labels_txt, &mut budget).unwrap();
        assert_eq!(labels.len(), 2);
        let formatted_lbl = format_audacity_labels(&labels, &mut budget).unwrap();
        let reparsed_lbl = parse_audacity_labels(&formatted_lbl, &mut budget).unwrap();
        assert_eq!(labels, reparsed_lbl);
    }
}
