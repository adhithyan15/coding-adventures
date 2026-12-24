# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD07` (`@coding-adventures/audio-waveform-peaks`).
- Implemented `src/error.ts` and `src/budget.ts` with all `AUD07` resource caps (`MAX_LEVELS = 20`, `MAX_CHANNELS = 16`, `MAX_SOURCE_FRAMES = 268435456`, `MAX_CHUNK_FRAMES = 1048576`, `MAX_TILES = 65536`, `MAX_QUERY_BINS = 16384`, `MAX_ALLOC_BYTES = 536870912`, `MAX_WORK_BUDGET = 268435456`, `SUBNORMAL_THRESHOLD = 1e-30`, `MAX_SAMPLE_AMPLITUDE = 1e6`), `PeaksError`, hardened `WorkBudget` (`WeakSet` brand, zeroes remaining on exhaustion, no rollback), `assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`/`isRealFloat64Array`/`isRealFloat32Array`, and FTZ canonicalization (`1e-30`, `-0.0 -> +0.0`).
- Implemented `src/warrant_ops.ts` with all 7 exact `bigint` (`U64`) Warrant v1 operations (`validateFrameRangeU64`, `validateChunkBoundsU64`, `selectMipLevelU64`, `computeBucketSpanU64`, `validateTileBudgetU64`, `validateWorkBudgetU64`, `dirtyStftFrameBoundsU64`).
- Implemented `src/waveform.ts` (`WaveformPeak`, `PeakQueryResult`, `WaveformPyramid` with 20 LOD levels, contiguous dirty-tail staging, cumulative `MAX_ALLOC_BYTES`, transactional `pushChunk`/`updateDirtyRange`, `fromPcmAudio`, and iterative `O(log N)` `queryPeaks`).
- Implemented `src/fft.ts` and `src/spectrogram.ts` (`WindowType`, `buildWindow`, `rfftScalar`, `stft` with iterative radix-2 + Bluestein FFT and `WorkBudget` charging, `SpectrogramConfig`, `SpectrogramCell`, `SpectrogramTile`, `SpectrogramQueryResult`, `SpectrogramCache` with contiguous dirty-strip staging, weighted `magRms`, and `queryTiles`).
- Added byte-identical `audio-waveform-peaks.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, zero-CVE hostile-input tests, and `SplitMix64` property-based tests.
