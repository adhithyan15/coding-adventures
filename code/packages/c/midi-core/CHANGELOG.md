# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`, zero `__int128`) implementation of `midi-core` (DAW03).
- Strict 4-byte VLQ codec (`midi_encode_vlq`, `midi_decode_vlq`).
- MIDI 1.0 Channel Voice, SysEx, and Meta events plus iterative SMF Type 0 / 1 / 2 parser and encoder (`midi_parse_smf`, `midi_encode_smf`).
- MPE dual-zone configuration, stateful `midi_mpe_processor_t`, exact `midi_mpe_pitch_bend_cents_x1000`, pure IEEE-754 `midi_mpe_note_frequency_hz`, `midi_semitones_to_pitch_bend_14`, and `midi_encode_meend_glide`.
- Exact portable 128-bit integer tempo-map conversions (`midi_ticks_to_micros_checked`, `midi_ticks_to_samples_checked`, `midi_micros_to_ticks_checked`, `midi_samples_to_ticks_checked`, `midi_tempo_map_t`).
- Zero-CVE & Family-1 hardening: volatile zero-on-free with idempotent NULL-ing, exact-length heap boundary tests, hostile-input tests, Warrant oracle tests, and deterministic SplitMix64 PBT suite.
