# play-3d

Unified deterministic 3D playable shell (`ITEM-23` / Playable Shell 3)
integrating **Labyrinth 3D** (`game-labyrinth3d`) and **6-DOF Flight Simulator**
(`game-flight-sim`) across headless verification, terminal ASCII (`paint-vm-ascii`
and luminance downsampling), software RGBA8 (`pixel-container`), and optional
native `window-core` presentation (`window-win32` / `window-appkit`).

## Binaries

- `play-3d` — Unified launcher (`--game labyrinth|flight`, default: `labyrinth`)
- `play-labyrinth3d` — Dedicated Labyrinth 3D binary (`Raycast25D` & `Software3D`)
- `play-flight-sim` — Dedicated 6-DOF Flight Simulator binary (`runway` & `level`, `GFDR` black-box recording/replay)

## Architecture

```text
  WindowEvent / ScriptCommand / Demo AI
        │
        ▼  InputNormalizer + CadenceScheduler (60 / 120 / 240 Hz, UI11b)
  GameInputFrame ──► [Optional WCIS v1 InputStreamRecorder]
        │
        ├──► Labyrinth 3D (game-labyrinth3d: Raycast25D / Software3D)
        │      └──► PixelContainer + Z-buffer ──► ASCII / Native Window
        │
        └──► Flight Simulator (game-flight-sim + terrain-lod + render3d-gpu-bridge)
               ├──► Optional GFDR v1 BlackBoxRecorder
               └──► PixelContainer + cockpit-hud-paint ──► paint-vm-ascii / Window
```

## Usage

```bash
# Labyrinth 3D autonomous demos (2.5D raycaster & 3D Z-buffered rasterizer)
cargo run --locked --bin play-labyrinth3d -- --demo --renderer raycast --frames 120 --mode headless
cargo run --locked --bin play-labyrinth3d -- --demo --renderer soft3d --frames 120 --mode ascii

# 6-DOF Flight Simulator autonomous demos (runway takeoff & level trim)
cargo run --locked --bin play-flight-sim -- --demo --scenario runway --frames 180 --mode headless
cargo run --locked --bin play-flight-sim -- --demo --scenario level --camera chase --mode ascii

# Unified launcher
cargo run --locked --bin play-3d -- --game flight --demo --frames 60 --mode headless

# Scripted input and WCIS v1 stream record / replay
printf "FORWARD\nACTION\nSTEP 20\nQUIT\n" | cargo run --locked --bin play-labyrinth3d -- --scripted --record-stream lab.wcis
cargo run --locked --bin play-labyrinth3d -- --replay-stream lab.wcis

# GFDR v1 black-box flight data record / bit-exact replay
cargo run --locked --bin play-flight-sim -- --demo --scenario runway --frames 60 --record-fdr flight.gfdr
cargo run --locked --bin play-flight-sim -- --replay-fdr flight.gfdr
```

## CLI Options

- `--game <labyrinth|flight>` — Select title (`play-3d` launcher; default: `labyrinth`)
- `--seed <N>` — Deterministic `u64` PRNG seed (default: `1992`)
- `--terrain-seed <N>` — Terrain synthesis seed for Flight Simulator (default: `42`)
- `--hz <60|120|240>` — Display refresh cadence (default: `60`)
- `--frames <N>` — Frame cap `0..=60000` (default: `180`)
- `--width <N>` — Software framebuffer width `1..=1024` (default: `320`)
- `--height <N>` — Software framebuffer height `1..=1024` (default: `200`)
- `--renderer <raycast|soft3d>` — Labyrinth 3D renderer (default: `raycast`)
- `--scenario <runway|level>` — Flight Simulator initial scenario (default: `runway`)
- `--camera <cockpit|chase>` — Flight Simulator camera mode (default: `cockpit`)
- `--mode <headless|ascii|window>` — Presentation output mode (default: `headless`)
- `--demo` — Run autonomous deterministic demonstration
- `--scripted` — Read bounded command lines from stdin
- `--record-stream <PATH>` — Record `WCIS` v1 binary input stream
- `--replay-stream <PATH>` — Replay and verify `WCIS` v1 binary input stream
- `--record-fdr <PATH>` — Record `GFDR` v1 black-box flight recording (Flight Simulator)
- `--replay-fdr <PATH>` — Replay and verify `GFDR` v1 black-box flight recording
- `-h, --help`, `-V, --version` — Print usage or version

## Security & Platform Notes

- Enforces `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and zero
  `.unwrap()`/`.expect()`/`panic!`/`todo!`/`unimplemented!`/`print!`/`println!`/`eprintln!` in `src/*.rs`.
- Parses `std::env::args_os().skip(1)` (`CliError::InvalidUtf8Argument`, exit `2`).
- Handles `ErrorKind::BrokenPipe` cleanly on stdout/stderr (exit `0`).
- Bounds line reads (`MAX_INPUT_LINE_BYTES = 4096`, `MAX_LINE_DRAIN_BYTES = 1048576`),
  interactive retries (`MAX_INVALID_ATTEMPTS = 1024`), frame counts (`60000`),
  framebuffer dimensions (`1024x1024`), frame event batches (`256`), and
  `WCIS` / `GFDR` file reads via `.take(cap + 1)`.
- Shadow-steps `CadenceScheduler` and `InputNormalizer` and validates all
  `WindowEvent` batches upfront for atomic rollback on error; rejects
  conflicting `--mode window` + `--scripted`/`--replay-stream`/`--replay-fdr`
  both in CLI parsing and inside `run_with_window_backend`.
- Native window backends (`window-win32`, `window-appkit`) are platform-gated so
  Linux CI remains 100% headless-safe with `render3d-gpu-bridge` (`default-features = false`).
