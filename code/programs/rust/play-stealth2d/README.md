# play-stealth2d

Deterministic, hostile-input-hardened **2D Stealth Dungeon Heist** (`ITEM-39`) showcasing **`lighting2d-visibility`** and **`particles2d-pool`** alongside **`game-asset-pack` (`GAP1`)**, **`game-render-list` (`GRL1`)**, and all Phase 3 2D engine bricks in 100% pure integer / `Q24.8` fixed-point simulation:

- **`lighting2d-visibility`**: Real-time 8-octant symmetric shadowcasting player FOV (`VisibilityState::{Unexplored, Explored, Visible}` fog-of-war), guard LOS vision cones, smoke-bomb `CellOpacity::Opaque` occlusion, and multi-source dynamic flickering torchlight + sentinel lanterns (`compute_lighting`).
- **`particles2d-pool`**: Pre-allocated `ParticlePool` (`Q24.8`, `OverflowPolicy::OverwriteOldest`) emitting deterministic wall-torch embers, smoke-bomb puffs, shadow-dash puffs, loot sparkles, and alarm sparks rendered as pure-integer `DrawCommand::FillRect` into `RenderList`.
- **`game-asset-pack` (`GAP1`)**: 3 handcrafted heist stages, `Bpp4` tileset/sprites, and 16-color palettes packed into `GAP1` and loaded exclusively via verified `decode()` + `get_by_path()`.
- **`game-render-list` (`GRL1`)**: Simulation emits strictly pure-integer `DrawCommand`s (`Clear`, `TileSpan`, `Line`, Y-sorted `Sprite`, `FillRect` fog/lighting/particles, and `PushClip`/`FillRect`/`PopClip` HUD scissor bars) into `RenderList` -> `FinalizedFrame` (SHA-256 `render_hash`) passed exclusively to the decoupled `320x180` host rasterizer (`pixel-container` + `tilemap2d` + `sprite-oam` + `palette-indexed`).
- **`game-grid-nav`**: Guard patrol routes, alert investigation A* pathing, and `--demo` weighted A* stealth autopilot routing around guard zones, cistern water (`cost = 4`), and laser conduits (`cost = 3`).
- **`game-entity-handles`**, **`physics2d-kinematic`**, **`camera2d-viewport`**, **`game-anim-tick`**, **`game-replay-checkpoint`** (`GRC1` replay + SHA-256 `CheckpointStore` Rewind), `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `game-clock`, `game-input-frame`, `window-core`, `window-cadence-input`, and `paint-vm-ascii`.

## Heist Stages

1. **Stage 1: Lantern Vault** — Stone vaults, flickering wall torches (`T`), shadow alcoves (`:`), patrol guards (`G`), smoke supply (`B`), 3 loot gems (`$`), and locked extraction gate (`E`).
2. **Stage 2: Shadow Cistern** — Flooded cistern water (`~`, `cost = 4`), toggling laser tripwires (`^`), shadow alcoves (`:`), patrol guards (`G`), carried-light lantern sentinel (`S`), 3 loot gems (`$`), and extraction gate (`E`).
3. **Stage 3: Obsidian Treasury** — Twin lantern sentinels (`S`), patrol guards (`G`), laser tripwires (`^`), obsidian cover pillars, 4 loot gems (`$`), and extraction gate (`E`).

## Usage

```bash
# Headless deterministic demo with GRC1 + GRL1 + GAP1 verification
cargo run --locked --release -- --mode headless --stage 1 --frames 180 --demo --verify-replay --verify-render-list --verify-assets

# Full 3-stage heist campaign demo + GRC1/GRL1/GAP1 verification
cargo run --locked --release -- --mode headless --stage 1 --frames 3000 --demo --verify-replay --verify-render-list --verify-assets

# Interactive or demo terminal ASCII mode (honoring fog-of-war)
cargo run --locked --release -- --mode ascii --stage 1 --frames 60 --demo
printf "RIGHT\nAIM 32 0\nSTEP 12\nSMOKE\nDASH\nREWIND\nQUIT\n" | cargo run --locked -- --mode ascii --scripted --verify-replay

# Native window mode (Windows / macOS) with live HUD title bar
cargo run --locked --release -- --mode window --stage 1 --frames 3600
```

## CLI Options

- `--mode <headless|ascii|window>` — Presentation output mode (default: `headless`)
- `--stage <1|2|3>` — Starting heist stage (default: `1`)
- `--frames <N>` — Frame cap `0..=60000` (default: `180`)
- `--seed <N>` — Deterministic `u64` seed (default: `2026`)
- `--hz <60|120|240>` — Display refresh cadence (default: `60`)
- `--demo` — Run autonomous FOV/lighting + weighted A* stealth autopilot
- `--scripted` — Read bounded command lines from stdin
- `--verify-replay` — Encode `GRC1` replay, decode, re-simulate from scratch, and assert bit-identical hashes
- `--verify-render-list` — Verify `GRL1` wire roundtrip & host rasterizer framebuffer parity every frame
- `--verify-assets` — Verify `GAP1` decode, SHA-256 pack digest, `AssetId`s, and `get_by_path()` lookups
- `-h, --help`, `-V, --version` — Print usage or version

## Security & Quality Guarantees

- `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`, `print!`, `println!`, or `eprintln!` in `src/*.rs`.
- 100% pure integer / `Q24.8` fixed-point gameplay simulation and render-list emission.
- Control-character sanitization (`CWE-117`) on all CLI and script diagnostic messages.
- `required_capabilities.json` declares only `stdin:read`, `stdout:write`, `ui:write`, and `ui:event` (zero `fs:*`, zero `net:*`, zero `ui:present`).
- Verified against `CWE-20`, `CWE-22`, `CWE-117`, `CWE-190`, `CWE-345`, `CWE-400`, and `CWE-835` in `tests/hostile_inputs.rs`.
