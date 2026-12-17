# play-platformer2d

Deterministic, hostile-input-hardened **2D precision platformer** (`ITEM-31a`) —
the first playable game built purely by composing the validated 2D engine bricks.
Standalone `[workspace]` binary + library, `#![forbid(unsafe_code)]`, zero
third-party crates, 100% integer / fixed-point simulation.

## Bricks composed (nothing re-implemented)

| Concern | Brick |
|---------|-------|
| Swept-AABB movement, gravity, coyote time, jump buffer, variable jump height, one-way planks, hazard tiles | `physics2d-kinematic` |
| Pixel-snapped follow camera, deadzone, lookahead, world clamp, landing / hurt trauma shake, 3-layer parallax | `camera2d-viewport` |
| Player idle / run / jump / fall / hurt / win state machine; coin, spring, checkpoint, beetle, pop, goal clips | `game-anim-tick` |
| ABA-safe generational handles + dense storage for coins, springs, checkpoints, beetles, pops, goal | `game-entity-handles` |
| 4 bpp tileset, 4 palette banks (main / hazy far / near / hurt flash), parallax tile layers | `palette-indexed`, `tilemap2d` |
| 128-slot sprite OAM, back-to-front priority, h-flip texel sampling | `sprite-oam` |
| 320x180 RGBA8 framebuffer | `pixel-container` |
| Jump, coin, spring, checkpoint, hurt, stage-clear SFX (deterministic mix -> audio hash) | `arcade-sfx` |
| Fixed 60 Hz accumulator; held -> pressed / released edges | `game-clock`, `game-input-frame` |
| Native window, wall-clock cadence, keyboard normalization | `window-core`, `window-cadence-input`, `window-win32` / `window-appkit` |

## Architecture

```text
 Demo autopilot / --script / stdin lines / WindowEvent ─► InputNormalizer
                         │ held mask
                         ▼  game_input_frame::reduce_frame (edges)
 game-clock (headless/ascii) | CadenceScheduler (window) ─► steps_to_run (<= 8)
                         ▼
 Game::step ── physics2d-kinematic ─► entity interactions (SparseSet<Entity>)
           ├─ patrols / anim ticks / pop expiry ─► AnimStateMachine (player)
           ├─ Camera2D::step (deadzone, lookahead, shake)  └─► SfxBank<4>
           ▼
 Renderer ── tilemap2d layers (sky, far 1/4, near 1/2, playfield 1/1)
          └─ sprite-oam OamTable ─► PixelContainer ─► FNV-1a fb hash
```

## Stages

1. **Sunlit Meadow** — steps, a plateau, three small pits, coins.
2. **Sky Bridges** — one-way plank bridges over wide gaps, springs that launch
   over an 8-tile wall.
3. **Spire Gauntlet** — checkpoints, spike strips, stone staircases, and
   patrolling beetles fenced in by blocks.

All three are proven completable in `tests/integration.rs` by the deterministic
autopilot; stage 1 is cleared with zero deaths.

## Usage

```bash
# Native window (Windows / macOS): arrows or WASD move, Space / Z / W / Up jump,
# Down / S drops through planks, Esc / Q quits.
cargo run --locked --release -- --stage 1

# Deterministic verification: one summary line with state / framebuffer / audio hashes.
cargo run --locked --release -- --mode headless --stage 1 --frames 180 --demo

# Terminal renderer: attract mode, scripted input, or interactive script lines.
cargo run --locked --release -- --mode ascii --stage 2 --frames 900 --demo --ascii-every 30
cargo run --locked --release -- --mode ascii --stage 1 --script "R:40 RJ:18 R:60"
cargo run --locked --release -- --mode ascii --stage 3        # type 'R:20 RJ:12', 'q' quits
```

Script steps are `<keys>[:<frames>]` with keys `L R U D J N` (e.g. `R:30 RJ:12 N:5 DJ`).

> [!NOTE]
> `window-core` does not yet expose a pixel-present API, so `--mode window`
> drives the game from native keyboard events at 60 Hz, renders the framebuffer
> every presented frame, and shows a live HUD in the window title. Blitting the
> framebuffer into the window is a follow-up for a future window-present brick.

## Hardening

* `CWE-20`: strict validation of every flag (mode, stage `1..=3`, frames
  `1..=216000`, seed `u64` decimal/hex, `--ascii-every 1..=3600`, scripts);
  unknown / duplicate / value-less flags and `--demo` + `--script` rejected.
* `CWE-176`: non-UTF-8 `argv` -> exit code `2`.
* `CWE-190`: checked parsing (no wrapping), saturating counters, `i64`
  geometry, clamped per-frame tick budget.
* `CWE-400` / `CWE-835`: `MAX_ARGS = 32`, `MAX_ARG_BYTES = 8192`, script
  `<= 4096` bytes / `512` steps, stage `<= 256x64` with `<= 192` spawns,
  `MAX_ENTITIES = 256`, `MAX_EVENTS_PER_FRAME = 256`, `MAX_TICKS_PER_FRAME = 8`,
  bounded stdin lines (`4 KiB`, `1 MiB` drain, `64` invalid attempts), fixed
  320x180 viewport, every loop bounded by `MAX_FRAMES`.
* `CWE-117` / `CWE-150`: echoed values are truncated and stripped of control
  characters.

## Verification

```bash
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
```
