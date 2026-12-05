/**
 * Polyphonic subtractive synthesizer (`SubtractiveSynth`) combining dual
 * PolyBLEP oscillators with unison, per-voice stereo ZDF SVF or 24 dB/oct
 * ladder filters, amp + filter ADSR envelopes, LFO modulation, and MPE
 * expression (`velocity`, `aftertouch`, `CC74`, `±96` semitone pitch bend).
 */

import {
  allocatorInternals,
  ladderInternals,
  midiNoteToHz,
  oscInternals,
  readOwn,
  svfInternals,
  validateConfigObject,
  validateEnumValue,
  validateSeedU64,
  validateStereoOutputBuffers,
} from "./_internal.js";
import {
  AdsrEnvelope,
  Lfo,
  defaultAdsrConfig,
  defaultLfoConfig,
  type AdsrConfig,
  type LfoConfig,
} from "./envelope.js";
import {
  FILTER_NYQUIST_RATIO,
  MAX_DETUNE_CENTS,
  MAX_DUTY_CYCLE,
  MAX_ENV_DEPTH_OCTAVES,
  MAX_FILTER_DRIVE,
  MAX_LADDER_RESONANCE,
  MAX_MASTER_GAIN,
  MAX_OSC_DETUNE_SEMITONES,
  MAX_SVF_RESONANCE,
  MIN_CUTOFF_HZ,
  MIN_DUTY_CYCLE,
  MIN_FILTER_DRIVE,
  flushDenormal,
  validateFilterCutoff,
  validateMidiChannel,
  validateMidiNote,
  validateRange,
  validateSampleRate,
  validateUnison,
  validateUnit,
  validateVoices,
} from "./error.js";
import {
  FilterMode,
  LadderFilter,
  ZdfSvfFilter,
  type LadderFilterConfig,
  type ZdfSvfConfig,
} from "./filter.js";
import { OscWaveform, PolyBlepOscillator } from "./oscillator.js";
import { StealPolicy, VoiceAllocator, type VoiceSlot } from "./voice.js";

const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const OSC2_SEED_XOR = 0xa5a5_5a5a_1234_5678n;
const LFO_SEED_XOR = 0x4c46_4f00_0000_0001n;

/** Selects which resonant filter topology processes each voice. */
export const FilterKind = Object.freeze({
  /** 12 dB/oct Zero-Delay-Feedback State Variable Filter (`ZdfSvfFilter`). */
  ZdfSvf: "ZdfSvf",
  /** 24 dB/oct 4-pole ZDF Nonlinear Ladder Filter (`LadderFilter`). */
  Ladder: "Ladder",
} as const);

export type FilterKind = (typeof FilterKind)[keyof typeof FilterKind];

const VALID_FILTER_KINDS = new Set<string>(Object.values(FilterKind));
const VALID_FILTER_MODES = new Set<string>(Object.values(FilterMode));
const VALID_OSC_WAVEFORMS = new Set<string>(Object.values(OscWaveform));
const VALID_STEAL_POLICIES = new Set<string>(Object.values(StealPolicy));

