/**
 * 50/60 Hz Harmonic & Adaptive De-Hummer (`DeHummer`, `AUD03`).
 *
 * ## Literate Design Overview
 *
 * Mains hum introduces a fundamental at `50.0` Hz or `60.0` Hz plus odd/even
 * harmonics. `DeHummer` designs a self-contained DFII-T RBJ biquad notch
 * cascade for every harmonic `h * f0 < 0.495 * sampleRateHz`, proving Jury
 * triangle stability and exact pole radius `< 1.0` for every stage.
 *
 * When `adaptiveTracking` is enabled on signals of length `>= 256`, a bounded
 * 21-point Goertzel sweep over `[f0 - trackWindowHz, f0 + trackWindowHz]`
 * refines the notch fundamental before filtering.
 */

import {
  BiquadCoeffs,
  BiquadState,
  MAX_HUM_HARMONICS,
  NYQUIST_GUARD_RATIO,
  RestorationError,
  WorkBudget,
  finalizeBiquad,
  finishOutputSample,
  isPlainRecord,
  readOwnProp,
  safeFormatValue,
  validateChannels,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validateMutableFloat64Bounds,
  validateMutableMonoWithBudget,
  validatePositiveNonzero,
  validateSampleRate,
  validateSignedSafeInt,
  writeBackInplace,
} from "./error.js";

/** Mains hum fundamental frequency (`50.0 Hz` or `60.0 Hz`). */
export const HumFrequency = {
  Hz50: 50.0,
  Hz60: 60.0,
} as const;

export type HumFrequency = (typeof HumFrequency)[keyof typeof HumFrequency];

function validateHumFrequency(value: unknown): HumFrequency {
  if (value !== HumFrequency.Hz50 && value !== HumFrequency.Hz60) {
    throw RestorationError.invalidParameter(
      "fundamental",
      "must be HumFrequency.Hz50 or HumFrequency.Hz60",
    );
  }
  return value;
}

/** Partial or full configuration options for `DeHummerConfig`. */
export interface DeHummerConfigOptions {
  readonly fundamental?: HumFrequency;
  readonly harmonics?: number;
  readonly q?: number;
  readonly adaptiveTracking?: boolean;
  readonly trackWindowHz?: number;
}

/** Validated, immutable configuration for `DeHummer`. */
export class DeHummerConfig {
  readonly fundamental: HumFrequency;
  readonly harmonics: number;
  readonly q: number;
  readonly adaptiveTracking: boolean;
  readonly trackWindowHz: number;

  constructor(options: DeHummerConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a DeHummerConfig object",
      );
    }
    const rawFund = readOwnProp(options, "fundamental");
    const rawHarm = readOwnProp(options, "harmonics");
    const rawQ = readOwnProp(options, "q");
    const rawAdapt = readOwnProp(options, "adaptiveTracking");
    const rawWin = readOwnProp(options, "trackWindowHz");

    const fundamental = validateHumFrequency(
      rawFund === undefined ? HumFrequency.Hz60 : rawFund,
    );
    const harmonics = validateSignedSafeInt(
      "harmonics",
      rawHarm === undefined ? 5 : rawHarm,
    );
    if (harmonics < 0) {
      throw RestorationError.invalidParameter("harmonics", "must be >= 1");
    }
    if (harmonics === 0) {
      throw RestorationError.zeroDimension("harmonics");
    }
    if (harmonics > MAX_HUM_HARMONICS) {
      throw RestorationError.limitExceeded(
        "MAX_HUM_HARMONICS",
        harmonics,
        MAX_HUM_HARMONICS,
      );
    }
    const q = validatePositiveNonzero(
      "q",
      rawQ === undefined ? 30.0 : rawQ,
      1.0,
      100.0,
    );
    const adaptiveTracking =
      rawAdapt === undefined ? false : rawAdapt;
    if (typeof adaptiveTracking !== "boolean") {
      throw RestorationError.invalidParameter(
        "adaptive_tracking",
        "must be a boolean",
      );
    }
    const trackWindowHz = validateFiniteRange(
      "track_window_hz",
      rawWin === undefined ? 2.0 : rawWin,
      0.1,
      5.0,
    );

    this.fundamental = fundamental;
    this.harmonics = harmonics;
    this.q = q;
    this.adaptiveTracking = adaptiveTracking;
    this.trackWindowHz = trackWindowHz;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: DeHummerConfig | DeHummerConfigOptions,
  ): DeHummerConfig {
    if (raw === undefined) {
      return new DeHummerConfig();
    }
    if (raw instanceof DeHummerConfig) {
      return raw;
    }
    return new DeHummerConfig(raw);
  }
}

