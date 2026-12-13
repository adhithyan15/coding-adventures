# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `synth-fm-wavetable` (`SYN02`) in `ca::synth_fm_wavetable`.
- `OperatorEnvelope`, `Lfo`, `FmVoice`, `WavetableBank`, `WavetableVoiceState`, `VoiceAllocator`, and `FmWavetableSynth` matching the Rust `synth-fm-wavetable` contract.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/overlap validation before scans, checked `std::size_t` arithmetic, `noexcept` volatile-zeroing destructors paired with `= default` Rule-of-5 copy/move, transactional `render_block` atomicity, and exact-length boundary + SplitMix64 PBT test suites.
