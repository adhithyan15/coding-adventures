# Changelog

All notable changes to the `daw-envelope-lfo` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-28

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `DAW01`.
- Implemented `DahdsrEnvelope` (Delay, Attack, Hold, Decay, Sustain, Release; Linear/Exponential/Logarithmic curves; Retrigger/Legato/Steal trigger modes).
- Implemented `MsegEnvelope` (up to `MAX_STAGES = 32` monotonic breakpoints with sustain and loop segments).
- Implemented `LfoEngine` (Sine, Triangle, SawUp, SawDown, Square, and deterministic SplitMix64 SampleAndHold; Hz and TempoSync BPM + division; phase offset, polarity, phase reset).
- Implemented `OnePoleSmoother` and `LinearRampSmoother` with FTZ subnormal flushing.
- Implemented `ModulationMatrix` (`MAX_MOD_ROUTES = 128`, depth/polarity clamping, iterative Kahn cycle detection).
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-835 with dedicated hostile-input and SplitMix64 property-based tests.
