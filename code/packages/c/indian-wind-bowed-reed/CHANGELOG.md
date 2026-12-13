# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `indian-wind-bowed-reed` (`IND03`).
- Physical models for Bansuri (`ind03_bansuri_t`), Shehnai (`ind03_shehnai_t`), Harmonium (`ind03_harmonium_t`), and Sarangi (`ind03_sarangi_t`) plus shared waveguide, passive filter, formant bank, and *meend*/*gamaka*/*murki* expression primitives.
- Zero-CVE hardening: pre-flight pointer/count/enum/overlap checks, checked `size_t` arithmetic, `memset` default config initialization, FTZ (`1.0e-30`) + `-0.0` canonicalization, volatile zero-on-free idempotent `*_destroy()`, transactional fail-closed setters, and sustained 8..=384 kHz oscillation + exact-allocation boundary + SplitMix64 PBT tests.
