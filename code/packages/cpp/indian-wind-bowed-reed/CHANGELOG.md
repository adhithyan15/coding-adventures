# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `indian-wind-bowed-reed` (`IND03`) in namespace `ca::indian_wind_bowed_reed`.
- Physical models for `Bansuri`, `Shehnai`, `Harmonium`, and `Sarangi` plus shared waveguide, passive filter, formant bank, and *meend*/*gamaka*/*murki* expression primitives.
- Zero-CVE hardening: pre-flight pointer/count/enum/overlap checks, checked `std::size_t` arithmetic, FTZ (`1.0e-30`) + `-0.0` canonicalization, Rule-of-5 (`noexcept` move `= default`) + volatile-zero `noexcept` destructors, transactional fail-closed setters, and sustained 8..=384 kHz oscillation + exact-allocation boundary + SplitMix64 PBT tests.
