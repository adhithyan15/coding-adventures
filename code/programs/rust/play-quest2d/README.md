# `play-quest2d` — Deterministic 2D Adventure Quest RPG

`play-quest2d` is the sixth playable 2D game in `coding-adventures`, built strictly by composing the validated pure-integer 2D engine bricks with `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero floating-point simulation math, and hostile-input hardening.

## Composed Engine Bricks

- **`dialogue-quest-vm`** (`GDQ1`): Branching NPC conversations (`Elder`, `Blacksmith`, `Gatekeeper`, `Shrine Spirit`), 256-bit `QuestState` flags & 64 `i32` counters packed into `GAP1` (`quests/quest_pack.gdq1`).
- **`ui2d-hud-layout`**: `HudLayout` emitting anchored top-left HP/Mana `MeterBar`s, quest counter `BitmapText`, and interactive `Panel` + `MenuList` dialogue choice boxes directly into `RenderList` using an 8x8 4bpp bitmap font (`sprites/font8x8.4bpp`).
- **`lighting2d-visibility`**: Real-time symmetric shadowcasting FOV/fog-of-war and multi-source torchlight.
- **`particles2d-pool`**: `Q24.8` fixed-point `ParticlePool` for torch embers, sword slash sparks, shard pickups, and victory bursts.
- **`game-asset-pack`** (`GAP1`): Content-addressed asset pack for all 3 regions, 4bpp tileset, 4bpp entity sprites, 8x8 bitmap font, palettes, and `GDQ1` quest pack.
- **`game-render-list`** (`GRL1`): Pure-integer `RenderList` -> `FinalizedFrame` consumed exclusively by the decoupled `320x180` `HostRasterizer`.
- **`game-grid-nav`**: A* pathfinding on `NavGrid` for `--demo` quest autopilot.
- **`game-entity-handles`**, **`physics2d-kinematic`**, **`camera2d-viewport`**, **`game-anim-tick`**, **`game-replay-checkpoint`** (`GRC1`), **`arcade-sfx`**, **`audio-mixer-realtime`**, **`pcm-audio`**, **`game-clock`**, **`game-input-frame`**, **`window-core`**, **`window-cadence-input`**, and **`paint-vm-ascii`**.

## Playable Regions

1. **Whispering Village** — Speak with the Elder to open the East Gate, visit the Blacksmith and Gatekeeper.
2. **Ember Ruins** — Collect 2 Relic Shards and defeat the Ruin Guardian to unlock the eastern portal.
3. **Sunlit Shrine** — Speak with the Shrine Spirit to claim the Sunlit Blessing and achieve `status=victory`.

## Usage

```sh
cargo run --locked --release -- --verify-assets
cargo run --locked --release -- --verify-quests
cargo run --locked --release -- --mode headless --region 1 --frames 180 --demo --verify-replay --verify-render-list
cargo run --locked --release -- --mode ascii --region 1 --frames 60 --demo
cargo run --locked --release -- --mode window --region 1 --frames 1800
```
