# play-arena2d

Deterministic, hostile-input-hardened **2D Top-Down Wave Arena Shoot-'Em-Up** (`ITEM-35`) composing **all seven** merged Phase 3 2D engine bricks in pure integer / `Q24.8` fixed-point simulation:

- **`game-render-list` (`GBL-057`)**: Simulation emits strictly pure-integer `DrawCommand`s (`Clear`, `TileSpan` parallax/floor/pillars, `Line` sniper/boss laser telegraph beams & aim reticle, Y-sorted `Sprite` entities/projectiles/pickups/sparks, and `PushClip`/`FillRect`/`PopClip` HUD scissor bars) into `RenderList`, seals a `FinalizedFrame` with canonical SHA-256 `render_hash` and `GRL1` wire codec, and hands ONLY `FinalizedFrame` to the decoupled host rasterizer (`320x180` `pixel-container` + `tilemap2d` + `sprite-oam` + `palette-indexed`).
- **`game-entity-handles`**: ABA-safe generational `EntityAllocator`, dense `SparseSet` component stores, and canonical `TickScheduler`.
- **`game-grid-nav`**: Weighted A* kiting and multi-goal Dijkstra enemy pursuit around arena pillars, coolant slow-fields (`cost = 4`), and plasma hazard conduits (`cost = 3`).
- **`physics2d-kinematic`**: Zero-gravity fixed-point `step_topdown_body` swept-AABB wall sliding and hazard conduit detection.
- **`camera2d-viewport`**: Pixel-snapped `320x180` camera tracking, deadzone, aim lookahead, world-bounds clamp, quadratic trauma shake, and `1/2`-rate parallax grid scroll.
- **`game-anim-tick`**: Shared `AnimBank` with per-entity `AnimStateMachine` and `AnimPlayer` emitting frame-entry `AnimEvent` cues.
- **`game-replay-checkpoint`**: Live `GRC1` replay recording/verification (`--verify-replay`) and SHA-256 `CheckpointStore` ring supporting in-game deterministic **Rewind** (`U` / `R` / `REWIND`).

Layered over `arcade-sfx`, `audio-mixer-realtime`, `pcm-audio`, `game-clock`, `game-input-frame`, `window-core`, `window-cadence-input` (+ target-gated `window-win32` / `window-appkit`), and `paint-vm-ascii`.

## Arena Waves

1. **Wave 1: Neon Courtyard** — 4 cover pillars, Chaser drones, Dasher interceptors, Shield cell, and Overdrive core.
2. **Wave 2: Pillar Crucible** — dense cover pillars, coolant slow-fields (`cost = 4`), plasma hazard conduits (`cost = 3`), Sniper turrets with laser telegraph beams, Chasers, and Dashers.
3. **Wave 3: Reactor Core** — central reactor chamber with cover pillars, hazard edges, Snipers, Chasers, and the **Core Overlord** wave boss.

## Usage

```bash
# Headless deterministic demo with full GRC1 + GRL1 verification
cargo run --locked --release -- --mode headless --wave 1 --frames 180 --demo --verify-replay

# Full 3-wave campaign demo + GRC1/GRL1 verification
cargo run --locked --release -- --mode headless --wave 1 --frames 2400 --demo --verify-replay --verify-render-list

# Interactive or demo terminal ASCII mode
cargo run --locked --release -- --mode ascii --wave 1 --frames 60 --demo
printf "RIGHT\nAIM 32 0\nSTEP 12\nDASH\nFIRE\nREWIND\nQUIT\n" | cargo run --locked -- --mode ascii --scripted --verify-replay

# Native window mode (Windows / macOS) with live HUD title bar & pointer aim
cargo run --locked --release -- --mode window --wave 1 --frames 3600
```

## CLI Options

- `--mode <headless|ascii|window>` — Presentation output mode (default: `headless`)
- `--wave <1|2|3>` — Starting arena wave (default: `1`)
- `--frames <N>` — Frame cap `0..=60000` (default: `180`)
- `--seed <N>` — Deterministic `u64` seed (default: `2026`)
- `--hz <60|120|240>` — Display refresh cadence (default: `60`)
- `--demo` — Run autonomous `game-grid-nav` A* kiting autopilot
- `--scripted` — Read bounded command lines from stdin
- `--verify-replay` — Encode `GRC1` replay, decode, re-simulate from scratch, and assert bit-identical `state_hash`, `render_hash`, `fb_hash`, and `audio_hash`
- `--verify-render-list` — Verify `GRL1` wire roundtrip & host rasterizer framebuffer parity every frame
- `-h, --help`, `-V, --version` — Print usage or version

## Security & Quality Guarantees

- `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]` crate-wide.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`, `print!`, `println!`, or `eprintln!` in `src/*.rs`.
- 100% pure integer / `Q24.8` fixed-point gameplay simulation and render-list emission.
- Control-character sanitization (`CWE-117`) on all CLI and script diagnostic messages.
- `required_capabilities.json` declares only `stdin:read`, `stdout:write`, `ui:write`, and `ui:event` (no `fs:*`, no `ui:present`).
- Verified against `CWE-20`, `CWE-117`, `CWE-190`, `CWE-345`, `CWE-400`, and `CWE-835` in `tests/hostile_inputs.rs`.
