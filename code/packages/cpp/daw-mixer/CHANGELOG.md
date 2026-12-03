# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-11-29

### Added

- Header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) implementation of `daw-mixer` (`DAW02`) in `ca::daw_mixer`.
- Planar multichannel `AudioBlock` with checked `std::size_t` sizing, FTZ (`1.0e-30`) / `-0.0` canonicalization, and safe `float` / `std::int16_t` narrowing (`CWE-681`).
- `ChannelStrip` with linear/dB gain, Mute, `SoloMode::Exclusive` / `Multi`, polarity invert, `-3 dB` constant-power panning, and pre/post-fader `AuxSend`s.
- `StudioMixer` with up to 32 buses, 128 strips, 256 aux sends, iterative Kahn topological sort, and atomic cycle rejection.
- `AutomationLane` with monotonic breakpoints and `Step` / `Linear` / `Exponential` curves.
- `MeterDetector` (Sample Peak, overflow-safe RMS, 4x polyphase True-Peak) and `SafetyLimiter` (lookahead & instantaneous brickwall True-Peak limiting).
- Family-1 & Zero-CVE hardening with unit, hostile-input, exact-size heap boundary, and SplitMix64 PBT test suites.
