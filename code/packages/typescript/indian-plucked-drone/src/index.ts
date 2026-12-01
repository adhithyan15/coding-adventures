/**
 * `@coding-adventures/indian-plucked-drone` (`IND02`)
 *
 * Pure, deterministic, zero-dependency physical and waveguide models for Indian
 * classical plucked and drone instruments in TypeScript (`Float64Array`).
 */

export {
  EmptyInputError,
  IndianInstrumentError,
  InvalidInputError,
  LengthMismatchError,
  LimitExceededError,
  MAX_BLOCK_SAMPLES,
  MAX_CONTROL_SECONDS,
  MAX_DELAY_SAMPLES,
  MAX_MEEND_CENTS,
  MAX_MODES,
  MAX_SAMPLE_RATE_HZ,
  MAX_STRINGS,
  MAX_STRING_FREQ_HZ,
  MAX_TARAF_STRINGS,
  MIN_SAMPLE_RATE_HZ,
  MIN_STRING_FREQ_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  SplitMix64,
  ZeroDivisionError,
  flushDenormal,
  safeFormatValue,
  safeText,
  validateBlockLen,
  validateBridgeAdmittance,
  validateFinite,
  validateFreqHz,
  validateFrequency,
  validateMeendCents,
  validateModeCount,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
  validateStringCount,
  validateTarafCount,
  validateUnitInterval,
} from "./error.js";

export {
  JawariBridge,
  defaultJawariConfig,
  sarodJawariConfig,
  sitarJawariConfig,
  tanpuraJawariConfig,
  validateJawariConfig,
  veenaJawariConfig,
  type JawariConfig,
} from "./jawari.js";

export {
  PluckedString,
  melodyStringParams,
  validateStringParams,
  type StringParams,
} from "./waveguide.js";

export {
  TarafBank,
  sarod15TarafConfig,
  sitarBhairav13TarafConfig,
  sitarYaman11TarafConfig,
  validateTarafConfig,
  type TarafConfig,
} from "./taraf.js";

export {
  ModalBodyResonator,
  SantoorSynth,
  SarodSynth,
  VeenaSynth,
  VeenaVariant,
  defaultSarodConfig,
  defaultVeenaConfig,
  standard10CoursesSantoorConfig,
  type ModalSpec,
  type SantoorConfig,
  type SantoorCourse,
  type SarodConfig,
  type VeenaConfig,
} from "./instruments.js";

export {
  TanpuraSynth,
  TanpuraTuningKind,
  TanpuraTunings,
  defaultTanpuraConfig,
  resolveTanpuraFrequencies,
  type TanpuraConfig,
  type TanpuraTuning,
} from "./tanpura.js";

export {
  SitarSynth,
  bhairav13SitarConfig,
  yaman11SitarConfig,
  type SitarConfig,
} from "./sitar.js";
