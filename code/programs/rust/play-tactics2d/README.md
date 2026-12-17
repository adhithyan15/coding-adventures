# play-tactics2d

Deterministic, hostile-input-hardened **2D Top-Down Tactics / Roguelike Dungeon Crawler** (`ITEM-31b`) composing all six Phase 3 2D engine bricks in pure integer / `Q24.8` fixed-point simulation:

- **`game-grid-nav`**: A* pathfinding for player click/auto-path guidance and `--demo` autopilot, plus multi-goal Dijkstra distance fields for enemy pursuit with weighted integer terrain costs (`floor = 1`, `trap = 2`, `mud/water = 4`, `wall/locked gate = 0`).
- **`game-entity-handles`**: ABA-safe generational `EntityAllocator`, dense `SparseSet` component stores, and deterministic `TickScheduler`.
- **`physics2d-kinematic`**: zero-gravity fixed-point `step_topdown_body` swept-AABB wall sliding and hazard contact detection.
- **`camera2d-viewport`**: pixel-snapped `320x180` top-down camera tracking, deadzone, lookahead, world-bounds clamp, deterministic trauma screen shake, and `1/2`-rate parallax backdrop scrolling.
- **`game-anim-tick`**: shared `AnimBank` with per-entity `AnimStateMachine` and `AnimPlayer` emitting frame-entry `AnimEvent` SFX/combat cues and active `AnimBox` hitboxes.
- **`game-replay-checkpoint`**: live `GRC1` replay recording/verification (`encode_replay_into` -> `decode_replay_into` -> re-simulation hash verification) and SHA-256 `CheckpointStore` ring supporting in-game deterministic **Rewind** (`U` key / `REWIND`).

Layered over `tilemap2d`, `palette-indexed` (`BitDepth::Bpp4`), `sprite-oam`, `pixel-container` (`320x180`), `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `game-clock`, `game-input-frame`, `window-core`, `window-cadence-input` (+ target-gated `window-win32` / `window-appkit`), and `paint-vm-ascii`.

## Dungeon Floors

1. **Floor 1: Torchlit Crypt** — stone corridors, flickering torches, slimes, spike trap hazard, treasure chests, healing potion, and exit portal.
2. **Floor 2: Flooded Sanctum** — high-cost mud/water tiles (`cost = 4`, slowing movement) demonstrating weighted `game-grid-nav` A* routing around flooded basins, slimes, sentinel archer, key, and locked gate.
3. **Floor 3: Obsidian Vault** — locked vault gate + key, patrolling sentinels firing bolts, slimes, potions, chest, and the **Obsidian Warden** boss guarding the final exit portal.

## Usage

```bash
# Headless deterministic demo with full GRC1 encode/decode/re-simulate verification
cargo run --locked --release -- --mode headless --floor 1 --frames 180 --demo --verify-replay

# Full 3-floor campaign demo + replay verification
cargo run --locked --release -- --mode headless --floor 1 --frames 1500 --demo --verify-replay

# Interactive or demo terminal tactical ASCII mode
cargo run --locked --release -- --mode ascii --floor 1 --frames 60 --demo
printf "RIGHT\nGOTO 12 8\nSTEP 12\nATTACK\nREWIND\nQUIT\n" | cargo run --locked -- --mode ascii --scripted --verify-replay

# Native window mode (Windows / macOS) with live HUD title bar & click-to-move A*
cargo run --locked --release -- --mode window --floor 1 --frames 3600
```

## CLI Options

- `--mode <headless|ascii|window>` — Presentation output mode (default: `headless`)
- `--floor <1|2|3>` — Starting tactical dungeon floor (default: `1`)
- `--frames <N>` — Frame cap `0..=60000` (default: `180`)
- `--seed <N>` — Deterministic `u64` seed (default: `2026`)
- `--hz <60|120|240>` — Display refresh cadence (default: `60`)
- `--demo` — Run autonomous `game-grid-nav` A* tactical autopilot
- `--scripted` — Read bounded command lines from stdin
- `--verify-replay` — Encode `GRC1` replay, decode, re-simulate from scratch, and assert bit-identical `state_hash`, `fb_hash`, and `audio_hash`
- `-h, --help`, `-V, --version` — Print usage or version

## Security & Quality Guarantees

- `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`, `print!`, `println!`, or `eprintln!` in `src/*.rs`.
- 100% pure integer / `Q24.8` fixed-point gameplay simulation (`src/sim.rs`, `src/levels.rs`, `src/cli.rs`).
- `required_capabilities.json` declares only `stdin:read`, `stdout:write`, `ui:write`, and `ui:event` (no `fs:*`, no `ui:present`).
- Verified against `CWE-20`, `CWE-117`, `CWE-190`, `CWE-345`, `CWE-400`, and `CWE-835` in `tests/hostile_inputs.rs`.
