/**
 * **Shehnai** — Quadruple-reed conical oboe physical & formant model (`IND03`).
 *
 * Combines:
 * - Conical-bore waveguide with passive open-bell reflection loss and high-pass
 *   bell radiation emphasis
 * - Pressure-controlled double/quad-reed nonlinear valve (`delta_p = p_mouth - p_bore`)
 * - Nasal/piercing formant bandpass bank (`<= MAX_FORMANTS = 16`, `|p| < 1`)
 * - Continuous *gayaki* *meend*, *gamaka*, and *murki* pitch bends
 */

import { flushDenormalUnchecked, readOwn, safeFormatValue } from "./_internal.js";
import { validateConfigObject, validateU64Seed } from "./_validate.js";
import {
  DcBlocker,
  FormantBank,
  OnePoleLoss,
  PitchExpression,
  SplitMix64,
  WaveguideDelay,
  validateFormantSpec,
  type FormantSpec,
} from "./bore.js";
import {
  InvalidInputError,
  LimitExceededError,
  MAX_FORMANTS,
  MAX_POLE_RADIUS,
  MIN_FREQ_HZ,
  NonFiniteOutputError,
  OutOfRangeError,
  safeSoftClip,
  validateFrequencyHz,
  validateOutputBuffer,
  validatePoleRadius,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
} from "./error.js";

/** Configuration for a `Shehnai` quadruple-reed conical oboe. */
export interface ShehnaiConfig {
  /** Sample rate in Hz (`[8_000.0, 384_000.0]`). */
  sampleRateHz: number;
  /** Base fundamental frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`). */
  baseFreqHz: number;
  /** Breath pressure driving the quadruple reed (`[0.0, 1.5]`). */
  breathPressure: number;
  /** Quad-reed stiffness / equilibrium opening (`[0.05, 1.0]`). */
  reedStiffness: number;
  /** Conical bore reflection lowpass pole (`[0.0, MAX_POLE_RADIUS]`). */
  reedDamping: number;
  /** Blend of piercing nasal formant bank (`[0.0, 1.0]`). */
  nasalMix: number;
  /** Continuous *meend* glide time constant in seconds (`[0.0, MAX_GLIDE_SECONDS]`). */
  meendGlideSeconds: number;
  /** *Gamaka* vibrato rate in Hz (`[0.0, 30.0]`). */
  gamakaRateHz: number;
  /** *Gamaka* vibrato depth in cents (`[0.0, MAX_ORNAMENT_CENTS]`). */
  gamakaDepthCents: number;
  /** Nasal/piercing formant bandpass bank (`<= MAX_FORMANTS = 16`). */
  formants: FormantSpec[];
  /** Deterministic PRNG seed for breath micro-turbulence. */
  seed: bigint | number;
}

/** Return default piercing nasal formants adapted cleanly for `sampleRateHz`. */
export function defaultShehnaiFormants(sampleRateHz: number): FormantSpec[] {
  const sr = validateSampleRate(sampleRateHz);
  const nyqSafe = Math.min(sr * 0.42, 20_000.0);
  const candidates: FormantSpec[] = [
    { freqHz: 580.0, bandwidthHz: 110.0, gain: 1.15 },
    { freqHz: 1_220.0, bandwidthHz: 160.0, gain: 1.55 },
    { freqHz: 2_450.0, bandwidthHz: 240.0, gain: 1.4 },
    { freqHz: 3_400.0, bandwidthHz: 320.0, gain: 0.95 },
  ];
  return candidates.filter((f) => f.freqHz <= nyqSafe);
}

/** Sensible default Shehnai configuration tuned near D4 (`293.66 Hz`). */
export function defaultShehnaiConfig(sampleRateHz: number): ShehnaiConfig {
  const sr = validateSampleRate(sampleRateHz);
  return {
    sampleRateHz: sr,
    baseFreqHz: Math.min(293.664_767_917_407_6, sr * 0.4),
    breathPressure: 0.78,
    reedStiffness: 0.72,
    reedDamping: 0.24,
    nasalMix: 0.72,
    meendGlideSeconds: 0.05,
    gamakaRateHz: 6.2,
    gamakaDepthCents: 18.0,
    formants: defaultShehnaiFormants(sr),
    seed: 0x5e4a_0001_0000_0001n,
  };
}

