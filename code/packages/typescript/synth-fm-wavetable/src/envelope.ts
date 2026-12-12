/**
 * 5-stage DX-style / ADSR operator envelopes and deterministic per-voice LFO (`SYN02`).
 */

import {
  ENVELOPE_INTERNALS,
  LFO_INTERNALS,
  clampFloat,
  flushCoeffUnchecked,
  flushDenormalUnchecked,
  remEuclid,
} from "./_internal.js";
import {
  InvalidInputError,
  MAX_ENV_SECONDS,
  MAX_LFO_HZ,
  SUBNORMAL_THRESHOLD,
  TAU,
  readOwn,
  safeFormatValue,
  validateConfigObject,
  validateMidiNote,
  validateRange,
  validateSampleRate,
  validateUnit,
} from "./error.js";

/** Stages of the 5-stage DX-style / ADSR operator envelope. */
export const EnvelopeStage = Object.freeze({
  Idle: "Idle",
  Delay: "Delay",
  Attack: "Attack",
  Decay1: "Decay1",
  Decay2: "Decay2",
  Sustain: "Sustain",
  Release: "Release",
} as const);

export type EnvelopeStage = (typeof EnvelopeStage)[keyof typeof EnvelopeStage];

/** Configuration for a 5-stage operator envelope (or classic 4-stage ADSR). */
export interface OperatorEnvelopeConfig {
  /** Initial pre-attack silence in seconds (`0.0..=120.0`). */
  delaySeconds: number;
  /** Attack ramp time from `0.0` to `1.0` in seconds (`0.0..=120.0`). */
  attackSeconds: number;
  /** First decay ramp time from `1.0` to `breakLevel` (`0.0..=120.0`). */
  decay1Seconds: number;
  /** Intermediate breakpoint level between `Decay1` and `Decay2` (`0.0..=1.0`). */
  breakLevel: number;
  /** Second decay ramp time from `breakLevel` to `sustainLevel` (`0.0..=120.0`). */
  decay2Seconds: number;
  /** Held sustain level (`0.0..=1.0`). */
  sustainLevel: number;
  /** Release ramp time from current level to `0.0` (`0.0..=120.0`). */
  releaseSeconds: number;
}

/** Validate and normalize an `OperatorEnvelopeConfig` from an untrusted object (**CWE-1321**). */
export function validateOperatorEnvelopeConfig(cfg: unknown): OperatorEnvelopeConfig {
  const obj = validateConfigObject("envelope_config", cfg);
  return Object.freeze({
    delaySeconds: validateRange("delay_seconds", readOwn(obj, "delaySeconds"), 0.0, MAX_ENV_SECONDS),
    attackSeconds: validateRange("attack_seconds", readOwn(obj, "attackSeconds"), 0.0, MAX_ENV_SECONDS),
    decay1Seconds: validateRange("decay1_seconds", readOwn(obj, "decay1Seconds"), 0.0, MAX_ENV_SECONDS),
    breakLevel: validateUnit("break_level", readOwn(obj, "breakLevel")),
    decay2Seconds: validateRange("decay2_seconds", readOwn(obj, "decay2Seconds"), 0.0, MAX_ENV_SECONDS),
    sustainLevel: validateUnit("sustain_level", readOwn(obj, "sustainLevel")),
    releaseSeconds: validateRange("release_seconds", readOwn(obj, "releaseSeconds"), 0.0, MAX_ENV_SECONDS),
  });
}

/** Construct a validated standard 4-stage ADSR envelope configuration. */
export function adsrEnvelopeConfig(
  attackSeconds: number,
  decaySeconds: number,
  sustainLevel: number,
  releaseSeconds: number,
): OperatorEnvelopeConfig {
  return validateOperatorEnvelopeConfig({
    delaySeconds: 0.0,
    attackSeconds,
    decay1Seconds: decaySeconds,
    breakLevel: sustainLevel,
    decay2Seconds: 0.0,
    sustainLevel,
    releaseSeconds,
  });
}

