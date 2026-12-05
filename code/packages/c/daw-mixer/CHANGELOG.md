# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `daw-mixer` (`DAW02`).
- Planar multichannel `daw_mix_audio_block_t` with checked `size_t` sizing, FTZ (`1.0e-30`) / `-0.0` canonicalization, and safe `float` / `int16_t` narrowing (`CWE-681`).
- `daw_mix_channel_strip_t` with linear/dB gain, Mute, Exclusive/Multi Solo, polarity invert, `-3 dB` constant-power panning, and pre/post-fader aux sends.
- `daw_mix_studio_mixer_t` with up to 32 buses, 128 strips, 256 aux sends, iterative Kahn topological sort, and atomic cycle rejection.
- `daw_mix_automation_lane_t` with monotonic breakpoints and `Step` / `Linear` / `Exponential` curves.
- `daw_mix_meter_measure_block` (Sample Peak, overflow-safe RMS, 4x polyphase True-Peak) and `daw_mix_safety_limiter_t` (lookahead & instantaneous brickwall True-Peak limiting).
- Family-1 & Zero-CVE hardening with unit, hostile-input, exact-size heap boundary, and SplitMix64 PBT test suites.
