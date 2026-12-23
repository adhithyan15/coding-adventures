# Changelog

## 0.1.0

- Initial **AUD10** implementation of `audio-project-bundle`:
  - Pure, headless, self-contained `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, `"capabilities": []` project bundle layer on `origin/main`.
  - Bounded iterative RFC 8259 canonical JSON parser/serializer (`MAX_MANIFEST_BYTES = 16 MiB`, `MAX_ASSETS = 16,384`, `MAX_JSON_DEPTH = 32`, zero regex) rejecting duplicate keys, trailing garbage, `NaN`/`Inf`, unknown fields, and symlink/junction bundle metadata.
  - Pure-Rust FIPS 180-4 SHA-256 (`sha256_bytes`, `sha256_hex`) and Castagnoli CRC32C (`crc32c`) for content-addressed clip binding (`AssetRef`) and recovery journal chaining.
  - Strict `CWE-22` relative path containment (`validate_relative_path`, `CanonicalRelPath`) blocking traversal, UNC/drive prefixes, NTFS ADS, NUL/control characters, trailing dots/spaces, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`).
  - Checksummed incremental autosave/recovery journal (`AutosaveJournal`, `MAX_JOURNAL_ENTRIES = 65,536`) with strict verification and deterministic prefix recovery.
  - Zero-regex linear-time CMX 3600 EDL (`24/25/29.97/30/48/50/60` fps) and Audacity Label Track (`.txt`) parsers and formatters.
  - Direct `&mut WorkBudget` non-rollback CPU and `MAX_ALLOC_BYTES` accounting.
  - Exact-domain Warrant v1 contract (`code/specs/audio-project-bundle.warrant`) bound via `evidence.bindings`, hostile-input suite (`tests/test_hostile_inputs.rs`), deterministic SplitMix64 PBT (`tests/test_pbt.rs`), `VER08b` runtime capability gate (`tests/runtime_capability.rs`), and full `VER01`/`VER04h`/`VER15` artifacts.
