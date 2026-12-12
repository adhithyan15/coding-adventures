# Changelog

All notable changes to the `synth-subtractive` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `SYN01`.
- Implemented `PolyBlepOscillator` (`PolyBlepOscConfig`, `OscWaveform::{Saw, Square, Triangle, Sine, SubOsc, Noise}`) with PolyBLEP/PolyBLAMP anti-aliasing, PWM duty cycle (`0.05..=0.95`), deterministic `SplitMix64` noise, and stereo unison stacking (`MAX_UNISON = 8`).
- Implemented `ZdfSvfFilter` and `LadderFilter` (`FilterMode::{Lowpass, Highpass, Bandpass, Notch}`) with bounded cutoff (`20.0..=0.45 * sr`), bounded resonance and drive, `tanh` nonlinear saturation, proved stability on all finite inputs, and FTZ denormal flushing (`1e-30`).
- Implemented `AdsrEnvelope`, `Lfo`, `VoiceAllocator` (`StealPolicy::{Oldest, Quietest, Lowest, Highest}`), and `SubtractiveSynth` (`MAX_VOICES = 64`) with per-voice amp/filter ADSR, LFO, velocity, aftertouch, MPE CC#74, `±96` semitone pitch bend, and strictly transactional stereo `render_block`.
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-681 with dedicated `tests/test_hostile_inputs.rs`, `tests/test_pbt.rs` (inline `SplitMix64`), and `synth-subtractive.warrant`.