class NotchStage {
  readonly freqHz: number;
  readonly coeffs: BiquadCoeffs;
  states: BiquadState[];

  constructor(freqHz: number, coeffs: BiquadCoeffs, channels: number) {
    this.freqHz = freqHz;
    this.coeffs = coeffs;
    this.states = [];
    for (let c = 0; c < channels; c++) {
      this.states.push(new BiquadState());
    }
  }

  clone(): NotchStage {
    const st = new NotchStage(this.freqHz, this.coeffs, 0);
    st.states = this.states.map((s) => s.clone());
    return st;
  }
}

function designNotchStages(
  sr: number,
  ch: number,
  f0: number,
  harmonics: number,
  q: number,
): NotchStage[] {
  const nyquistLimit = NYQUIST_GUARD_RATIO * sr;
  const stages: NotchStage[] = [];
  for (let h = 1; h <= harmonics; h++) {
    const freqHz = f0 * h;
    if (freqHz >= nyquistLimit) {
      break;
    }
    const w0 = (2.0 * Math.PI * freqHz) / sr;
    const cosW0 = Math.cos(w0);
    const sinW0 = Math.sin(w0);
    const alpha = sinW0 / (2.0 * q);
    if (!Number.isFinite(alpha) || alpha <= 0.0) {
      throw RestorationError.unstableFilter(
        `invalid notch alpha for harmonic ${h} (${freqHz} Hz)`,
      );
    }
    const coeffs = finalizeBiquad(
      1.0,
      -2.0 * cosW0,
      1.0,
      1.0 + alpha,
      -2.0 * cosW0,
      1.0 - alpha,
    );
    stages.push(new NotchStage(freqHz, coeffs, ch));
  }
  return stages;
}

function goertzelPower(
  samples: Float64Array,
  freqHz: number,
  sr: number,
  budget: WorkBudget,
): number {
  const n = Math.min(samples.length, 8_192);
  if (n <= 0) return 0.0;
  const w = (2.0 * Math.PI * freqHz) / sr;
  const coeff = 2.0 * Math.cos(w);
  let s0 = 0.0;
  let s1 = 0.0;
  let s2 = 0.0;
  budget.charge(n);
  for (let i = 0; i < n; i++) {
    s0 = samples[i] + coeff * s1 - s2;
    s2 = s1;
    s1 = s0;
  }
  return Math.max(0.0, s1 * s1 + s2 * s2 - coeff * s1 * s2);
}

/** Self-contained pole-checked harmonic notch cascade (`AUD03`). */
export class DeHummer {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private readonly _config: DeHummerConfig;
  private _trackedFundamentalHz: number;
  private _stages: NotchStage[];

