/**
 * Hybrid 6-Operator FM & Mip-Mapped Wavetable Polyphonic Synthesizer (`SYN02`).
 *
 * Combines `FmVoice` and `WavetableVoiceState` inside each polyphonic voice
 * slot with per-voice LFO, master/modulation envelopes, MPE expression routing,
 * and strictly transactional, zero-allocation `FmWavetableSynth.renderBlock`.
 */

import {
  ENVELOPE_INTERNALS,
  FM_VOICE_INTERNALS,
  LFO_INTERNALS,
  VOICE_ALLOCATOR_INTERNALS,
  WAVETABLE_BANK_INTERNALS,
  WAVETABLE_VOICE_INTERNALS,
  clampFloat,
  flushDenormalUnchecked,
} from "./_internal.js";
import {
  Lfo,
  type LfoConfig,
  OperatorEnvelope,
  type OperatorEnvelopeConfig,
  adsrEnvelopeConfig,
  defaultLfoConfig,
  validateLfoConfig,
  validateOperatorEnvelopeConfig,
} from "./envelope.js";
import {
  DEFAULT_FRAME_LEN,
  InvalidInputError,
  InvalidVoiceCountError,
  MAX_BLOCK_SAMPLES,
  MAX_MASTER_GAIN,
  MAX_PITCH_BEND_SEMITONES,
  MAX_VOICES,
  NonFiniteOutputError,
  readOwn,
  safeTanh,
  validateBipolar,
  validateBlockBuffers,
  validateBoolean,
  validateConfigObject,
  validateRange,
  validateSampleRate,
  validateUnit,
} from "./error.js";
import {
  type FmPatchConfig,
  FmVoice,
  defaultFmPatchConfig,
  validateFmPatchConfig,
} from "./fm.js";
import {
  StealPolicy,
  VoiceAllocator,
  type VoiceSlot,
  VoiceState,
  validateStealPolicy,
} from "./voice.js";
import {
  WavetableBank,
  type WavetableConfig,
  WavetableVoiceState,
  defaultWavetableConfig,
  validateWavetableConfig,
} from "./wavetable.js";

/** Top-level synthesizer configuration (`SYN02`). */
export interface SynthConfig {
  /** Maximum polyphony (`1..=64`). */
  maxVoices: number;
  /** Voice stealing policy. */
  stealPolicy: StealPolicy;
  /** Mix gain of the 6-operator FM engine (`0.0..=1.0`). */
  fmMix: number;
  /** Mix gain of the mip-mapped wavetable engine (`0.0..=1.0`). */
  wtMix: number;
  /** Master output gain (`0.0..=2.0`). */
  masterGain: number;
  /** Apply soft `tanh` limiting on master stereo outputs. */
  softClip: boolean;
  /** 6-operator FM patch configuration. */
  fmPatch: FmPatchConfig;
  /** Wavetable oscillator and shaper configuration. */
  wavetable: WavetableConfig;
  /** Voice master amplitude envelope (used for wavetable & overall voice gating). */
  ampEnvelope: OperatorEnvelopeConfig;
  /** Voice modulation envelope (routes to wavetable position & FM index). */
  modEnvelope: OperatorEnvelopeConfig;
  /** Per-voice LFO configuration. */
  lfo: LfoConfig;
  /** LFO depth to pitch in semitones (`0.0..=24.0`). */
  lfoToPitchSemitones: number;
  /** LFO depth to wavetable frame position (`-1.0..=1.0`). */
  lfoToWtPos: number;
  /** LFO depth to FM modulation index scale (`0.0..=2.0`). */
  lfoToFmIndex: number;
  /** Mod-envelope depth to wavetable frame position (`-1.0..=1.0`). */
  modEnvToWtPos: number;
  /** Mod-envelope depth to FM modulation index scale (`0.0..=2.0`). */
  modEnvToFmIndex: number;
  /** MPE CC74 (`0..1`, centered at `0.5`) depth to wavetable frame position (`-1.0..=1.0`). */
  cc74ToWtPos: number;
  /** Aftertouch (`0..1`) depth to FM modulation index scale (`0.0..=2.0`). */
  aftertouchToFmIndex: number;
}

