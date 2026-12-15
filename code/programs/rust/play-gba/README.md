# play-gba

Playable Shell 7: deterministic Game Boy Advance (ARM7TDMI / AGB) console host
wiring the GBA PPU & 4-channel DMA controller (`sim-gba-ppu-dma` / `GAME29a`),
DirectSound FIFO A/B, legacy DMG 1-4 APU, and cascading Timers 0-3
(`sim-gba-audio-timer` / `GAME29b`), `arm7tdmi-simulator` types, a
zero-allocation 32-bit GBA bus ARM7TDMI core, `pixel-container`,
`audio-mixer-realtime`, `window-core`, `window-cadence-input` (`UI11b`), and
`coding_adventures_sha256`.

## Built-in Clean-Room Demo ROMs

- `mode3-bars`: Mode 3 `240x160` RGB555 color bars / gradient testcard + DMG CH1
  pulse/sweep chime.
- `sprite-mover`: Mode 0 tiled background + OAM sprite moved smoothly by GBA
  `KEYINPUT` (`0x0400_0130` active-low D-pad/A/B/L/R/Start/Select) + DMG CH1/CH4
  audio SFX on A/B press.
- `dma-directsound`: Mode 4 `240x160` 8bpp paletted bitmap blitted from ROM via
  DMA3 + `BLDCNT`/`BLDY` brightness pulse + Timer 0 + DMA1 DirectSound FIFO A
  stereo PCM playback.

## Usage

```bash
# Autonomous showcase of all 3 built-in demo ROMs
cargo run --locked -- --demo

# Specific built-in ROM with GBA stereo audio meter
cargo run --locked -- --rom mode3-bars --frames 2 --audio-meter

# Software window-core host with DirectSound + DMA3 ROM and audio meter
cargo run --locked -- --mode window --rom dma-directsound --frames 2 --audio-meter

# Scripted KEYINPUT + WCIS v1 stream recording and replay
cargo run --locked -- --rom sprite-mover --scripted "pad Right+A; step 4; release A; step 2; quit" --record-stream gba.wcis
cargo run --locked -- --rom sprite-mover --replay-stream gba.wcis
```

## CLI Options

- `--rom <mode3-bars|sprite-mover|dma-directsound>` (default: `mode3-bars`)
- `--gba <path>` - Load an external `.gba` ROM (`<= 32 MiB`)
- `--demo` - Run a short deterministic showcase of all 3 built-in demo ROMs
- `--mode <ascii|headless|window>` (default: `ascii`)
- `--frames <1..=1024>` (default: `8`)
- `--sample-rate <8000..=192000>` (default: `32768`)
- `--width <16..=160>` (default: `80`)
- `--height <8..=64>` (default: `24`)
- `--scripted <cmds>` - Run `step`, `pad`, `press`, `release`, `reset`, `quit` (or `-` for stdin)
- `--record-stream <path>` / `--replay-stream <path>` - `WCIS` v1 streams (`<= 4 MiB`)
- `--audio-meter` - Emit GBA stereo PCM16 peak/RMS/SHA-256 meter in all modes
- `-h, --help`, `-V, --version`

## Security & Determinism Guarantees

- `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero third-party crates.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
  `print!`, `println!`, or `eprintln!` in `src/`.
- `size_of::<GbaShellHost>() <= 8 KiB` enforced at compile time and in tests.
- Zero per-frame heap allocations during hot frame stepping (`tests/no_alloc.rs`).
- Bounded reads (`--gba <= 32 MiB`, `WCIS <= 4 MiB`, bounded `--scripted -` line
  reader), fail-closed CLI validation (exit `2` on invalid UTF-8 args or
  conflicting flags), and `BrokenPipe` safety (exit `0`).
- Atomic `step_with_window_events` validating the full event batch, delta bounds,
  and `WCIS` capacity before mutating host state.
