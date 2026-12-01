/**
 * @module dahdsr
 *
 * §1. Sample-Accurate 6-Stage DAHDSR Envelope Generator (`DAW01`).
 *
 * State transition diagram:
 * ```text
 *   noteOn() ──► Delay ──► Attack ──► Hold ──► Decay ──► Sustain (held)
 *                                                            │
 *   Idle ◄──────────────────────── Release ◄───── noteOff() ─┘
 * ```
 *
 * §2. Stage Invariants and Zero-Duration Skipping.
 *
 * Every stage duration $d \ge 0$ is converted once at construction or
 * reconfiguration into an exact non-negative safe-integer sample count
 * $N = \text{round}(d \cdot f_s)$. Whenever a stage has $N = 0$, `enterStage`
 * skips iteratively through at most 6 transitions (**CWE-835**), ensuring
 * sample-accurate zero-latency entry into the first non-zero stage (or
 * `Sustain`/`Idle`) without recursion (**CWE-674**).
 *
 * §3. Voice-Trigger Policies (`TriggerMode`).
 *
 * - `Retrigger`: resets `level = 0.0` and `attackStartLevel = 0.0`, entering `Delay`.
 * - `Legato`: while active in `Delay..Sustain`, preserves current progression;
 *   if in `Release`, captures `attackStartLevel = level` and enters `Attack`;
 *   if `Idle`, starts normally from `0.0`.
 * - `Steal`: captures `attackStartLevel = level` and restarts from `Delay` so
 *   voice stealing avoids discontinuous clicks.
 */

import {
  CurveShape,
  shapeUnit,
  validateCurveShape,
} from "./curve.js";
import {
  checkedSumSamples,
  durationToSamples,
  flushDenormalUnchecked,
  OutOfRangeError,
  readOwnProperty,
  safeFormatValue,
  validateConfigObject,
  validateFloat64Buffer,
  validateSampleRate,
  validateStageDuration,
  validateUnitInterval,
} from "./error.js";

/** Active phase of a `DahdsrEnvelope`. */
export enum DahdsrStage {
  Idle = "Idle",
  Delay = "Delay",
  Attack = "Attack",
  Hold = "Hold",
  Decay = "Decay",
  Sustain = "Sustain",
  Release = "Release",
}

/** How `DahdsrEnvelope.noteOn()` behaves when a voice is already active. */
export enum TriggerMode {
  /** Reset level to `0.0` and restart from `Delay`. */
  Retrigger = "Retrigger",
  /**
   * Preserve active envelope progression (`Delay`..`Sustain`) without
   * re-attacking; if releasing, re-attack smoothly from the current level.
   */
  Legato = "Legato",
  /**
   * Start a new `Delay`/`Attack` cycle anchored at the current output level
   * so voice stealing avoids discontinuous clicks.
   */
  Steal = "Steal",
}

const VALID_TRIGGER_MODES: ReadonlySet<string> = new Set([
  TriggerMode.Retrigger,
  TriggerMode.Legato,
  TriggerMode.Steal,
]);

function validateTriggerMode(field: string, value: unknown): TriggerMode {
  if (typeof value !== "string" || !VALID_TRIGGER_MODES.has(value)) {
    throw new OutOfRangeError(field, `invalid TriggerMode: ${safeFormatValue(value)}`);
  }
  return value as TriggerMode;
}

/** Parameters configuring a `DahdsrEnvelope`. */
export interface DahdsrConfig {
  readonly delaySeconds: number;
  readonly attackSeconds: number;
  readonly holdSeconds: number;
  readonly decaySeconds: number;
  readonly sustainLevel: number;
  readonly releaseSeconds: number;
  readonly attackCurve: CurveShape;
  readonly decayCurve: CurveShape;
  readonly releaseCurve: CurveShape;
  readonly triggerMode: TriggerMode;
}

/** Default `DahdsrConfig` matching DAW01 reference defaults. */
export const DEFAULT_DAHDSR_CONFIG: DahdsrConfig = Object.freeze({
  delaySeconds: 0.0,
  attackSeconds: 0.01,
  holdSeconds: 0.0,
  decaySeconds: 0.1,
  sustainLevel: 0.7,
  releaseSeconds: 0.2,
  attackCurve: CurveShape.Linear,
  decayCurve: CurveShape.Logarithmic,
  releaseCurve: CurveShape.Logarithmic,
  triggerMode: TriggerMode.Retrigger,
});

