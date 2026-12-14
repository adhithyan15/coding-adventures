# Changelog

All notable changes to `sim-gameboy-apu-mbc` will be documented in this file.

## [0.1.0] - 2026-11-29

### Added
- Initial `GAME28b` (`sim-gameboy-apu-mbc`) implementation and `code/specs/sim-gameboy-apu-mbc.warrant` specification.
- DMG 4-Channel APU (`$FF10`–`$FF3F`): 512 Hz 8-step Frame Sequencer, CH1 pulse + sweep (`> 2047` overflow mute, negate-to-add quirk, `NR12 & 0xF8 == 0` DAC off), CH2 pulse, CH3 Wave RAM (`$FF30`–`$FF3F`), CH4 15/7-bit LFSR seeded `0x7FFF`, `NR50`/`NR51`/`NR52` (`NR52.7 == 0` zeroes `$FF10`–`$FF25` preserving Wave RAM), and zero-alloc deterministic decimation (`4_194_304` Hz -> `8_000..=192_000` Hz) integrated with `pcm-audio` and `audio-mixer-realtime`.
- Hardware Timers (`DIV`/`TIMA`/`TMA`/`TAC`, `$FF04`–`$FF07`) with `$FF04` reset falling-edge `TIMA` tick quirk, `TMA` auto-reload, and Timer IRQ (`IF` bit 2, `$0050`).
- Hardened DMG cartridge loader (`$0100`–`$014F`, `$014D` header checksum, ROM `<= 8 MiB`, RAM `<= 128 KiB`, checked arithmetic) + `ROM-only`, `MBC1`, `MBC2`, `MBC3` (with explicit caller-clocked `rtc_advance_seconds(u64)` and `$00 -> $01` latch, zero `SystemTime`), and `MBC5` (9-bit ROM bank where bank `0` is valid).
- Compact `GameBoyConsoleBus` (`size_of <= 8192`) combining `sim-gameboy-ppu::GameBoyPpu`, `GameBoyApu`, `GameBoyTimer`, `GameBoyCartridge`, boxed 8 KiB WRAM (+ Echo RAM), 127 B HRAM, `IF`/`IE`, `$FF46` OAM DMA, and zero-alloc `z80-simulator` bridge (`VBlank` `$0040`, `STAT` `$0048`, `Timer` `$0050`).
- Top-level Warrant entry points (`validate_step_budget`, `validate_sample_rate`, `validate_cartridge_bounds`, `advance_frame_sequencer_step`, `timer_prescaler_cycles`), `conformance`, `hostile_inputs` (incl. 2,000-case fuzz), `microbenchmarks`, and `runtime_capability` (`RCG001`) suites.
