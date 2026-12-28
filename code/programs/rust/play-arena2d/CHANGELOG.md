# Changelog

## [0.1.0] — Initial Playable 2D Wave Arena Shoot-'Em-Up (`play-arena2d`, `ITEM-35`)

### Added
- Standalone `[workspace]` binary and library (`src/lib.rs`, `src/cli.rs`, `src/arenas.rs`, `src/sim.rs`, `src/render.rs`, `src/host.rs`, `src/main.rs`) with committed `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json` (`stdin:read`, `stdout:write`, `ui:write`, `ui:event`), and `README.md`.
- Strict composition of all seven Phase 3 2D engine bricks:
  - `game-render-list` (`GBL-057`): simulation emits strictly pure-integer `DrawCommand`s (`Clear`, `TileSpan`, `Line`, Y-sorted `Sprite`, `PushClip`/`FillRect`/`PopClip` HUD scissor), computes canonical `render_hash` (SHA-256), verifies `GRL1` wire roundtrips (`--verify-render-list`), and feeds a decoupled host rasterizer executing ONLY `FinalizedFrame`.
  - `game-entity-handles`: ABA-safe generational `EntityAllocator`, dense `SparseSet` stores, and canonical `TickScheduler`.
  - `game-grid-nav`: weighted A* kiting autopilot and Dijkstra enemy pursuit around arena pillars, coolant slow-fields, and plasma hazard conduits.
  - `physics2d-kinematic`: top-down zero-gravity `step_topdown_body` swept-AABB wall sliding and hazard conduit detection.
  - `camera2d-viewport`: pixel-snapped `320x180` camera tracking, deadzone, aim lookahead, world-bounds clamp, quadratic trauma shake, and `1/2` parallax grid scroll.
  - `game-anim-tick`: shared `AnimBank` + per-entity `AnimStateMachine` and `AnimPlayer` emitting `AnimEvent` cues.
  - `game-replay-checkpoint`: `GRC1` wire-format encode/decode verification (`--verify-replay`) and SHA-256 `CheckpointStore` ring supporting in-game deterministic **Rewind** (`U` / `R` / `REWIND`).
- Decoupled host presentation and audio stack over `tilemap2d`, `palette-indexed` (`BitDepth::Bpp4`), `sprite-oam`, `pixel-container` (`320x180`), `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `paint-vm-ascii`, `window-core`, `window-cadence-input`, and target-gated `window-win32` / `window-appkit`.
- Three handcrafted completable arena waves (`1: Neon Courtyard`, `2: Pillar Crucible`, `3: Reactor Core` with Core Overlord wave boss).
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`) verification suites covering `GRL1` render-list roundtrips, `GRC1` replay roundtrips, SHA-256 checkpoint rewind, 3-wave `--demo` completion, `CWE-20`/`CWE-117`/`CWE-190`/`CWE-345`/`CWE-400`/`CWE-835`, non-UTF-8 `argv`, control-char stripping, `BrokenPipe`, stdin floods, and window event floods.
