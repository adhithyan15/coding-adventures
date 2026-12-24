# coding-adventures-audio-spectral-editor

Pure Python parity port of `AUD04` (`audio-spectral-editor`): deterministic, zero-capability, zero-runtime-dependency 2D spectral editor, spot-healing brush, spectral freeze/morph/HPSS, audio region finders, silence truncation, and ITU-R BS.1770-4 loudness metering & true-peak-bounded normalization.

## Stack Position

`audio-spectral-editor` sits alongside `audio-edit-core` (`AUD01`), `audio-time-pitch` (`AUD02`), and `audio-restoration` (`AUD03`) in the pure-Python audio stack. It contains its own self-contained radix-2 FFT, STFT/COLA OLA synthesis, ITU-R BS.1770-4 K-weighting biquads, and 4x Kaiser-sinc polyphase true-peak interpolator with zero runtime dependencies.

## Features

1. **2D Spectral Editing, Spot-Healing, Freeze, Morph & HPSS (`spectral_edit`)**:
   - `SpectralRegion` & `SpectralMask` (`MAX_MASKS = 256`, `[start_frame, end_frame)` x `[low_hz, high_hz]`, raised-cosine feathering up to `64` bins and `32` frames, `gain_db in [-96.0, +24.0]`).
   - `SpectralSpotHeal` (`neighborhood_radius in 1..=16`): boundary-distance ("onion-peel") inverse-distance-weighted STFT inpainting to heal coughs, squeaks, and clicks while preserving or reconstructing smooth phase.
   - `spectral_freeze`, `spectral_morph`, and `hpss` (Fitzgerald median-filter Harmonic-Percussive Source Separation).
   - Safe `COLA_NORM_FLOOR = 1.0e-3` overlap-add synthesis prevents numerical roundoff amplification on silent boundaries.
2. **Audio Finders & Silence Truncation (`finders`)**:
   - `find_silence` / `find_sound` (`threshold_db`, `min_duration_ms`).
   - `find_clipping` (`threshold in [0.1, 1.0]`, `min_run >= 1`).
   - `phase_correlation` (stereo `L`/`R` Pearson correlation in `[-1.0, +1.0]` with `1.0e-30` zero-energy guard).
   - `find_onsets` (STFT spectral flux + 1-level Haar detail energy novelty).
   - `truncate_silence` (compresses or truncates long silent regions preserving `<= MAX_OUTPUT_FRAMES`, with optional raised-cosine splice taper).
3. **ITU-R BS.1770-4 Loudness Metering & Normalization (`loudness`)**:
   - Self-contained pole-checked `KWeightingFilter` (exact `48,000` Hz Table 1 coefficients and bilinear-transformed coefficients across `[8,000, 384,000]` Hz, Jury + `|p| < 1.0` verified).
   - BS.1770-4 channel weights (`1.0` for `L/R/C`, `1.41` for surround channels when `>= 4` ch, plus `Itu51WithLfe` and `Custom`).
   - `Momentary` (`400 ms`), `ShortTerm` (`3000 ms`), `Integrated` LUFS (`-70 LKFS` absolute gate + `-10 LU` relative gate), `LRA` (EBU Tech 3342), 4x polyphase True-Peak (`measure_true_peak_4x`), and `normalize_lufs` / `normalize_lufs_inplace` respecting `true_peak_ceiling_dbtp`.

## Usage

```python
import math
from audio_spectral_editor import (
    LoudnessConfig,
    SpectralConfig,
    SpectralMask,
    SpectralRegion,
    apply_spectral_masks,
    find_silence_mono,
    measure_loudness,
    normalize_lufs,
)

sr = 48_000.0
audio = [0.25 * math.sin(2.0 * math.pi * 1_000.0 * i / sr) for i in range(48_000)]

# 1. Attenuate a 2D spectral region by -12 dB
mask = SpectralMask.new(
    SpectralRegion.new(4_096, 16_384, 800.0, 1_200.0, 4, 2, sr),
    -12.0,
)
edited = apply_spectral_masks(audio, SpectralConfig(), [mask])

# 2. Measure LUFS and normalize with a -1.0 dBTP true-peak ceiling
report = measure_loudness([audio], LoudnessConfig())
normalized = normalize_lufs([audio], LoudnessConfig(), -14.0, -1.0)

# 3. Detect silence
regions = find_silence_mono([0.0] * 4_800, sr, -40.0, 50.0)
```

## Verification

```sh
ruff check src tests
PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py
PYTHONPATH="src:../test-bootstrap/src" pytest --cov=src/audio_spectral_editor --cov-report=term-missing
```
