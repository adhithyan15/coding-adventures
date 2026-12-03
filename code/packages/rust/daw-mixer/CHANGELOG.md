# Changelog

All notable changes to the `daw-mixer` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-28

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `DAW02`.
- Implemented `AudioBlock` (`MAX_CHANNELS = 16`, `MAX_BLOCK_FRAMES = 65_536`, `MIN_SAMPLE_RATE_HZ = 1.0`, `MAX_SAMPLE_RATE_HZ = 384_000.0`) with checked `usize` buffer sizing and safe `f32` / `i16` narrowing.
- Implemented `ChannelStrip` (linear/dB gain, mute, exclusive/multi `SoloMode`, polarity invert, constant-power pan, pre/post-fader `AuxSend`).
- Implemented `StudioMixer` (`MAX_BUSES = 32`, `MAX_STRIPS = 128`, `MAX_SENDS = 256`) with iterative Kahn topological sort, atomic cycle rejection, and atomic output rendering.
- Implemented `AutomationLane` (`MAX_AUTOMATION_POINTS = 65_536`, monotonic finite timestamps, `Step`/`Linear`/`Exponential` segments, overflow-free interpolation).
- Implemented `MeterDetector` (Peak, overflow-safe RMS, 4x polyphase FIR True-Peak) and `SafetyLimiter` (lookahead/instantaneous brickwall ceiling limiter with FTZ denormal flushing).
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681, and CWE-835 with dedicated hostile-input and SplitMix64 property-based tests.
