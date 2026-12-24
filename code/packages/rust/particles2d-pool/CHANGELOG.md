# Changelog

All notable changes to `particles2d-pool` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial implementation of `ITEM-38` (`particles2d-pool`): pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer / `Q24.8` fixed-point deterministic 2D particle emitter and pre-allocated pool crate.
- Bounded `ParticlePool` (`1..=MAX_PARTICLES = 4_096`) with intrusive birth-order list and pre-allocated `free_stack`, guaranteeing **0 B** hot-path heap allocation across `emit_burst`, `step`, `clear`, `snapshot_particles`, and `state_digest`.
- Deterministic `EmitterSpec` (`MAX_BURST = 256`, `MAX_DRAG_SHIFT = 8`, `Q14` 256-entry unit-circle table, local `SplitMix64` PRNG with zero global state) and `OverflowPolicy::{DropNew, OverwriteOldest}` saturation handling.
- Pure-integer RGBA32 color interpolation `(t * end + (max - t) * start) / max`, `saturating` `Q24.8` kinematics, and FIPS 180-4 `coding_adventures_sha256` `state_digest()`.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/particles2d-pool.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
