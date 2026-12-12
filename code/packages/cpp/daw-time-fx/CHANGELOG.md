# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `daw-time-fx` (`DAW06`) in `ca::daw_time_fx`.
- `TapeDelay`, `Chorus`, `ThroughZeroFlanger`, `Phaser`, and `FdnReverb` matching the Rust `daw-time-fx` contract.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/aliasing validation before scans, checked `std::size_t` math, volatile zero-on-free (`volatile unsigned char*`) destructors, strict transactional `process_block` atomicity, and exact-length heap boundary + SplitMix64 PBT test suites.