/** Complete patch and engine configuration for `SubtractiveSynth`. */
export interface SubtractiveSynthConfig {
  /** Polyphony limit (`1..=MAX_VOICES`). */
  maxVoices: number;
  /** Voice-stealing policy when polyphony is exhausted. */
  stealPolicy: StealPolicy;
  /** Primary oscillator waveform. */
  osc1Waveform: OscWaveform;
  /** Primary oscillator PWM duty cycle (`0.05..=0.95`). */
  osc1DutyCycle: number;
  /** Primary oscillator mix level (`0.0..=1.0`). */
  osc1Level: number;
  /** Secondary oscillator waveform. */
  osc2Waveform: OscWaveform;
  /** Secondary oscillator PWM duty cycle (`0.05..=0.95`). */
  osc2DutyCycle: number;
  /** Secondary oscillator coarse/fine detune in semitones (`-24.0..=24.0`). */
  osc2DetuneSemitones: number;
  /** Secondary oscillator mix level (`0.0..=1.0`). */
  osc2Level: number;
  /** Unison voice stack count per oscillator (`1..=MAX_UNISON`). */
  unisonVoices: number;
  /** Unison detune spread in cents (`0.0..=1200.0`). */
  unisonDetuneCents: number;
  /** Unison stereo panning width (`0.0..=1.0`). */
  unisonStereoSpread: number;
  /** Per-voice filter topology. */
  filterKind: FilterKind;
  /** Per-voice filter response mode. */
  filterMode: FilterMode;
  /** Base filter cutoff frequency in Hertz (`20.0..=0.45 * sr`). */
  filterCutoffHz: number;
  /** Filter resonance (`0.0..=0.99` for Ladder, `0.0..=0.995` for ZdfSvf). */
  filterResonance: number;
  /** Filter saturation drive (`0.1..=10.0`). */
  filterDrive: number;
  /** Filter envelope modulation depth in octaves (`-8.0..=8.0`). */
  filterEnvDepthOctaves: number;
  /** Keyboard cutoff tracking amount (`0.0..=1.0`). */
  filterKeyTrack: number;
  /** Per-voice amplitude ADSR envelope. */
  ampAdsr: AdsrConfig;
  /** Per-voice filter cutoff ADSR envelope. */
  filterAdsr: AdsrConfig;
  /** Per-voice LFO configuration. */
  lfoConfig: LfoConfig;
  /** LFO pitch modulation depth in semitones (`-24.0..=24.0`). */
  lfoPitchDepthSemitones: number;
  /** LFO filter cutoff modulation depth in octaves (`-8.0..=8.0`). */
  lfoCutoffDepthOctaves: number;
  /** LFO PWM duty-cycle modulation depth (`0.0..=0.45`). */
  lfoPwmDepth: number;
  /** MPE CC#74 brightness cutoff depth in octaves (`-8.0..=8.0`). */
  cc74CutoffOctaves: number;
  /** Aftertouch filter cutoff depth in octaves (`-8.0..=8.0`). */
  aftertouchCutoffOctaves: number;
  /** Aftertouch scaling added to LFO pitch/cutoff modulation (`0.0..=1.0`). */
  aftertouchLfoDepth: number;
  /** Master stereo output gain (`0.0..=2.0`). */
  masterGain: number;
  /** Base deterministic seed for noise and LFO S&H across voices. */
  seed: bigint;
}

/** Return a fresh default `SubtractiveSynthConfig`. */
export function defaultSubtractiveSynthConfig(): SubtractiveSynthConfig {
  return {
    maxVoices: 16,
    stealPolicy: StealPolicy.Oldest,
    osc1Waveform: OscWaveform.Saw,
    osc1DutyCycle: 0.5,
    osc1Level: 0.8,
    osc2Waveform: OscWaveform.Square,
    osc2DutyCycle: 0.5,
    osc2DetuneSemitones: 0.0,
    osc2Level: 0.4,
    unisonVoices: 1,
    unisonDetuneCents: 10.0,
    unisonStereoSpread: 0.5,
    filterKind: FilterKind.Ladder,
    filterMode: FilterMode.Lowpass,
    filterCutoffHz: 2_000.0,
    filterResonance: 0.25,
    filterDrive: 1.0,
    filterEnvDepthOctaves: 2.0,
    filterKeyTrack: 0.0,
    ampAdsr: defaultAdsrConfig(),
    filterAdsr: defaultAdsrConfig(),
    lfoConfig: defaultLfoConfig(),
    lfoPitchDepthSemitones: 0.0,
    lfoCutoffDepthOctaves: 0.0,
    lfoPwmDepth: 0.0,
    cc74CutoffOctaves: 2.0,
    aftertouchCutoffOctaves: 1.5,
    aftertouchLfoDepth: 0.0,
    masterGain: 0.5,
    seed: 0x5359_4e30_3100_0001n,
  };
}

