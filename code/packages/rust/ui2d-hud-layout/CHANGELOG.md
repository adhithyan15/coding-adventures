# Changelog

All notable changes to `ui2d-hud-layout` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial implementation of `ITEM-40` (`ui2d-hud-layout`): pure Tier 0 (`"capabilities": []`), 100% pure-integer deterministic 2D HUD, menu, meter-bar, bitmap-text, and panel layout brick emitting directly into `game-render-list`.
- Bounded `HudLayout` (`1..=MAX_WIDGETS = 256`, `MAX_VIEWPORT_DIM = 16_384`), 9-point `Anchor` placement with checked `i64`/`i32` arithmetic (`CWE-190`), and `layout_digest(&self) -> [u8; 32]` via `coding_adventures_sha256`.
- Deterministic widget primitives: `Panel` (background `FillRect`, optional 1px border, optional balanced `PushClip`/`PopClip`), `MeterBar` (`u64` scaled fill width, `max == 0` safe, optional segmented ticks), `BitmapText` (fixed-width monospace ASCII `0x20..=0x7E` with `CWE-117` sanitization/strict validation), and `MenuList` (zero-alloc keyboard/d-pad navigation state machine with `move_up`, `move_down`, `activate`, wrapping/clamping, and scroll windowing).
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/ui2d-hud-layout.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
