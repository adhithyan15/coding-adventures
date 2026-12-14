# Changelog

All notable changes to `sim-gba-audio-timer` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial implementation of `GAME29b: sim-gba-audio-timer` pure Tier 1 GBA DirectSound FIFO A/B (`0x0400_00A0` / `0x0400_00A4`), Legacy DMG Channels 1–4 (`0x0400_0060`–`0x0400_009F`), `SOUNDCNT_L`/`H`/`X`, `SOUNDBIAS` (`0x0400_0088`), and Cascading Hardware Timers 0–3 (`0x0400_0100`–`0x0400_010F`).
- Wired DirectSound FIFO A/B `<= 16`-byte refill requests directly to `sim-gba-ppu-dma` (`GAME29a`) `DmaController::trigger_sound_fifo_dma` on `DMA1`/`DMA2`.
- Zero-allocation stereo PCM mixing and deterministic integer decimation (`16.78 MHz` to `8_000..=192_000` Hz) into caller-owned slices, `audio-mixer-realtime::PcmRingBuffer`, and `pcm-audio::PcmAudio`.
- Separate zero-allocation `bridge_arm7::GbaAudioTimerSystem` adapter combining `GbaPpu`, `DmaController`, `InterruptController`, `GbaApu`, `GbaTimers`, and `Arm7TdmiSimulator` with strict `CWE-843` alignment (`GbaError::UnalignedAccess`) and `size_of <= 8 KiB`.
- Formal verification, testing, and assurance artifacts: `code/specs/sim-gba-audio-timer.warrant`, `tests/conformance.rs`, `tests/hostile_inputs.rs` (including 2,000-case fuzz campaign), `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`, `effect_certificate.json`, `assurance-profile.json`, and `assurance_report.json`.