function validateSynthConfig(sr: number, config: unknown): SubtractiveSynthConfig {
  validateConfigObject("SubtractiveSynthConfig", config);
  const obj = config as object;

  const maxVoices = validateVoices(readOwn(obj, "maxVoices"));
  const stealPolicy = validateEnumValue<StealPolicy>(
    "steal_policy",
    readOwn(obj, "stealPolicy"),
    VALID_STEAL_POLICIES,
  );
  const osc1Waveform = validateEnumValue<OscWaveform>(
    "osc1_waveform",
    readOwn(obj, "osc1Waveform"),
    VALID_OSC_WAVEFORMS,
  );
  const osc1DutyCycle = validateRange(
    "osc1_duty_cycle",
    readOwn(obj, "osc1DutyCycle"),
    MIN_DUTY_CYCLE,
    MAX_DUTY_CYCLE,
  );
  const osc1Level = validateUnit("osc1_level", readOwn(obj, "osc1Level"));
  const osc2Waveform = validateEnumValue<OscWaveform>(
    "osc2_waveform",
    readOwn(obj, "osc2Waveform"),
    VALID_OSC_WAVEFORMS,
  );
  const osc2DutyCycle = validateRange(
    "osc2_duty_cycle",
    readOwn(obj, "osc2DutyCycle"),
    MIN_DUTY_CYCLE,
    MAX_DUTY_CYCLE,
  );
  const osc2DetuneSemitones = validateRange(
    "osc2_detune_semitones",
    readOwn(obj, "osc2DetuneSemitones"),
    -MAX_OSC_DETUNE_SEMITONES,
    MAX_OSC_DETUNE_SEMITONES,
  );
  const osc2Level = validateUnit("osc2_level", readOwn(obj, "osc2Level"));
  const unisonVoices = validateUnison(readOwn(obj, "unisonVoices"));
  const unisonDetuneCents = validateRange(
    "unison_detune_cents",
    readOwn(obj, "unisonDetuneCents"),
    0.0,
    MAX_DETUNE_CENTS,
  );
  const unisonStereoSpread = validateUnit(
    "unison_stereo_spread",
    readOwn(obj, "unisonStereoSpread"),
  );
  const filterKind = validateEnumValue<FilterKind>(
    "filter_kind",
    readOwn(obj, "filterKind"),
    VALID_FILTER_KINDS,
  );
  const filterMode = validateEnumValue<FilterMode>(
    "filter_mode",
    readOwn(obj, "filterMode"),
    VALID_FILTER_MODES,
  );
  const filterCutoffHz = validateFilterCutoff(readOwn(obj, "filterCutoffHz"), sr);
  const maxRes =
    filterKind === FilterKind.ZdfSvf ? MAX_SVF_RESONANCE : MAX_LADDER_RESONANCE;
  const filterResonance = validateRange(
    "filter_resonance",
    readOwn(obj, "filterResonance"),
    0.0,
    maxRes,
  );
  const filterDrive = validateRange(
    "filter_drive",
    readOwn(obj, "filterDrive"),
    MIN_FILTER_DRIVE,
    MAX_FILTER_DRIVE,
  );
  const filterEnvDepthOctaves = validateRange(
    "filter_env_depth_octaves",
    readOwn(obj, "filterEnvDepthOctaves"),
    -MAX_ENV_DEPTH_OCTAVES,
    MAX_ENV_DEPTH_OCTAVES,
  );
  const filterKeyTrack = validateUnit("filter_key_track", readOwn(obj, "filterKeyTrack"));

  const rawAmpAdsr = readOwn(obj, "ampAdsr");
  const validatedAmpEnv = new AdsrEnvelope(sr, rawAmpAdsr as AdsrConfig);
  const rawFilterAdsr = readOwn(obj, "filterAdsr");
  const validatedFilterEnv = new AdsrEnvelope(sr, rawFilterAdsr as AdsrConfig);
  const rawLfoCfg = readOwn(obj, "lfoConfig");
  const validatedLfo = new Lfo(sr, rawLfoCfg as LfoConfig);

  const lfoPitchDepthSemitones = validateRange(
    "lfo_pitch_depth_semitones",
    readOwn(obj, "lfoPitchDepthSemitones"),
    -MAX_OSC_DETUNE_SEMITONES,
    MAX_OSC_DETUNE_SEMITONES,
  );
  const lfoCutoffDepthOctaves = validateRange(
    "lfo_cutoff_depth_octaves",
    readOwn(obj, "lfoCutoffDepthOctaves"),
    -MAX_ENV_DEPTH_OCTAVES,
    MAX_ENV_DEPTH_OCTAVES,
  );
  const lfoPwmDepth = validateRange("lfo_pwm_depth", readOwn(obj, "lfoPwmDepth"), 0.0, 0.45);
  const cc74CutoffOctaves = validateRange(
    "cc74_cutoff_octaves",
    readOwn(obj, "cc74CutoffOctaves"),
    -MAX_ENV_DEPTH_OCTAVES,
    MAX_ENV_DEPTH_OCTAVES,
  );
  const aftertouchCutoffOctaves = validateRange(
    "aftertouch_cutoff_octaves",
    readOwn(obj, "aftertouchCutoffOctaves"),
    -MAX_ENV_DEPTH_OCTAVES,
    MAX_ENV_DEPTH_OCTAVES,
  );
  const aftertouchLfoDepth = validateUnit(
    "aftertouch_lfo_depth",
    readOwn(obj, "aftertouchLfoDepth"),
  );
  const masterGain = validateRange("master_gain", readOwn(obj, "masterGain"), 0.0, MAX_MASTER_GAIN);
  const seed = validateSeedU64("seed", readOwn(obj, "seed"));

  return {
    maxVoices,
    stealPolicy,
    osc1Waveform,
    osc1DutyCycle,
    osc1Level,
    osc2Waveform,
    osc2DutyCycle,
    osc2DetuneSemitones,
    osc2Level,
    unisonVoices,
    unisonDetuneCents,
    unisonStereoSpread,
    filterKind,
    filterMode,
    filterCutoffHz,
    filterResonance,
    filterDrive,
    filterEnvDepthOctaves,
    filterKeyTrack,
    ampAdsr: { ...validatedAmpEnv.config },
    filterAdsr: { ...validatedFilterEnv.config },
    lfoConfig: { ...validatedLfo.config },
    lfoPitchDepthSemitones,
    lfoCutoffDepthOctaves,
    lfoPwmDepth,
    cc74CutoffOctaves,
    aftertouchCutoffOctaves,
    aftertouchLfoDepth,
    masterGain,
    seed,
  };
}

