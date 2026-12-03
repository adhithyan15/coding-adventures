# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `daw-eq-dynamics` (`DAW05`).
- Implemented `daw_parametric_eq_t` (`ZdfSvf` & `BiquadDf2t`), `daw_compressor_t` (`Peak` & overflow-safe `Rms` with soft knee, sidechain, and lookahead), `daw_lookahead_limiter_t` (4x polyphase closed-form brickwall true-peak ceiling), `daw_noise_gate_t` (hysteresis + hold state machine), and `daw_loudness_meter_t` (ITU-R BS.1770-4 K-weighting + O(1)-memory 14,000-bin gated integrated LUFS + 4x true-peak).
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-401, CWE-415, CWE-416, CWE-476, CWE-674, CWE-681, buffer aliasing, and stack-frame bloat (`-Wconversion -Wframe-larger-than=16384`).
