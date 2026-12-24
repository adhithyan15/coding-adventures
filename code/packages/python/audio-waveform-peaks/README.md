# coding-adventures-audio-waveform-peaks

Pure Python parity port of `AUD07` (`audio-waveform-peaks`): strictly headless, deterministic, zero-capability, zero-regex (`CWE-1333`) multi-resolution waveform mipmap peak pyramid and 2D STFT spectrogram LOD tile cache.

## Features

- **Waveform Mipmap Peak Pyramid (`waveform`)**: `WaveformPyramid` maintains up to `MAX_LEVELS = 20` mipmap levels (`stride = 2^k`) across `1..=16` channels and up to `MAX_SOURCE_FRAMES = 2^28` frames, with incremental `push_chunk`, incremental `update_dirty_range`, cumulative `MAX_ALLOC_BYTES` enforcement, and `O(log N)` `query_peaks` returning exact sample `min`/`max` extrema and FTZ-canonicalized `rms`.
- **2D STFT Spectrogram LOD Tile Cache (`spectrogram`, `_fft`)**: `SpectrogramCache` uses a self-contained iterative radix-2 + Bluestein STFT (`WindowType.RECTANGULAR`, `HAMMING`, `HANN`, `BLACKMAN`), partitions magnitudes and dB values into bounded tiles (`<= MAX_TILES = 65_536`), stages contiguous dirty strips without cloning untouched columns, computes exact frame-count-weighted `mag_rms`, and serves `query_tiles` viewports.
- **Zero-CVE Hardening & Work Budget (`error`, `budget`)**: Upfront sequence-type validation, checked 64-bit integer arithmetic, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, FTZ canonicalization (`1.0e-30`, `-0.0 -> +0.0`), zero recursion, atomic rollback on error, and non-rollback `WorkBudget`.
- **Exact-Domain Warrant Contract (`warrant_ops`)**: All 7 pure `U64` operations matching `audio-waveform-peaks.warrant`.

## Usage

```python
import math
from audio_waveform_peaks import (
    SpectrogramCache,
    SpectrogramConfig,
    WaveformPyramid,
    WindowType,
)

ch0 = [math.sin(i * 0.15) for i in range(128)]
ch1 = [-math.cos(i * 0.15) for i in range(128)]
pyr = WaveformPyramid.from_samples(48_000, [ch0, ch1])
res = pyr.query_peaks(0, 0, 128, 16)

cfg = SpectrogramConfig(
    sample_rate_hz=48_000,
    n_fft=64,
    hop_length=32,
    window=WindowType.HANN,
    tile_frames=8,
    tile_bins=16,
    db_floor=-120.0,
)
sig = [math.sin(2.0 * math.pi * 440.0 * i / 48_000.0) for i in range(512)]
spec = SpectrogramCache.from_samples(cfg, sig)
view = spec.query_tiles(0, 512, 0, spec.freq_bins(), 8, 16)
```
