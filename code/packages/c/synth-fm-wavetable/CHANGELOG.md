# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `synth-fm-wavetable` (`SYN02`).
- 6-operator FM / PM engine (`syn_fm_voice_t`) with all 32 DX7 topologies, custom `6x6` matrix, 2-sample averaged self-feedback, key-rate scaling, velocity sensitivity, and 5-stage/ADSR operator envelopes (`syn_envelope_t`).
- Band-limited mip-mapped wavetable engine (`syn_wavetable_bank_t`, `syn_wavetable_voice_t`) using load-time iterative radix-2 FFT/IFFT, 2D morphing, Linear/Cubic Hermite interpolation, unison (`1..=8`) with stereo spread, phase distortion, wavefolder, and spectral tilt.
- Deterministic 64-voice polyphonic allocator (`syn_voice_allocator_t`) with MPE channel isolation, LFO (`syn_lfo_t`), and strictly transactional `syn_synth_render_block`.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/overlap validation before scans, checked `size_t` math, volatile zero-on-free (`volatile unsigned char *`) with idempotent `NULL`-ing destructors, and exact-length heap boundary + SplitMix64 PBT test suites.
