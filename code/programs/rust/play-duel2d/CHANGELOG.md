# Changelog

## [0.1.0] — Initial Playable 2D Platform Arena Duel Fighter (`play-duel2d`, `ITEM-37`)

### Added
- Standalone `[workspace]` binary and library (`src/lib.rs`, `src/assets.rs`, `src/sim.rs`, `src/demo.rs`, `src/rollback.rs`, `src/render.rs`, `src/cli.rs`, `src/host.rs`, `src/main.rs`) with `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json`, and `README.md`.
- `game-asset-pack` (`GBL-055`) integration: packs 3 duel stages (`1: Foundry Deck`, `2: Sky Pillars`, `3: Storm Spire`), 4bpp tilesets, sprite sheets, palettes, and fighter config into a canonical `GAP1` `AssetPack`, decodes via `decode()`, and loads via `get_by_path()`.
- `game-rollback-net` (`GBL-052`) integration: `RollbackSim` on `DuelWorld` with dual-peer `RollbackSession` simulation over deterministic delay/jitter channels, `GRB1` `SyncChecksum` verification, and bit-exact Peer 0 / Peer 1 / Ground Truth convergence.
- `game-render-list` (`GBL-057`) integration: pure-integer `DrawCommand` emission into `RenderList` -> `FinalizedFrame` (`GRL1`) passed exclusively to the decoupled `320x180` `HostRasterizer` (`tilemap2d`, `sprite-oam`, `palette-indexed`, `pixel-container`).
- Platformer duel gameplay (`physics2d-kinematic`, `camera2d-viewport`, `game-anim-tick`, `game-entity-handles`, `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `game-clock`, `game-input-frame`, `game-replay-checkpoint`, `window-core`, `window-cadence-input`, `paint-vm-ascii`): Best-of-3 rounds, dash-strike melee, energy bolts, shield/parry reflection, and arena power-ups.
- Integration (`tests/integration.rs`) and hostile-input (`tests/hostile_inputs.rs`) verification suites.
