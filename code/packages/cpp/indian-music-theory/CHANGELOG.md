# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only pure ISO C++17 (`ca::indian_music_theory`, zero `<cmath>` / `-lm`) implementation of `indian-music-theory` (`IND01`).
- Exact-rational 22-Shruti engine (`shruti_ratio`, `RationalRatio`, portable `U128`), bounded regex-free Scala (`.scl`) parser & exporter, 10 Hindustani *Thaats*, algorithmic 72 Carnatic *Melakartas*, 17 canonical *Ragas*, 12 canonical *Talas*, deterministic *Tihai* solver, microtonal ornament curve generators (*Meend*, *Gamaka*, *Andolan*, *Kan-Swar*), and bounded MIDI 1.0 / MPE byte-stream exporter.
- Zero-CVE hardening: pre-flight bounds/domain validation before scanning, checked integer arithmetic, subnormal `< 1.0e-30` rejection & FTZ/`-0.0` canonicalization, Rule-of-5 `= default` copy/move with `noexcept` volatile zero-on-free destructors (`static_assert(std::is_nothrow_move_constructible_v<...>)`), and exact-size `std::vector` boundary + hostile-input + SplitMix64 PBT test suite.
