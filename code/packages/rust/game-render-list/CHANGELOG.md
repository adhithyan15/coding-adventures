# Changelog

All notable changes to `game-render-list` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-16

### Added
- Initial implementation of `GBL-057` / `ITEM-32` (`game-render-list`): pure integer, zero-alloc-hot-loop deterministic 2D render-command list, canonical SHA-256 golden-frame digest, and `GRL1` binary wire codec.
- Bounded `RenderList` (`MAX_COMMANDS = 16_384`, `MAX_CLIP_DEPTH = 32`, `MAX_VIEWPORT_DIM = 16_384`), pure-integer `IntRect`, `DrawCommand::{Clear, PushClip, PopClip, FillRect, TileSpan, Sprite, Line}`, and deterministic total-order `SortKey { layer, y_sort, order }`.
- Zero-allocation `begin_frame`, `submit`, in-place `finalize` with clip-stack balance validation and `coding_adventures_sha256` frame digest, and read-only `FinalizedFrame` view.
- Canonical little-endian `GRL1` wire codec (`encode` / `decode`) with trailing SHA-256 integrity digest and two-pass atomic destination preservation on error.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/game-render-list.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
