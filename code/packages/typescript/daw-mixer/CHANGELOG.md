# Changelog

All notable changes to `@coding-adventures/daw-mixer` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, zero-dependency TypeScript (`Float64Array`) port of `DAW02` (`daw-mixer`).
- Implemented `MixerError` subclass hierarchy (`NonFiniteInputError`, `OutOfRangeError`, `ZeroDivisionError`, `ZeroDimensionError`, `LimitExceededError`, `CheckedOverflowError`, `DimensionMismatchError`, `NonMonotonicTimeError`, `CycleDetectedError`, `InvalidRoutingError`, `NonFiniteOutputError`, `InvalidInputError`), `safeFormatValue`, FTZ denormal flushing, and safe `f32`/`i16` narrowing.
- Implemented planar `AudioBlock` (`MAX_CHANNELS = 16`, `MAX_BLOCK_FRAMES = 65_536`, `MIN_SAMPLE_RATE_HZ = 1.0`, `MAX_SAMPLE_RATE_HZ = 384_000.0`) with anti-aliasing checks and atomic `Float64Array`/`Float32Array`/`Int16Array` interleaved conversions.
- Implemented `ChannelStrip`, `AuxSend`, `SoloMode` (`Exclusive`/`Multi`), and `constantPowerGains`.
- Implemented `StudioMixer` and `Bus` (`MAX_BUSES = 32`, `MAX_STRIPS = 128`, `MAX_SENDS = 256`) with iterative Kahn topological sort, atomic cycle rejection, and atomic master rendering.
- Implemented `AutomationLane` (`MAX_AUTOMATION_POINTS = 65_536`, monotonic finite timestamps, `Step`/`Linear`/`Exponential` curves, overflow-free segment interpolation).
- Implemented `MeterDetector` (Peak, overflow-safe RMS, 4x polyphase FIR True-Peak) and `SafetyLimiter` (lookahead `<= 0.02s` and instantaneous brickwall limiting with FTZ hygiene).
- Added unit tests, hostile-input security tests (CWE-20/190/369/400/674/681/835/1321/1333), and `SplitMix64` property-based / fuzz tests using `@coding-adventures/test-bootstrap`.
