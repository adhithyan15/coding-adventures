# Changelog

All notable changes to the `daw-time-fx` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `DAW06`.
- Implemented `TapeDelay` (`DelayMode::Stereo | PingPong`, `TapeDelayConfig`) with 4-point cubic Hermite fractional interpolation up to `MAX_DELAY_SECONDS = 10.0`, bounded feedback (`|g| <= 0.995`), optional LFO wow/flutter modulation, 1-pole tape damping lowpass, soft `tanh` saturation, and FTZ denormal flushing.
- Implemented `Chorus` (`ChorusConfig`) with `MAX_VOICES = 8` modulated cubic-Hermite delay lines, phase spread across voices and channels, bounded feedback, wet/dry mix, and FTZ.
- Implemented `ThroughZeroFlanger` (`ThroughZeroFlangerConfig`) with dual delay lines (reference + modulated) crossing through zero relative delay, polarity inversion, bounded feedback (`|g| <= 0.995`), and FTZ.
- Implemented `Phaser` (`PhaserConfig`) with cascaded 1st-order bilinear all-pass stages (`MAX_STAGES = 16`), bounded exponential LFO sweep (`< 0.495 * sample_rate_hz`), bounded feedback (`|g| <= 0.995`), and FTZ.
- Implemented `FdnReverb` (`FdnReverbConfig`, `FdnMatrix::Hadamard | Householder`) with 8-channel unitary feedback network, mutually prime delay lengths scaled by sample rate and room size, bounded RT60 decay and damping, proved Lyapunov energy decay, optional pre-delay, and FTZ.
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-681 with strict transactional `process_block` atomicity and dedicated `tests/test_hostile_inputs.rs` + `tests/test_pbt.rs` (inline SplitMix64).