/** Default hybrid FM + Wavetable synthesizer configuration. */
export function defaultSynthConfig(): SynthConfig {
  return Object.freeze({
    maxVoices: 16,
    stealPolicy: StealPolicy.Oldest,
    fmMix: 0.7,
    wtMix: 0.5,
    masterGain: 0.8,
    softClip: true,
    fmPatch: defaultFmPatchConfig(),
    wavetable: defaultWavetableConfig(),
    ampEnvelope: adsrEnvelopeConfig(0.005, 0.2, 0.8, 0.25),
    modEnvelope: adsrEnvelopeConfig(0.01, 0.4, 0.2, 0.3),
    lfo: defaultLfoConfig(),
    lfoToPitchSemitones: 0.0,
    lfoToWtPos: 0.0,
    lfoToFmIndex: 0.0,
    modEnvToWtPos: 0.25,
    modEnvToFmIndex: 0.0,
    cc74ToWtPos: 0.5,
    aftertouchToFmIndex: 0.5,
  });
}

/** Validate and normalize a `SynthConfig` (**CWE-1321**). */
export function validateSynthConfig(cfg: unknown): SynthConfig {
  const obj = validateConfigObject("synth_config", cfg);
  const rawMaxVoices = readOwn(obj, "maxVoices");
  if (
    typeof rawMaxVoices !== "number" ||
    !Number.isFinite(rawMaxVoices) ||
    !Number.isSafeInteger(rawMaxVoices) ||
    rawMaxVoices <= 0 ||
    rawMaxVoices > MAX_VOICES
  ) {
    throw new InvalidVoiceCountError();
  }

  return Object.freeze({
    maxVoices: rawMaxVoices,
    stealPolicy: validateStealPolicy(readOwn(obj, "stealPolicy")),
    fmMix: validateUnit("fm_mix", readOwn(obj, "fmMix")),
    wtMix: validateUnit("wt_mix", readOwn(obj, "wtMix")),
    masterGain: validateRange("master_gain", readOwn(obj, "masterGain"), 0.0, MAX_MASTER_GAIN),
    softClip: validateBoolean("soft_clip", readOwn(obj, "softClip")),
    fmPatch: validateFmPatchConfig(readOwn(obj, "fmPatch")),
    wavetable: validateWavetableConfig(readOwn(obj, "wavetable")),
    ampEnvelope: validateOperatorEnvelopeConfig(readOwn(obj, "ampEnvelope")),
    modEnvelope: validateOperatorEnvelopeConfig(readOwn(obj, "modEnvelope")),
    lfo: validateLfoConfig(readOwn(obj, "lfo")),
    lfoToPitchSemitones: validateRange(
      "lfo_to_pitch_semitones",
      readOwn(obj, "lfoToPitchSemitones"),
      0.0,
      24.0,
    ),
    lfoToWtPos: validateBipolar("lfo_to_wt_pos", readOwn(obj, "lfoToWtPos")),
    lfoToFmIndex: validateRange("lfo_to_fm_index", readOwn(obj, "lfoToFmIndex"), 0.0, 2.0),
    modEnvToWtPos: validateBipolar("mod_env_to_wt_pos", readOwn(obj, "modEnvToWtPos")),
    modEnvToFmIndex: validateRange("mod_env_to_fm_index", readOwn(obj, "modEnvToFmIndex"), 0.0, 2.0),
    cc74ToWtPos: validateBipolar("cc74_to_wt_pos", readOwn(obj, "cc74ToWtPos")),
    aftertouchToFmIndex: validateRange(
      "aftertouch_to_fm_index",
      readOwn(obj, "aftertouchToFmIndex"),
      0.0,
      2.0,
    ),
  });
}

class SynthVoice {
  readonly fm: FmVoice;
  readonly wt: WavetableVoiceState;
  readonly ampEnv: OperatorEnvelope;
  readonly modEnv: OperatorEnvelope;
  readonly lfo: Lfo;

  constructor(sampleRateHz: number, cfg: SynthConfig) {
    this.fm = new FmVoice(sampleRateHz, cfg.fmPatch);
    this.wt = new WavetableVoiceState(sampleRateHz);
    this.ampEnv = new OperatorEnvelope(sampleRateHz, cfg.ampEnvelope);
    this.modEnv = new OperatorEnvelope(sampleRateHz, cfg.modEnvelope);
    this.lfo = new Lfo(sampleRateHz, cfg.lfo);
  }

