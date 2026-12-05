/**
 * `@coding-adventures/daw-eq-dynamics` (`DAW05`)
 *
 * Pure, deterministic, zero-dependency studio equalization, dynamic range
 * processing, brickwall true-peak limiting, noise gating, and ITU-R BS.1770-4
 * loudness metering in TypeScript (`Float64Array`).
 */

export {
  CheckedOverflowError,
  EqDynamicsError,
  InvalidInputError,
  LimitExceededError,
  MAX_ATTACK_MS,
  MAX_BLOCK_FRAMES,
  MAX_CEILING_DB,
  MAX_CHANNELS,
  MAX_EQ_BANDS,
  MAX_EQ_GAIN_DB,
  MAX_GATE_FLOOR_DB,
  MAX_HOLD_MS,
  MAX_HYSTERESIS_DB,
  MAX_KNEE_DB,
  MAX_LOOKAHEAD_MS,
  MAX_MAKEUP_DB,
  MAX_Q,
  MAX_RATIO,
  MAX_RELEASE_MS,
  MAX_RMS_WINDOW_MS,
  MAX_SAMPLE_RATE_HZ,
  MAX_THRESHOLD_DB,
  MIN_CEILING_DB,
  MIN_EQ_GAIN_DB,
  MIN_GAIN_DB,
  MIN_GATE_FLOOR_DB,
  MIN_HYSTERESIS_DB,
  MIN_KNEE_DB,
  MIN_LOUDNESS_SAMPLE_RATE_HZ,
  MIN_MAKEUP_DB,
  MIN_Q,
  MIN_RATIO,
  MIN_RMS_WINDOW_MS,
  MIN_SAMPLE_RATE_HZ,
  MIN_THRESHOLD_DB,
  NYQUIST_GUARD_RATIO,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  UnstableFilterError,
  ZeroDimensionError,
  ZeroDivisionError,
  dbToLinear,
  flushDenormal,
  linearToDbFloored,
  measureTruePeak,
  msToSamples,
  safeFormatValue,
  safeText,
  validateChannels,
  validateFinite,
  validateLoudnessSampleRate,
  validatePositiveNonzero,
  validateRange,
  validateSampleRate,
} from "./error.js";

export {
  EqBandType,
  EqTopology,
  ParametricEq,
  defaultEqBand,
  verifyBiquadPoles,
  type EqBand,
} from "./eq.js";

export {
  Compressor,
  DetectionMode,
  defaultCompressorConfig,
  softKneeGainReductionDb,
  type CompressorConfig,
  type CompressorTelemetry,
} from "./compressor.js";

export {
  LookaheadLimiter,
  defaultLookaheadLimiterConfig,
  type LimiterTelemetry,
  type LookaheadLimiterConfig,
} from "./limiter.js";

export {
  GateState,
  NoiseGate,
  defaultNoiseGateConfig,
  type GateTelemetry,
  type NoiseGateConfig,
} from "./gate.js";

export {
  LoudnessMeter,
  SURROUND_WEIGHT,
  type LoudnessSnapshot,
} from "./loudness.js";
