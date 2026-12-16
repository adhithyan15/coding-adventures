# Changelog

All notable changes to this package will be documented in this file.

## [0.1.1] - 2026-12-15

### Changed

- Added passive 1-pole low-pass noise filtering (`noise_lp_state_`, `noise_lp_alpha_`, `set_noise_cutoff_hz`) inside `StrikeExcitation` (`2200 Hz` default / `Dayan` finger pad, `700 Hz` `Bayan` palm thump), with `secure_zero_scalar` cleanup and FTZ flushing.
- Tuned `BayanConfig` defaults (`fundamental_hz = 82.41` E2, `cavity_hz = 96.0`, `cavity_coupling = 0.55`, `heel_pressure = 0.25`, `damping = 0.18`), `BAYAN_MODE_SPECS`, `Ge`/`Ghe` excitation (`8.0/8.8 ms` pulse, `-110 -> +170` cents over `140 ms`), and `0.92` output scale, removing double-counted `heel_pressure` in `process_sample`.
- Tuned `Dayan` `DAYAN_MODE_SPECS`, `Na`/`Ta`/`Tin`/`Tun` stroke weights and finger-pad excitation, natural membrane-tension pitch-drop (`+35 -> 0` cents over `18 ms` on `Na`/`Ta`/`Tin` preserving `stroke_decay_scale_`), and `0.72` output scale.
- Balanced `TablaConfig` mix (`dayan_level = 0.72`, `bayan_level = 1.25`).
- Added `test_acoustic_spectral_warmth_and_parity` verifying Goertzel band energy ratios on `Bayan` `Ge`, `Tabla` `Dha`, and `Dayan` `Na`, LP transient attenuation, `set_noise_cutoff_hz` hostile validation, and `< 1e-6` cross-language numerical parity vectors.

## [0.1.0] - 2026-11-29

### Added

- Header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `indian-percussion` (`IND04`) in `ca::indian_percussion`.
- Passive coupled-form `ModalResonator`, `ModalBank`, `HelmholtzCavity`, and `StrikeExcitation` with `SplitMix64` transient synthesis.
- `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Bounded iterative zero-regex `parse_bols` parser (`MAX_GROUP_DEPTH = 4`) and tempo-locked `TalaRenderer`.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/overlap validation, checked arithmetic, Rule-of-5 + `noexcept` volatile-zero destructors, canonicalized configs, transactional atomicity, and `std::vector` boundary + SplitMix64 PBT test suites.
