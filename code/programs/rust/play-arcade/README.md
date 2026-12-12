# play-arcade

Unified deterministic playable arcade host (`ITEM-20` / Playable Shell 2) wiring
`game-pong`, `game-breakout`, and `game-monster-rpg` through `window-core`,
`window-cadence-input` (`UI11b`), `game-clock`, `paint-batch-tiles`,
`paint-vm-ascii`, `pixel-container`, `audio-mixer-realtime`, and `pcm-audio`.

## Architecture

```text
  WindowEvent / ScriptCommand / Demo AI
        │
        ▼  InputNormalizer + CadenceScheduler (60 / 120 / 240 Hz)
  GameInputFrame ──► [Optional WCIS v1 InputStreamRecorder]
        │
        ▼  step_{pong,breakout,rpg}_with_clock
  SpriteQuad[] + SfxBank<4>
        ├──► paint-batch-tiles (PaintScene) ──► paint-vm-ascii / PixelContainer
        └──► render_*_audio_into ──► PcmRingBuffer ──► RealtimeMixerState / PcmAudio
```

## Usage

```bash
# Deterministic autonomous demos
cargo run --locked -- --game pong --demo --frames 180 --mode headless
cargo run --locked -- --game breakout --demo --frames 180 --mode ascii
cargo run --locked -- --game rpg --demo --hz 120 --frames 120 --mode headless

# Scripted input and WCIS v1 stream record / replay
printf "LEFT\nACTION\nSTEP 30\nQUIT\n" | cargo run --locked -- --game breakout --scripted --record-stream session.wcis
cargo run --locked -- --game breakout --replay-stream session.wcis
```

## CLI Options

- `--game <pong|breakout|rpg>` — Select arcade title (default: `pong`)
- `--seed <N>` — Deterministic `u64` PRNG seed (default: `1972`)
- `--hz <60|120|240>` — Display refresh cadence (default: `60`)
- `--frames <N>` — Frame cap `0..=60000` (default: `180`)
- `--mode <headless|ascii|window>` — Presentation output mode (default: `headless`)
- `--demo` — Run autonomous deterministic demonstration
- `--scripted` — Read bounded command lines from stdin
- `--record-stream <PATH>` — Record `WCIS` v1 binary input stream
- `--replay-stream <PATH>` — Replay and verify `WCIS` v1 binary input stream
- `-h, --help`, `-V, --version` — Print usage or version

## Security & Platform Notes

- Enforces `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and zero
  `.unwrap()`/`.expect()`/`panic!`/`print!`/`println!`/`eprintln!` in `src/*.rs`.
- Parses `std::env::args_os().skip(1)` (`CliError::InvalidUtf8Argument`, exit `2`).
- Handles `ErrorKind::BrokenPipe` cleanly on stdout/stderr (exit `0`).
- Bounds line reads (`MAX_INPUT_LINE_BYTES = 4096`, `MAX_LINE_DRAIN_BYTES = 1048576`),
  interactive retries (`MAX_INVALID_ATTEMPTS = 1024`), frame counts (`60000`),
  frame event batches (`256`), and `WCIS` stream blobs (`MAX_STREAM_BYTES`).
- Native window backends (`window-win32`, `window-appkit`) are platform-gated so
  Linux CI remains 100% headless-safe with zero display-server dependencies.
