# play-gameboy

Playable Shell 6: deterministic Game Boy (LR35902 / DMG) console host wiring
the DMG PPU (`sim-gameboy-ppu`), 4-channel APU, hardware timers, and
`ROM-only`/`MBC1`/`MBC2`/`MBC3`/`MBC5` mappers (`sim-gameboy-apu-mbc`), a
zero-allocation SM83 CPU interpreter, `pixel-container`,
`audio-mixer-realtime`, `window-core`, `window-cadence-input` (`UI11b`), and
`coding_adventures_sha256`.

## Built-in Clean-Room Demo ROMs

- `testcard` (`ROM-ONLY`, 32 KiB): configures `BGP`, 2bpp tiles, and `$9800` BG
  tilemap to render a 160x144 4-shade DMG test pattern + plays a square-wave
  chime on APU CH1.
- `sprite-mover` (`MBC1`, 64 KiB): switches MBC1 ROM banks, polls `$FF00` P1
  joypad D-pad/A/B input, moves an OAM sprite smoothly via `$FF46` OAM DMA, and
  triggers CH1 pulse / CH4 noise SFX on A/B press.
- `stat-raster` (`MBC5`, 64 KiB): exercises MBC5 ROM banking, `LYC`/`STAT`
  mid-screen raster split (`$0048`), Window layer HUD (`WY`/`WX`), `TIMA` timer
  IRQ (`$0050`), and multi-channel APU output.

## Usage

```bash
# Autonomous showcase of all 3 built-in demo ROMs
cargo run --locked -- --demo

# Specific built-in ROM with DMG stereo audio meter
cargo run --locked -- --rom testcard --frames 2 --audio-meter

# Software window-core host with STAT raster split ROM and audio meter
cargo run --locked -- --mode window --rom stat-raster --frames 2 --audio-meter

# Scripted Joypad input + WCIS v1 stream recording and replay
cargo run --locked -- --rom sprite-mover --scripted "pad Right+A; step 4; release A; step 2; quit" --record-stream gb.wcis
cargo run --locked -- --rom sprite-mover --replay-stream gb.wcis
```

## CLI Options

- `--rom <testcard|sprite-mover|stat-raster>` (default: `testcard`)
- `--gb <path>` — Load an external DMG `.gb` ROM (`<= 8 MiB`)
- `--demo` — Run a short deterministic showcase of all 3 built-in demo ROMs
- `--mode <ascii|headless|window>` (default: `ascii`)
- `--frames <1..=1024>` (default: `8`)
- `--sample-rate <8000..=192000>` (default: `44100`)
- `--width <16..=160>` (default: `80`)
- `--height <8..=64>` (default: `24`)
- `--palette <green|grey>` (default: `green`)
- `--scripted <cmds>` — Run `step`, `pad`, `press`, `release`, `reset`, `quit` (or `-` for stdin)
- `--record-stream <path>` / `--replay-stream <path>` — `WCIS` v1 streams (`<= 4 MiB`)
- `--audio-meter` — Emit DMG stereo PCM16 peak/RMS/SHA-256 meter in all modes
- `-h, --help`, `-V, --version`

## Security & Determinism Guarantees

- `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero third-party crates.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
  `print!`, `println!`, or `eprintln!` in `src/`.
- `size_of::<GbShellHost>() <= 8 KiB` enforced at compile time and in tests.
- Zero per-frame heap allocations during console stepping.
- Fail-closed CLI validation (exit `2` on invalid UTF-8 args or conflicting flags)
  and `BrokenPipe` safety (exit `0`).
- Atomic `step_with_window_events` validating the full event batch, delta bounds,
  and `WCIS` capacity before mutating host state.
