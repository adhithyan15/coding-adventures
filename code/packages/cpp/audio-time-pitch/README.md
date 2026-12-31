# audio-time-pitch (C++)

**WSOLA Time-Stretching, Phase-Locked Phase Vocoder, Formant Preservation, Varispeed & Beat-Sync / Tempo-Ramp Warping** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`, zero external runtime dependencies) in namespace `ca::audio_time_pitch`.

Faithful C++17 implementation matching the [`AUD02`](../../../specs/AUD02-audio-time-pitch.md) specification and [`audio-time-pitch.warrant`](./audio-time-pitch.warrant).

## Features

- **Bounded Domain & `WorkBudget`**: Upfront parameter caps (`MAX_CHANNELS = 16`, `MIN_SAMPLE_RATE_HZ = 8000.0`, `MAX_SAMPLE_RATE_HZ = 384000.0`, `MIN_TIME_RATIO = 0.25`, `MAX_TIME_RATIO = 4.0`, `MIN_PITCH_SEMITONES = -24.0`, `MAX_PITCH_SEMITONES = 24.0`, `MIN_FRAME_SIZE = 64`, `MAX_FRAME_SIZE = 8192`, `MAX_SEARCH_WINDOW = 1024`, `MAX_INPUT_FRAMES = 1048576`, `MAX_OUTPUT_FRAMES = 4194304`, `MAX_WORK_BUDGET = 268435456`) with checked `std::size_t`/`std::uint64_t` math before allocations, FTZ (`1.0e-30`) / `-0.0 -> +0.0` canonicalization, and `MAX_SAMPLE_AMPLITUDE = 1.0e6` bounds.
- **`WsolaTimeStretcher`**: Per-channel streaming `process`, `flush`, `set_time_ratio`, `reset`, and `render_offline` with periodic Hann COLA and normalized cross-correlation (NCC) search.
- **`PhaseVocoder`**: Self-contained iterative radix-2 FFT/IFFT (`fft_forward` / `fft_inverse`, zero recursion), Laroche & Dolson identity phase-locking, spectral-flux transient phase reset, 16-tap Hann-windowed anti-aliased sinc resampling, and optional cepstral-liftering formant preservation (`preserve_formants`).
- **`TimePitchProcessor`**: Unified WSOLA/PhaseVocoder processor with canonical 16-bit PCM RIFF/WAVE byte export (`render_offline_wav`) and `measure_peak_frequency_hz`.
- **Varispeed & Time-Warping**: Coupled speed+pitch 16-tap windowed-sinc `VarispeedResampler`, piecewise-linear beat-anchor `render_beat_sync`, and linear/BPM `render_tempo_ramp` / `build_bpm_ramp_anchors`.
- **All 11 Warrant Operations**: Exact-domain integer `warrant::*` validators, bounds checks, budget charger, clamping, and FTZ ops.
- **Zero-CVE & Family-1 Hardened**: Atomic rollback on rejected calls, `std::deque` `O(1)` ring buffers, leak-free RAII error exits, and heap-allocated large buffers keeping stack frames under 16 KiB.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
