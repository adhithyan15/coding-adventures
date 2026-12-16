# Changelog

All notable changes to `@coding-adventures/indian-percussion` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.1] - 2026-12-15

### Changed
- Added passive 1-pole low-pass noise filtering (`#noiseLpState`, `#noiseLpAlpha`, `setNoiseCutoffHz`) inside `StrikeExcitation` (`2200 Hz` default / *Dayan* finger pad, `700 Hz` *Bayan* palm thump) to eliminate harsh white-noise transient hiss while remaining strictly passive and FTZ-flushed.
- Tuned `defaultBayanConfig()` (`fundamentalHz = 82.41` E2, `cavityHz = 96.0`, `cavityCoupling = 0.55`, `heelPressure = 0.25`, `damping = 0.18`), `BAYAN_MODE_SPECS`, `Ge`/`Ghe` excitation (`8.0/8.8 ms` pulse, `-110 -> +170` cents over `140 ms`), and `0.92` output scale, removing double-counted `heelPressure` in `processSample()`.
- Tuned *Dayan* `DAYAN_MODE_SPECS`, `Na`/`Ta`/`Tin`/`Tun` stroke weights and softer finger-pad excitation, natural membrane-tension pitch-drop (`+35 -> 0` cents over `18 ms` on `Na`/`Ta`/`Tin` preserving `#strokeDecayScale`), and `0.72` output scale.
- Balanced `defaultTablaConfig()` mix (`dayanLevel = 0.72`, `bayanLevel = 1.25`).
- Added acoustic spectral-warmth, LP transient attenuation, `setNoiseCutoffHz` validation, and cross-language Rust numerical parity tests.

## [0.1.0] - 2026-11-29

### Added
- Initial pure, zero-dependency TypeScript implementation of `IND04` with `Float64Array` audio buffers and `Uint8Array` Bol input support.
- Implemented passive coupled-form `ModalResonator`, `ModalBank`, `HelmholtzCavity`, `StrikeExcitation`, and 64-bit `SplitMix64` transient synthesis.
- Implemented `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak` with ES2022 `#private` encapsulation and transactional fail-closed atomicity.
- Implemented deterministic zero-regex iterative `parseBols` parser and tempo-locked `TalaRenderer`.
- Hardened against CWE-20, CWE-119, CWE-190, CWE-369, CWE-400, CWE-674, CWE-1321, and CWE-1333 with dedicated hostile-input and SplitMix64 property-based/fuzz tests.
