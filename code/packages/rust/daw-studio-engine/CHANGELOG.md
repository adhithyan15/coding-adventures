# Changelog

All notable changes to the `daw-studio-engine` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-13

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-capability implementation of `DAW07` (`rust/daw-studio-engine`).
- Implemented `StudioError` and warrant-aligned pure validation helpers (`validate_sample_rate_u64`, `validate_track_count_u64`, `validate_clip_count_u64`, `validate_block_frames_u64`, `validate_bounce_budget_u64`, `validate_project_bytes_u64`, `validate_json_depth_u64`, `validate_midi_note_u8`, `validate_ident_byte_u8`).
- Implemented `InstrumentKind` (all 18 Western, Indian plucked/drone, Indian wind/bowed/reed, and Indian percussion instruments), `StudioProject`, `TrackSpec`, `TrackFxConfig`, `StudioClip`, and `StudioNote` with identifier and range validation.
- Implemented hand-written iterative, zero-regex JSON serializer (`to_json`) and parser (`from_json`) with explicit depth stack (`<= 32`), duplicate-key rejection, prototype-key rejection, and strict float/UTF-8/control-character hygiene.
- Implemented `StudioSession` composing all 14 sibling crates (`daw-envelope-lfo`, `daw-mixer`, `midi-core`, `daw-timeline`, `daw-eq-dynamics`, `daw-time-fx`, `synth-subtractive`, `synth-fm-wavetable`, `synth-physical-granular`, `indian-music-theory`, `indian-plucked-drone`, `indian-wind-bowed-reed`, `indian-percussion`, `pcm-audio`) with chunked `<= 4096`-frame rendering and stereo 16-bit WAV bounce.
- Added comprehensive unit tests, `tests/test_hostile_inputs.rs`, and `tests/test_pbt.rs` with SplitMix64 property-based testing.
