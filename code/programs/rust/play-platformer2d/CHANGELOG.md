# Changelog

## [0.1.0] — Initial 2D Precision Platformer (`play-platformer2d`, ITEM-31a)

### Added
- Standalone `[workspace]` binary + library (`src/{lib,main,cli,host,game,render,art,stages,script,demo}.rs`) with committed `Cargo.lock`, `BUILD`, `BUILD_linux`, `BUILD_windows`, `required_capabilities.json`, and `README.md`.
- Pure integer simulation composing `physics2d-kinematic` (swept AABB, gravity, coyote time, jump buffer, variable jump, one-way planks, hazards), `camera2d-viewport` (deadzone, lookahead, world clamp, landing / hurt trauma shake, parallax), `game-anim-tick` (player state machine + entity clips), and `game-entity-handles` (generational handles + `SparseSet` storage for coins, springs, checkpoints, patrol beetles, collect pops, and the goal).
- Composited renderer: `tilemap2d` sky / far / near / playfield layers with a 4 bpp `palette-indexed` tileset and four palette banks, `sprite-oam` 128-slot sprites with priority ordering and h-flip sampling, into a 320x180 `pixel-container` framebuffer with FNV-1a hashing; tile-resolution ASCII renderer with HUD.
- `arcade-sfx` jump / coin / spring / checkpoint / hurt / stage-clear patches mixed deterministically into an audio hash.
- Three handcrafted stages (Sunlit Meadow, Sky Bridges, Spire Gauntlet) validated and lowered from ASCII maps with automatic bottomless-pit hazards.
- `--mode window` (native `window-win32` / `window-appkit` host via `window-cadence-input` normalizer + cadence scheduler, title HUD), `--mode ascii` (periodic frames or interactive script lines), `--mode headless` (deterministic summary + checksums), `--demo` deterministic autopilot that clears all three stages, and a bounded `--script` input language.
- `tests/integration.rs` (replay parity, stage completion, coyote / jump-buffer / drop-through / spring / checkpoint composition, ASCII + interactive + mock-window modes, no-float source audit, binary determinism) and `tests/hostile_inputs.rs` (CWE-20 / 117 / 176 / 190 / 400 / 835 coverage, event floods, line floods, entity-cap coin carpet, BrokenPipe, 300-case seeded fuzz campaign).
