# Changelog

All notable changes to `coding-adventures-synth-physical-granular` will be documented in this file.

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `SYN03` (`synth-physical-granular`).
- `KarplusStrongString` and `BidirectionalWaveguide` with Thiran allpass and cubic Lagrange fractional delay tuning, bridge lowpass damping, pick-position comb filtering, continuous *meend* glides, and Lyapunov `total_energy_sq()`.
- `ModalResonator` supporting up to `MAX_MODES = 64` damped 2-pole conjugate modes with strict per-sample decay and FTZ (`1.0e-30`).
- `GranularSynth` supporting `MAX_GRAINS = 128`, `MAX_SOURCE_SAMPLES = 16_777_216`, Hann/Tukey/Gaussian windows, Linear/CubicHermite interpolation, deterministic `SplitMix64` jitter, and overlap-normalized stereo rendering.
- `synth-physical-granular.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