/** Default 4-stage ADSR envelope (`5 ms` attack, `250 ms` decay, `0.7` sustain, `200 ms` release). */
export function defaultOperatorEnvelopeConfig(): OperatorEnvelopeConfig {
  return adsrEnvelopeConfig(0.005, 0.25, 0.7, 0.2);
}

function computeEnvelopeInc(durationSeconds: number, sr: number, rateScale: number): number {
  const samples = (durationSeconds / rateScale) * sr;
  if (!Number.isFinite(samples) || samples <= 1.0) {
    return 1.0;
  }
  const inv = flushCoeffUnchecked(1.0 / samples);
  return inv > SUBNORMAL_THRESHOLD ? inv : SUBNORMAL_THRESHOLD;
}

function convexMixFast(a: number, b: number, t: number): number {
  const tc = clampFloat(t, 0.0, 1.0);
  return flushDenormalUnchecked((1.0 - tc) * a + tc * b);
}

/** Real-time-safe 5-stage DX-style / ADSR operator envelope state machine. */
export class OperatorEnvelope {
  #config: OperatorEnvelopeConfig;
  #sampleRateHz: number;
  #rateScale: number;
  #stage: EnvelopeStage;
  #level: number;
  #stagePos: number;
  #stageStartLevel: number;
  #delayRemaining: number;
  #attackInc: number;
  #decay1Inc: number;
  #decay2Inc: number;
  #releaseInc: number;

  constructor(sampleRateHz: number, config: OperatorEnvelopeConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateOperatorEnvelopeConfig(config);
    this.#config = validCfg;
    this.#sampleRateHz = sr;
    this.#rateScale = 1.0;
    this.#stage = EnvelopeStage.Idle;
    this.#level = 0.0;
    this.#stagePos = 0.0;
    this.#stageStartLevel = 0.0;
    this.#delayRemaining = 0;
    this.#attackInc = 1.0;
    this.#decay1Inc = 1.0;
    this.#decay2Inc = 1.0;
    this.#releaseInc = 1.0;
    this.#recomputeSteps();

    ENVELOPE_INTERNALS.set(this, {
      setSampleRateUnchecked: (nextSr: number) => {
        this.#sampleRateHz = nextSr;
        this.#recomputeSteps();
      },
      setConfigValidated: (nextCfg: OperatorEnvelopeConfig) => {
        this.#config = nextCfg;
        this.#recomputeSteps();
      },
      triggerUnchecked: (note: number, keyRateScaling: number) => {
        this.#triggerInternal(note, keyRateScaling);
      },
      releaseUnchecked: () => {
        this.release();
      },
      resetUnchecked: () => {
        this.reset();
      },
      nextSampleUnchecked: () => this.nextSample(),
      currentLevelUnchecked: () => this.#level,
      isActiveUnchecked: () => this.#stage !== EnvelopeStage.Idle,
      stageUnchecked: () => this.#stage,
      copyFrom: (other: OperatorEnvelope) => {
        this.#copyFromInternal(other);
      },
    });
  }

