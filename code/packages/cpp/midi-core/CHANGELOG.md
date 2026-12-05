# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only pure ISO C++17 (zero `<cmath>` / `-lm`, zero `__int128`) implementation of `midi-core` (DAW03) in `namespace ca::midi_core`.
- Strict 4-byte VLQ codec (`encode_vlq`, `encode_vlq_into`, `decode_vlq`, `decode_vlq_checked`).
- MIDI 1.0 Channel Voice, SysEx, and Meta events plus iterative SMF Type 0 / 1 / 2 parser and encoder (`parse_smf`, `encode_smf`).
- MPE dual-zone configuration, stateful `MpeProcessor`, exact `mpe_pitch_bend_cents_x1000`, pure IEEE-754 `mpe_note_frequency_hz`, `semitones_to_pitch_bend_14`, and `encode_meend_glide`.
- Exact portable 128-bit integer tempo-map conversions (`ticks_to_micros_checked`, `ticks_to_samples_checked`, `micros_to_ticks_checked`, `samples_to_ticks_checked`, `TempoMap`).
- Zero-CVE & Family-1 hardening: volatile byte zeroing, exact-length heap boundary tests, hostile-input tests, Warrant oracle tests, and deterministic SplitMix64 PBT suite.
