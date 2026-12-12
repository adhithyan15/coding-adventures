# sim-nes-apu-mappers

Ricoh 2A03 NES Audio Processing Unit (APU) simulator, hardened iNES (`NES\x1a`) ROM parser, `NROM` (0) / `MMC1` (1) / `MMC3` (4) cartridge mappers with PPU A12 scanline IRQ, and integrated `NesConsoleBus` (`GAME27b`).

## Architecture

- **Pure Tier 0 Core (`"capabilities": []`, `PureCapabilities`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`)**:
  - **Ricoh 2A03 APU (`$4000`–`$4017`)**:
    - Pulse 1 & 2 (`$4000`–`$4007`): 4 duty cycles (`12.5%`, `25%`, `50%`, `75%`), 11-bit timer, 32-entry length counter, volume envelope, and sweep unit implementing the authentic Pulse 1 one's-complement vs Pulse 2 two's-complement negate quirk and `< 8` / `> 0x7FF` muting.
    - Triangle (`$4008`–`$400B`): 32-step DAC (`15..=0`, `0..=15`), 7-bit linear counter with reload/control flag, and length counter.
    - Noise (`$400C`–`$400F`): 15-bit LFSR seeded to `1` (never `0`), mode bit-1 (32,767-step) vs bit-6 (93-step metallic loop), 16-entry NTSC period table, envelope, and length counter.
    - DMC (`$4010`–`$4013`): 16-entry NTSC rate table, 7-bit DAC (`0..=127` clamped `±2`), sample address `$C000 + A*64` wrapping `$FFFF -> $8000` on fetch, length `L*16 + 1`, loop + IRQ flags, and caller-supplied bounded `DmcMemoryReader` returning DMA stall cycles.
    - Status (`$4015`) & Frame Counter (`$4017`): 4-step (60 Hz + IRQ) and 5-step (48 Hz, immediate quarter+half clock, no IRQ) modes.
    - Authentic zero-guarded non-linear Pulse + TND mixer (`mix_2a03_nonlinear`), zero-alloc deterministic downsampling from `1.789773 MHz` to validated `8_000..=192_000` Hz, and integration with `pcm-audio` and `audio-mixer-realtime`.
  - **Hardened iNES Loader & Mappers**:
    - Checked-arithmetic `NES\x1a` parser with optional 512-byte trainer extraction and CWE-400 caps (`512 KiB` PRG, `256 KiB` CHR, `32 KiB` PRG-RAM).
    - `NROM` (0), `MMC1` (1, 5-bit shift register, bit-7 reset -> PRG mode 3, dynamic mirroring, PRG/CHR banking), and `MMC3` (4, 8 KiB PRG / 1 KiB CHR banking + PPU A12 rising-edge scanline IRQ wired directly to `sim-nes-ppu::ChrBus`).
  - **`NesConsoleBus`**:
    - Connects `Ppu2C02`, `Apu2A03`, `Cartridge`, 2 KiB internal CPU RAM (`$0000`–`$07FF` mirrored to `$1FFF`), controller latches (`$4016`/`$4017`), and `mos6502-simulator` bridge with NMI, APU/MMC3 IRQ, `$4014` OAM DMA, and DMC DMA routing (`size_of::<NesConsoleBus>() <= 8 KiB`).

## Usage

```rust
use sim_nes_apu_mappers::{build_ines_rom, Cartridge, NesConsoleBus};
use sim_nes_ppu::MirroringMode;

let prg = vec![0xEAu8; 32 * 1024];
let chr = vec![0u8; 8 * 1024];
let rom = build_ines_rom(0, MirroringMode::Horizontal, false, &prg, &chr).unwrap();
let cart = Cartridge::from_ines_bytes(&rom).unwrap();
let mut console = NesConsoleBus::new(cart, 44_100).unwrap();
let mut pcm = [0i16; 1024];
let report = console.bus_render_audio_i16(29_780, &mut pcm).unwrap();
assert!(report.samples_written > 0);
```