  #recomputeSteps(): void {
    const sr = this.#sampleRateHz;
    const rs = this.#rateScale;
    this.#attackInc = computeEnvelopeInc(this.#config.attackSeconds, sr, rs);
    this.#decay1Inc = computeEnvelopeInc(this.#config.decay1Seconds, sr, rs);
    this.#decay2Inc = computeEnvelopeInc(this.#config.decay2Seconds, sr, rs);
    this.#releaseInc = computeEnvelopeInc(this.#config.releaseSeconds, sr, rs);
  }

  #copyFromInternal(other: OperatorEnvelope): void {
    this.#config = other.#config;
    this.#sampleRateHz = other.#sampleRateHz;
    this.#rateScale = other.#rateScale;
    this.#stage = other.#stage;
    this.#level = other.#level;
    this.#stagePos = other.#stagePos;
    this.#stageStartLevel = other.#stageStartLevel;
    this.#delayRemaining = other.#delayRemaining;
    this.#attackInc = other.#attackInc;
    this.#decay1Inc = other.#decay1Inc;
    this.#decay2Inc = other.#decay2Inc;
    this.#releaseInc = other.#releaseInc;
  }

  #triggerInternal(note: number, keyRateScaling: number): void {
    const krs = Number.isFinite(keyRateScaling) ? clampFloat(keyRateScaling, 0.0, 1.0) : 0.0;
    const noteOffset = note - 60;
    this.#rateScale = clampFloat(Math.pow(2.0, (krs * noteOffset) / 24.0), 0.125, 8.0);
    this.#recomputeSteps();

    this.#stagePos = 0.0;
    this.#stageStartLevel = 0.0;
    this.#level = 0.0;
    const delaySamples = (this.#config.delaySeconds / this.#rateScale) * this.#sampleRateHz;
    if (Number.isFinite(delaySamples) && delaySamples > 1.0) {
      this.#delayRemaining = Math.round(delaySamples);
      this.#stage = EnvelopeStage.Delay;
    } else {
      this.#delayRemaining = 0;
      this.#stage = EnvelopeStage.Attack;
    }
  }

  #advanceFromAttack(): void {
    this.#stagePos = 0.0;
    this.#stageStartLevel = 1.0;
    if (this.#decay1Inc >= 1.0) {
      this.#advanceFromDecay1();
    } else {
      this.#stage = EnvelopeStage.Decay1;
    }
  }

  #advanceFromDecay1(): void {
    this.#stagePos = 0.0;
    this.#stageStartLevel = this.#config.breakLevel;
    if (this.#decay2Inc >= 1.0) {
      this.#stage = EnvelopeStage.Sustain;
    } else {
      this.#stage = EnvelopeStage.Decay2;
    }
  }

  /** Update configuration without losing sample rate (validates first). */
  setConfig(config: OperatorEnvelopeConfig): void {
    this.#config = validateOperatorEnvelopeConfig(config);
    this.#recomputeSteps();
  }

  /** Update sample rate (validates first). */
  setSampleRate(sampleRateHz: number): void {
    this.#sampleRateHz = validateSampleRate(sampleRateHz);
    this.#recomputeSteps();
  }

  /** Trigger note-on with validated MIDI note (`0..=127`) and key-rate scaling (`0.0..=1.0`). */
  trigger(midiNote: number, keyRateScaling: number): void {
    const note = validateMidiNote(midiNote);
    const krs = validateUnit("key_rate_scaling", keyRateScaling);
    this.#triggerInternal(note, krs);
  }

  /** Trigger release phase from the current level. */
  release(): void {
    if (this.#stage === EnvelopeStage.Idle) {
      return;
    }
    this.#releaseInc = computeEnvelopeInc(
      this.#config.releaseSeconds,
      this.#sampleRateHz,
      this.#rateScale,
    );
    if (this.#level <= 0.0 || this.#releaseInc >= 1.0) {
      this.#level = 0.0;
      this.#stagePos = 0.0;
      this.#stageStartLevel = 0.0;
      this.#stage = EnvelopeStage.Idle;
    } else {
      this.#stageStartLevel = this.#level;
      this.#stagePos = 0.0;
      this.#stage = EnvelopeStage.Release;
    }
  }

  /** Reset envelope immediately to idle `0.0`. */
  reset(): void {
    this.#stage = EnvelopeStage.Idle;
    this.#level = 0.0;
    this.#stagePos = 0.0;
    this.#stageStartLevel = 0.0;
    this.#delayRemaining = 0;
  }

  /** Current envelope stage. */
  stage(): EnvelopeStage {
    return this.#stage;
  }

  /** Current envelope level in `[0.0, 1.0]`. */
  currentLevel(): number {
    return this.#level;
  }

  /** Whether the envelope is still producing non-idle output. */
  isActive(): boolean {
    return this.#stage !== EnvelopeStage.Idle;
  }

  /** Deep-clone this envelope including current stage and progress. */
  clone(): OperatorEnvelope {
    const copy = new OperatorEnvelope(this.#sampleRateHz, this.#config);
    copy.#copyFromInternal(this);
    return copy;
  }

  /** Advance one sample and return the flushed level in `[0.0, 1.0]`. */
  nextSample(): number {
    switch (this.#stage) {
      case EnvelopeStage.Idle: {
        this.#level = 0.0;
        break;
      }
      case EnvelopeStage.Delay: {
        if (this.#delayRemaining > 1) {
          this.#delayRemaining -= 1;
          this.#level = 0.0;
        } else {
          this.#delayRemaining = 0;
          this.#stage = EnvelopeStage.Attack;
          this.#stagePos = 0.0;
          this.#stageStartLevel = 0.0;
          this.#level = 0.0;
        }
        break;
      }
      case EnvelopeStage.Attack: {
        this.#stagePos = Math.min(this.#stagePos + this.#attackInc, 1.0);
        this.#level = convexMixFast(this.#stageStartLevel, 1.0, this.#stagePos);
        if (this.#stagePos >= 1.0) {
          this.#level = 1.0;
          this.#advanceFromAttack();
        }
        break;
      }
      case EnvelopeStage.Decay1: {
        this.#stagePos = Math.min(this.#stagePos + this.#decay1Inc, 1.0);
        this.#level = convexMixFast(1.0, this.#config.breakLevel, this.#stagePos);
        if (this.#stagePos >= 1.0) {
          this.#level = this.#config.breakLevel;
          this.#advanceFromDecay1();
        }
        break;
      }
      case EnvelopeStage.Decay2: {
        this.#stagePos = Math.min(this.#stagePos + this.#decay2Inc, 1.0);
        this.#level = convexMixFast(
          this.#config.breakLevel,
          this.#config.sustainLevel,
          this.#stagePos,
        );
        if (this.#stagePos >= 1.0) {
          this.#level = this.#config.sustainLevel;
          this.#stagePos = 0.0;
          this.#stage = EnvelopeStage.Sustain;
        }
        break;
      }
      case EnvelopeStage.Sustain: {
        this.#level = this.#config.sustainLevel;
        break;
      }
      case EnvelopeStage.Release: {
        this.#stagePos = Math.min(this.#stagePos + this.#releaseInc, 1.0);
        this.#level = convexMixFast(this.#stageStartLevel, 0.0, this.#stagePos);
        if (this.#stagePos >= 1.0) {
          this.#level = 0.0;
          this.#stagePos = 0.0;
          this.#stageStartLevel = 0.0;
          this.#stage = EnvelopeStage.Idle;
        }
        break;
      }
    }
    this.#level = clampFloat(flushDenormalUnchecked(this.#level), 0.0, 1.0);
    return this.#level;
  }
}

