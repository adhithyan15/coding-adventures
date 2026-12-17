# Changelog

## [0.1.0] — Initial Playable 2D Tactics Dungeon Crawler (`play-tactics2d`, `ITEM-31b`)

### Added
- Standalone `[workspace]` binary and library (`src/lib.rs`, `src/cli.rs`, `src/levels.rs`, `src/sim.rs`, `src/render.rs`, `src/host.rs`, `src/main.rs`) with committed `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json` (`stdin:read`, `stdout:write`, `ui:write`, `ui:event`), and `README.md`.
- Strict composition of all six Phase 3 2D engine bricks:
  - `game-grid-nav`: weighted A* guidance, `--demo` autopilot, and Dijkstra enemy distance fields.
  - `game-entity-handles`: ABA-safe generational `EntityAllocator`, dense `SparseSet` stores, and canonical `TickScheduler`.
  - `physics2d-kinematic`: top-down zero-gravity `step_topdown_body` swept-AABB wall sliding and hazard detection.
  - `camera2d-viewport`: pixel-snapped `320x180` camera tracking, deadzone, lookahead, world-bounds clamp, quadratic trauma shake, and `1/2` parallax scroll.
  - `game-anim-tick`: shared `AnimBank` + per-entity `AnimStateMachine` and `AnimPlayer` emitting `AnimEvent` cues and active `AnimBox` hitboxes.
  - `game-replay-checkpoint`: `GRC1` wire-format encode/decode verification (`--verify-replay`) and SHA-256 `CheckpointStore` ring supporting in-game deterministic **Rewind** (`U` / `REWIND`).
- 2D presentation and audio stack over `tilemap2d`, `palette-indexed` (`BitDepth::Bpp4`), `sprite-oam`, `pixel-container` (`320x180`), `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `paint-vm-ascii`, `window-core`, `window-cadence-input`, and target-gated `window-win32` / `window-appkit`.
- Three handcrafted completable floors (`1: Torchlit Crypt`, `2: Flooded Sanctum`, `3: Obsidian Vault` with locked gate, key, patrolling sentinels, and Obsidian Warden boss).
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`) verification suites covering deterministic replay roundtrips, SHA-256 checkpoint rewind, 3-floor `--demo` completion, `CWE-20`/`CWE-117`/`CWE-190`/`CWE-345`/`CWE-400`/`CWE-835`, non-UTF-8 `argv`, `BrokenPipe`, stdin floods, and window event floods.
