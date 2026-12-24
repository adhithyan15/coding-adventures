# coding-adventures-audio-time-pitch

Pure Python parity port of `AUD02` (`audio-time-pitch`): deterministic streaming-safe time-stretching, pitch-shifting, formant preservation, tempo/beat-sync warping, and varispeed resampling.

## Features

- **WSOLA Time-Stretcher (`WsolaTimeStretcher`)**: Periodic Hann COLA overlap-add across `1..=16` channels, `time_ratio` in `[0.25, 4.0]`, and bounded normalized cross-correlation search (`<= 1024`).
- **Phase-Locked Phase Vocoder (`PhaseVocoder`, `PitchShifter`)**: Iterative radix-2 STFT/ISTFT with Laroche & Dolson identity phase-locking, spectral-flux transient phase reset, optional cepstral formant-preserving envelope, and 16-tap Hann-windowed anti-aliased sinc resampling (`[-24.0, +24.0]` semitones).
- **Tempo Ramp, Beat-Sync Warp & Varispeed (`warp`)**: `tempo_ramp_warp`, `beat_sync_warp` (`BeatAnchor`), `VarispeedResampler`, `varispeed_resample`, and `varispeed_ramp`.
- **Zero-CVE & Resource Bounds**: `WorkBudget` (`MAX_WORK_BUDGET = 268_435_456`) charged at every loop level, `collections.deque` ring FIFOs (`O(k)` pops), FTZ (`1e-30`) canonicalization, atomic error rollback, and `capabilities: []`.

## Usage

```python
import math
from audio_time_pitch import PhaseVocoder, PhaseVocoderConfig, measure_peak_frequency_hz

sr = 48_000.0
sig = [0.5 * math.sin(2.0 * math.pi * 440.0 * i / sr) for i in range(16_384)]
out = PhaseVocoder.render_offline(
    PhaseVocoderConfig(sample_rate_hz=sr, time_ratio=1.0, pitch_semitones=12.0, frame_size=1024),
    sig,
)
peak_hz = measure_peak_frequency_hz(out[2048:-2048], sr, 2048)
```
