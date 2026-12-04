# Changelog

All notable changes to `coding-adventures-synth-subtractive` will be documented in this file.

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `SYN01` (`synth-subtractive`).
- `PolyBlepOscillator` (`Saw`, `Square` with PWM `0.05..0.95`, `Triangle` PolyBLAMP, `Sine`, `SubOsc`, deterministic `SplitMix64` `Noise`) with up to `MAX_UNISON = 8` stereo unison voices.
- `ZdfSvfFilter` (12 dB/oct trapezoidal ZDF SVF with passive Lyapunov decay) and `LadderFilter` (24 dB/oct 4-pole ZDF nonlinear ladder) across `Lowpass`, `Highpass`, `Bandpass`, `Notch`.
- `AdsrEnvelope` and deterministic `Lfo` (`Sine`, `Triangle`, `Saw`, `Square`, `SampleAndHold`) with FTZ (`1.0e-30`) coefficient/state hygiene.
- `VoiceAllocator` (`Oldest`, `Quietest`, `Lowest`, `Highest`, `MAX_VOICES = 64`) and `SubtractiveSynth` with MPE pitch bend (`±96` semitones), channel/polyphonic aftertouch, CC#74 timbre, and transactional stereo `render_block`.
- `synth-subtractive.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
