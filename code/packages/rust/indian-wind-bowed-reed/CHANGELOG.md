# Changelog

All notable changes to the `indian-wind-bowed-reed` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial `#![forbid(unsafe_code)]`, zero-dependency implementation of `IND03` (`indian-wind-bowed-reed`).
- Implemented shared waveguide, passive `OnePoleLoss`, `DcBlocker`, `FormantBank` (`<= MAX_FORMANTS = 16`), `SplitMix64`, and `PitchExpression` (*meend*/*gamaka*/*murki*) primitives in `src/bore.rs`.
- Implemented `Bansuri` (jet-drive flute + breath turbulence + cylindrical waveguide + half-hole *meend*).
- Implemented `Shehnai` (quadruple-reed conical oboe + nasal formant bank + *meend*/*gamaka*).
- Implemented `Harmonium` (coupled bellows reservoir + 22-Shruti/12-TET tuning + dual/triple reed bank + 4 drone stops + `MAX_VOICES = 32` + wooden box resonance).
- Implemented `Sarangi` (Friedlander/Helmholtz stick-slip bowing + 3 main gut strings + up to `MAX_TARAF_STRINGS = 36` sympathetic strings via passive scattering bridge `|k| < 1`).
- Added Warrant v1 contracts (`indian-wind-bowed-reed.warrant`), `required_capabilities.json` (`[]`), hostile-input tests (`tests/test_hostile_inputs.rs`), and SplitMix64 PBT (`tests/test_pbt.rs`).