interface SynthVoice {
  readonly osc1: PolyBlepOscillator;
  readonly osc2: PolyBlepOscillator;
  readonly svfL: ZdfSvfFilter;
  readonly svfR: ZdfSvfFilter;
  readonly ladderL: LadderFilter;
  readonly ladderR: LadderFilter;
  readonly ampEnv: AdsrEnvelope;
  readonly filterEnv: AdsrEnvelope;
  readonly lfo: Lfo;
}

function createSynthVoice(
  sr: number,
  cfg: SubtractiveSynthConfig,
  slotIdx: number,
): SynthVoice {
  const voiceSeed = BigInt.asUintN(
    64,
    cfg.seed + BigInt.asUintN(64, BigInt(slotIdx) * GOLDEN_GAMMA),
  );
  const initFreq = Math.min(440.0, 0.45 * sr);

  const osc1 = new PolyBlepOscillator(sr, {
    waveform: cfg.osc1Waveform,
    freqHz: initFreq,
    dutyCycle: cfg.osc1DutyCycle,
    unisonVoices: cfg.unisonVoices,
    detuneCents: cfg.unisonDetuneCents,
    stereoSpread: cfg.unisonStereoSpread,
    seed: voiceSeed,
  });
  const osc2 = new PolyBlepOscillator(sr, {
    waveform: cfg.osc2Waveform,
    freqHz: initFreq,
    dutyCycle: cfg.osc2DutyCycle,
    unisonVoices: cfg.unisonVoices,
    detuneCents: cfg.unisonDetuneCents,
    stereoSpread: cfg.unisonStereoSpread,
    seed: BigInt.asUintN(64, voiceSeed ^ OSC2_SEED_XOR),
  });

  const svfCfg: ZdfSvfConfig = {
    mode: cfg.filterMode,
    cutoffHz: cfg.filterCutoffHz,
    resonance: Math.min(cfg.filterResonance, MAX_SVF_RESONANCE),
    drive: cfg.filterDrive,
  };
  const ladderCfg: LadderFilterConfig = {
    mode: cfg.filterMode,
    cutoffHz: cfg.filterCutoffHz,
    resonance: Math.min(cfg.filterResonance, MAX_LADDER_RESONANCE),
    drive: cfg.filterDrive,
  };

  const svfL = new ZdfSvfFilter(sr, svfCfg);
  const svfR = new ZdfSvfFilter(sr, svfCfg);
  const ladderL = new LadderFilter(sr, ladderCfg);
  const ladderR = new LadderFilter(sr, ladderCfg);
  const ampEnv = new AdsrEnvelope(sr, cfg.ampAdsr);
  const filterEnv = new AdsrEnvelope(sr, cfg.filterAdsr);
  const lfo = new Lfo(sr, {
    ...cfg.lfoConfig,
    seed: BigInt.asUintN(64, voiceSeed ^ LFO_SEED_XOR),
  });

  return {
    osc1,
    osc2,
    svfL,
    svfR,
    ladderL,
    ladderR,
    ampEnv,
    filterEnv,
    lfo,
  };
}

