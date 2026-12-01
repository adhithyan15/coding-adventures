# Changelog

## 0.1.0

- Initial TypeScript (`Float64Array`) port of SYN01 (`@coding-adventures/synth-subtractive`).
- Added `SynthError` hierarchy (`NonFiniteInputError`, `OutOfRangeError`, `ZeroDivisionError`, `ZeroDimensionError`, `LimitExceededError`, `CheckedOverflowError`, `ShapeMismatchError`, `NonFiniteOutputError`, `InvalidInputError`), `safeFormatValue`, `safeText`, `flushDenormal`, `SplitMix64`, and validators.
- Added `PolyBlepOscillator` (`Saw`, `Square`, `Triangle`, `Sine`, `SubOsc`, `Noise`, PWM `0.05..=0.95`, unison `1..=8` with stereo spread).
- Added `ZdfSvfFilter` and 4-pole `LadderFilter` (`Lowpass`, `Highpass`, `Bandpass`, `Notch`, overflow-safe `tanh` saturation, FTZ `1e-30` coefficients/state).
- Added `AdsrEnvelope` and `Lfo` (`Sine`, `Triangle`, `Saw`, `Square`, `SampleAndHold`).
- Added `VoiceAllocator` (`Oldest`, `Quietest`, `Lowest`, `Highest`, up to `64` voices) and `SubtractiveSynth` (dual oscillators, per-voice stereo filter, dual ADSR, LFO, MPE expression, transactional `renderBlock`).
- Added unit tests, hostile-input security tests, and `@coding-adventures/test-bootstrap` PBT & fuzzing tests (`>= 95%` line coverage).
