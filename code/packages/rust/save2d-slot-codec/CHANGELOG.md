# Changelog

All notable changes to `save2d-slot-codec` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial implementation of `ITEM-43` (`save2d-slot-codec`): pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer deterministic multi-slot 2D save-game codec (`GSS1` / `GSB1`).
- Pre-allocated `SaveBank` (`1..=MAX_SLOTS = 16`, per-slot `1..=MAX_SLOT_PAYLOAD = 65_536`), inline `SlotMeta`, `FixedLabel` (`<= 32` printable ASCII `0x20..=0x7E`), and **0 B** heap allocation hot paths across `write_slot`, `read_slot`, `delete_slot`, `copy_slot`, `bank_digest`, `encode_slot`, `decode_slot`, `encode_bank`, and `decode_bank`.
- `SchemaRange` validation and pure-integer `SaveMigration` / `MigrationFn` upgrade hooks with atomic destination preservation on all error paths.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/save2d-slot-codec.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