function cloneSynthVoice(v: SynthVoice): SynthVoice {
  return {
    osc1: v.osc1.clone(),
    osc2: v.osc2.clone(),
    svfL: v.svfL.clone(),
    svfR: v.svfR.clone(),
    ladderL: v.ladderL.clone(),
    ladderR: v.ladderR.clone(),
    ampEnv: v.ampEnv.clone(),
    filterEnv: v.filterEnv.clone(),
    lfo: v.lfo.clone(),
  };
}

function triggerSynthVoice(v: SynthVoice, wasStolen: boolean): void {
  if (!wasStolen) {
    v.osc1.reset();
    v.osc2.reset();
    v.svfL.reset();
    v.svfR.reset();
    v.ladderL.reset();
    v.ladderR.reset();
    v.lfo.reset();
  }
  v.ampEnv.trigger(!wasStolen);
  v.filterEnv.trigger(!wasStolen);
}

function releaseSynthVoice(v: SynthVoice): void {
  v.ampEnv.release();
  v.filterEnv.release();
}

function resetSynthVoice(v: SynthVoice): void {
  v.osc1.reset();
  v.osc2.reset();
  v.svfL.reset();
  v.svfR.reset();
  v.ladderL.reset();
  v.ladderR.reset();
  v.ampEnv.reset();
  v.filterEnv.reset();
  v.lfo.reset();
}

/**
 * Deterministic polyphonic subtractive synthesizer (`SYN01`).
 */
export class SubtractiveSynth {
  #sampleRateHz: number;
  #config: SubtractiveSynthConfig;
  #allocator: VoiceAllocator;
  #voices: SynthVoice[];

  constructor(sampleRateHz: number, config: SubtractiveSynthConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateSynthConfig(sr, config);

    const allocator = new VoiceAllocator(validCfg.maxVoices, validCfg.stealPolicy);
    const voices: SynthVoice[] = [];
    for (let idx = 0; idx < validCfg.maxVoices; idx++) {
      voices.push(createSynthVoice(sr, validCfg, idx));
    }

    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#allocator = allocator;
    this.#voices = voices;
  }

