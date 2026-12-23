# audio-project-bundle

Pure, headless, self-contained, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, `"capabilities": []` Rust crate implementing **AUD10**: in-memory audio project bundle persistence, canonical JSON manifests, FIPS 180-4 SHA-256 content-addressed clip references, strict `CWE-22` relative path containment, checksummed recovery journaling, and CMX 3600 EDL / Audacity label track interchange.

## Features

- **Canonical JSON Project Manifest (`json`, `manifest`)**:
  - Bounded iterative RFC 8259 parser/serializer (`MAX_JSON_DEPTH = 32`, `MAX_MANIFEST_BYTES = 16 MiB`, `MAX_ASSETS = 16,384`, zero regex).
  - Rejects duplicate keys, trailing garbage, `NaN`/`±Inf`, malformed numbers, unknown fields, and symlink/junction bundle metadata.
- **SHA-256 Content-Addressed Clip References (`checksum`, `manifest`)**:
  - Pure-Rust FIPS 180-4 SHA-256 (`sha256_bytes`, `sha256_hex`) and Castagnoli CRC32C (`crc32c`) binding `asset_id`, `byte_len`, `rel_path`, and `content_sha256`.
- **Strict Relative Path Containment (`path`, `CWE-22`)**:
  - Rejects `..`, `.`, leading/trailing `/`, backslashes & UNC paths, Windows drive letters, NTFS Alternate Data Streams (`:`), NUL/control bytes, trailing dots/spaces, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`).
- **Checksummed Recovery Journal (`journal`)**:
  - Monotonic sequence numbers (`<= MAX_JOURNAL_ENTRIES = 65,536`) with SHA-256 + CRC32C entry chaining (`AJR1`) and deterministic prefix recovery up to the last intact entry.
- **CMX 3600 EDL & Audacity Label Track Interchange (`interchange`)**:
  - Linear-time zero-regex parsers and formatters with validated SMPTE timecodes (`24/25/29.97/30/48/50/60` fps) and finite non-negative non-decreasing labels.
- **Explicit Non-Rollback `WorkBudget` (`budget`)**:
  - Direct `&mut WorkBudget` charging with upfront `check_available` and cumulative `MAX_ALLOC_BYTES` enforcement.

## Usage

```rust
use audio_project_bundle::{
    AssetKind, AssetRef, EdlFrameRate, ProjectManifest, WorkBudget, verify_asset_bytes,
};

let mut budget = WorkBudget::new();
let clip_data = b"RIFF_PCM_DATA";
let asset = AssetRef::from_bytes(
    "take_01",
    AssetKind::AudioPcm,
    "audio/takes/take_01.wav",
    clip_data,
    &mut budget,
).unwrap();
verify_asset_bytes(&asset, clip_data, &mut budget).unwrap();

let mut manifest = ProjectManifest::new("Session", 48_000, EdlFrameRate::Fps24, 2).unwrap();
manifest.add_asset(asset, &mut budget).unwrap();
let json_bytes = manifest.to_canonical_json_bytes(&mut budget).unwrap();
let parsed = ProjectManifest::from_json_bytes(&json_bytes, &mut budget).unwrap();
assert_eq!(parsed, manifest);
```

## Assurance & Verification

`audio-project-bundle` adopts `VER01` / `VER04h` / `VER15`:
- Pure computation (`required_capabilities.json` declares `[]`, verified by `ca-capability-analyzer`, `effect_certificate.json`, and `tests/runtime_capability.rs`).
- Formal specification in `code/specs/audio-project-bundle.warrant` (mirrored byte-for-byte at `audio-project-bundle.warrant`), bound via `evidence.bindings`, verified by `tests/warrant_evidence.rs`, `warrant_negctl.py` fault-injection gates, `warrant-oracle check`, and `assurance_report.json`.
