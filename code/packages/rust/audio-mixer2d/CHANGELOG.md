# Changelog

All notable changes to `audio-mixer2d` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-24

### Added
- Initial implementation of `ITEM-46` (`audio-mixer2d`): pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer / fixed-point deterministic 2D game audio mixer and chiptune synthesizer.
- Fixed-capacity deterministic voice mixer (`MAX_VOICES = 16`, `SAMPLE_RATE_22050 = 22_050`, `SAMPLE_RATE_44100 = 44_100`, validated `1..=96_000`, `MAX_BLOCK_SAMPLES = 2_048`) with priority-based voice stealing (`trigger_voice`, `release_voice`, `stop_all`).
- Four pure-integer waveform generators (`Square` with `duty_q8` in `1..=255`, `Triangle`, `Sawtooth`, and deterministic 15-bit `LfsrNoise`), pure-integer ADSR envelope (`attack_ticks`, `decay_ticks`, `sustain_q15`, `release_ticks`), 32-bit phase accumulator (`phase_inc`), stereo pan (`-128..=127`), and mono/stereo `i16` PCM block rendering (`render_block`, `render_stereo_block`) with soft-clipped master gain and `0 B` heap allocation on the hot path.
- Canonical little-endian binary patch codec `GAM1` (`encode_patch` / `decode_patch`) with bounded frame size, trailing FIPS 180-4 SHA-256 checksum, atomic destination preservation on decode error, and `mixer_digest()` SHA-256 state fingerprint.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/audio-mixer2d.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
