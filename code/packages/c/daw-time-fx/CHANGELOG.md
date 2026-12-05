# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `daw-time-fx` (`DAW06`).
- Modulated Stereo & Ping-Pong Tape Delay (`daw_tape_delay_t`), Multi-Voice Chorus (`daw_chorus_t`), Through-Zero Flanger (`daw_flanger_t`), All-Pass Phaser (`daw_phaser_t`), and 8-channel Unitary FDN Reverb (`daw_fdn_reverb_t`).
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/aliasing validation before scans, checked `size_t` math, volatile zero-on-free (`volatile unsigned char *`) with idempotent `NULL`-ing destructors, strict transactional `process_block` atomicity, and exact-length heap boundary + SplitMix64 PBT test suites.