/** Validate and canonicalize every field, rejecting `formants.length > MAX_FORMANTS`. */
export function validateShehnaiConfig(config: unknown): ShehnaiConfig {
  const obj = validateConfigObject("ShehnaiConfig", config);
  const sampleRateHz = validateSampleRate(readOwn(obj, "sampleRateHz"));
  const baseFreqHz = validateFrequencyHz("base_freq_hz", readOwn(obj, "baseFreqHz"), sampleRateHz);
  const breathPressure = validateRangeFinite(
    "breath_pressure",
    readOwn(obj, "breathPressure"),
    0.0,
    1.5,
  );
  const reedStiffness = validatePositiveRangeFinite(
    "reed_stiffness",
    readOwn(obj, "reedStiffness"),
    0.05,
    1.0,
  );
  const reedDamping = validatePoleRadius("reed_damping", readOwn(obj, "reedDamping"));
  if (reedDamping < 0.0) {
    throw new OutOfRangeError("reed_damping", `must be >= 0.0, got ${reedDamping}`);
  }
  const nasalMix = validateRangeFinite("nasal_mix", readOwn(obj, "nasalMix"), 0.0, 1.0);

  const rawGlide = readOwn(obj, "meendGlideSeconds");
  const rawRate = readOwn(obj, "gamakaRateHz");
  const rawDepth = readOwn(obj, "gamakaDepthCents");
  new PitchExpression(
    sampleRateHz,
    baseFreqHz,
    rawGlide as number,
    rawRate as number,
    rawDepth as number,
  );

  const rawFormants = readOwn(obj, "formants");
  if (!Array.isArray(rawFormants)) {
    throw new InvalidInputError(`formants must be an array; got ${safeFormatValue(rawFormants)}`);
  }
  if (rawFormants.length > MAX_FORMANTS) {
    throw new LimitExceededError("MAX_FORMANTS", rawFormants.length, MAX_FORMANTS);
  }
  const formants: FormantSpec[] = [];
  for (let i = 0; i < rawFormants.length; i++) {
    formants.push(validateFormantSpec(readOwn(rawFormants, String(i)), sampleRateHz));
  }
  const seed = validateU64Seed("seed", readOwn(obj, "seed"));

  return {
    sampleRateHz,
    baseFreqHz,
    breathPressure,
    reedStiffness,
    reedDamping,
    nasalMix,
    meendGlideSeconds: flushDenormalUnchecked(rawGlide as number),
    gamakaRateHz: flushDenormalUnchecked(rawRate as number),
    gamakaDepthCents: flushDenormalUnchecked(rawDepth as number),
    formants,
    seed,
  };
}

/** Quadruple-reed conical oboe waveguide + formant synthesizer. */
export class Shehnai {
  readonly #config: ShehnaiConfig;
  readonly #sampleRateHz: number;
  #breathPressure: number;
  #prevBreathPressure: number;
  readonly #reedStiffness: number;
  readonly #reedDamping: number;
  readonly #nasalMix: number;
  #boreDelay: WaveguideDelay;
  #boreLoss: OnePoleLoss;
  #formants: FormantBank;
  #loopDc: DcBlocker;
  #dcBlocker: DcBlocker;
  #expr: PitchExpression;
  #rng: SplitMix64;
  #prevBellWave: number;
  readonly #seed: bigint;

  /** Construct and pre-allocate a `Shehnai` from a validated `ShehnaiConfig`. */
  constructor(config: ShehnaiConfig) {
    const cfg = validateShehnaiConfig(config);
    const maxDelay = Math.max(16, Math.ceil(cfg.sampleRateHz / MIN_FREQ_HZ));
    const dcPole = Math.min(
      MAX_POLE_RADIUS,
      Math.max(0.95, Math.exp((-2.0 * Math.PI * 3.0) / cfg.sampleRateHz)),
    );
    this.#config = cfg;
    this.#sampleRateHz = cfg.sampleRateHz;
    this.#breathPressure = cfg.breathPressure;
    this.#prevBreathPressure = 0.0;
    this.#reedStiffness = cfg.reedStiffness;
    this.#reedDamping = cfg.reedDamping;
    this.#nasalMix = cfg.nasalMix;
    this.#boreDelay = new WaveguideDelay(maxDelay);
    this.#boreLoss = new OnePoleLoss(cfg.reedDamping);
    this.#formants = new FormantBank(cfg.formants, cfg.sampleRateHz);
    this.#loopDc = new DcBlocker(dcPole);
    this.#dcBlocker = new DcBlocker(dcPole);
    this.#expr = new PitchExpression(
      cfg.sampleRateHz,
      cfg.baseFreqHz,
      cfg.meendGlideSeconds,
      cfg.gamakaRateHz,
      cfg.gamakaDepthCents,
    );
    this.#seed = cfg.seed as bigint;
    this.#rng = new SplitMix64(this.#seed);
    this.#prevBellWave = 0.0;
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Number of active nasal formant filters (`<= MAX_FORMANTS`). */
  get formantCount(): number {
    return this.#formants.length;
  }

  /** Current target frequency in Hz. */
  targetFrequencyHz(): number {
    return this.#expr.targetFreqHz();
  }

  /** Transactionally update breath pressure (`[0.0, 1.5]`). */
  setBreathPressure(pressure: number): void {
    this.#breathPressure = validateRangeFinite("breath_pressure", pressure, 0.0, 1.5);
  }

