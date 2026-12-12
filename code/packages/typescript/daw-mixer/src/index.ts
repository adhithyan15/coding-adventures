/**
 * `@coding-adventures/daw-mixer` — DAW02 Studio Mixer, Acyclic Bus Routing,
 * Sample-Accurate Automation & True-Peak Safety Limiter.
 *
 * Pure, deterministic, zero-dependency studio mixing primitives over planar
 * `Float64Array` audio buffers.
 *
 * ## Zero-CVE Security Invariants
 *
 * - **CWE-20**: All floating-point inputs are validated with `Number.isFinite`,
 *   raw numeric bounds are checked BEFORE FTZ (`1.0e-30`) flushing, and
 *   subnormals / `-0.0` are flushed to `+0.0`.
 * - **CWE-190 / CWE-369**: Safe integer sizing (`Number.isSafeInteger`) and
 *   zero-divisor guards on sample rate, zero channels/frames, and `linearToDb(0.0)`.
 * - **CWE-400 / CWE-674 / CWE-835**: Bounded resources and strictly iterative
 *   Kahn topological sort rejecting all routing cycles atomically.
 * - **CWE-681**: Safe `f64 -> f32` and `f64 -> i16` narrowing with finite checks
 *   and explicit clamping before integer rounding.
 * - **CWE-1321 / CWE-1333**: Zero prototype-pollutable dynamic-key objects and
 *   zero regular expressions.
 */

export {
  checkedSampleCount,
  CheckedOverflowError,
  clampNumber,
  CycleDetectedError,
  dbToLinear,
  DimensionMismatchError,
  F32_MAX,
  f64ToF32Audio,
  f64ToF32Finite,
  f64ToI16Pcm,
  flushDenormal,
  I16_MAX,
  I16_MIN,
  InvalidInputError,
  InvalidRoutingError,
  LimitExceededError,
  linearToDb,
  MAX_AUTOMATION_POINTS,
  MAX_AUTOMATION_SECONDS,
  MAX_BLOCK_FRAMES,
  MAX_BUSES,
  MAX_CHANNELS,
  MAX_GAIN_DB,
  MAX_GAIN_LINEAR,
  MAX_LOOKAHEAD_SECONDS,
  MAX_RELEASE_SECONDS,
  MAX_SAMPLE_RATE_HZ,
  MAX_SENDS,
  MAX_STRIPS,
  MIN_GAIN_DB,
  MIN_GAIN_LINEAR,
  MIN_RELEASE_SECONDS,
  MIN_SAMPLE_RATE_HZ,
  MixerError,
  type MixerErrorKind,
  NonFiniteInputError,
  NonFiniteOutputError,
  NonMonotonicTimeError,
  OutOfRangeError,
  safeFormatValue,
  safeText,
  SUBNORMAL_THRESHOLD,
  SUBNORMAL_THRESHOLD_F32,
  validateBoolean,
  validateChannels,
  validateFinite,
  validateFrames,
  validateGainDb,
  validateGainLinear,
  validatePan,
  validateRawFinite,
  validateSafeNonNegInt,
  validateSampleRate,
  ZeroDimensionError,
  ZeroDivisionError,
} from "./error.js";

export { assertAudioBlock, assertFloat64Array, AudioBlock } from "./block.js";

export {
  AuxSend,
  channelPanGain,
  ChannelStrip,
  constantPowerGains,
  SoloMode,
  validateSoloMode,
} from "./strip.js";

export { AutomationCurve, AutomationLane, type AutomationPoint } from "./automation.js";

export {
  defaultSafetyLimiterConfig,
  type LimiterTelemetry,
  MeterDetector,
  type MeterSnapshot,
  SafetyLimiter,
  type SafetyLimiterConfig,
} from "./limiter.js";

export { Bus, StudioMixer } from "./graph.js";
