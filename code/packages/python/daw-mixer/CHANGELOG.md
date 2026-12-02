# Changelog

All notable changes to `coding-adventures-daw-mixer` will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-29

### Added
- Initial pure-Python `DAW02` (`daw-mixer`) parity port.
- `AudioBlock` planar channel-major audio buffer with checked sizing, atomic accumulation/copying, and `f32` / `i16` safe narrowing.
- `ChannelStrip`, `AuxSend`, `SoloMode`, `constant_power_gains`, and `channel_pan_gain`.
- `StudioMixer` and `Bus` with iterative Kahn topological sort and fail-closed cycle rejection.
- `AutomationLane`, `AutomationPoint`, and `AutomationCurve` (`Step`, `Linear`, `Exponential`).
- `MeterDetector`, `MeterSnapshot`, `SafetyLimiter`, `SafetyLimiterConfig`, and `LimiterTelemetry`.
- `MixerError`, FTZ (`1.0e-30`) denormal flushing, `daw-mixer.warrant`, and `required_capabilities.json`.
