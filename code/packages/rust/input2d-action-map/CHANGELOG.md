# Changelog

All notable changes to `input2d-action-map` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-24

### Added
- Initial implementation of `ITEM-45` (`input2d-action-map`): pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer 2D action-binding table, edge/buffer/coyote tracker, and canonical `GIN1` binary codec.
- Fixed-capacity `ActionMap` (`MAX_ACTIONS = 32`, `MAX_BINDINGS = 64`, `MAX_RAW_CODE = 4095`) with multi-key bindings, canonical `(action, code)` ordering, `axis4`/`axis8` digital directional extraction (`i8` in `-1..=1`), and zero-alloc `step`/`step_mask`.
- Frame-accurate `is_down`, `just_pressed`, `just_released`, saturating `held_ticks`, checked `consume_buffered`, and `coyote_window` (`CWE-190` safe at `u32::MAX`).
- Canonical little-endian `GIN1` codec (`encode_frame`/`decode_frame`, bounded `encode_stream`/`decode_stream` up to `4096` frames) with trailing SHA-256 checksums, atomic destination preservation, and deterministic `input_digest()`.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/input2d-action-map.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
