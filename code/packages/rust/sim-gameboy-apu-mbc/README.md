# `sim-gameboy-apu-mbc` (`GAME28b`)

Pure Tier 0 Game Boy (LR35902 / DMG) 4-channel Audio Processing Unit, hardware
timers, hardened cartridge loader (`ROM-only`, `MBC1`, `MBC2`, `MBC3` + caller-clocked
RTC, `MBC5`), and integrated console bus with a zero-allocation `z80-simulator`
bridge.

## Architecture & Guarantees

- **Pure Tier 0 Core**: `"capabilities": []`, `PureCapabilities`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`.
- **DMG 4-Channel APU (`$FF10`–`$FF3F`)**:
  - 512 Hz 8-step Frame Sequencer (8,192 T-cycles/step; Length on 0/2/4/6, Sweep on 2/6, Envelope on 7).
  - **CH1**: Pulse + duty + length + envelope + hardware sweep (`> 2047` overflow mute & negate-to-add quirk; DAC off when `NR12 & 0xF8 == 0`).
  - **CH2**: Pulse + duty + length + envelope.
  - **CH3**: 32x4-bit Wave RAM (`$FF30`–`$FF3F`), 256-step length, 0/100/50/25% shift.
  - **CH4**: 15-bit & 7-bit LFSR noise seeded `0x7FFF` (never `0`).
  - **Master Control (`NR50`/`NR51`/`NR52`)**: `NR52.7 == 0` zeroes `$FF10`–`$FF25` while preserving Wave RAM `$FF30`–`$FF3F`.
  - **Zero-Alloc Deterministic Stereo Decimation**: Fixed-point box averaging from `4_194_304` Hz to `8_000..=192_000` Hz into caller-owned stereo slices, `audio_mixer_realtime::PcmRingBuffer`, or `pcm_audio::PcmAudio`.
- **Hardware Timers (`DIV`/`TIMA`/`TMA`/`TAC`, `$FF04`–`$FF07`)**: 16-bit internal system counter (`DIV` at 16,384 Hz), authentic falling-edge `TIMA` tick quirk on `$FF04`/`TAC` writes, `TMA` auto-reload, and Timer IRQ (`IF` bit 2, `$0050`).
- **Hardened Cartridge Loader & MBCs**: Validates `$0100`–`$014F`, `$014D` header checksum, ROM `32 KiB ..= 8 MiB`, RAM `<= 128 KiB` with checked arithmetic; implements `ROM-only`, `MBC1` (`0 -> 1` quirk, simple/advanced mode), `MBC2` (built-in 512x4-bit RAM, `addr & 0x0100` select), `MBC3` (2 MiB ROM / 32 KiB RAM + deterministic `rtc_advance_seconds(u64)` with `$00 -> $01` latch, zero `SystemTime`), and `MBC5` (9-bit ROM bank where bank `0` is valid, 4-bit RAM bank up to 128 KiB).
- **Integrated `GameBoyConsoleBus`**: Combines `GameBoyPpu`, `GameBoyApu`, `GameBoyTimer`, `GameBoyCartridge`, boxed 8 KiB WRAM (+ Echo RAM), 127 B HRAM, `IF`/`IE`, `$FF46` OAM DMA, and `z80-simulator` interrupt dispatch (`VBlank` `$0040`, `STAT` `$0048`, `Timer` `$0050`) with compact `size_of::<GameBoyConsoleBus>() <= 8192`.

## Usage

```rust
use sim_gameboy_apu_mbc::{GameBoyApu, GameBoyConsoleBus};

let mut apu = GameBoyApu::new(48_000)?;
apu.write_register(0xFF26, 0x80)?;
apu.write_register(0xFF24, 0x77)?;
apu.write_register(0xFF25, 0xFF)?;
apu.write_register(0xFF12, 0xF0)?;
apu.write_register(0xFF14, 0x84)?;

let mut stereo = [0i16; 1024];
let frames = apu.step_and_mix_stereo(4_096, &mut stereo)?;
assert!(frames > 0);

let mut bus = GameBoyConsoleBus::new_empty();
bus.step_cycles(456)?;
# Ok::<(), sim_gameboy_apu_mbc::ApuMbcError>(())
```
