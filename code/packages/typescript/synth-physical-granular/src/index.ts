/**
 * `@coding-adventures/synth-physical-granular` (`SYN03`)
 *
 * Pure, deterministic, zero-dependency physical modeling and granular cloud DSP
 * synthesizers in TypeScript (`Float64Array`):
 * - `KarplusStrongString` & `BidirectionalWaveguide`
 * - `ModalResonator` & `ModalMode`
 * - `GranularSynth`, `GrainWindow`, & `GrainInterpolation`
 */

export {
  CheckedOverflowError,
  InvalidInputError,
  LimitExceededError,
  MAX_BLOCK_FRAMES,
  MAX_BRIDGE_GAIN,
  MAX_DECAY_SECONDS,
  MAX_GLIDE_MS,
  MAX_GRAINS,
  MAX_GRAIN_DENSITY_HZ,
  MAX_GRAIN_DURATION_MS,
  MAX_GRAIN_GAIN,
  MAX_MODES,
  MAX_MODE_AMPLITUDE,
  MAX_PITCH_RATIO,
  MAX_PITCH_SPRAY_SEMITONES,
  MAX_PLUCK_AMPLITUDE,
  MAX_SAMPLE_RATE_HZ,
  MAX_SOURCE_SAMPLES,
  MAX_STRING_DELAY_SAMPLES,
  MIN_DECAY_SECONDS,
  MIN_GRAIN_DURATION_MS,
  MIN_PITCH_RATIO,
  MIN_SAMPLE_RATE_HZ,
  NYQUIST_GUARD_RATIO,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  SynthError,
  ZeroDimensionError,
  ZeroDivisionError,
  flushDenormal,
  msToSamplesChecked,
  safeFormatValue,
  safeText,
  validateBridgeGain,
  validateFinite,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
} from "./error.js";

export {
  BidirectionalWaveguide,
  FractionalDelayMode,
  KarplusStrongString,
  defaultBidirectionalWaveguideConfig,
  defaultKarplusStrongConfig,
  type BidirectionalWaveguideConfig,
  type KarplusStrongConfig,
} from "./waveguide.js";

export {
  ModalResonator,
  defaultModalMode,
  type ModalMode,
} from "./modal.js";

export {
  GrainInterpolation,
  GrainWindow,
  GrainWindowType,
  GranularSynth,
  defaultGranularConfig,
  evalGrainWindow,
  validateGrainWindow,
  type GranularConfig,
} from "./granular.js";
