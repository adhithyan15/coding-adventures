# Changelog

All notable changes to the `cpp/indian-plucked-drone` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial header-only pure ISO C++17 (zero `<cmath>`, zero `-lm`) parity port of `IND02` (`indian-plucked-drone`) in `ca::indian_plucked_drone`.
- Implemented `JawariBridge`, `PluckedString`, `TarafBank`, `ModalBodyResonator`, `TanpuraSynth`, `SitarSynth`, `SarodSynth`, `VeenaSynth`, and `SantoorSynth`.
- Hardened with Rule-of-5 `noexcept` destructors that volatile-zero delay lines, sympathetic banks, and scalar DSP states (`static_assert(std::is_nothrow_move_constructible_v<...>)`), checked `std::size_t` arithmetic, FTZ (`1.0e-30`) + `-0.0` canonicalization, pointer overlap checks, and transactional `render_block` atomicity.
- Added comprehensive pure ISO C++17 test suite covering unit invariants, hostile inputs, exact-size `std::vector` boundaries, Rule-of-5 semantics, and SplitMix64 property-based tests.
