# Changelog

All notable changes to the `indian-percussion` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.1] - 2026-12-15

### Changed
- Added passive 1-pole low-pass noise filtering (`noise_lp_state`, `noise_lp_alpha`, `set_noise_cutoff_hz`) inside `StrikeExcitation` (`2200 Hz` default / *Dayan* finger pad, `700 Hz` *Bayan* palm thump) to eliminate harsh white-noise transient hiss while remaining strictly passive and FTZ-flushed.
- Tuned *Bayan* defaults (`fundamental_hz = 82.41` E2, `cavity_hz = 96.0`, `cavity_coupling = 0.55`, `heel_pressure = 0.25`, `damping = 0.18`), `BAYAN_MODE_SPECS`, `Ge`/`Ghe` excitation (`8.0/8.8 ms` pulse, `-110 -> +170` cents over `140 ms`), and `0.92` output scale, removing double-counted `heel_pressure` in `process_sample`.
- Tuned *Dayan* `DAYAN_MODE_SPECS`, `Na`/`Ta`/`Tin`/`Tun` stroke weights and softer finger-pad excitation, natural membrane-tension pitch-drop (`+35 -> 0` cents over `18 ms` on `Na`/`Ta`/`Tin` preserving `stroke_decay_scale`), and `0.72` output scale.
- Balanced `TablaConfig` mix (`dayan_level = 0.72`, `bayan_level = 1.25`).
- Added `acoustic_spectral_warmth_and_strike_lp_regression` verifying low-band dominance on `Tabla` `Dha` and `Bayan` `Ge`, warm 1st–3rd harmonic balance on `Dayan` `Na`, LP transient attenuation, and cross-language numerical parity vectors.

## [0.1.0] - 2026-11-29

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `IND04`.
- Implemented passive coupled-form `ModalResonator`, `ModalBank`, `HelmholtzCavity`, and `StrikeExcitation` with `SplitMix64` transient synthesis.
- Implemented `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Implemented deterministic zero-regex iterative `parse_bols` parser and tempo-locked `TalaRenderer`.
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-835, and CWE-1333 with dedicated hostile-input and SplitMix64 property-based tests.
