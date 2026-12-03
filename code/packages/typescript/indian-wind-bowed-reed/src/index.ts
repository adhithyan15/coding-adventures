/**
 * `@coding-adventures/indian-wind-bowed-reed` (`IND03`)
 *
 * Pure, deterministic, zero-dependency physical, formant, and waveguide models
 * for Bansuri, Shehnai, Harmonium, and Sarangi in TypeScript (`Float64Array`).
 */

export {
  InstrumentError,
  InvalidConfigurationError,
  InvalidInputError,
  InvalidVoiceIndexError,
  LimitExceededError,
  MAX_BLOCK_SAMPLES,
  MAX_BRIDGE_COUPLING,
  MAX_DELAY_SAMPLES,
  MAX_DETUNE_CENTS,
  MAX_DRONE_STOPS,
  MAX_FORMANTS,
  MAX_FREQ_HZ,
  MAX_GLIDE_SECONDS,
  MAX_MAIN_STRINGS,
  MAX_MEEND_CENTS,
  MAX_ORNAMENT_CENTS,
  MAX_POLE_RADIUS,
  MAX_SAMPLE_RATE_HZ,
  MAX_TARAF_STRINGS,
  MAX_VOICES,
  MIN_FREQ_HZ,
  MIN_SAMPLE_RATE_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  SubnormalInputError,
  ZeroDivisionError,
  centsToRatio,
  clampDerivedFreqHz,
  flushDenormal,
  isFloat64Array,
  maxDerivedFreqHz,
  safeFormatValue,
  safeSoftClip,
  safeText,
  validateAudioBlockNoAlias,
  validateBlockLen,
  validateBridgeCoupling,
  validateFinite,
  validateFrequencyHz,
  validateOutputBuffer,
  validatePoleRadius,
  validatePositiveFinite,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
} from "./error.js";

export {
  DcBlocker,
  FormantBank,
  FormantFilter,
  OnePoleLoss,
  PitchExpression,
  SplitMix64,
  WaveguideDelay,
  validateFormantSpec,
  type FormantSpec,
} from "./bore.js";

export {
  Bansuri,
  defaultBansuriConfig,
  validateBansuriConfig,
  type BansuriConfig,
} from "./bansuri.js";

export {
  Shehnai,
  defaultShehnaiConfig,
  defaultShehnaiFormants,
  validateShehnaiConfig,
  type ShehnaiConfig,
} from "./shehnai.js";

export {
  Harmonium,
  ReedBankMode,
  SHRUTI_22_RATIOS,
  TuningSystem,
  defaultHarmoniumBoxFormants,
  defaultHarmoniumConfig,
  validateDroneStop,
  validateHarmoniumConfig,
  type DroneStop,
  type HarmoniumConfig,
} from "./harmonium.js";

export {
  Sarangi,
  defaultSarangiBodyFormants,
  defaultSarangiConfig,
  validateSarangiConfig,
  validateTarafStringConfig,
  type SarangiConfig,
  type TarafStringConfig,
} from "./sarangi.js";
