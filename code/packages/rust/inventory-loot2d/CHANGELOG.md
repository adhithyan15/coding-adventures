# Changelog

All notable changes to `inventory-loot2d` are documented in this file.

## [0.1.0] - 2026-12-31

### Added
- Initial ITEM-49 implementation: pure Tier 0 `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% integer `inventory-loot2d` crate.
- Fixed-capacity `Inventory` (`MAX_SLOTS = 32`, `MAX_EQUIP_SLOTS = 8`, `MAX_ITEM_DEFS = 64`) with atomic `add_item`, `remove_item`, `split_or_move_slot`, `equip`, `unequip`, `total_stat_bonuses`, and live-slot `PartialEq`/`Eq`.
- Deterministic SplitMix64 weighted `LootTable` (`MAX_LOOT_ENTRIES = 32`) with checked total weights and `CWE-369` zero-weight / empty-table rejection.
- Canonical little-endian `GIL1` binary snapshot codec (`encode_inventory`, `decode_inventory` with atomic destination preservation, `from_snapshot`) and `inventory_digest()` SHA-256.
- Warrant v1 contract (`code/specs/inventory-loot2d.warrant`), capability manifest (`required_capabilities.json`), `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`, and `BUILD` / `BUILD_linux` / `BUILD_windows`.
- Test suites: `tests/conformance.rs`, `tests/hostile_inputs.rs` (including >=2,500-case deterministic fuzz), `tests/microbenchmarks.rs` (TAP 14 `0 B` alloc + sabotage detection), and `tests/runtime_capability.rs`.
