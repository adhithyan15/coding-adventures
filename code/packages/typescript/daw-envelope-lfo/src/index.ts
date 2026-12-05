/**
 * @coding-adventures/daw-envelope-lfo
 *
 * Pure, deterministic, `Float64Array`-backed DAW01 envelope, LFO, parameter
 * smoother, and acyclic modulation matrix primitives for synthesis and effects.
 */

export {
  CurveShape,
  SplitMix64,
  shapeUnit,
  validateCurveShape,
  validateSeed,
} from "./curve.js";

export {
  DahdsrEnvelope,
  DahdsrStage,
  DEFAULT_DAHDSR_CONFIG,
  TriggerMode,
  type DahdsrConfig,
} from "./dahdsr.js";

export {
  CycleDetectedError,
  EnvelopeLfoError,
  InvalidBufferError,
  InvalidLoopOrSustainError,
  LimitExceededError,
  MAX_BLOCK_FRAMES,
  MAX_BPM,
  MAX_MOD_NODES,
  MAX_MOD_ROUTES,
  MAX_SAMPLE_RATE_HZ,
  MAX_STAGES,
  MAX_STAGE_SECONDS,
  MIN_BPM,
  MIN_SAMPLE_RATE_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  NonMonotonicTimeError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ZeroDivisionError,
  checkedSumSamples,
  durationToSamples,
  flushDenormal,
  safeFormatValue,
  safeText,
  validateBlockLen,
  validateDisjointFloat64Buffers,
  validateFinite,
  validateFloat64Buffer,
  validateSafeInt,
  validateSampleRate,
  validateStageDuration,
  validateUnitInterval,
  type EnvelopeLfoErrorKind,
} from "./error.js";

export {
  DEFAULT_LFO_CONFIG,
  LfoEngine,
  LfoPolarity,
  LfoRate,
  LfoWaveform,
  TempoDivision,
  beatsPerCycle,
  type LfoConfig,
} from "./lfo.js";

export { ModulationMatrix, type ModRoute } from "./matrix.js";

export { MsegEnvelope, type MsegConfig, type MsegPoint } from "./mseg.js";

export { LinearRampSmoother, OnePoleSmoother } from "./smoother.js";
