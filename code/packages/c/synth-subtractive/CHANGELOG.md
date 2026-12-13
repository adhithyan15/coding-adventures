# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `synth-subtractive` (`SYN01`).
- `syn_osc_t` PolyBLEP/PolyBLAMP oscillators with PWM and up to 8-voice stereo unison.
- `syn_svf_t` and `syn_ladder_t` resonant ZDF filters with `tanh` saturation, passive Lyapunov decay, and FTZ (`1.0e-30`) hygiene.
- `syn_adsr_t`, `syn_lfo_t`, `syn_voice_alloc_t` (up to 64 voices with MPE expression), and `syn_synth_t` with transactional stereo rendering.
- Family-1..4 Zero-CVE hardening with unit, hostile-input, exact-size heap boundary, padding equality, aliasing, and SplitMix64 PBT tests.
