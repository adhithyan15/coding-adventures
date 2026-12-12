# Changelog

All notable changes to the `indian-percussion` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `IND04`.
- Implemented passive coupled-form `ModalResonator`, `ModalBank`, `HelmholtzCavity`, and `StrikeExcitation` with `SplitMix64` transient synthesis.
- Implemented `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Implemented deterministic zero-regex iterative `parse_bols` parser and tempo-locked `TalaRenderer`.
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-835, and CWE-1333 with dedicated hostile-input and SplitMix64 property-based tests.
