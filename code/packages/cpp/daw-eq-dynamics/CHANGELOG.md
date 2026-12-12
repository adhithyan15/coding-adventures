# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `daw-eq-dynamics` (`DAW05`) in `ca::daw_eq_dynamics`.
- Implemented `ParametricEq` (`ZdfSvf` & `BiquadDf2t`), `Compressor` (`Peak` & overflow-safe `Rms` with soft knee, sidechain, and lookahead), `LookaheadLimiter` (4x polyphase closed-form brickwall true-peak ceiling), `NoiseGate` (hysteresis + hold state machine), and `LoudnessMeter` (ITU-R BS.1770-4 K-weighting + O(1)-memory 14,000-bin gated integrated LUFS + 4x true-peak).
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-476, CWE-674, CWE-681, buffer aliasing, and stack-frame bloat (`-Wconversion -Wframe-larger-than=16384`).
