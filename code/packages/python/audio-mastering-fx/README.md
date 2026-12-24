# coding-adventures-audio-mastering-fx

Pure Python parity port of `AUD05` (`audio-mastering-fx`): deterministic,
zero-runtime-dependency, zero-capability audio mastering DSP suite with shared
`WorkBudget` accounting and atomic error rollback.

## Features

- **4-Band Linkwitz-Riley (LR4) Multiband Compressor & True-Peak Limiter
  (`MultibandCompressor`, `LookaheadLimiter`)**: Jury/pole-checked (`|p| < 1.0`)
  phase-aligned 4-band LR4 crossover (`|H_sum| ≈ 1.0`), per-band soft-knee
  compression (`solo`/`bypass`), and self-contained 4x polyphase true-peak
  lookahead brickwall limiter.
- **Equalization (`GraphicEq`, `MatchEq`, `ParametricEq`, `LinearPhaseEq`)**:
  31-band ISO 1/3-octave DFII-T graphic EQ (`[-18.0, +18.0] dB`, `0.45 * sr`
  Nyquist guard), Parseval-normalized FFT spectral matching, 8-band ZDF SVF /
  DFII-T parametric EQ, and zero-phase FFT overlap-save linear-phase EQ.
- **Mid-Side Stereo Imager & Sidechain Auto-Duck (`MidSideImager`,
  `AutoDuck`)**: Exact M/S encoding/decoding (`encode_mid_side`,
  `decode_mid_side`), `width in [0.0, 2.0]`, optional LR4 mono-bass crossover,
  bit-clean unity bypass, and sidechain attack/hold/release ducking.
- **Partitioned FFT Convolution Reverb (`ConvolutionReverb`)**: `O(N log N)`
  uniformly partitioned overlap-save FFT convolution (`MAX_IR_SAMPLES = 960_000`,
  `MAX_PARTITIONS = 512`, `block_size` power of two in `[64, 4096]`).
- **TPDF & Noise-Shaped Dithering (`DitherProcessor`)**: Deterministic 16-bit
  and 24-bit TPDF and error-feedback noise-shaped dithering driven by an inline
  SplitMix64 PRNG.

## Usage

```python
from audio_mastering_fx import (
    ConvolutionConfig,
    ConvolutionReverb,
    MultibandCompressor,
    MultibandConfig,
)

mb = MultibandCompressor(48_000.0, 2, MultibandConfig())
buf_l = [0.25] * 512
buf_r = [-0.25] * 512
telemetry = mb.process_block([buf_l, buf_r])
assert telemetry.output_peak <= 1.0
```