  applyConfig(sampleRateHz: number, cfg: SynthConfig): void {
    FM_VOICE_INTERNALS.get(this.fm)!.applyValidated(sampleRateHz, cfg.fmPatch);
    WAVETABLE_VOICE_INTERNALS.get(this.wt)!.setSampleRateUnchecked(sampleRateHz);
    const ampInt = ENVELOPE_INTERNALS.get(this.ampEnv)!;
    ampInt.setSampleRateUnchecked(sampleRateHz);
    ampInt.setConfigValidated(cfg.ampEnvelope);
    const modInt = ENVELOPE_INTERNALS.get(this.modEnv)!;
    modInt.setSampleRateUnchecked(sampleRateHz);
    modInt.setConfigValidated(cfg.modEnvelope);
    const lfoInt = LFO_INTERNALS.get(this.lfo)!;
    lfoInt.setSampleRateUnchecked(sampleRateHz);
    lfoInt.setConfigValidated(cfg.lfo);
  }

  noteOn(note: number, cfg: SynthConfig): void {
    FM_VOICE_INTERNALS.get(this.fm)!.noteOnUnchecked(note, cfg.fmPatch);
    WAVETABLE_VOICE_INTERNALS.get(this.wt)!.noteOnUnchecked(cfg.wavetable.unisonVoices);
    const ampInt = ENVELOPE_INTERNALS.get(this.ampEnv)!;
    ampInt.setConfigValidated(cfg.ampEnvelope);
    ampInt.triggerUnchecked(note, 0.0);
    const modInt = ENVELOPE_INTERNALS.get(this.modEnv)!;
    modInt.setConfigValidated(cfg.modEnvelope);
    modInt.triggerUnchecked(note, 0.0);
    LFO_INTERNALS.get(this.lfo)!.triggerUnchecked();
  }

  noteOff(): void {
    FM_VOICE_INTERNALS.get(this.fm)!.noteOffUnchecked();
    ENVELOPE_INTERNALS.get(this.ampEnv)!.releaseUnchecked();
    ENVELOPE_INTERNALS.get(this.modEnv)!.releaseUnchecked();
  }

  reset(): void {
    FM_VOICE_INTERNALS.get(this.fm)!.resetUnchecked();
    WAVETABLE_VOICE_INTERNALS.get(this.wt)!.resetUnchecked();
    ENVELOPE_INTERNALS.get(this.ampEnv)!.resetUnchecked();
    ENVELOPE_INTERNALS.get(this.modEnv)!.resetUnchecked();
    LFO_INTERNALS.get(this.lfo)!.triggerUnchecked();
  }

  isActive(): boolean {
    return (
      ENVELOPE_INTERNALS.get(this.ampEnv)!.isActiveUnchecked() ||
      FM_VOICE_INTERNALS.get(this.fm)!.isActiveUnchecked()
    );
  }

  copyFrom(other: SynthVoice): void {
    FM_VOICE_INTERNALS.get(this.fm)!.copyFrom(other.fm);
    WAVETABLE_VOICE_INTERNALS.get(this.wt)!.copyFrom(other.wt);
    ENVELOPE_INTERNALS.get(this.ampEnv)!.copyFrom(other.ampEnv);
    ENVELOPE_INTERNALS.get(this.modEnv)!.copyFrom(other.modEnv);
    LFO_INTERNALS.get(this.lfo)!.copyFrom(other.lfo);
  }
}

function fastMidiNoteToHz(note: number, bendSemitones: number): number {
  const clampedBend = Number.isFinite(bendSemitones)
    ? clampFloat(bendSemitones, -MAX_PITCH_BEND_SEMITONES, MAX_PITCH_BEND_SEMITONES)
    : 0.0;
  const semitoneOffset = (note - 69) + clampedBend;
  return 440.0 * Math.pow(2.0, semitoneOffset / 12.0);
}

const SYNTH_TOKEN = Symbol("FmWavetableSynth");