interface ValidatedDahdsr {
  readonly config: DahdsrConfig;
  readonly delaySamples: number;
  readonly attackSamples: number;
  readonly holdSamples: number;
  readonly decaySamples: number;
  readonly releaseSamples: number;
}

function validateDahdsrConfig(
  sampleRateHz: number,
  input: Partial<DahdsrConfig>,
  base: DahdsrConfig,
): ValidatedDahdsr {
  const obj = validateConfigObject("config", input);
  const rawDelay = readOwnProperty(obj, "delaySeconds", base.delaySeconds);
  const rawAttack = readOwnProperty(obj, "attackSeconds", base.attackSeconds);
  const rawHold = readOwnProperty(obj, "holdSeconds", base.holdSeconds);
  const rawDecay = readOwnProperty(obj, "decaySeconds", base.decaySeconds);
  const rawSustain = readOwnProperty(obj, "sustainLevel", base.sustainLevel);
  const rawRelease = readOwnProperty(obj, "releaseSeconds", base.releaseSeconds);
  const rawAttackCurve = readOwnProperty(obj, "attackCurve", base.attackCurve);
  const rawDecayCurve = readOwnProperty(obj, "decayCurve", base.decayCurve);
  const rawReleaseCurve = readOwnProperty(obj, "releaseCurve", base.releaseCurve);
  const rawTriggerMode = readOwnProperty(obj, "triggerMode", base.triggerMode);

  const sustainLevel = validateUnitInterval("sustain_level", rawSustain);
  const delaySeconds = validateStageDuration("delay_seconds", rawDelay);
  const attackSeconds = validateStageDuration("attack_seconds", rawAttack);
  const holdSeconds = validateStageDuration("hold_seconds", rawHold);
  const decaySeconds = validateStageDuration("decay_seconds", rawDecay);
  const releaseSeconds = validateStageDuration("release_seconds", rawRelease);

  const delaySamples = durationToSamples("delay_seconds", rawDelay, sampleRateHz);
  const attackSamples = durationToSamples("attack_seconds", rawAttack, sampleRateHz);
  const holdSamples = durationToSamples("hold_seconds", rawHold, sampleRateHz);
  const decaySamples = durationToSamples("decay_seconds", rawDecay, sampleRateHz);
  const releaseSamples = durationToSamples("release_seconds", rawRelease, sampleRateHz);
  checkedSumSamples([delaySamples, attackSamples, holdSamples, decaySamples, releaseSamples]);

  const attackCurve = validateCurveShape("attack_curve", rawAttackCurve);
  const decayCurve = validateCurveShape("decay_curve", rawDecayCurve);
  const releaseCurve = validateCurveShape("release_curve", rawReleaseCurve);
  const triggerMode = validateTriggerMode("trigger_mode", rawTriggerMode);

  return {
    config: Object.freeze({
      delaySeconds,
      attackSeconds,
      holdSeconds,
      decaySeconds,
      sustainLevel,
      releaseSeconds,
      attackCurve,
      decayCurve,
      releaseCurve,
      triggerMode,
    }),
    delaySamples,
    attackSamples,
    holdSamples,
    decaySamples,
    releaseSamples,
  };
}

/**
 * Sample-accurate 6-stage DAHDSR envelope generator.
 */
export class DahdsrEnvelope {
  #sampleRateHz: number;
  #config: DahdsrConfig;
  #delaySamples: number;
  #attackSamples: number;
  #holdSamples: number;
  #decaySamples: number;
  #releaseSamples: number;
  #stage: DahdsrStage = DahdsrStage.Idle;
  #stageSample: number = 0;
  #level: number = 0.0;
  #attackStartLevel: number = 0.0;
  #releaseStartLevel: number = 0.0;

  /**
   * Construct a validated `DahdsrEnvelope` initialized in `DahdsrStage.Idle`.
   */
  constructor(sampleRateHz: number, config: Partial<DahdsrConfig> = DEFAULT_DAHDSR_CONFIG) {
    const rate = validateSampleRate(sampleRateHz);
    const validated = validateDahdsrConfig(rate, config, DEFAULT_DAHDSR_CONFIG);
    this.#sampleRateHz = rate;
    this.#config = validated.config;
    this.#delaySamples = validated.delaySamples;
    this.#attackSamples = validated.attackSamples;
    this.#holdSamples = validated.holdSamples;
    this.#decaySamples = validated.decaySamples;
    this.#releaseSamples = validated.releaseSamples;
  }

