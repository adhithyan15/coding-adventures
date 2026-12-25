# Changelog

All notable changes to `lighting2d-visibility` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-20

### Added
- Initial implementation of `ITEM-36` (`lighting2d-visibility`): pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% integer deterministic 2D FOV, fog-of-war, and multi-source tile lighting crate.
- Bounded `VisibilityGrid` (`1..=256` dimensions, `<= 65_536` cells) with `CellOpacity`, `VisibilityState`, `u8` light levels, and pre-allocated scratch buffers for **0 B** hot-path heap allocation across `compute_fov`, `compute_lighting`, `clear_visibility`, `reset_fog`, `clear_lighting`, and `state_digest`.
- Iterative 8-octant symmetric shadowcasting FOV using exact `i128`-widened rational `Slope { num: i64, den: i64 }` arithmetic and a bounded stack (`CWE-674` safe), guaranteeing symmetry on transparent tiles, origin-always-visible, and zero 2-wall diagonal corner leaks.
- Deterministic 4-cardinal BFS multi-source integer tile lighting (`MAX_LIGHT_SOURCES = 128`, `MAX_LIGHT_RADIUS = 32`) with `LightCombineMode::{Max, SaturatingAdd}` order-independent combining and `coding_adventures_sha256` `state_digest()`.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/lighting2d-visibility.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
