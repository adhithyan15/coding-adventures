/**
 * `@coding-adventures/audio-mastering-fx` (`AUD05`)
 *
 * Pure, deterministic, zero-dependency studio mastering DSP suite providing:
 * - `MultibandCompressor` (4-band Jury/pole-checked LR4 crossover + per-band compressor + master limiter)
 * - `LookaheadLimiter` & `measureTruePeak` (4x polyphase ITU-R BS.1770-4 true-peak brickwall limiter)
 * - `GraphicEq` (31-band ISO 1/3-octave DFII-T peaking EQ)
 * - `MatchEq` & `SpectralProfile` (Hann-windowed Parseval spectral matching)
 * - `ParametricEq`, `EqBand`, `EqBandType`, `EqTopology` (ZDF SVF & DFII-T biquad)
 * - `LinearPhaseEq` (zero-phase FFT overlap-save FIR equalizer)
 * - `MidSideImager`, `encodeMidSide`, `decodeMidSide` (with optional LR4 mono-bass crossover)
 * - `AutoDuck` (sidechain envelope follower)
 * - `ConvolutionReverb` (uniformly partitioned FFT overlap-save convolution)
 * - `DitherProcessor` (16/24-bit `NONE`/`TPDF`/`NOISE_SHAPED` via `BigInt` SplitMix64)
 * - Hardened `WorkBudget`, numeric hygiene, Jury pole verification, and Warrant ops
 */

export {
  MAX_CHANNELS,
  MAX_CONVOLVER_BLOCK_SIZE,
  MAX_FFT_SIZE,
  MAX_INPUT_FRAMES,
  MAX_IR_SAMPLES,
  MAX_PARTITIONS,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_RATE_HZ,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_CONVOLVER_BLOCK_SIZE,
  MIN_GAIN_DB,
  MIN_SAMPLE_RATE_HZ,
  NYQUIST_GUARD_RATIO,
  SUBNORMAL_THRESHOLD,
  BiquadState,
  MasteringError,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  canonicalizeScalar,
  dbToLinear,
  finalizeBiquad,
  flushDenormalUnchecked,
  isPlainArray,
  isRealFloat64Array,
  linearToDbFloored,
  msToSamples,
  readOwnProp,
  safeFormatValue,
  timeConstantCoeff,
  validateChannels,
  validateConvolverBounds,
  validateCrossoversHz,
  validateDuckDbCenti,
  validateFinite,
  validateGraphicGainCdb,
  validateInputFrames,
  validateMsWidthMilli,
  validateMultibandRatioCenti,
  validatePositiveNonzero,
  validateRange,
  validateSafeInt,
  validateSample,
  validateSampleRate,
  validateSignedSafeInt,
  validateWetDryMilli,
  validateWorkBudget,
  verifyBiquadPoles,
  type BiquadCoeffs,
  type MasteringErrorDetails,
  type MasteringErrorKind,
  type MutableAudioChannel,
  type ReadonlyAudioChannel,
} from "./error.js";

export { bitLengthPowerOfTwo, irfftScalar, rfftScalar } from "./fft.js";

export {
  MAX_ATTACK_MS,
  MAX_BAND_RATIO,
  MAX_CEILING_DB,
  MAX_CROSSOVER_NYQUIST_RATIO,
  MAX_KNEE_DB,
  MAX_LIMITER_LOOKAHEAD_MS,
  MAX_MAKEUP_DB,
  MAX_RELEASE_MS,
  MAX_THRESHOLD_DB,
  MIN_BAND_RATIO,
  MIN_CEILING_DB,
  MIN_CROSSOVER_HZ,
  MIN_MAKEUP_DB,
  MIN_THRESHOLD_DB,
  NUM_MULTIBAND_BANDS,
  TRUE_PEAK_PHASES,
  BandCompressorConfig,
  LimiterTelemetry,
  LookaheadLimiter,
  LookaheadLimiterConfig,
  MultibandCompressor,
  MultibandConfig,
  MultibandTelemetry,
  designButterworthTrio,
  measureTruePeak,
  type BandCompressorConfigOptions,
  type LookaheadLimiterConfigOptions,
  type MultibandConfigOptions,
} from "./multiband.js";

export {
  DEFAULT_GRAPHIC_Q,
  ISO_31_BAND_CENTERS_HZ,
  MATCH_EQ_FFT_SIZE,
  MAX_GRAPHIC_GAIN_DB,
  MAX_GRAPHIC_Q,
  MAX_PARAMETRIC_BANDS,
  MAX_PARAMETRIC_GAIN_DB,
  MAX_PARAMETRIC_Q,
  MIN_GRAPHIC_GAIN_DB,
  MIN_GRAPHIC_Q,
  MIN_PARAMETRIC_GAIN_DB,
  MIN_PARAMETRIC_Q,
  NUM_GRAPHIC_BANDS,
  PARAMETRIC_NYQUIST_RATIO,
  EqBand,
  EqBandType,
  EqTopology,
  GraphicEq,
  LinearPhaseEq,
  MatchEq,
  ParametricEq,
  SpectralProfile,
  type EqBandOptions,
} from "./graphic_eq.js";

export {
  MAX_DUCK_DB,
  MAX_HOLD_MS,
  MAX_MS_WIDTH,
  MIN_DUCK_DB,
  MIN_MS_WIDTH,
  AutoDuck,
  AutoDuckConfig,
  AutoDuckTelemetry,
  MidSideImager,
  MidSideImagerConfig,
  decodeMidSide,
  encodeMidSide,
  type AutoDuckConfigOptions,
  type MidSideImagerConfigOptions,
} from "./stereo_duck.js";

export {
  ConvolutionConfig,
  ConvolutionReverb,
  type ConvolutionConfigOptions,
} from "./convolver.js";

export {
  DEFAULT_DITHER_SEED,
  SUPPORTED_DITHER_BIT_DEPTHS,
  DitherConfig,
  DitherMode,
  DitherProcessor,
  type DitherConfigOptions,
} from "./dither.js";
