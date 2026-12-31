# audio-time-pitch (C)

**WSOLA Time-Stretching, Phase-Locked Phase Vocoder, Formant Preservation, Varispeed & Beat-Sync / Tempo-Ramp Warping** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`, zero external runtime dependencies).

Faithful C17 implementation matching the [`AUD02`](../../../specs/AUD02-audio-time-pitch.md) specification and [`audio-time-pitch.warrant`](./audio-time-pitch.warrant).

## Features

- **Bounded Domain & `WorkBudget` (`atp_work_budget_t`)**: Upfront parameter caps (`ATP_MAX_CHANNELS = 16`, `ATP_MIN_SAMPLE_RATE_HZ = 8000.0`, `ATP_MAX_SAMPLE_RATE_HZ = 384000.0`, `ATP_MIN_TIME_RATIO = 0.25`, `ATP_MAX_TIME_RATIO = 4.0`, `ATP_MIN_PITCH_SEMITONES = -24.0`, `ATP_MAX_PITCH_SEMITONES = 24.0`, `ATP_MIN_FRAME_SIZE = 64`, `ATP_MAX_FRAME_SIZE = 8192`, `ATP_MAX_SEARCH_WINDOW = 1024`, `ATP_MAX_INPUT_FRAMES = 1048576`, `ATP_MAX_OUTPUT_FRAMES = 4194304`, `ATP_MAX_WORK_BUDGET = 268435456`) with checked `size_t`/`uint64_t` math before allocations, FTZ (`1.0e-30`) / `-0.0 -> +0.0` canonicalization, and `ATP_MAX_SAMPLE_AMPLITUDE = 1.0e6` bounds.
- **WSOLA Time-Stretcher (`atp_wsola_t`)**: Per-channel streaming `process`, `flush`, `set_time_ratio`, `reset`, and `render_offline` with periodic Hann COLA (`w[n] + w[n + N/2] == 1.0`) and normalized cross-correlation (NCC) search.
- **Phase-Locked Phase Vocoder (`atp_vocoder_t`)**: Self-contained iterative radix-2 FFT/IFFT (`atp_fft_forward` / `atp_fft_inverse`, zero recursion), Laroche & Dolson identity phase-locking, spectral-flux transient phase reset, 16-tap Hann-windowed anti-aliased sinc resampling, and optional cepstral-liftering formant preservation (`preserve_formants`).
- **Unified Processor & WAV Export (`atp_processor_t`)**: Dispatches to WSOLA or Phase Vocoder, exports canonical 16-bit PCM RIFF/WAVE bytes (`atp_processor_render_offline_wav`), and estimates dominant spectral peak frequency (`atp_measure_peak_frequency_hz`).
- **Varispeed & Time-Warping**: Coupled speed+pitch 16-tap windowed-sinc `atp_varispeed_t` resampler, piecewise-linear beat-anchor `atp_render_beat_sync`, and linear/BPM `atp_render_tempo_ramp`.
- **All 11 Warrant Operations**: Exact-domain `int64_t`/`uint64_t` `atp_warrant_*` validators, bounds checks, budget charger, clamping, and FTZ ops.
- **Zero-CVE & Family-1 Hardened**: Atomic rollback on rejected calls, `O(1)` amortized circular ring buffers, leak-free error exits, and `volatile` zero-on-free with idempotent `*ptr = NULL` on destroy.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
