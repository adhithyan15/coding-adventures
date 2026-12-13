# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only pure ISO C++17 (`ca::synth_physical_granular`, zero `<cmath>` / `-lm`) implementation of `synth-physical-granular` (`SYN03`).
- Extended Karplus-Strong plucked string (`KarplusStrongString`), Bidirectional digital waveguide (`BidirectionalWaveguide`), Modal body resonator bank (`ModalResonator`), and Granular cloud synthesizer (`GranularSynth`).
- Zero-CVE hardening: Rule-of-5 + volatile-zero `noexcept` destructors, pre-flight pointer/enum/bounds/`uintptr_t` overlap validation, subnormal rejection in positive validators, checked `std::size_t` math, strict transactional atomicity, exact-size `std::vector` boundary tests, and `SplitMix64` PBT suites.
