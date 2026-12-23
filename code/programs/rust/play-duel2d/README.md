# play-duel2d

Deterministic, hostile-input-hardened **2D Platform Arena Duel Fighter** (`ITEM-37`) built by strictly composing our validated 2D engine bricks with 100% pure-integer / `Q24.8` fixed-point simulation:

- **`game-asset-pack` (`GBL-055`)**: Packs all 3 arena layouts, 4bpp tileset, 4bpp fighter & VFX sprite sheet, stage/fighter palettes, and combat tuning into a canonical `GAP1` `AssetPack`, decodes via `decode()`, and loads exclusively via `get_by_path()` (`--verify-assets` verifies tamper & `CWE-22` path traversal rejection).
- **`game-rollback-net` (`GBL-052`)**: Implements `RollbackSim` for `DuelWorld`. Under `--verify-rollback` / `--latency <0..=8>`, executes two independent `RollbackSession` instances (`Peer 0` and `Peer 1`) over a deterministic delay/jitter channel, exchanges `GRB1` `SyncChecksum` packets, performs real rollbacks and resimulations, and proves bit-identical convergence (`peer0_hash == peer1_hash == ground_truth_hash`).
- **`game-render-list` (`GBL-057`)**: Simulation emits strictly pure-integer `DrawCommand`s (`Clear`, `TileSpan`, `Sprite`, `Line`, `PushClip`/`FillRect`/`PopClip`) into `RenderList` -> `FinalizedFrame` (SHA-256 `render_hash`) and passes only `&FinalizedFrame` to the decoupled `320x180` `HostRasterizer` (`tilemap2d` + `sprite-oam` + `palette-indexed` + `pixel-container`).
- **`physics2d-kinematic`**: Swept-AABB platformer physics (gravity, coyote time, jump buffer, one-way girder platforms, knockback, hazard pits).
- **`camera2d-viewport`**: Pixel-snapped dynamic midpoint camera tracking both fighters with world-bounds clamp and deterministic trauma screen shake.
- **`game-anim-tick`**: 6-state fighter animation state machines (`Idle`, `Run`, `Jump`, `Attack`, `Hurt`, `KoOrVictory`).
- **`game-entity-handles`**: ABA-safe generational `EntityAllocator` + `SparseSet` for energy bolts, hit sparks, and arena power-ups.
- **`game-replay-checkpoint`**, **`arcade-sfx`**, **`audio-mixer-realtime`**, **`pcm-audio`**, **`game-clock`**, **`game-input-frame`**, **`window-core`**, **`window-cadence-input`** (+ target-gated `window-win32`/`window-appkit`), and **`paint-vm-ascii`**.

## Stages

1. **Foundry Deck** — Symmetric steel deck with central girder bridge, side perches, and outer plasma pits.
2. **Sky Pillars** — Twin alloy pillars flanking a central one-way sky-bridge and tiered platforms.
3. **Storm Spire** — Raised central alloy altar with tiered storm ledges and corner lightning pits.

## Usage

```bash
# Headless AI-vs-AI duel with simulated latency=4 and full dual-peer rollback verification
cargo run --locked --release -- --mode headless --stage 1 --frames 240 --latency 4 --demo --verify-rollback

# Verify GAP1 asset pack integrity & CWE-22 path-traversal rejection
cargo run --locked --release -- --verify-assets

# Live terminal ASCII duel (P1 vs AI)
cargo run --locked --release -- --mode ascii --stage 1 --frames 240

# Native window mode (Windows / macOS) with live HUD title bar
cargo run --locked --release -- --mode window --stage 1 --frames 3600
```

## Security & Quality Guarantees

- `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`, `print!`, `println!`, or `eprintln!` in `src/*.rs`.
- 100% pure-integer / `Q24.8` fixed-point simulation and `DrawCommand` emission.
- `required_capabilities.json` declares only `stdin:read`, `stdout:write`, `ui:write`, and `ui:event` (no `fs:*`, no `ui:present`).
- Verified against `CWE-20`, `CWE-22`, `CWE-117`, `CWE-176`, `CWE-190`, `CWE-345`, `CWE-400`, and `CWE-835` in `tests/hostile_inputs.rs`.
