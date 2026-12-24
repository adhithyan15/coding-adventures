# audio-time-pitch

Pure, deterministic, `#![forbid(unsafe_code)]`, streaming-safe time-stretching
and pitch-shifting DSP crate for digital audio workstations (`AUD02`):

- **WSOLA Time-Stretching** (`WsolaTimeStretcher`, `WsolaConfig`):
  Per-channel Waveform-Similarity Overlap-Add across `1..=MAX_CHANNELS` (`16`)
  interleaved channels, `time_ratio` in `[0.25, 4.0]`, bounded similarity search
  window (`<= MAX_SEARCH_WINDOW = 1024`), and periodic Hann COLA synthesis.
- **Phase-Locked Phase Vocoder** (`PhaseVocoder`, `PhaseVocoderConfig`):
  STFT-based time-stretching and formant-agnostic pitch-shifting (`[-24.0, +24.0]`
  semitones) using `dsp-fft` real FFT/IFFT, `dsp-stft::WindowType`, Laroche &
  Dolson identity phase-locking around spectral peaks, spectral-flux transient
  detection with phase reset, and 16-tap Hann-windowed anti-aliased sinc
  resampling.
- **Unified Streaming & Offline API** (`TimePitchProcessor`, `TimePitchConfig`,
  `TimePitchMode`): Streaming `process(&mut self, input: &[f64])`, `flush()`,
  `reset()`, `render_offline`, `render_offline_wav` (via `pcm-audio`), and
  `measure_peak_frequency_hz` (via `dsp-stft`).
- **CWE Hardening**: Bounded `MAX_INPUT_FRAMES`, `MAX_OUTPUT_FRAMES`,
  `MAX_FRAME_SIZE`, `MAX_SEARCH_WINDOW`, `MAX_CHANNELS`, and a single shared
  per-call `MAX_WORK_BUDGET` (`268_435_456`) charged at every loop level; checked
  `u64`/`usize` arithmetic before allocation; FTZ at `1e-30` and `-0.0 -> +0.0`;
  output bounded to `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`; zero
  recursion; atomic error rollback.

## Example

```rust
use audio_time_pitch::{TimePitchConfig, TimePitchMode, TimePitchProcessor};

let cfg = TimePitchConfig {
    mode: TimePitchMode::Wsola,
    sample_rate_hz: 48_000.0,
    channels: 1,
    time_ratio: 2.0,
    ..TimePitchConfig::default()
};
let input: Vec<f64> = (0..4_800)
    .map(|i| 0.5 * (2.0 * std::f64::consts::PI * 440.0 * (i as f64) / 48_000.0).sin())
    .collect();
let output = TimePitchProcessor::render_offline(cfg, &input).unwrap();
assert_eq!(output.len(), 9_600);
```