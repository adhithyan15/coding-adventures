/**
 * `@coding-adventures/audio-waveform-peaks` (`AUD07`)
 *
 * Pure, deterministic, zero-dependency, zero-CVE headless waveform mipmap peak
 * pyramid and 2D STFT spectrogram LOD tile cache:
 * - **Bounded Security & Numeric Hygiene** (`error`, `budget`): upfront caps,
 *   FTZ canonicalization (`1.0e-30`, `-0.0 -> +0.0`), `WorkBudget`, `WeakSet`
 *   brand checks, and prototype-pollution guards.
 * - **Exact-Domain Warrant v1 Bounds** (`warrant_ops`): all 7 checked `bigint`
 *   `U64` operations matching `audio-waveform-peaks.warrant`.
 * - **Waveform Mipmap Peak Pyramid** (`waveform`): `WaveformPyramid` with 20
 *   LOD levels, incremental `pushChunk`/`updateDirtyRange`, and `O(log N)`
 *   `queryPeaks`.
 * - **2D STFT Spectrogram LOD Tile Cache** (`fft`, `spectrogram`): iterative
 *   radix-2 + Bluestein STFT, `SpectrogramCache` with contiguous dirty-strip
 *   staging, weighted `magRms`, and `queryTiles`.
 */

export {
  F32_MAX,
  FLOAT32_BYTES,
  INTEGER_TOLERANCE,
  MAX_ALLOC_BYTES,
  MAX_CHANNELS,
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_AMPLITUDE_F32,
  MAX_SAMPLE_RATE_HZ,
  MAX_SOURCE_FRAMES,
  MAX_TILES,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_SAMPLE_RATE_HZ,
  SPECTROGRAM_CELL_BYTES,
  SUBNORMAL_THRESHOLD,
  SUBNORMAL_THRESHOLD_F32,
  U32_MAX,
  U64_MAX,
  WAVEFORM_PEAK_BYTES,
  PeaksError,
  assertPlainRecord,
  canonicalizeSampleF32,
  canonicalizeSampleF64ToF32,
  checkedAllocCount,
  copyDenseArray,
  flushFtzF32,
  isRealFloat32Array,
  isRealFloat64Array,
  isRealInt32Array,
  isRealUint8Array,
  readDenseElement,
  readOwnProp,
  safeFormatValue,
  safeText,
  validateChannelCount,
  validateDenseArrayHeader,
  validateFiniteNumber,
  validateNonNegSafeInt,
  validateSampleRate,
  validateSequenceBounds,
  validateSequenceHeader,
  validateSignedSafeInt,
  validateU64,
  type PeaksErrorCode,
  type PeaksErrorDetails,
  type PeaksErrorKind,
  type SampleSequence,
  type SequenceHeader,
} from "./error.js";

export {
  WorkBudget,
  assertWorkBudget,
  resolveWorkBudget,
} from "./budget.js";

export {
  computeBucketSpanU64,
  dirtyStftFrameBoundsU64,
  makeBudgetRemaining,
  makeFrameTotal,
  makeMipChoice,
  makeTileCount,
  selectMipLevelU64,
  validateChunkBoundsU64,
  validateFrameRangeU64,
  validateTileBudgetU64,
  validateWorkBudgetU64,
  type BudgetRemaining,
  type FrameTotal,
  type MipChoice,
  type TileCount,
} from "./warrant_ops.js";

export {
  PeakQueryResult,
  WaveformPeak,
  WaveformPyramid,
  assertPeakQueryResult,
  assertWaveformPeak,
  assertWaveformPyramid,
  checkCumulativePyramidAlloc,
  extractPcmFields,
  extractPcmHeader,
  pcm16ToF32,
  type PcmAudioLike,
  type PcmFormatLike,
} from "./waveform.js";

export {
  DSP_STFT_MAX_FFT_LEN,
  DSP_STFT_MAX_FRAMES,
  DSP_STFT_MAX_SAMPLES,
  WindowType,
  assertWindowType,
  buildWindow,
  rfftScalar,
  stft,
} from "./fft.js";

export {
  MAX_DB_FLOOR,
  MIN_DB_FLOOR,
  MIN_FFT_SIZE,
  SpectrogramCache,
  SpectrogramCell,
  SpectrogramConfig,
  SpectrogramQueryResult,
  SpectrogramTile,
  assertSpectrogramCache,
  assertSpectrogramCell,
  assertSpectrogramConfig,
  assertSpectrogramQueryResult,
  assertSpectrogramTile,
} from "./spectrogram.js";
