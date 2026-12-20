# Changelog

All notable changes to `game-asset-pack` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-20

### Added
- Initial implementation of `game-asset-pack` (`GBL-055` / `ITEM-33`), pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]` deterministic asset identity, path validator, and bounded `GAP1` binary pack codec.
- `AssetKind` (`1..=7`), content-addressed `AssetId([u8; 32])`, and canonical relative path validator `validate_asset_path` (`<= 128` lowercase `[a-z0-9._/-]` bytes; rejects traversal, absolute paths, backslashes, colons, NUL, and control chars).
- Pre-allocated `AssetPack` (`<= 1_024` entries, `<= 1 MiB` payload) with inline `[u8; 128]` path storage, sorted path index, duplicate rejection, and zero hot-loop heap allocation across `clear`, `insert`, `get_by_path`, `get_by_id`, `encode`, and `decode`.
- Two-pass atomic `encode` and `decode` for the little-endian `GAP1` v1 wire format with insertion-order-independent canonical byte output, per-entry `AssetId` verification, and trailing FIPS 180-4 SHA-256 pack digest.
- Formal Warrant specification `code/specs/game-asset-pack.warrant` (`VER04m`) and verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`).
