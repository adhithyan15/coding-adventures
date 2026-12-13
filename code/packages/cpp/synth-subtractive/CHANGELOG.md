# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only pure ISO C++17 implementation of `synth-subtractive` (`SYN01`) in namespace `ca::synth_subtractive`.
- `PolyBlepOscillator`, `ZdfSvfFilter`, `LadderFilter`, `AdsrEnvelope`, `Lfo`, `VoiceAllocator`, and `SubtractiveSynth`.
- Family-1..4 Zero-CVE hardening with Rule-of-5 `noexcept` move + volatile-zeroing destructors, exact-size `std::vector` boundary tests, aliasing overlap guards, and SplitMix64 PBT tests.
