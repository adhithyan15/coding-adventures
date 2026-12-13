# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `indian-music-theory` (`IND01`).
- Exact-rational 22-Shruti engine (`imt_shruti_ratio`, `imt_rational_*`, portable `imt_u128_t`), bounded regex-free Scala (`.scl`) parser & exporter, 10 Hindustani *Thaats*, algorithmic 72 Carnatic *Melakartas*, 17 canonical *Ragas*, 12 canonical *Talas*, deterministic *Tihai* solver, microtonal ornament curve generators (*Meend*, *Gamaka*, *Andolan*, *Kan-Swar*), and bounded MIDI 1.0 / MPE byte-stream exporter.
- Zero-CVE hardening: pre-flight pointer/enum/bounds/overlap validation before scanning, checked `uint64_t`/`size_t`/`int64_t` math, subnormal `< 1.0e-30` rejection & FTZ/`-0.0` canonicalization, volatile zero-on-free (`volatile unsigned char *`) with `NULL`-ing destructors, and exact-size heap boundary + hostile-input + SplitMix64 PBT test suite.
