# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `indian-percussion` (`IND04`) in `ca::indian_percussion`.
- Passive coupled-form `ModalResonator`, `ModalBank`, `HelmholtzCavity`, and `StrikeExcitation` with `SplitMix64` transient synthesis.
- `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Bounded iterative zero-regex `parse_bols` parser (`MAX_GROUP_DEPTH = 4`) and tempo-locked `TalaRenderer`.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/overlap validation, checked arithmetic, Rule-of-5 + `noexcept` volatile-zero destructors, canonicalized configs, transactional atomicity, and `std::vector` boundary + SplitMix64 PBT test suites.