  /**
   * Atomically validate and apply a new envelope configuration.
   * On validation failure, existing state remains completely untouched.
   */
  setConfig(config: Partial<DahdsrConfig>): void {
    const validated = validateDahdsrConfig(this.#sampleRateHz, config, this.#config);
    this.#config = validated.config;
    this.#delaySamples = validated.delaySamples;
    this.#attackSamples = validated.attackSamples;
    this.#holdSamples = validated.holdSamples;
    this.#decaySamples = validated.decaySamples;
    this.#releaseSamples = validated.releaseSamples;
  }

  /**
   * Atomically update the sample rate and recompute discrete stage lengths.
   */
  setSampleRate(sampleRateHz: number): void {
    const rate = validateSampleRate(sampleRateHz);
    const validated = validateDahdsrConfig(rate, this.#config, this.#config);
    this.#sampleRateHz = rate;
    this.#delaySamples = validated.delaySamples;
    this.#attackSamples = validated.attackSamples;
    this.#holdSamples = validated.holdSamples;
    this.#decaySamples = validated.decaySamples;
    this.#releaseSamples = validated.releaseSamples;
  }

  /** Current envelope stage. */
  stage(): DahdsrStage {
    return this.#stage;
  }

  /** Current output level in `[0.0, 1.0]`. */
  level(): number {
    return this.#level;
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current validated configuration snapshot. */
  config(): DahdsrConfig {
    return this.#config;
  }

  /** Reset immediately to `DahdsrStage.Idle` with output `0.0`. */
  reset(): void {
    this.#stage = DahdsrStage.Idle;
    this.#stageSample = 0;
    this.#level = 0.0;
    this.#attackStartLevel = 0.0;
    this.#releaseStartLevel = 0.0;
  }

  /** Trigger note-on according to the configured `TriggerMode`. */
  noteOn(): void {
    switch (this.#config.triggerMode) {
      case TriggerMode.Retrigger:
        this.#level = 0.0;
        this.#attackStartLevel = 0.0;
        this.#enterStage(DahdsrStage.Delay);
        break;
      case TriggerMode.Legato:
        if (this.#stage === DahdsrStage.Idle) {
          this.#level = 0.0;
          this.#attackStartLevel = 0.0;
          this.#enterStage(DahdsrStage.Delay);
        } else if (this.#stage === DahdsrStage.Release) {
          this.#attackStartLevel = this.#level;
          this.#enterStage(DahdsrStage.Attack);
        }
        break;
      case TriggerMode.Steal:
        this.#attackStartLevel = this.#level;
        this.#enterStage(DahdsrStage.Delay);
        break;
    }
  }

  /** Trigger note-off, transitioning into `DahdsrStage.Release` if active. */
  noteOff(): void {
    if (this.#stage === DahdsrStage.Idle || this.#stage === DahdsrStage.Release) {
      return;
    }
    this.#releaseStartLevel = this.#level;
    this.#enterStage(DahdsrStage.Release);
  }

  /**
   * Enter `target` and skip any zero-duration stages iteratively (at most 6 steps).
   */
  #enterStage(target: DahdsrStage): void {
    let current = target;
    for (let step = 0; step < 6; step++) {
      this.#stageSample = 0;
      switch (current) {
        case DahdsrStage.Delay:
          if (this.#delaySamples > 0) {
            this.#stage = DahdsrStage.Delay;
            return;
          }
          current = DahdsrStage.Attack;
          break;
        case DahdsrStage.Attack:
          if (this.#attackSamples > 0) {
            this.#stage = DahdsrStage.Attack;
            return;
          }
          this.#level = 1.0;
          current = DahdsrStage.Hold;
          break;
        case DahdsrStage.Hold:
          if (this.#holdSamples > 0) {
            this.#level = 1.0;
            this.#stage = DahdsrStage.Hold;
            return;
          }
          current = DahdsrStage.Decay;
          break;
        case DahdsrStage.Decay:
          if (this.#decaySamples > 0) {
            this.#stage = DahdsrStage.Decay;
            return;
          }
          this.#level = this.#config.sustainLevel;
          current = DahdsrStage.Sustain;
          break;
        case DahdsrStage.Sustain:
          this.#level = this.#config.sustainLevel;
          this.#stage = DahdsrStage.Sustain;
          return;
        case DahdsrStage.Release:
          if (this.#releaseSamples > 0) {
            this.#stage = DahdsrStage.Release;
            return;
          }
          this.#level = 0.0;
          current = DahdsrStage.Idle;
          break;
        case DahdsrStage.Idle:
          this.#level = 0.0;
          this.#stage = DahdsrStage.Idle;
          return;
      }
    }
  }

  /** Advance the envelope by one sample and return the output in `[0.0, 1.0]`. */
  nextSample(): number {
    switch (this.#stage) {
      case DahdsrStage.Idle:
        this.#level = 0.0;
        return 0.0;

      case DahdsrStage.Delay: {
        const out = this.#attackStartLevel;
        this.#level = out;
        this.#stageSample += 1;
        if (this.#stageSample >= this.#delaySamples) {
          this.#enterStage(DahdsrStage.Attack);
        }
        return out;
      }

      case DahdsrStage.Attack: {
        const n = this.#attackSamples > 1 ? this.#attackSamples : 1;
        const nextIdx = this.#stageSample + 1;
        const u = nextIdx / n;
        const shaped = shapeUnit(u, this.#config.attackCurve);
        const val = this.#attackStartLevel + (1.0 - this.#attackStartLevel) * shaped;
        const clamped = val < 0.0 ? 0.0 : val > 1.0 ? 1.0 : val;
        const out = flushDenormalUnchecked(clamped);
        this.#level = out;
        this.#stageSample = nextIdx;
        if (this.#stageSample >= this.#attackSamples) {
          this.#level = 1.0;
          this.#enterStage(DahdsrStage.Hold);
        }
        return out;
      }

      case DahdsrStage.Hold: {
        const out = 1.0;
        this.#level = out;
        this.#stageSample += 1;
        if (this.#stageSample >= this.#holdSamples) {
          this.#enterStage(DahdsrStage.Decay);
        }
        return out;
      }

      case DahdsrStage.Decay: {
        const n = this.#decaySamples > 1 ? this.#decaySamples : 1;
        const nextIdx = this.#stageSample + 1;
        const u = nextIdx / n;
        const shaped = shapeUnit(u, this.#config.decayCurve);
        const val = 1.0 + (this.#config.sustainLevel - 1.0) * shaped;
        const clamped = val < 0.0 ? 0.0 : val > 1.0 ? 1.0 : val;
        const out = flushDenormalUnchecked(clamped);
        this.#level = out;
        this.#stageSample = nextIdx;
        if (this.#stageSample >= this.#decaySamples) {
          this.#level = this.#config.sustainLevel;
          this.#enterStage(DahdsrStage.Sustain);
        }
        return out;
      }

      case DahdsrStage.Sustain:
        this.#level = this.#config.sustainLevel;
        return this.#level;

      case DahdsrStage.Release: {
        const n = this.#releaseSamples > 1 ? this.#releaseSamples : 1;
        const nextIdx = this.#stageSample + 1;
        const u = nextIdx / n;
        const shaped = shapeUnit(u, this.#config.releaseCurve);
        const val = this.#releaseStartLevel * (1.0 - shaped);
        const clamped = val < 0.0 ? 0.0 : val > 1.0 ? 1.0 : val;
        const out = flushDenormalUnchecked(clamped);
        this.#level = out;
        this.#stageSample = nextIdx;
        if (this.#stageSample >= this.#releaseSamples) {
          this.#level = 0.0;
          this.#enterStage(DahdsrStage.Idle);
        }
        return out;
      }
    }
  }

  /**
   * Fill `output` (`Float64Array`) with sample-accurate envelope values,
   * validating the buffer type and `MAX_BLOCK_FRAMES` bound before advancing state.
   */
  processBlock(output: Float64Array): void {
    const buf = validateFloat64Buffer(output, "output");
    for (let i = 0; i < buf.length; i++) {
      buf[i] = this.nextSample();
    }
  }
}
