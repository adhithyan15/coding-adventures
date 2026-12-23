# Changelog

All notable changes to the `audio-time-pitch` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial pure, `#![forbid(unsafe_code)]`, deterministic implementation of `AUD02`.
- Implemented `WsolaTimeStretcher` (`WsolaConfig`) with `time_ratio` in `[0.25, 4.0]`, bounded normalized cross-correlation search (`<= MAX_SEARCH_WINDOW`), periodic Hann COLA overlap-add, and per-channel streaming state for `1..=MAX_CHANNELS` (`16`).
- Implemented `PhaseVocoder` (`PhaseVocoderConfig`) with `dsp-fft` per-frame STFT/ISTFT, `dsp-stft::WindowType` windowing, identity phase-locking around spectral peaks, spectral-flux transient detection with phase reset, and 16-tap Hann-windowed sinc resampling for formant-agnostic pitch shifting in `[-24.0, +24.0]` semitones.
- Implemented unified `TimePitchProcessor` (`TimePitchConfig`, `TimePitchMode`) with streaming `process`, `flush`, `reset`, `render_offline`, `render_offline_wav` (via `pcm-audio`), and `measure_peak_frequency_hz` (via `dsp-stft`).
- Enforced CWE-20, CWE-190, CWE-369, CWE-400, CWE-407, CWE-674, CWE-681, and CWE-789 hardening: upfront checked `u64`/`usize` output-frame bounds before allocation, single shared per-call `MAX_WORK_BUDGET` charged at every loop level, FTZ at `1e-30` (`-0.0 -> +0.0`), amplitude bounds `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`, zero recursion, and atomic rollback on rejected calls.
- Added `tests/test_hostile_inputs.rs` and deterministic SplitMix64 `tests/test_pbt.rs`.