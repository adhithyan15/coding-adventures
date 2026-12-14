# sim-gba-audio-timer

Pure, zero-ambient-authority (`"capabilities": []`, `PureCapabilities`), `#![forbid(unsafe_code)]`, deterministic Game Boy Advance DirectSound FIFO A/B, Legacy DMG Sound Channels 1–4, and Cascading Hardware Timers 0–3 (`GAME29b`) wired to `sim-gba-ppu-dma` (`GAME29a`) DMA1/DMA2 Sound FIFO hooks and `ARM7TDMI`.

## Overview

1. **DirectSound FIFO A/B (`0x0400_00A0` / `0x0400_00A4`):**
   - Two 32-byte (`8 x 32-bit`) signed 8-bit PCM circular FIFOs (`DirectSoundFifo`).
   - `SOUNDCNT_H` (`0x0400_0082`) FIFO reset bits (bits 11 & 15), Timer 0/1 clock select, Left/Right routing, and 50%/100% volume scaling.
   - DMA1 (FIFO A) / DMA2 (FIFO B) Sound FIFO refill requests when depth `<= 16` bytes, wired directly to `sim_gba_ppu_dma::DmaController::trigger_sound_fifo_dma`.
2. **Legacy DMG Sound Channels 1–4 (`0x0400_0060`–`0x0400_009F`):**
   - Channel 1 Pulse with hardware sweep (`SOUND1CNT_L`/`H`/`X`), Channel 2 Pulse (`SOUND2CNT_L`/`H`), Channel 3 dual-bank 32-byte Wave RAM (`SOUND3CNT_L`/`H`/`X` + `0x0400_0090..=0x0400_009F` with 32/64-sample mode and GBA 75% force-volume bit), and Channel 4 15/7-bit LFSR Noise (`SOUND4CNT_L`/`H`).
   - `SOUNDCNT_L`/`H`/`X` (`SOUNDCNT_X` bit 7 master power gating clears `0x60..=0x81` while preserving Wave RAM) and `SOUNDBIAS` (`0x0400_0088`) clamped to `0..=0x3FF`.
   - Zero-allocation stereo PCM mixing and deterministic integer decimation from `16.78 MHz` (`16_777_216` Hz) to validated sample rates (`8_000..=192_000` Hz), integrating with `pcm-audio` and `audio-mixer-realtime`.
3. **Cascading Hardware Timers 0–3 (`0x0400_0100`–`0x0400_010F`):**
   - 16-bit reload (`TMxCNT_L` write) / live counter (`TMxCNT_L` read), prescalers (`1`/`64`/`256`/`1024`), Count-up Cascade mode (`Timers 1..=3` clock on `Timer N-1` overflow), IRQ enable (`IF` bits `3..=6`), and DirectSound FIFO A/B overflow triggers.
4. **Strict `CWE-843` Alignment & Compact Stack (`<= 8 KiB`):**
   - Unaligned 16-bit and 32-bit MMIO, Wave RAM, Timer, and FIFO accesses fail with `GbaError::UnalignedAccess`.

## Verification

```text
cargo test --locked -p sim-gba-audio-timer -- --nocapture
cargo test --locked -p sim-gba-audio-timer --release -- --nocapture
cargo clippy --locked -p sim-gba-audio-timer --all-targets -- -D warnings
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
