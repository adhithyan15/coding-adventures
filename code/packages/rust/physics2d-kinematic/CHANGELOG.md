# Changelog

All notable changes to `physics2d-kinematic` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Initial implementation of `ITEM-28: physics2d-kinematic`, a pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero-float/zero-`libm` deterministic 2D tilemap swept-AABB kinematic character controller.
- `TileColliderGrid` (`width`, `height <= 256`, `<= 65_536` cells, `tile_size_subpx` in `1..=65_536` with `SUBPX_PER_PX = 256`), `TileSolidity::{Empty, Solid, OneWayPlatform, Hazard}`, and zero-allocation `set_tile`, `get_tile`, `fill`, and `fill_rect`.
- `KinematicBody2D`, `KinematicConfig`, `KinematicInput`, `StepContacts`, and `PhysicsError` with `i64` widening arithmetic (`CWE-190`), bounded substepping (`<= 16`, `CWE-835`), and atomic rollback on `Err`.
- Platformer `step_body` (acceleration, friction, coyote time, jump buffer, variable jump cut, one-way platform pass-up/land/drop-through, wall-slide clamp, hazard overlap, world clamping) and top-down `step_topdown_body` (8-way motion and swept-AABB wall sliding with zero gravity).
- Verification suites: `tests/conformance.rs` (including independent non-overlap oracle), `tests/hostile_inputs.rs` (`#![forbid(unsafe_code)]`, `CWE-190`/`CWE-400`/`CWE-835`, atomic rollback, and 2,000-case seeded fuzz campaign), `tests/microbenchmarks.rs` (`CountingAllocator` zero-alloc TAP 14 + sabotage check), and `tests/runtime_capability.rs` (`VER08b`).
- Formal verification & assurance artifacts: `code/specs/physics2d-kinematic.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