  constructor(
    sampleRateHz: number,
    channels: number,
    config?: DeHummerConfig | DeHummerConfigOptions,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const cfg = DeHummerConfig.from(config);
    const f0 = cfg.fundamental;
    this._sampleRateHz = sr;
    this._channels = ch;
    this._config = cfg;
    this._trackedFundamentalHz = f0;
    this._stages = designNotchStages(sr, ch, f0, cfg.harmonics, cfg.q);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Configured parameters. */
  config(): DeHummerConfig {
    return this._config;
  }

  /** Number of active notch filter stages. */
  stageCount(): number {
    return this._stages.length;
  }

  /** Currently active fundamental frequency in Hertz. */
  trackedFundamentalHz(): number {
    return this._trackedFundamentalHz;
  }

  /** Return exact discrete pole radius `< 1.0` for `stageIdx`, or `null`. */
  stageMaxPoleRadius(stageIdx: number): number | null {
    if (
      typeof stageIdx === "number" &&
      Number.isSafeInteger(stageIdx) &&
      stageIdx >= 0 &&
      stageIdx < this._stages.length
    ) {
      return this._stages[stageIdx].coeffs.maxPoleRadius;
    }
    return null;
  }

  /** Zero all biquad delay memory across every stage. */
  reset(): void {
    for (let i = 0; i < this._stages.length; i++) {
      const states = this._stages[i].states;
      for (let c = 0; c < states.length; c++) {
        states[c].reset();
      }
    }
  }

  /** Return a deep copy for staged transactional execution. */
  clone(): DeHummer {
    const copy = new DeHummer(
      this._sampleRateHz,
      this._channels,
      this._config,
    );
    copy._trackedFundamentalHz = this._trackedFundamentalHz;
    copy._stages = this._stages.map((s) => s.clone());
    return copy;
  }

  /** Process a single channel slice, returning a newly allocated `Float64Array`. */
  process(
    channelIdx: number,
    samples: Float64Array | readonly number[],
  ): Float64Array {
    const budget = new WorkBudget();
    const out = validateMonoSamplesWithBudget(samples, "sample", budget);
    this.processChannelWithBudget(channelIdx, out, budget);
    return out;
  }

  /** Process a single channel `Float64Array` slice in-place atomically. */
  processInplace(channelIdx: number, samples: Float64Array): void {
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const budget = new WorkBudget();
    this.processChannelWithBudget(channelIdx, buf, budget);
  }

  /** Process a channel `Float64Array` slice in-place charging `budget`. */
  processChannelWithBudget(
    channelIdx: number,
    samples: Float64Array,
    budget: WorkBudget,
  ): void {
    if (
      typeof channelIdx !== "number" ||
      !Number.isSafeInteger(channelIdx) ||
      channelIdx < 0 ||
      channelIdx >= this._channels
    ) {
      throw RestorationError.shapeMismatch(
        `channel index ${safeFormatValue(channelIdx)} out of range (${this._channels} channels)`,
      );
    }
    if (!(budget instanceof WorkBudget)) {
      throw RestorationError.invalidParameter("budget", "must be a WorkBudget");
    }
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const clean = validateMutableMonoWithBudget(buf, "sample", budget);
    const n = clean.length;
    if (n === 0) {
      return;
    }

    let stages = this._stages.map((st) => st.clone());
    let trackedF0 = this._trackedFundamentalHz;

    if (this._config.adaptiveTracking && n >= 256) {
      const nom: number = this._config.fundamental;
      const win = this._config.trackWindowHz;
      let bestF: number = nom;
      let bestPow = -1.0;
      const nyquistLimit = NYQUIST_GUARD_RATIO * this._sampleRateHz;
      for (let step = -10; step <= 10; step++) {
        const candF = nom + (win * step) / 10.0;
        if (candF <= 1.0 || candF >= nyquistLimit) {
          continue;
        }
        const p = goertzelPower(clean, candF, this._sampleRateHz, budget);
        if (p > bestPow) {
          bestPow = p;
          bestF = candF;
        }
      }
      if (Math.abs(bestF - trackedF0) > 1.0e-3) {
        const newStages = designNotchStages(
          this._sampleRateHz,
          this._channels,
          bestF,
          this._config.harmonics,
          this._config.q,
        );
        const keep = Math.min(stages.length, newStages.length);
        for (let idx = 0; idx < keep; idx++) {
          newStages[idx].states = stages[idx].states;
        }
        stages = newStages;
        trackedF0 = bestF;
      }
    }

    const stagedOut = new Float64Array(n);
    const numStages = stages.length;
    for (let i = 0; i < n; i++) {
      budget.charge(1);
      let y = clean[i];
      for (let s = 0; s < numStages; s++) {
        budget.charge(1);
        const st = stages[s];
        y = st.states[channelIdx].processSample(st.coeffs, y);
      }
      stagedOut[i] = finishOutputSample(y);
    }

    writeBackInplace(buf, stagedOut);
    this._stages = stages;
    this._trackedFundamentalHz = trackedF0;
  }
}
