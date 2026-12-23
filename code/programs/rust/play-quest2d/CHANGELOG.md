# Changelog

## 0.1.0 (2026-12-23)

- Initial release of `play-quest2d` (`ITEM-42`), a deterministic, hostile-input-hardened 2D Adventure Quest RPG.
- Composed `ui2d-hud-layout`, `dialogue-quest-vm`, `lighting2d-visibility`, `particles2d-pool`, `game-asset-pack`, `game-render-list`, `game-grid-nav`, `game-entity-handles`, `physics2d-kinematic`, `camera2d-viewport`, `game-anim-tick`, `game-replay-checkpoint`, `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `game-clock`, `game-input-frame`, `window-core`, `window-cadence-input`, and `paint-vm-ascii`.
- Added 3 handcrafted quest regions (`Whispering Village`, `Ember Ruins`, `Sunlit Shrine`), 8x8 4bpp bitmap font sheet, `--demo` A* quest autopilot, `GRC1` replay/checkpoint rewind verification, and `tests/integration.rs` + `tests/hostile_inputs.rs`.
