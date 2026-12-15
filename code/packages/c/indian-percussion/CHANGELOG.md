# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `indian-percussion` (`IND04`).
- Passive coupled-form `ind_modal_resonator_t`, `ind_modal_bank_t`, `ind_helmholtz_cavity_t`, and `ind_splitmix64_t` strike synthesis.
- Synthesizers for `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Bounded iterative zero-regex `ind_parse_bols` parser (`MAX_GROUP_DEPTH = 4`) and tempo-locked `ind_tala_renderer_t`.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/overlap validation, checked arithmetic, volatile zero-on-free (`volatile unsigned char *`) destructors, `memset`-initialized configs with padding-free equality, and exact-size `malloc` boundary + SplitMix64 PBT test suites.
