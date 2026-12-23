# AUD10 — Audio Project Bundle, Path Containment, Recovery Journal & Interchange (`audio-project-bundle`)

**Status**: V1 specification (`audio-project-bundle` Rust crate).

**Scope**: Pure, headless, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, `"capabilities": []`, zero-regex (`CWE-1333`), self-contained Rust crate for in-memory audio project bundle persistence, canonical JSON manifest serialization, FIPS 180-4 SHA-256 content-addressed clip binding, strict `CWE-22` relative path containment, checksummed incremental recovery journaling, and CMX 3600 EDL / Audacity Label Track interchange.

Zero `std::fs`, `std::net`, `std::process`, clocks, randomness, or environment access is permitted anywhere in the crate. All operations validate byte slices, path strings, and domain structures strictly in memory under direct `&mut WorkBudget` resource accounting.

---

## 1. Bounded Domain & `WorkBudget` Discipline (`src/error.rs`, `src/budget.rs`)

### Security Caps (`CWE-400` / `CWE-674`)

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_MANIFEST_BYTES` | `16_777_216` (16 MiB) | Maximum serialized JSON manifest size (**CWE-400**) |
| `MAX_ASSETS` | `16_384` | Maximum content-addressed clip/asset references (**CWE-400**) |
| `MAX_JSON_DEPTH` | `32` | Maximum JSON container nesting depth (**CWE-674**) |
| `MAX_JSON_STRING_BYTES` | `65_536` | Maximum decoded JSON string length (**CWE-400**) |
| `MAX_JSON_ARRAY_LEN` | `65_536` | Maximum elements in one JSON array (**CWE-400**) |
| `MAX_JSON_OBJECT_KEYS` | `65_536` | Maximum keys in one JSON object (**CWE-400**) |
| `MAX_JSON_TOKENS` | `2_097_152` | Maximum JSON tokens per parse (**CWE-400**) |
| `MAX_PATH_BYTES` | `512` | Maximum canonical relative path byte length (**CWE-22 / CWE-400**) |
| `MAX_PATH_SEGMENTS` | `32` | Maximum path segments separated by `/` (**CWE-22 / CWE-400**) |
| `MAX_SEGMENT_BYTES` | `128` | Maximum byte length per path segment (**CWE-22 / CWE-400**) |
| `MAX_ASSET_ID_BYTES` | `128` | Maximum byte length of an `asset_id` (**CWE-20 / CWE-400**) |
| `MAX_ASSET_BYTES` | `1_073_741_824` (1 GiB) | Maximum logical asset byte length (**CWE-400**) |
| `MAX_TRACKS` | `4_096` | Maximum declared track count in manifest (**CWE-400**) |
| `MAX_JOURNAL_ENTRIES` | `65_536` | Maximum autosave/recovery journal entries (**CWE-400**) |
| `MAX_JOURNAL_BYTES` | `33_554_432` (32 MiB) | Maximum serialized recovery journal byte length (**CWE-400**) |
| `MAX_JOURNAL_PAYLOAD_BYTES` | `65_536` | Maximum payload bytes per journal entry (**CWE-400**) |
| `MAX_EDL_BYTES` | `4_194_304` (4 MiB) | Maximum CMX 3600 EDL text byte length (**CWE-400**) |
| `MAX_EDL_EVENTS` | `16_384` | Maximum CMX 3600 EDL edit events (**CWE-400**) |
| `MAX_EDL_LINE_BYTES` | `1_024` | Maximum single EDL line byte length (**CWE-400**) |
| `MAX_LABEL_BYTES` | `4_194_304` (4 MiB) | Maximum Audacity label track byte length (**CWE-400**) |
| `MAX_LABELS` | `65_536` | Maximum Audacity label entries (**CWE-400**) |
| `MAX_LABEL_TEXT_BYTES` | `1_024` | Maximum UTF-8 byte length of a single label text (**CWE-400**) |
| `MAX_WORK_BUDGET` | `268_435_456` | Maximum cumulative CPU work units (**CWE-400 / CWE-407**) |
| `MAX_ALLOC_BYTES` | `67_108_864` (64 MiB) | Maximum cumulative heap allocation budget (**CWE-400 / CWE-789**) |

### `WorkBudget` Semantics

- Every non-trivial API accepts `budget: &mut WorkBudget`.
- **Upfront `check_available(work, alloc)`**: Validates sufficient remaining work and allocation capacity before large scans or allocations.
- **Direct non-rollback charging**: Work and allocation bytes charged before or during an operation are **never** rolled back on `Err`. Repeated failing calls cannot bypass the budget.
- Checked `u64` arithmetic prevents overflow (`CWE-190`).

---

## 2. Deterministic Canonical JSON & Project Manifest (`src/json.rs`, `src/manifest.rs`)

- **Iterative RFC 8259 Parser & Serializer (`MAX_JSON_DEPTH = 32`)**:
  - Explicit heap stack (zero recursion, `CWE-674`) and zero regular expressions (`CWE-1333`).
  - Rejects duplicate keys in any JSON object (`BundleError::DuplicateKey`), trailing non-whitespace garbage, leading zeros/plus/trailing-dot malformed numbers, non-finite floats (`NaN`, `±Inf`), lone UTF-16 surrogates, unescaped control bytes `< 0x20`, and inputs exceeding `MAX_MANIFEST_BYTES`, `MAX_JSON_STRING_BYTES`, `MAX_JSON_ARRAY_LEN`, `MAX_JSON_OBJECT_KEYS`, or `MAX_JSON_TOKENS`.
  - Canonical serializer emits compact deterministic JSON with object keys sorted lexicographically by UTF-8 byte order (`BTreeMap`) and `-0.0` flushed to `0.0`.
- **`ProjectManifest` (`schema_version = "aud10-project-bundle-v1"`)**:
  - Validates `project_name` (`1..=256` bytes, no control chars), `sample_rate_hz` (`[8_000, 384_000]`), `frame_rate` (`EdlFrameRate`), `tracks_count` (`<= MAX_TRACKS`), and `assets` (`<= MAX_ASSETS`, unique `asset_id` and `rel_path`, sorted canonically on serialization).
  - Rejects unknown manifest/asset fields (`deny_unknown_fields`) and explicitly rejects any symlink/junction metadata markers (`entry_type`/`kind` equal to `"symlink"`, `"junction"`, `"hardlink"`, `"device"`, or boolean `"is_symlink": true`, or `"symlink_target"`).

---

## 3. Pure-Rust FIPS 180-4 SHA-256 & Content-Addressed Clip References (`src/checksum.rs`, `src/manifest.rs`)

- Pure-Rust, zero-dependency FIPS 180-4 SHA-256 (`sha256_bytes`, `sha256_hex`, streaming `Sha256Hasher`) and Castagnoli CRC32C (`crc32c`).
- Each `AssetRef` binds:
  - `asset_id`: canonical ASCII `[A-Za-z0-9_.-]{1..=128}`
  - `kind`: `AudioPcm | Midi | Automation | LabelTrack | Edl | Metadata`
  - `rel_path`: validated `CanonicalRelPath`
  - `byte_len`: `0..=MAX_ASSET_BYTES`
  - `content_sha256`: `[u8; 32]` (lowercase 64-hex in JSON)
  - `binding_sha256`: `SHA-256("AUD10-ASSET-BIND-v1\0" || u32_be(id_len) || asset_id || u32_be(path_len) || rel_path || u64_be(byte_len) || content_sha256)`
- `verify_asset_bytes` checks exact `byte_len`, `content_sha256`, and `binding_sha256` under `WorkBudget`.

---

## 4. Strict Canonical Relative Path Containment (`src/path.rs`, `CWE-22`)

`validate_relative_path` enforces containment without filesystem access:

1. Byte length `1..=MAX_PATH_BYTES` (`512`).
2. Rejects NUL (`\0`), ASCII control chars (`< 0x20`, `0x7F`), and Unicode `char::is_control()`.
3. Rejects backslashes `\` (blocks UNC `\\server\share`, `C:\...`, `..\...`).
4. Rejects leading `/` and trailing `/`, and empty segments `//`.
5. Rejects `:` anywhere in the path (blocks Windows drive letters `C:` and NTFS Alternate Data Streams `file.wav:stream`).
6. Rejects Windows invalid filename chars `*`, `?`, `"`, `<`, `>`, `|`.
7. Segment count `1..=MAX_PATH_SEGMENTS` (`32`), each segment `1..=MAX_SEGMENT_BYTES` (`128`).
8. Rejects `.` and `..` segments, leading/trailing spaces, and trailing `.` on any segment.
9. Rejects Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`) case-insensitively, both bare and with any extension (`stem = seg.split('.').next()`).

---

## 5. Checksummed Incremental Autosave / Recovery Journal (`src/journal.rs`)

- Binary framed journal (`AJR1`, version `1`), capped at `MAX_JOURNAL_ENTRIES = 65_536` and `MAX_JOURNAL_BYTES = 33_554_432`:
  - `seq: u64` (strictly monotonic `0, 1, 2, ...`)
  - `op_kind: JournalOpKind` (`CheckpointManifest = 1`, `AddAsset = 2`, `RemoveAsset = 3`, `UpdateMetadata = 4`, `AddLabel = 5`, `UpdateEdl = 6`)
  - `payload: Vec<u8>` (`<= MAX_JOURNAL_PAYLOAD_BYTES`)
  - `prev_chain_sha256: [u8; 32]` (genesis = `[0u8; 32]`)
  - `entry_sha256: [u8; 32]` = `SHA-256("AUD10-JOURNAL-ENTRY-v1\0" || seq_le || op_u8 || payload_len_le || payload || prev_chain_sha256)`
  - `frame_crc32c: u32` = CRC32C over the frame body (`seq_le || op_u8 || payload_len_le || prev_chain_sha256 || entry_sha256 || payload`)
- `verify_journal_strict`: fails closed on any tamper, checksum mismatch, sequence gap, or tail truncation.
- `recover_journal`: deterministically validates and returns the longest valid prefix `0..k` up to the last intact entry, reporting `RecoveryStopReason` (`CleanEof`, `TruncatedTail`, `CorruptEntryAt { seq }`, `SequenceErrorAt { expected, actual }`).

---

## 6. CMX 3600 EDL & Audacity Label Track Interchange (`src/interchange.rs`)

- **Zero-regex linear-time parsers and formatters (`CWE-1333`)**:
  - **CMX 3600 EDL**: validates optional `TITLE:` and `FCM: DROP FRAME | NON-DROP FRAME` headers, event count `<= MAX_EDL_EVENTS`, line length `<= MAX_EDL_LINE_BYTES`, total bytes `<= MAX_EDL_BYTES`, SMPTE timecodes `HH:MM:SS:FF` at validated frame rates (`24`, `25`, `29.97`, `30`, `48`, `50`, `60`), `src_out >= src_in`, `rec_out >= rec_in`, and deterministic roundtrip formatting.
  - **Audacity Label Track (`.txt`)**: parses strict `start_sec\tend_sec\tlabel` lines (`<= MAX_LABELS`, `<= MAX_LABEL_BYTES`), validating finite non-negative `f64` timestamps (`start_sec >= 0.0`, `end_sec >= start_sec`, non-decreasing `start_sec` across entries, `-0.0` flushed to `0.0`), and control-char-free label text (`<= MAX_LABEL_TEXT_BYTES`).

---

## 7. Exact-Domain Warrant Contract (`code/specs/audio-project-bundle.warrant`)

Eight pure integer-domain validation operations bound via `evidence.bindings` and verified against `warrant-grammar --test v0_compat`, `warrant-oracle check`, `warrant_negctl.py`, and `assurance_report.json`:

1. `validate_manifest_bytes_u64(len_bytes)`
2. `validate_asset_budget_u64(current_assets, delta_assets)`
3. `validate_journal_step_u64(current_count, expected_seq, entry_seq)`
4. `verify_chain_step_u64(prev_tag, expected_tag, seq, expected_seq)`
5. `validate_path_bounds_u64(path_bytes, segments, max_seg_bytes)`
6. `validate_work_budget_u64(spent_work, charge_work, max_work)`
7. `validate_alloc_budget_u64(used_bytes, charge_bytes, max_alloc_bytes)`
8. `validate_edl_label_bounds_u64(edl_events, label_count)`
