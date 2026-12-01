/**
 * `@coding-adventures/synth-subtractive` (`SYN01`)
 *
 * Pure, deterministic, zero-dependency polyphonic subtractive synthesizer
 * in TypeScript (`Float64Array`).
 */

export {
  CheckedOverflowError,
  FILTER_NYQUIST_RATIO,
  InvalidInputError,
  LimitExceededError,
  MAX_ADSR_SECONDS,
  MAX_BLOCK_FRAMES,
  MAX_DETUNE_CENTS,
  MAX_DUTY_CYCLE,
  MAX_ENV_DEPTH_OCTAVES,
  MAX_FILTER_DRIVE,
  MAX_LADDER_RESONANCE,
  MAX_LFO_RATE_HZ,
  MAX_MASTER_GAIN,
  MAX_MIDI_CHANNEL,
  MAX_MIDI_NOTE,
  MAX_OSC_DETUNE_SEMITONES,
  MAX_PITCH_BEND_SEMITONES,
  MAX_SAMPLE_RATE_HZ,
  MAX_SVF_RESONANCE,
  MAX_UNISON,
  MAX_VOICES,
  MIN_CUTOFF_HZ,
  MIN_DUTY_CYCLE,
  MIN_FILTER_DRIVE,
  MIN_OSC_FREQ_HZ,
  MIN_SAMPLE_RATE_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  OSC_NYQUIST_RATIO,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  SplitMix64,
  SynthError,
  ZeroDimensionError,
  ZeroDivisionError,
  flushDenormal,
  safeFormatValue,
  safeText,
  validateBlockFrames,
  validateFilterCutoff,
  validateFinite,
  validateMidiChannel,
  validateMidiNote,
  validateOscFrequency,
  validatePositiveNonzero,
  validateRange,
  validateSampleRate,
  validateUnison,
  validateUnit,
  validateVoices,
} from "./error.js";

export {
  OscWaveform,
  PolyBlepOscillator,
  defaultPolyBlepOscConfig,
  type PolyBlepOscConfig,
} from "./oscillator.js";

export {
  FilterMode,
  LadderFilter,
  ZdfSvfFilter,
  defaultLadderFilterConfig,
  defaultZdfSvfConfig,
  type LadderFilterConfig,
  type ZdfSvfConfig,
} from "./filter.js";

export {
  AdsrEnvelope,
  AdsrStage,
  Lfo,
  LfoWaveform,
  defaultAdsrConfig,
  defaultLfoConfig,
  type AdsrConfig,
  type LfoConfig,
} from "./envelope.js";

export {
  StealPolicy,
  VoiceAllocator,
  defaultVoiceSlot,
  type VoiceSlot,
} from "./voice.js";

export {
  FilterKind,
  SubtractiveSynth,
  defaultSubtractiveSynthConfig,
  type SubtractiveSynthConfig,
} from "./synth.js";
