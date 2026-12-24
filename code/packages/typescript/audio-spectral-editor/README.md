# @coding-adventures/audio-spectral-editor

Pure, deterministic, zero-dependency 2D STFT spectral editing, audio region finders, silence truncation, and ITU-R BS.1770-4 loudness metering & normalization (`AUD04`).

## Features

- **2D Spectral Frequency Selection & Spot-Healing (`spectral_edit.ts`)**:
  - `SpectralRegion`, `SpectralMask` (`MAX_MASKS = 256`, raised-cosine `featherBins <= 64`, `featherFrames <= 32`, `gainDb in [-96.0, +24.0]`), and `SpectralSpotHeal` (`neighborhoodRadius in 1..=16`, onion-peel inverse-distance inpainting).
  - Bounded STFT/ISTFT with `COLA_NORM_FLOOR = 1.0e-3` and self-contained iterative radix-2 FFT (`rfftScalar`/`irfftScalar`).
  - `spectralFreeze`, `spectralMorph`, and `hpss` (2D median filtering + soft Wiener harmonic/percussive separation).
- **Audio Finders & Silence Truncation (`finders.ts`)**:
  - `findSilence`, `findSound` (with short zero-crossing bridging), `findClipping` (`threshold in [0.1, 1.0]`, `minRun >= 1`), `phaseCorrelation` (bounded to `[-1.0, +1.0]` with `1.0e-30` zero-energy guard), `findOnsets` (STFT spectral flux + Haar detail novelty), and `truncateSilence` (compression or hard truncation with optional raised-cosine splice tapers).
- **ITU-R BS.1770-4 Loudness Metering & Normalization (`loudness.ts`)**:
  - Self-contained Jury/pole-checked (`|p| < 1.0`) `KWeightingFilter` (exact `48_000 Hz` Table 1 + bilinear coefficients across `[8_000, 384_000] Hz`).
  - Momentary (`400 ms`), Short-Term (`3000 ms`), Integrated LUFS (`-70 LKFS` absolute + `-10 LU` relative gate), EBU Tech 3342 LRA, 4x 48-tap Kaiser-sinc polyphase True-Peak, `normalizeLufs`, and atomic `normalizeLufsInplace`.
- **Zero-CVE & Warrant Contract**:
  - `MAX_WORK_BUDGET = 268_435_456`, upfront `channels * frames` + inner-loop work charging, raw-bounds-before-FTZ (`1.0e-30`, `-0.0 -> +0.0`), zero `RegExp`, zero recursion, prototype-pollution guards, and all 14 Warrant domain ops.

## Usage

```ts
import {
  LoudnessConfig,
  SpectralConfig,
  SpectralMask,
  SpectralRegion,
  applySpectralMasks,
  measureLoudness,
  normalizeLufs,
} from "@coding-adventures/audio-spectral-editor";

const sr = 48_000;
const tone = new Float64Array(sr);
for (let i = 0; i < sr; i++) {
  tone[i] = 0.25 * Math.sin((2 * Math.PI * 1_000 * i) / sr);
}

const region = new SpectralRegion(0, sr, 800, 1_200, 4, 2, sr);
const edited = applySpectralMasks(tone, new SpectralConfig({ sampleRateHz: sr }), [
  new SpectralMask(region, -12.0),
]);
const report = measureLoudness([edited], new LoudnessConfig({ sampleRateHz: sr }));
const normalized = normalizeLufs([edited], new LoudnessConfig({ sampleRateHz: sr }), -14.0, -1.0);
```
