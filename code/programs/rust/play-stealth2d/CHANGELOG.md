# Changelog

## [0.1.0] — Initial Playable 2D Stealth Dungeon Heist (`play-stealth2d`, `ITEM-39`)

### Added
- Standalone `[workspace]` binary and library (`src/lib.rs`, `src/cli.rs`, `src/stages.rs`, `src/sim.rs`, `src/render.rs`, `src/host.rs`, `src/main.rs`) with committed `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json` (`stdin:read`, `stdout:write`, `ui:write`, `ui:event`), and `README.md`.
- Strict composition of `lighting2d-visibility`, `particles2d-pool`, `game-asset-pack` (`GAP1`), `game-render-list` (`GRL1`), and all Phase 3 2D engine bricks:
  - `lighting2d-visibility`: Real-time symmetric shadowcasting player FOV (`VisibilityState::{Unexplored, Explored, Visible}`), guard LOS vision cones, smoke-bomb `CellOpacity::Opaque` occlusion, and multi-source dynamic flickering torchlight + sentinel lanterns (`compute_lighting`).
  - `particles2d-pool`: Pre-allocated `ParticlePool` emitting deterministic torch embers, smoke-bomb puffs, dash puffs, loot sparkles, and alert sparks rendered as pure-integer `DrawCommand::FillRect` into `RenderList`.
  - `game-asset-pack` (`GAP1`): 3 handcrafted heist stages, `Bpp4` tileset/sprites, and palettes packed into `GAP1` and loaded exclusively via verified `decode()` + `get_by_path()`.
  - `game-render-list` (`GRL1`): Pure-integer `DrawCommand` emission, canonical SHA-256 `render_hash`, `--verify-render-list` wire roundtrip parity, and decoupled `320x180` host rasterizer applying fog-of-war dimming and tile lighting.
  - `game-grid-nav`: Guard patrol routes, alert investigation A* pathing, and `--demo` weighted A* stealth autopilot clearing all 3 stages with smoke-bomb cover and SHA-256 checkpoint rewind.
  - `game-entity-handles`, `physics2d-kinematic`, `camera2d-viewport`, `game-anim-tick`, and `game-replay-checkpoint` (`GRC1` replay + `ST21` checkpoint rewind).
- Three handcrafted completable heist stages (`1: Lantern Vault`, `2: Shadow Cistern`, `3: Obsidian Treasury`).
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`) verification suites covering `lighting2d-visibility`, `particles2d-pool`, `GAP1`, `GRL1`, `GRC1`, 3-stage `--demo` clear, and `CWE-20`/`CWE-22`/`CWE-117`/`CWE-190`/`CWE-345`/`CWE-400`/`CWE-835`.