/** Supported LFO waveforms. */
export const LfoWaveform = Object.freeze({
  Sine: "Sine",
  Triangle: "Triangle",
  Saw: "Saw",
  Square: "Square",
} as const);

export type LfoWaveform = (typeof LfoWaveform)[keyof typeof LfoWaveform];

const VALID_LFO_WAVEFORMS = new Set<string>(Object.values(LfoWaveform));

/** Configuration for the per-voice LFO. */
export interface LfoConfig {
  waveform: LfoWaveform;
  /** Rate in Hz (`0.0..=200.0`). */
  rateHz: number;
  /** Initial phase on trigger (`0.0..=1.0`). */
  initialPhase: number;
}

/** Validate and normalize an `LfoConfig` (**CWE-1321**). */
export function validateLfoConfig(cfg: unknown): LfoConfig {
  const obj = validateConfigObject("lfo_config", cfg);
  const waveform = readOwn(obj, "waveform");
  if (typeof waveform !== "string" || !VALID_LFO_WAVEFORMS.has(waveform)) {
    throw new InvalidInputError(`invalid LfoWaveform: ${safeFormatValue(waveform)}`);
  }
  return Object.freeze({
    waveform: waveform as LfoWaveform,
    rateHz: validateRange("lfo_rate_hz", readOwn(obj, "rateHz"), 0.0, MAX_LFO_HZ),
    initialPhase: validateUnit("lfo_initial_phase", readOwn(obj, "initialPhase")),
  });
}