/** Polyphonic 6-Operator FM & Mip-Mapped Wavetable Synthesizer. */
export class FmWavetableSynth {
  #sampleRateHz: number;
  #config: SynthConfig;
  #bank: WavetableBank;
  #allocator: VoiceAllocator;
  #voices: SynthVoice[];
  #stagingAllocator: VoiceAllocator;
  #stagingVoices: SynthVoice[];
  #stagingLeft: Float64Array;
  #stagingRight: Float64Array;
  #wtScratch: Float64Array;

  constructor(
    token: symbol,
    sr: number,
    validCfg: SynthConfig,
    bankCopy: WavetableBank,
  ) {
    if (token !== SYNTH_TOKEN) {
      throw new InvalidInputError("use FmWavetableSynth.create or FmWavetableSynth.withWavetable");
    }
    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#bank = bankCopy;
    this.#allocator = new VoiceAllocator(validCfg.maxVoices, validCfg.stealPolicy);
    this.#stagingAllocator = new VoiceAllocator(validCfg.maxVoices, validCfg.stealPolicy);
    this.#voices = [];
    this.#stagingVoices = [];
    for (let i = 0; i < validCfg.maxVoices; i++) {
      this.#voices.push(new SynthVoice(sr, validCfg));
      this.#stagingVoices.push(new SynthVoice(sr, validCfg));
    }
    this.#stagingLeft = new Float64Array(MAX_BLOCK_SAMPLES);
    this.#stagingRight = new Float64Array(MAX_BLOCK_SAMPLES);
    this.#wtScratch = new Float64Array(2);
  }

  /** Construct a synth with the default 4-frame basic shapes wavetable (`frameLen = 2048`). */
  static create(sampleRateHz: number, config: SynthConfig): FmWavetableSynth {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateSynthConfig(config);
    const bank = WavetableBank.basicShapes(DEFAULT_FRAME_LEN);
    return new FmWavetableSynth(SYNTH_TOKEN, sr, validCfg, bank);
  }

  /** Construct a synth with a custom validated `WavetableBank`. */
  static withWavetable(
    sampleRateHz: number,
    config: SynthConfig,
    bank: WavetableBank,
  ): FmWavetableSynth {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateSynthConfig(config);
    if (!(bank instanceof WavetableBank) || !WAVETABLE_BANK_INTERNALS.has(bank)) {
      throw new InvalidInputError("bank must be a WavetableBank instance");
    }
    return new FmWavetableSynth(SYNTH_TOKEN, sr, validCfg, bank.clone());
  }

  /** Configured sample rate in Hz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Frozen snapshot of the active configuration. */
  config(): SynthConfig {
    return this.#config;
  }

  /** Defensive clone of the active wavetable bank. */
  wavetableBank(): WavetableBank {
    return this.#bank.clone();
  }

  /** Replace the active wavetable bank. */
  setWavetableBank(bank: WavetableBank): void {
    if (!(bank instanceof WavetableBank) || !WAVETABLE_BANK_INTERNALS.has(bank)) {
      throw new InvalidInputError("bank must be a WavetableBank instance");
    }
    this.#bank = bank.clone();
  }

