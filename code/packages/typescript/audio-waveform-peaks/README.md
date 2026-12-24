# @coding-adventures/audio-waveform-peaks

Pure TypeScript parity port of `AUD07` (`audio-waveform-peaks`): strictly headless, deterministic, zero-dependency, zero-capability, zero-regex (`CWE-1333`) multi-resolution waveform mipmap peak pyramid and 2D STFT spectrogram LOD tile cache.

## Features

- **Waveform Mipmap Peak Pyramid (`waveform`)**: `WaveformPyramid` maintains up to `MAX_LEVELS = 20` mipmap levels (`stride = 2^k`) across `1..=16` channels and up to `MAX_SOURCE_FRAMES = 2^28` frames, with incremental `pushChunk`, incremental `updateDirtyRange`, cumulative `MAX_ALLOC_BYTES` enforcement, and `O(log N)` `queryPeaks` returning exact sample `min`/`max` extrema and FTZ-canonicalized `rms`.
- **2D STFT Spectrogram LOD Tile Cache (`spectrogram`, `fft`)**: `SpectrogramCache` uses a self-contained iterative radix-2 + Bluestein STFT (`WindowType.RECTANGULAR`, `HAMMING`, `HANN`, `BLACKMAN`), partitions magnitudes and dB values into bounded tiles (`<= MAX_TILES = 65_536`), stages contiguous dirty strips without cloning untouched columns, computes exact frame-count-weighted `magRms`, and serves `queryTiles` viewports.
- **Zero-CVE Hardening & Work Budget (`error`, `budget`)**: Upfront dense-array and typed-array brand validation (`isRealFloat64Array`, `isRealFloat32Array`, `isRealUint8Array`), `WeakSet`-authenticated classes, `Object.freeze` on exported records/results, checked 64-bit integer arithmetic, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, FTZ canonicalization (`1.0e-30`, `-0.0 -> +0.0`), zero recursion, atomic rollback on error, and non-rollback `WorkBudget`.
- **Exact-Domain Warrant Contract (`warrant_ops`)**: All 7 pure `bigint` (`U64`) operations matching `audio-waveform-peaks.warrant`.

## Usage

```ts
import {
  SpectrogramCache,
  SpectrogramConfig,
  WaveformPyramid,
  WindowType,
} from "@coding-adventures/audio-waveform-peaks";

const ch0 = Array.from({ length: 128 }, (_, i) => Math.sin(i * 0.15));
const ch1 = Array.from({ length: 128 }, (_, i) => -Math.cos(i * 0.15));
const pyr = WaveformPyramid.fromSamples(48_000, [ch0, ch1]);
const res = pyr.queryPeaks(0, 0, 128, 16);

const cfg = new SpectrogramConfig(
  48_000,
  64,
  32,
  WindowType.HANN,
  8,
  16,
  -120.0,
);
const sig = Array.from({ length: 512 }, (_, i) =>
  Math.sin((2.0 * Math.PI * 440.0 * i) / 48_000.0),
);
const spec = SpectrogramCache.fromSamples(cfg, sig);
const view = spec.queryTiles(0, 512, 0, spec.freqBins(), 8, 16);
```

## Verification

```sh
npm ci --silent
npm run build
npm test
```
