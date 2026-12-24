/**
 * `@coding-adventures/audio-time-pitch` (`AUD02`)
 *
 * Pure, deterministic, zero-dependency TypeScript WSOLA time-stretching,
 * phase-locked Phase Vocoder pitch-shifting, cepstral formant preservation,
 * varispeed/beat-sync warping, and canonical 16-bit PCM WAV export.
 */

export {
  COLA_NORM_FLOOR,
  MAX_BEAT_ANCHORS,
  MAX_BUFFERED_INPUT_FRAMES,
  MAX_CHANNELS,
  MAX_FRAME_SIZE,
  MAX_INPUT_FRAMES,
  MAX_OUTPUT_FRAMES,
  MAX_PITCH_SEMITONES,
  MAX_PV_STRETCH,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_RATE_HZ,
  MAX_SEARCH_WINDOW,
  MAX_TIME_RATIO,
  MAX_TRANSIENT_THRESHOLD,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_FRAME_SIZE,
  MIN_PITCH_SEMITONES,
  MIN_SAMPLE_RATE_HZ,
  MIN_TIME_RATIO,
  MIN_TRANSIENT_THRESHOLD,
  RingFloat64,
  SUBNORMAL_THRESHOLD,
  TimePitchError,
  U64_MAX,
  WorkBudget,
  assertAudioSequence,
  canonicalizeInputSample,
  canonicalizeOutputSample,
  chargeWorkBudget,
  checkedInterleavedLen,
  checkedOutputFrames,
  checkedOutputFramesU64,
  checkedProjectedOutputFrames,
  checkedScaledFrames,
  clampSampleMicro,
  deinterleaveAndValidate,
  flushDenormal,
  flushSubnormalAbs,
  interleaveCanonicalOutput,
  isRealFloat64Array,
  safeFormatValue,
  validateBoolean,
  validateChannels,
  validateFiniteNonSubnormal,
  validateFloat64Array,
  validateFrameSize,
  validateInputFrames,
  validateIntNoBool,
  validatePitchMilli,
  validatePitchSemitones,
  validateSampleRate,
  validateSampleRateInt,
  validateSearchWindow,
  validateTimeRatio,
  validateTimeRatioMilli,
  validateTransientThreshold,
  type TimePitchErrorKind,
} from "./error.js";

export { irfftScalar, rfftScalar } from "./fft.js";

export {
  WsolaConfig,
  WsolaTimeStretcher,
  type WsolaConfigInit,
} from "./wsola.js";

export {
  MAX_CEPSTRAL_ORDER,
  PhaseVocoder,
  PhaseVocoderConfig,
  PitchShifter,
  PitchShifterConfig,
  SINC_HALF_TAPS,
  WindowType,
  buildPeriodicWindow,
  type PhaseVocoderConfigInit,
  type PitchShifterConfigInit,
} from "./vocoder.js";

export {
  BeatAnchor,
  VarispeedResampler,
  beatSyncWarp,
  tempoRampWarp,
  varispeedRamp,
  varispeedResample,
  type WarpOptions,
} from "./warp.js";

export {
  PCM_MAX_CHANNELS,
  PCM_MAX_DURATION_SECONDS,
  PCM_MAX_SAMPLES,
  PCM_MAX_SAMPLE_RATE_HZ,
  PCM_MAX_WAV_BYTES,
  TimePitchConfig,
  TimePitchMode,
  TimePitchProcessor,
  measurePeakFrequencyHz,
  type TimePitchConfigInit,
} from "./processor.js";