  /** Update configuration (preserving `maxVoices`, validated before applying). */
  setConfig(config: SynthConfig): void {
    const validCfg = validateSynthConfig(config);
    if (validCfg.maxVoices !== this.#config.maxVoices) {
      throw new InvalidVoiceCountError();
    }
    for (let i = 0; i < this.#voices.length; i++) {
      this.#voices[i].applyConfig(this.#sampleRateHz, validCfg);
    }
    VOICE_ALLOCATOR_INTERNALS.get(this.#allocator)!.setPolicyUnchecked(validCfg.stealPolicy);
    this.#config = validCfg;
  }

  /** Frozen defensive snapshot of voice allocator slots. */
  voiceSlots(): readonly VoiceSlot[] {
    return this.#allocator.slots();
  }

  /** Number of currently non-idle voices. */
  activeVoiceCount(): number {
    return this.#allocator.activeCount();
  }

  /** Reset all voices and MPE channel states. */
  reset(): void {
    this.#allocator.reset();
    for (let i = 0; i < this.#voices.length; i++) {
      this.#voices[i].reset();
    }
  }

  /** Trigger a MIDI note-on (`channel in 0..=15`, `note in 0..=127`, `velocity in [0.0, 1.0]`). */
  noteOn(channel: number, note: number, velocity: number): number {
    const outcome = this.#allocator.allocate(channel, note, velocity);
    this.#voices[outcome.slot].noteOn(note, this.#config);
    return outcome.slot;
  }

  /** Trigger note-off for `(channel, note)`. Returns number of voices transitioned to release. */
  noteOff(channel: number, note: number): number {
    const released = this.#allocator.releaseNote(channel, note);
    if (released > 0) {
      const allocInt = VOICE_ALLOCATOR_INTERNALS.get(this.#allocator)!;
      const maxV = this.#allocator.maxVoices();
      for (let idx = 0; idx < maxV; idx++) {
        if (
          allocInt.slotStateAt(idx) === VoiceState.Releasing &&
          allocInt.slotChannelAt(idx) === channel &&
          allocInt.slotNoteAt(idx) === note
        ) {
          this.#voices[idx].noteOff();
        }
      }
    }
    return released;
  }

  /** Set channel pitch bend in semitones (`-96.0..=96.0`). */
  setPitchBend(channel: number, semitones: number): void {
    this.#allocator.setChannelPitchBend(channel, semitones);
  }

  /** Set channel aftertouch (`0.0..=1.0`). */
  setChannelAftertouch(channel: number, value: number): void {
    this.#allocator.setChannelAftertouch(channel, value);
  }

  /** Set polyphonic key aftertouch (`0.0..=1.0`) for `(channel, note)`. */
  setNoteAftertouch(channel: number, note: number, value: number): void {
    this.#allocator.setNoteAftertouch(channel, note, value);
  }

  /** Set channel CC74 brightness / morph (`0.0..=1.0`). */
  setCc74(channel: number, value: number): void {
    this.#allocator.setChannelCc74(channel, value);
  }

  /** Deep-clone this synthesizer including all voice states, MPE state, and wavetable bank. */
  clone(): FmWavetableSynth {
    const copy = new FmWavetableSynth(SYNTH_TOKEN, this.#sampleRateHz, this.#config, this.#bank.clone());
    VOICE_ALLOCATOR_INTERNALS.get(copy.#allocator)!.copyFrom(this.#allocator);
    for (let i = 0; i < this.#voices.length; i++) {
      copy.#voices[i].copyFrom(this.#voices[i]);
    }
    return copy;
  }

  /**
   * Render a stereo audio block (`1..=MAX_BLOCK_SAMPLES`) transactionally with zero allocations.
   *
   * On error, neither `left`/`right` nor internal synth state is modified.
   */
  renderBlock(left: Float64Array, right: Float64Array): void {
    const n = validateBlockBuffers(left, right);

    const stagingAllocInt = VOICE_ALLOCATOR_INTERNALS.get(this.#stagingAllocator)!;
    stagingAllocInt.copyFrom(this.#allocator);
    for (let i = 0; i < this.#voices.length; i++) {
      this.#stagingVoices[i].copyFrom(this.#voices[i]);
    }

    const cfg = this.#config;
    const bank = this.#bank;
    const maxV = this.#stagingAllocator.maxVoices();
    const wtScratch = this.#wtScratch;

    for (let i = 0; i < n; i++) {
      let mixL = 0.0;
      let mixR = 0.0;

      for (let slotIdx = 0; slotIdx < maxV; slotIdx++) {
        const state = stagingAllocInt.slotStateAt(slotIdx);
        if (state === VoiceState.Idle) {
          continue;
        }

        const voice = this.#stagingVoices[slotIdx];
        const ampEnvVal = ENVELOPE_INTERNALS.get(voice.ampEnv)!.nextSampleUnchecked();
        const modEnvVal = ENVELOPE_INTERNALS.get(voice.modEnv)!.nextSampleUnchecked();
        const lfoVal = LFO_INTERNALS.get(voice.lfo)!.nextSampleUnchecked();

        const pitchBend = stagingAllocInt.slotPitchBendAt(slotIdx);
        const note = stagingAllocInt.slotNoteAt(slotIdx);
        const velocity = stagingAllocInt.slotVelocityAt(slotIdx);
        const aftertouch = stagingAllocInt.slotAftertouchAt(slotIdx);
        const cc74 = stagingAllocInt.slotCc74At(slotIdx);

        const totalBend = pitchBend + lfoVal * cfg.lfoToPitchSemitones;
        const noteHz = fastMidiNoteToHz(note, totalBend);

        const wtPosOffset =
          lfoVal * cfg.lfoToWtPos +
          modEnvVal * cfg.modEnvToWtPos +
          (cc74 - 0.5) * 2.0 * cfg.cc74ToWtPos;

        const fmModScale = clampFloat(
          1.0 +
            lfoVal * cfg.lfoToFmIndex +
            modEnvVal * cfg.modEnvToFmIndex +
            aftertouch * cfg.aftertouchToFmIndex,
          0.0,
          4.0,
        );

        const fmSample =
          cfg.fmMix > 0.0
            ? FM_VOICE_INTERNALS.get(voice.fm)!.processSampleUnchecked(
                noteHz,
                velocity,
                fmModScale,
                cfg.fmPatch,
              )
            : 0.0;

        let wtL = 0.0;
        let wtR = 0.0;
        if (cfg.wtMix > 0.0) {
          WAVETABLE_VOICE_INTERNALS.get(voice.wt)!.processSampleUnchecked(
            bank,
            cfg.wavetable,
            noteHz,
            wtPosOffset,
            wtScratch,
          );
          wtL = wtScratch[0];
          wtR = wtScratch[1];
        }

        const wtAmp = ampEnvVal * velocity;
        const voiceL = cfg.fmMix * fmSample + cfg.wtMix * wtL * wtAmp;
        const voiceR = cfg.fmMix * fmSample + cfg.wtMix * wtR * wtAmp;
        if (!Number.isFinite(voiceL) || !Number.isFinite(voiceR)) {
          throw new NonFiniteOutputError();
        }

        mixL += voiceL;
        mixR += voiceR;
        if (!Number.isFinite(mixL) || !Number.isFinite(mixR)) {
          throw new NonFiniteOutputError();
        }

        const fmEnvLvl =
          cfg.fmMix > 0.0
            ? FM_VOICE_INTERNALS.get(voice.fm)!.carrierEnvelopeLevelUnchecked(cfg.fmPatch) *
              velocity
            : 0.0;
        const mixSum = cfg.fmMix + cfg.wtMix;
        const combinedLevel =
          mixSum > 0.0
            ? clampFloat((cfg.fmMix * fmEnvLvl + cfg.wtMix * wtAmp) / mixSum, 0.0, 1.0)
            : 0.0;
        stagingAllocInt.setAmpLevelUnchecked(slotIdx, combinedLevel);

        const stillActive =
          (cfg.wtMix > 0.0 && ENVELOPE_INTERNALS.get(voice.ampEnv)!.isActiveUnchecked()) ||
          (cfg.fmMix > 0.0 && FM_VOICE_INTERNALS.get(voice.fm)!.isActiveUnchecked());
        if ((state === VoiceState.Releasing && !stillActive) || !voice.isActive()) {
          stagingAllocInt.markIdleUnchecked(slotIdx);
          voice.reset();
        }
      }

      const preMasterL = mixL * cfg.masterGain;
      const preMasterR = mixR * cfg.masterGain;
      if (!Number.isFinite(preMasterL) || !Number.isFinite(preMasterR)) {
        throw new NonFiniteOutputError();
      }

      const outL = cfg.softClip ? safeTanh(preMasterL) : flushDenormalUnchecked(preMasterL);
      const outR = cfg.softClip ? safeTanh(preMasterR) : flushDenormalUnchecked(preMasterR);
      if (!Number.isFinite(outL) || !Number.isFinite(outR)) {
        throw new NonFiniteOutputError();
      }

      this.#stagingLeft[i] = outL;
      this.#stagingRight[i] = outR;
    }

    left.set(this.#stagingLeft.subarray(0, n));
    right.set(this.#stagingRight.subarray(0, n));
    VOICE_ALLOCATOR_INTERNALS.get(this.#allocator)!.copyFrom(this.#stagingAllocator);
    for (let i = 0; i < this.#voices.length; i++) {
      this.#voices[i].copyFrom(this.#stagingVoices[i]);
    }
  }
}
