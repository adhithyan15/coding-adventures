# AUD02 — Audio Time-Stretching & Pitch-Shifting (`audio-time-pitch`)

**Status**: V1 specification (`audio-time-pitch` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, streaming-safe multi-channel time-stretching and pitch-shifting DSP crate:

1. **Bounded Domain & Numeric Hygiene (`src/error.rs`)**:
   - Upfront security caps against resource exhaustion, algorithmic complexity, and numeric overflow (**CWE-20 / CWE-190 / CWE-369 / CWE-400 / CWE-407 / CWE-674 / CWE-681**):
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MIN_SAMPLE_RATE_HZ = 8_000.0`, `MAX_SAMPLE_RATE_HZ = 384_000.0`
     - `MIN_TIME_RATIO = 0.25`, `MAX_TIME_RATIO = 4.0`
     - `MIN_PITCH_SEMITONES = -24.0`, `MAX_PITCH_SEMITONES = 24.0`
     - `MIN_FRAME_SIZE = 64`, `MAX_FRAME_SIZE = 8_192` (power of two)
     - `MAX_SEARCH_WINDOW = 1_024`
     - `MAX_INPUT_FRAMES = 1_048_576` (`2^20`)
     - `MAX_OUTPUT_FRAMES = 4_194_304` (`2^22`)
     - `MAX_BUFFERED_INPUT_FRAMES = MAX_INPUT_FRAMES + MAX_FRAME_SIZE + MAX_SEARCH_WINDOW` (`1_057_792`)
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28` inner-loop work units per call)
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`
     - `SUBNORMAL_THRESHOLD = 1.0e-30`
     - `MIN_TRANSIENT_THRESHOLD = 1.0`, `MAX_TRANSIENT_THRESHOLD = 20.0`
   - Scalar parameters (`sample_rate_hz`, `time_ratio`, `pitch_semitones`, `transient_threshold`) must be finite and non-subnormal (`!x.is_subnormal()`). Zero divisors (`sample_rate_hz == 0.0`, `time_ratio == 0.0`) fail closed with `ZeroDivision`.
   - Checked `u64`/`usize` arithmetic computes output frame bounds **before** any `Vec` allocation (`checked_output_frames`), including streaming `buffered_before + input_frames` projections.
   - Streaming channel queues (`in_buf`, `pv_out_buf`) use `VecDeque<f64>` ring buffers with `O(k)` front-popping charged to `WorkBudget` (preventing `O(N^2)` `memmove` DoS).
   - Every audio input sample validates `.is_finite()` and `|x| <= MAX_SAMPLE_AMPLITUDE`, canonicalizing `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
   - Every emitted audio output sample is verified finite, FTZ-canonicalized (`|x| < 1e-30` and `-0.0` flushed to `+0.0`), and bounded to `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`. Overlap-add normalization uses `COLA_NORM_FLOOR = 1.0e-3` so `f32` IFFT roundoff on unoverlapped boundary tapers is never amplified.
   - **Single shared per-call work budget (`WorkBudget`)**: initialized to `MAX_WORK_BUDGET` on every `process`, `flush`, `render_offline`, and spectral diagnostic call, and charged at **every loop level** (outer frame/hop loops, WSOLA candidate offset loops, inner correlation dot-product loops, overlap-add loops, STFT/ISTFT bin and peak-locking loops, and windowed-sinc resampler tap loops). Exhaustion fails closed with `LimitExceeded { limit: "MAX_WORK_BUDGET", .. }`.
   - **Zero recursion** (**CWE-674**): all algorithms are strictly iterative.
   - **Atomic error rollback**: any rejected `process`, `flush`, or configuration-setter call leaves processor state bit-for-bit unchanged.

2. **WSOLA Time-Stretch (`src/wsola.rs`)**:
   - `WsolaTimeStretcher` (`WsolaConfig`): per-channel waveform-similarity overlap-add time-stretcher for `1..=MAX_CHANNELS` interleaved audio, `time_ratio` in `[0.25, 4.0]`, power-of-two `frame_size` in `[64, 8192]` (`synthesis_hop = frame_size / 2`), and bounded `search_window <= MAX_SEARCH_WINDOW`.
   - Uses periodic Hann window COLA (`w[n] + w[n + frame_size / 2] == 1.0`) and normalized cross-correlation (NCC) against the natural continuation of the previous frame across `delta in [-search_window, +search_window]`.
   - Exposes streaming `process(&mut self, input: &[f64]) -> Result<Vec<f64>, TimePitchError>`, `flush(&mut self) -> Result<Vec<f64>, TimePitchError>`, `set_time_ratio(&mut self, ratio: f64)`, `reset(&mut self)`, and `render_offline(config, input)`.