  /** Transactionally update continuous *meend* target frequency in Hz. */
  setTargetFrequency(freqHz: number): void {
    this.#expr.setTargetFrequency(freqHz);
  }

  /** Transactionally update continuous *meend* offset in cents (`[-2400, 2400]`). */
  setMeendCents(cents: number): void {
    this.#expr.setMeendCents(cents);
  }

  /** Transactionally configure *gamaka* vibrato. */
  setGamaka(rateHz: number, depthCents: number): void {
    this.#expr.setGamaka(rateHz, depthCents);
  }

  /** Transactionally trigger a fast *murki* ornament. */
  triggerMurki(depthCents: number, durationSeconds: number): void {
    this.#expr.triggerMurki(depthCents, durationSeconds);
  }

  /** Reset waveguide, formant bank, and PRNG state without reallocating. */
  reset(): void {
    this.#boreDelay.reset();
    this.#boreLoss.reset();
    this.#formants.reset();
    this.#loopDc.reset();
    this.#dcBlocker.reset();
    this.#expr.reset();
    this.#rng.reset(this.#seed);
    this.#prevBreathPressure = 0.0;
    this.#prevBellWave = 0.0;
  }

  /** Deep-clone this `Shehnai` preserving waveguide, formant, expression, and PRNG state. */
  clone(): Shehnai {
    const copy = new Shehnai(this.#config);
    copy.#restoreFrom(this);
    return copy;
  }

  #restoreFrom(src: Shehnai): void {
    this.#breathPressure = src.#breathPressure;
    this.#prevBreathPressure = src.#prevBreathPressure;
    this.#boreDelay = src.#boreDelay.clone();
    this.#boreLoss = src.#boreLoss.clone();
    this.#formants = src.#formants.clone();
    this.#loopDc = src.#loopDc.clone();
    this.#dcBlocker = src.#dcBlocker.clone();
    this.#expr = src.#expr.clone();
    this.#rng = src.#rng.clone();
    this.#prevBellWave = src.#prevBellWave;
  }

  /** Synthesize one audio sample with zero heap allocation. */
  processSample(): number {
    const freqHz = this.#expr.nextFreqHz();
    const w = (2.0 * Math.PI * freqHz) / this.#sampleRateHz;
    const g = this.#reedDamping;
    const phaseDelay =
      g > 0.0 && w > 0.0 ? Math.atan2(g * Math.sin(w), 1.0 - g * Math.cos(w)) / w : 0.0;
    const delaySamples = Math.max(2.0, this.#sampleRateHz / freqHz - phaseDelay);

    const boreRaw = this.#boreDelay.readFractional(delaySamples);
    const boreFiltered = this.#boreLoss.process(boreRaw);
    const boreAc = this.#loopDc.process(boreFiltered);

    const breathStep = this.#breathPressure - this.#prevBreathPressure;
    this.#prevBreathPressure = this.#breathPressure;
    const noise = this.#rng.nextBipolarF64() * 0.015 * this.#breathPressure;

    const reedGain =
      this.#breathPressure > 0.05
        ? 1.15 + 1.25 * this.#breathPressure * (0.4 + 0.6 * this.#reedStiffness)
        : 0.0;
    const drive = boreAc * reedGain + breathStep * 0.65 + noise;
    if (!Number.isFinite(drive)) {
      throw new NonFiniteOutputError();
    }
    const x = Math.min(1.15, Math.max(-1.15, drive));
    const reedOut = Math.min(1.0, Math.max(-1.0, x - 0.22 * x * x - 0.55 * x * x * x));

    const boreIn = safeSoftClip(0.86 * boreAc + 0.48 * reedOut);
    this.#boreDelay.push(boreIn);

    const bellRad = 0.72 * boreAc - 0.42 * this.#prevBellWave;
    this.#prevBellWave = flushDenormalUnchecked(boreAc);

    const nasal = this.#formants.process(bellRad);
    const mixed = (1.0 - this.#nasalMix) * bellRad + this.#nasalMix * nasal;
    const blocked = this.#dcBlocker.process(mixed);
    return safeSoftClip(blocked * 1.15);
  }

  /**
   * Render `output.length` samples (`<= MAX_BLOCK_SAMPLES = 4096`) into a genuine
   * `Float64Array`, rolling back state and leaving `output` untouched on error.
   */
  renderBlock(output: Float64Array): void {
    const buf = validateOutputBuffer(output);
    if (buf.length === 0) {
      return;
    }
    const staged = new Float64Array(buf.length);
    const backup = this.clone();
    try {
      for (let i = 0; i < buf.length; i++) {
        staged[i] = this.processSample();
      }
    } catch (err) {
      this.#restoreFrom(backup);
      throw err;
    }
    buf.set(staged);
  }
}
