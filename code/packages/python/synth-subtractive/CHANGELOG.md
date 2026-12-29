# Changelog

All notable changes to `coding-adventures-synth-subtractive` will be documented in this file.

## Unreleased

### Changed
- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` now runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 17 tests are preserved with identical assertions.
- `pytest.raises` became the shared `raises(...)` (`match=` text is a substring test; no test relied on regex metacharacters) and test collection became `register_namespace`, both imported from `coding_adventures_test_bootstrap` (no per-package helper copies).
- `BUILD` / `BUILD_windows` now run `tests/run_tests.py` with `PYTHONPATH` pointing at `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `SYN01` (`synth-subtractive`).
- `PolyBlepOscillator` (`Saw`, `Square` with PWM `0.05..0.95`, `Triangle` PolyBLAMP, `Sine`, `SubOsc`, deterministic `SplitMix64` `Noise`) with up to `MAX_UNISON = 8` stereo unison voices.
- `ZdfSvfFilter` (12 dB/oct trapezoidal ZDF SVF with passive Lyapunov decay) and `LadderFilter` (24 dB/oct 4-pole ZDF nonlinear ladder) across `Lowpass`, `Highpass`, `Bandpass`, `Notch`.
- `AdsrEnvelope` and deterministic `Lfo` (`Sine`, `Triangle`, `Saw`, `Square`, `SampleAndHold`) with FTZ (`1.0e-30`) coefficient/state hygiene.
- `VoiceAllocator` (`Oldest`, `Quietest`, `Lowest`, `Highest`, `MAX_VOICES = 64`) and `SubtractiveSynth` with MPE pitch bend (`±96` semitones), channel/polyphonic aftertouch, CC#74 timbre, and transactional stereo `render_block`.
- `synth-subtractive.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
