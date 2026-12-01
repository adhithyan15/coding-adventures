# Changelog

All notable changes to `@coding-adventures/indian-percussion` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, zero-dependency TypeScript implementation of `IND04` with `Float64Array` audio buffers and `Uint8Array` Bol input support.
- Implemented passive coupled-form `ModalResonator`, `ModalBank`, `HelmholtzCavity`, `StrikeExcitation`, and 64-bit `SplitMix64` transient synthesis.
- Implemented `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak` with ES2022 `#private` encapsulation and transactional fail-closed atomicity.
- Implemented deterministic zero-regex iterative `parseBols` parser and tempo-locked `TalaRenderer`.
- Hardened against CWE-20, CWE-119, CWE-190, CWE-369, CWE-400, CWE-674, CWE-1321, and CWE-1333 with dedicated hostile-input and SplitMix64 property-based/fuzz tests.
