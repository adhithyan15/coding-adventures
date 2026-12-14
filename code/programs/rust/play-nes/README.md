# play-nes

Playable Shell 5: deterministic Nintendo Entertainment System (NES) console host
wiring the Ricoh 2C02 PPU (`sim-nes-ppu`), Ricoh 2A03 APU and cartridge mappers
(`sim-nes-apu-mappers`), MOS 6502 CPU (`mos6502-simulator`), `pixel-container`,
`audio-mixer-realtime`, `window-core`, `window-cadence-input`, and
`coding_adventures_sha256`.

## Built-in Clean-Room Demo ROMs

- `testcard` (`NROM`, Mapper `0`): 2C02 palette/nametable test card, Sprite 0 hit,
  `$4014` OAM DMA, Pulse 1 + Triangle chiptune, and `$4016` joypad-driven `PPUSCROLL`.
- `sprite-mover` (`MMC1`, Mapper `1`): `$4016` joypad-driven Sprite 0 movement,
  `$4014` OAM DMA, Pulse/Noise SFX on `A`/`B`, and CHR banking on `Select`.
- `mmc3-scanline` (`MMC3`, Mapper `4`): PRG/CHR banking (`$8000`/`$8001`), PPU A12
  scanline IRQ mid-screen split scroll (`$C000`/`$C001`/`$E001`), and dual-Pulse tone.

## Usage

```bash
# Autonomous demo in ASCII mode
cargo run --locked -- --demo

# Specific built-in ROM with 2A03 audio meter
cargo run --locked -- --rom testcard --frames 2 --audio-meter

# Software window-core host with MMC3 scanline IRQ ROM and audio meter
cargo run --locked -- --mode window --rom mmc3-scanline --frames 2 --audio-meter

# Scripted Joypad 1 input + WCIS v1 stream recording and replay
cargo run --locked -- --rom sprite-mover --scripted "pad Right+A; step 4; release A; step 2; quit" --record-stream nes.wcis
cargo run --locked -- --rom sprite-mover --replay-stream nes.wcis
```

## CLI Options

- `--rom <testcard|sprite-mover|mmc3-scanline>` (default: `testcard`)
- `--nes <path>` — Load an external iNES `.nes` ROM (`<= 1 MiB`)
- `--demo` — Run autonomous deterministic demo inputs
- `--mode <ascii|headless|window>` (default: `ascii`)
- `--frames <1..=1024>` (default: `8`)
- `--sample-rate <8000..=192000>` (default: `44100`)
- `--width <16..=160>` (default: `80`)
- `--height <8..=64>` (default: `24`)
- `--scripted <cmds>` — Run `step`, `pad`, `press`, `release`, `reset`, `quit` (or `-` for stdin)
- `--record-stream <path>` / `--replay-stream <path>` — `WCIS` v1 streams (`<= 4 MiB`)
- `--audio-meter` — Emit 2A03 PCM16 peak/RMS/SHA-256 meter in all modes
- `-h, --help`, `-V, --version`

## Security & Determinism Guarantees

- `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero third-party crates.
- Zero `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`,
  `.chunks_exact`, `print!`, `println!`, or `eprintln!` in `src/`.
- `size_of::<NesShellHost>() <= 8 KiB` enforced at compile time and in tests.
- Fail-closed CLI validation (exit `2` on invalid UTF-8 args or conflicting flags)
  and `BrokenPipe` safety (exit `0`).
- Atomic `step_with_window_events` validating the full event batch, delta bounds,
  and `WCIS` capacity before mutating host state.
