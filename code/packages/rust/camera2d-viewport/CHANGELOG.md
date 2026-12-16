# Changelog

All notable changes to `camera2d-viewport` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Initial implementation of `ITEM-29a: camera2d-viewport` pure integer `Q24.8` fixed-point (`SUBPX_PER_PX = 256`) deterministic 2D camera, viewport culling, screen shake, and multi-layer parallax scrolling crate.
- `ViewportRect` (`1..=4096` px), `WorldBounds` (`min < max` in `Q24.8` subpixels), `CameraConfig` (deadzone, directional lookahead, integer rational smoothing `1 <= smooth_num <= smooth_den <= 1024`, trauma shake limits), `TileRange`, and `ParallaxLayer` (`i64` rational scroll + Euclidean tile wrapping).
- Compact `Copy` `Camera2D` (`size_of <= 256` bytes) with zero heap allocations across `new`, `snap_to_target`, `step`, `add_trauma`, `pixel_origin`, `world_to_screen_px`, `screen_to_world_subpx`, `visible_tile_range`, `parallax_scroll_px`, and `is_aabb_visible`, including clean centering for worlds smaller than the viewport and `SplitMix64` quadratic trauma shake.
- Verification suites: `tests/conformance.rs`, `tests/hostile_inputs.rs` (`#![forbid(unsafe_code)]`, `CWE-190`/`CWE-400`/`CWE-369` checks, atomic rollback, and seeded 2,000-case hostile fuzz campaign), `tests/microbenchmarks.rs` (`CountingAllocator` zero-alloc TAP 14 + sabotage check), and `tests/runtime_capability.rs` (`VER08b`).
- Formal verification & assurance artifacts: `code/specs/camera2d-viewport.warrant` (`VER04m`), `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
