# Changelog

All notable changes to `game-anim-tick` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Initial implementation of `GBL-056` / `ITEM-29b` (`game-anim-tick`): pure integer, zero-alloc-hot-loop deterministic tick-based 2D sprite animation clip bank, player, frame-event/hitbox emitter, and state machine.
- Bounded `AnimBank`, `AnimClip`, `AnimFrame`, `AnimBox`, and `LoopMode::{OnceHold, Loop, PingPong}` (`MAX_CLIPS = 256`, `MAX_FRAMES_PER_CLIP = 256`, `MAX_TOTAL_FRAMES = 16_384`, `duration_ticks >= 1`).
- Compact `Copy` `AnimPlayer` (`size_of <= 64` bytes) with rational integer speed `speed_num / speed_den` (`1..=16`), bounded `step` (`delta_ticks <= MAX_STEP_TICKS = 10_000`), `OnceHold`/`Loop`/`PingPong` (including 1-frame and 2-frame edge cases), and atomic rollback on error.
- Fixed-capacity `AnimStateMachine` (`<= MAX_STATES = 64`, `<= MAX_TRANSITIONS = 256`) with deterministic `(from_state, trigger_id)` lookup and `on_finish_state` auto-transition.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/game-anim-tick.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
