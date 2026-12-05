# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Pure ISO C17 port of `daw-envelope-lfo` (`DAW01`) with zero `<math.h>` / `-lm` dependency.
- DAHDSR envelope, MSEG breakpoint envelope, LFO engine (with deterministic SplitMix64 S&H), one-pole and linear-ramp parameter smoothers, and acyclic modulation matrix with iterative Kahn topological sort.
- Family-1 Zero-CVE hardening: NULL-pointer guards, structural-before-scan bounds, FTZ (`1.0e-30`) + `-0.0` canonicalization, volatile zero-on-free with idempotent pointer NULLing, aliasing rejection, and sub-16 KiB stack frames.
- Unit, hostile-input, exact-length boundary, and SplitMix64 PBT test suite via `iso-harness`.