  /** Returns the configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns a deep-frozen copy of the active synth configuration. */
  get config(): SubtractiveSynthConfig {
    return Object.freeze({
      ...this.#config,
      ampAdsr: Object.freeze({ ...this.#config.ampAdsr }),
      filterAdsr: Object.freeze({ ...this.#config.filterAdsr }),
      lfoConfig: Object.freeze({ ...this.#config.lfoConfig }),
    });
  }

  /** Returns the current number of active sounding voices. */
  get activeVoices(): number {
    return this.#allocator.activeCount;
  }

  /** Returns an immutable defensive view of all voice allocation slots. */
  voiceSlots(): readonly VoiceSlot[] {
    return this.#allocator.slots();
  }

  /** Resets all voices, filters, envelopes, and MPE per-channel expression state. */
  reset(): void {
    this.#allocator.reset();
    for (let i = 0; i < this.#voices.length; i++) {
      resetSynthVoice(this.#voices[i]);
    }
  }

  /** Returns a deep copy of this synth including all voices, filters, envelopes, and allocator state. */
  clone(): SubtractiveSynth {
    const copy = new SubtractiveSynth(this.#sampleRateHz, this.#config);
    copy.#allocator = this.#allocator.clone();
    copy.#voices = this.#voices.map(cloneSynthVoice);
    return copy;
  }

  #commitFrom(staged: SubtractiveSynth): void {
    this.#allocator = staged.#allocator;
    this.#voices = staged.#voices;
  }

  /**
   * Triggers a polyphonic note (`channel in 0..=15`, `note in 0..=127`, `velocity in 0.0..=1.0`).
   *
   * A `velocity === 0.0` acts as `noteOff(channel, note)` per MIDI convention.
   */
  noteOn(channel: number, note: number, velocity: number): void {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    const vel = validateUnit("velocity", velocity);
    if (vel === 0.0) {
      this.noteOff(ch, n);
      return;
    }

    const [slotIdx, wasStolen] = this.#allocator.allocate(ch, n, vel);
    triggerSynthVoice(this.#voices[slotIdx], wasStolen);
    this.#allocator.setAmpLevel(slotIdx, this.#voices[slotIdx].ampEnv.level);
  }

  /** Releases any held voices matching `(channel, note)`. */
  noteOff(channel: number, note: number): void {
    const released = this.#allocator.release(channel, note);
    for (let i = 0; i < released.length; i++) {
      releaseSynthVoice(this.#voices[released[i]]);
    }
  }

  /** Releases all held voices into their envelope release stage. */
  allNotesOff(): void {
    const released = this.#allocator.releaseAll();
    for (let i = 0; i < released.length; i++) {
      releaseSynthVoice(this.#voices[released[i]]);
    }
  }

  /** Sets MPE per-channel pitch bend (`-96.0..=96.0` semitones) (**CWE-20**). */
  setPitchBend(channel: number, semitones: number): void {
    this.#allocator.setChannelPitchBend(channel, semitones);
  }

  /** Sets per-channel aftertouch (`0.0..=1.0`) (**CWE-20**). */
  setAftertouch(channel: number, value: number): void {
    this.#allocator.setChannelAftertouch(channel, value);
  }

  /** Sets polyphonic key aftertouch (`0.0..=1.0`) for `(channel, note)` (**CWE-20**). */
  setNoteAftertouch(channel: number, note: number, value: number): void {
    this.#allocator.setNoteAftertouch(channel, note, value);
  }

  /** Sets MPE CC#74 timbre/slide (`0.0..=1.0`) for `channel` (**CWE-20**). */
  setCc74(channel: number, value: number): void {
    this.#allocator.setChannelCc74(channel, value);
  }

  /**
   * Renders `left.length` stereo frames transactionally.
   *
   * Never mutates `left`, `right`, or `this` if validation or processing throws an error.
   */
  renderBlock(left: Float64Array, right: Float64Array): void {
    const frames = validateStereoOutputBuffers(left, right);
    if (frames === 0) {
      return;
    }

    const staged = this.clone();
    const outL = new Float64Array(frames);
    const outR = new Float64Array(frames);

    const cfg = staged.#config;
    const sr = staged.#sampleRateHz;
    const maxCutoff = Math.max(FILTER_NYQUIST_RATIO * sr, MIN_CUTOFF_HZ);
    const maxVoices = cfg.maxVoices;
    const slots = allocatorInternals.get(staged.#allocator)!();

    for (let f = 0; f < frames; f++) {
      let mixL = 0.0;
      let mixR = 0.0;

      for (let slotIdx = 0; slotIdx < maxVoices; slotIdx++) {
        const slot = slots[slotIdx];
        if (!slot.active) {
          continue;
        }

        const voice = staged.#voices[slotIdx];
        const ampVal = voice.ampEnv.nextSample();
        if (voice.ampEnv.isIdle) {
          staged.#allocator.markIdle(slotIdx);
          continue;
        }
        staged.#allocator.setAmpLevel(slotIdx, ampVal);

        const filtEnvVal = voice.filterEnv.nextSample();
        const lfoVal = voice.lfo.nextSample();
        const lfoDepthScale = 1.0 + slot.aftertouch * cfg.aftertouchLfoDepth;

        const pitchModSemi =
          slot.pitchBendSemitones +
          lfoVal * cfg.lfoPitchDepthSemitones * lfoDepthScale;
        const f1 = midiNoteToHz(slot.note, pitchModSemi, sr);
        const f2 = midiNoteToHz(slot.note, pitchModSemi + cfg.osc2DetuneSemitones, sr);

        const duty1 = Math.max(
          MIN_DUTY_CYCLE,
          Math.min(MAX_DUTY_CYCLE, cfg.osc1DutyCycle + lfoVal * cfg.lfoPwmDepth),
        );
        const duty2 = Math.max(
          MIN_DUTY_CYCLE,
          Math.min(MAX_DUTY_CYCLE, cfg.osc2DutyCycle + lfoVal * cfg.lfoPwmDepth),
        );

        const [o1L, o1R] = oscInternals.get(voice.osc1)!(f1, duty1);
        const [o2L, o2R] = oscInternals.get(voice.osc2)!(f2, duty2);

        const oscL = cfg.osc1Level * o1L + cfg.osc2Level * o2L;
        const oscR = cfg.osc1Level * o1R + cfg.osc2Level * o2R;

        const octaves =
          filtEnvVal * cfg.filterEnvDepthOctaves +
          slot.cc74 * cfg.cc74CutoffOctaves +
          slot.aftertouch * cfg.aftertouchCutoffOctaves +
          lfoVal * cfg.lfoCutoffDepthOctaves * lfoDepthScale +
          cfg.filterKeyTrack * ((slot.note - 60.0) / 12.0);
        const effCutoff = Number.isFinite(octaves)
          ? Math.max(
              MIN_CUTOFF_HZ,
              Math.min(
                maxCutoff,
                cfg.filterCutoffHz * Math.pow(2.0, Math.max(-16.0, Math.min(16.0, octaves))),
              ),
            )
          : cfg.filterCutoffHz;

        let fltL: number;
        let fltR: number;
        if (cfg.filterKind === FilterKind.ZdfSvf) {
          svfInternals.get(voice.svfL)!(effCutoff);
          svfInternals.get(voice.svfR)!(effCutoff);
          fltL = voice.svfL.processSample(oscL);
          fltR = voice.svfR.processSample(oscR);
        } else {
          ladderInternals.get(voice.ladderL)!(effCutoff);
          ladderInternals.get(voice.ladderR)!(effCutoff);
          fltL = voice.ladderL.processSample(oscL);
          fltR = voice.ladderR.processSample(oscR);
        }

        const voiceGain = ampVal * slot.velocity;
        mixL += fltL * voiceGain;
        mixR += fltR * voiceGain;
      }

      outL[f] = flushDenormal(mixL * cfg.masterGain);
      outR[f] = flushDenormal(mixR * cfg.masterGain);
    }

    this.#commitFrom(staged);
    left.set(outL);
    right.set(outR);
  }
}
