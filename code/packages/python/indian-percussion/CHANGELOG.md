# Changelog

All notable changes to `coding-adventures-indian-percussion` will be documented in this file.

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `IND04` (`indian-percussion`).
- `ModalResonator`, `ModalBank`, `HelmholtzCavity`, `StrikeExcitation`, and `SplitMix64` passive 2D state-space physical synthesis primitives.
- Six Indian percussion models: `Tabla` (`Dayan` + `Bayan`), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Bounded zero-regex iterative *Bol* parser (`parse_bols`, `Bol`, `BolEvent`, `BolSequence`) and tempo-locked `TalaRenderer` (`PercussionInstrument`).
- `indian-percussion.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