/** Default LFO configuration (`Sine`, `4.5 Hz`, phase `0.0`). */
export function defaultLfoConfig(): LfoConfig {
  return Object.freeze({
    waveform: LfoWaveform.Sine,
    rateHz: 4.5,
    initialPhase: 0.0,
  });
}

/** Deterministic zero-allocation per-voice LFO. */
export class Lfo {
  #config: LfoConfig;
  #sampleRateHz: number;
  #phase: number;
  #phaseInc: number;

  constructor(sampleRateHz: number, config: LfoConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateLfoConfig(config);
    this.#config = validCfg;
    this.#sampleRateHz = sr;
    this.#phase = remEuclid(validCfg.initialPhase, 1.0);
    this.#phaseInc = 0.0;
    this.#recomputeInc();

    LFO_INTERNALS.set(this, {
      setSampleRateUnchecked: (nextSr: number) => {
        this.#sampleRateHz = nextSr;
        this.#recomputeInc();
      },
      setConfigValidated: (nextCfg: LfoConfig) => {
        this.#config = nextCfg;
        this.#recomputeInc();
      },
      triggerUnchecked: () => {
        this.trigger();
      },
      nextSampleUnchecked: () => this.nextSample(),
      copyFrom: (other: Lfo) => {
        this.#copyFromInternal(other);
      },
    });
  }

  #recomputeInc(): void {
    if (this.#config.rateHz <= 0.0 || this.#config.rateHz >= 0.495 * this.#sampleRateHz) {
      this.#phaseInc = 0.0;
    } else {
      this.#phaseInc = this.#config.rateHz / this.#sampleRateHz;
    }
  }

  #copyFromInternal(other: Lfo): void {
    this.#config = other.#config;
    this.#sampleRateHz = other.#sampleRateHz;
    this.#phase = other.#phase;
    this.#phaseInc = other.#phaseInc;
  }

  /** Update configuration without losing sample rate. */
  setConfig(config: LfoConfig): void {
    this.#config = validateLfoConfig(config);
    this.#recomputeInc();
  }

  /** Update sample rate (validates first). */
  setSampleRate(sampleRateHz: number): void {
    this.#sampleRateHz = validateSampleRate(sampleRateHz);
    this.#recomputeInc();
  }

  /** Reset phase to `initialPhase`. */
  trigger(): void {
    this.#phase = remEuclid(this.#config.initialPhase, 1.0);
  }

  /** Deep-clone this LFO including its phase accumulator. */
  clone(): Lfo {
    const copy = new Lfo(this.#sampleRateHz, this.#config);
    copy.#copyFromInternal(this);
    return copy;
  }

  /** Advance one sample and emit a bipolar value in `[-1.0, 1.0]`. */
  nextSample(): number {
    const p = this.#phase;
    let out: number;
    switch (this.#config.waveform) {
      case LfoWaveform.Sine:
        out = Math.sin(p * TAU);
        break;
      case LfoWaveform.Triangle:
        if (p < 0.25) {
          out = 4.0 * p;
        } else if (p < 0.75) {
          out = 2.0 - 4.0 * p;
        } else {
          out = 4.0 * p - 4.0;
        }
        break;
      case LfoWaveform.Saw:
        out = 2.0 * p - 1.0;
        break;
      case LfoWaveform.Square:
        out = p < 0.5 ? 1.0 : -1.0;
        break;
    }
    const nextP = remEuclid(this.#phase + this.#phaseInc, 1.0);
    this.#phase = Number.isFinite(nextP) ? nextP : 0.0;
    return flushDenormalUnchecked(out);
  }
}
