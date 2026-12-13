# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `synth-physical-granular` (`SYN03`).
- Extended Karplus-Strong plucked string (`spg_karplus_strong_t`), Bidirectional digital waveguide (`spg_bidirectional_waveguide_t`), Modal body resonator bank (`spg_modal_resonator_t`), and Granular cloud synthesizer (`spg_granular_synth_t`).
- Zero-CVE hardening: pre-flight pointer/enum/bounds/overlap validation, subnormal rejection in positive validators, checked `size_t` math, volatile zero-on-free (`volatile unsigned char *`) with idempotent `NULL`-ing destructors, strict transactional atomicity, exact-size `malloc` boundary tests, and `SplitMix64` PBT suites.