3. **Phase-Locked Phase Vocoder (`src/vocoder.rs`)**:
   - `PhaseVocoder` (`PhaseVocoderConfig`): STFT-based time-stretcher and formant-agnostic pitch-shifter (`time_ratio` in `[0.25, 4.0]`, `pitch_semitones` in `[-24.0, +24.0]`).
   - Delegates real-input FFT/IFFT per frame to `dsp-fft` (`rfft_scalar` / `irfft_scalar`) and window selection to `dsp-stft::WindowType` (default `WindowType::Hann`).
   - **Identity phase-locking** (Laroche & Dolson): identifies spectral magnitude peaks and locks surrounding bins to each nearest peak's synthesis-minus-analysis phase offset (`O(N)` two-pass assignment, zero nested loops).
   - **Transient detection with phase reset**: detects sharp positive spectral-flux jumps against an adaptive moving baseline and resets synthesis phases to analysis phases on transient frames to preserve attack clarity.
   - **Resample + stretch pitch shifting**: stretches by `pv_stretch = time_ratio * 2^(pitch_semitones / 12)` and resamples via a 16-tap Hann-windowed anti-aliased sinc interpolator at step `2^(pitch_semitones / 12)` (pass-through when `pitch_semitones == 0.0`). Both intermediate and final buffer bounds are checked before allocation.
   - Exposes `process(&mut self, input: &[f64])`, `flush(&mut self)`, `set_time_ratio`, `set_pitch_semitones`, `reset`, and `render_offline`.

4. **Unified Streaming Processor, Spectral Analysis & WAV Export (`src/lib.rs`)**:
   - `TimePitchProcessor` (`TimePitchConfig`, `TimePitchMode::Wsola | PhaseVocoder`) dispatching uniformly to WSOLA or Phase Vocoder with `process`, `flush`, `reset`, `render_offline`, and `render_offline_wav` (delegating 16-bit PCM RIFF/WAVE encoding to `pcm-audio`).
   - `measure_peak_frequency_hz`: bounded STFT dominant-frequency estimator delegating spectrogram computation to `dsp-stft::stft` and charging `WorkBudget`.

5. **Warrant Contract (`code/specs/audio-time-pitch.warrant`)**:
   - Pure integer-domain validation and budget/bounds operations (`validate_sample_rate`, `validate_channels`, `validate_time_ratio_milli`, `validate_pitch_milli`, `validate_frame_size`, `validate_search_window`, `validate_input_frames`, `checked_output_frames`, `charge_work_budget`, `clamp_sample_micro`, `flush_subnormal_abs`) type-checked by `warrant-grammar` and verified by `warrant-oracle`.

## Relationship to Existing Specs

`AUD02` builds on `DSP01` (`dsp-fft`), `DSP05` (`dsp-stft`), and `MUS01` Stage 5 (`pcm-audio`), sitting alongside `AUD01` (`audio-edit-core`) and `DAW05` (`daw-eq-dynamics`). It never touches `dsp-filters/` or legacy `audio-mixer-realtime/`.

## CWE Hardening Summary

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_CHANNELS` | `16` | Maximum interleaved audio channels (**CWE-400**) |
| `MIN_SAMPLE_RATE_HZ` / `MAX_SAMPLE_RATE_HZ` | `8_000.0` / `384_000.0` | Valid sample-rate range (**CWE-20 / CWE-369 / CWE-400**) |
| `MIN_TIME_RATIO` / `MAX_TIME_RATIO` | `0.25` / `4.0` | Valid time-stretch ratio (**CWE-20 / CWE-369 / CWE-400**) |
| `MIN_PITCH_SEMITONES` / `MAX_PITCH_SEMITONES` | `-24.0` / `24.0` | Valid pitch-shift range in semitones (**CWE-20**) |
| `MIN_FRAME_SIZE` / `MAX_FRAME_SIZE` | `64` / `8_192` | Power-of-two analysis/FFT frame bounds (**CWE-400**) |
| `MAX_SEARCH_WINDOW` | `1_024` | Maximum WSOLA half-search radius in frames (**CWE-400 / CWE-407**) |
| `MAX_INPUT_FRAMES` | `1_048_576` | Maximum input frames per call (**CWE-400 / CWE-789**) |
| `MAX_OUTPUT_FRAMES` | `4_194_304` | Maximum output/intermediate frames per call (**CWE-190 / CWE-400 / CWE-789**) |
| `MAX_BUFFERED_INPUT_FRAMES` | `1_057_792` | Maximum per-channel streaming FIFO frames (**CWE-400**) |
| `MAX_WORK_BUDGET` | `268_435_456` | Shared per-call inner-loop work budget (**CWE-400 / CWE-407**) |
| `MAX_SAMPLE_AMPLITUDE` | `1.0e6` | Input & output sample amplitude bound (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold for `-0.0` and subnormals (**CWE-20**) |