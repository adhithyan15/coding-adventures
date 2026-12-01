/**
 * `@coding-adventures/daw-time-fx` — DAW06 Studio Time & Modulation FX.
 *
 * Pure, deterministic, zero-dependency DSP processors in `Float64Array` for
 * digital audio workstations:
 * - `TapeDelay` (`DelayMode.Stereo` / `DelayMode.PingPong`)
 * - `Chorus` (`MAX_VOICES = 8`)
 * - `ThroughZeroFlanger` (dual reference + modulated delay lines)
 * - `Phaser` (`MAX_STAGES = 16` cascaded 1st-order bilinear all-pass)
 * - `FdnReverb` (`FdnMatrix.Hadamard` / `FdnMatrix.Householder`)
 */

export {
  advancePhase,
  CheckedOverflowError,
  clampScalar,
  convexMix,
  FDN_CHANNELS,
  finalizeEnergySq,
  flushDenormal,
  hermiteInterp,
  LimitExceededError,
  lowpassPole,
  MAX_BLOCK_FRAMES,
  MAX_CHANNELS,
  MAX_CHORUS_BASE_DELAY_MS,
  MAX_DELAY_SECONDS,
  MAX_DRIVE,
  MAX_FEEDBACK,
  MAX_FLANGER_DELAY_MS,
  MAX_LFO_RATE_HZ,
  MAX_MOD_DEPTH_MS,
  MAX_PRE_DELAY_MS,
  MAX_ROOM_SIZE,
  MAX_RT60_SECONDS,
  MAX_SAMPLE_RATE_HZ,
  MAX_STAGES,
  MAX_VOICES,
  MIN_ROOM_SIZE,
  MIN_RT60_SECONDS,
  MIN_SAMPLE_RATE_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  NYQUIST_GUARD_RATIO,
  OutOfRangeError,
  safeFormatValue,
  safeText,
  secondsToSamplesChecked,
  ShapeMismatchError,
  SUBNORMAL_THRESHOLD,
  TAU,
  TimeFxError,
  type TimeFxErrorCode,
  validateBoundedIntDimension,
  validateChannelBuffers,
  validateChannels,
  validateFeedback,
  validateFinite,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
  ZeroDimensionError,
  ZeroDivisionError,
} from "./errors.js";

export {
  defaultTapeDelayConfig,
  DelayMode,
  TapeDelay,
  type TapeDelayConfig,
} from "./delay.js";

export {
  Chorus,
  type ChorusConfig,
  defaultChorusConfig,
} from "./chorus.js";

export {
  defaultThroughZeroFlangerConfig,
  ThroughZeroFlanger,
  type ThroughZeroFlangerConfig,
} from "./flanger.js";

export {
  defaultPhaserConfig,
  Phaser,
  type PhaserConfig,
} from "./phaser.js";

export {
  defaultFdnReverbConfig,
  FdnMatrix,
  FdnReverb,
  type FdnReverbConfig,
} from "./reverb.js";
