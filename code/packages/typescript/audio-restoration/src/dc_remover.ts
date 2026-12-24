/**
 * DC Offset Removal (`DcRemover`, `removeDcMean`, `removeDcMeanInplace`) and
 * Stereo Phase Repair (`PhaseRepair`, `repairStereoPhase`) (`AUD03`).
 *
 * ## Literate Design Overview
 *
 * 1. **1-Pole DC Blocker (`DcRemover`)**:
 *    Implements `H(z) = 0.5 * (1 + R) * (1 - z^-1) / (1 - R * z^-1)` with
 *    `R in [0.95, 0.9999]`, placing an exact zero at `z = 1` (DC = 0), a pole
 *    strictly inside the unit circle (`|p| = R < 1.0`), and passive Nyquist
 *    gain `<= 1.0`.
 * 2. **Offline Mean Subtraction (`removeDcMean` / `removeDcMeanInplace`)**:
 *    Uses Neumaier-compensated summation to subtract exact DC bias without
 *    catastrophic cancellation on large buffers.
 * 3. **Stereo Polarity & Time-Lag Alignment (`PhaseRepair` / `repairStereoPhase`)**:
 *    Scans integer lags in `[-maxDelayFrames, +maxDelayFrames]` (`<= 1024`) over
 *    up to `8192` leading samples via normalized cross-correlation, optionally
 *    correcting polarity inversion (`autoPolarity`).
 */

import {
  MAX_DC_POLE_R,
  MAX_PHASE_LAG_FRAMES,
  MIN_DC_POLE_R,
  RestorationError,
  WorkBudget,
  finishOutputSample,
  flushDenormalUnchecked,
  isPlainRecord,
  readOwnProp,
  safeFormatValue,
  validateChannels,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validateMutableFloat64Bounds,
  validateMutableMonoWithBudget,
  validateSignedSafeInt,
  writeBackInplace,
} from "./error.js";

export { MAX_PHASE_LAG_FRAMES };

/** Partial or full configuration options for `DcRemoverConfig`. */
export interface DcRemoverConfigOptions {
  readonly poleR?: number;
}

/** Validated, immutable configuration for `DcRemover`. */
export class DcRemoverConfig {
  readonly poleR: number;

  constructor(options: DcRemoverConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a DcRemoverConfig object",
      );
    }
    const rawPole = readOwnProp(options, "poleR");
    const r = validateFiniteRange(
      "pole_r",
      rawPole === undefined ? 0.995 : rawPole,
      MIN_DC_POLE_R,
      MAX_DC_POLE_R,
    );
    const oneMinusR = 1.0 - r;
    if (!Number.isFinite(oneMinusR) || oneMinusR <= 0.0) {
      throw RestorationError.unstableFilter(
        `1 - R must be strictly positive, got ${oneMinusR}`,
      );
    }
    this.poleR = r;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: DcRemoverConfig | DcRemoverConfigOptions,
  ): DcRemoverConfig {
    if (raw === undefined) {
      return new DcRemoverConfig();
    }
    if (raw instanceof DcRemoverConfig) {
      return raw;
    }
    return new DcRemoverConfig(raw);
  }
}

class DcChannelState {
  xPrev = 0.0;
  yPrev = 0.0;

  clone(): DcChannelState {
    const st = new DcChannelState();
    st.xPrev = this.xPrev;
    st.yPrev = this.yPrev;
    return st;
  }

  reset(): void {
    this.xPrev = 0.0;
    this.yPrev = 0.0;
  }
}

/** Self-contained passive 1-pole DC-blocking high-pass filter (`AUD03`). */
export class DcRemover {
  private readonly _poleR: number;
  private readonly _gain: number;
  private readonly _channels: number;
  private readonly _config: DcRemoverConfig;
  private readonly _states: DcChannelState[];

  constructor(
    channels: number,
    config?: DcRemoverConfig | DcRemoverConfigOptions,
  ) {
    const ch = validateChannels(channels);
    const cfg = DcRemoverConfig.from(config);
    this._poleR = cfg.poleR;
    this._gain = 0.5 * (1.0 + cfg.poleR);
    this._channels = ch;
    this._config = cfg;
    this._states = [];
    for (let c = 0; c < ch; c++) {
      this._states.push(new DcChannelState());
    }
  }

  /** Configured pole radius `R` (`|p| < 1.0`). */
  poleR(): number {
    return this._poleR;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Configured parameters. */
  config(): DcRemoverConfig {
    return this._config;
  }

  /** Zero all filter delay memory. */
  reset(): void {
    for (let c = 0; c < this._states.length; c++) {
      this._states[c].reset();
    }
  }

  /** Return a deep copy for staged transactional execution. */
  clone(): DcRemover {
    const copy = new DcRemover(this._channels, this._config);
    for (let c = 0; c < this._channels; c++) {
      copy._states[c] = this._states[c].clone();
    }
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

    const st = this._states[channelIdx].clone();
    const staged = new Float64Array(n);
    const r = this._poleR;
    const gain = this._gain;

    for (let i = 0; i < n; i++) {
      budget.charge(1);
      const x = clean[i];
      const yRaw = gain * (x - st.xPrev) + r * st.yPrev;
      const y = finishOutputSample(yRaw);
      st.xPrev = x;
      st.yPrev = y;
      staged[i] = y;
    }

    writeBackInplace(buf, staged);
    this._states[channelIdx] = st;
  }
}

function removeDcMeanStagedWithBudget(
  target: Float64Array,
  clean: Float64Array,
  budget: WorkBudget,
): number {
  const n = clean.length;
  if (n === 0) {
    return 0.0;
  }

  let s = 0.0;
  let c = 0.0;
  budget.charge(n);
  for (let i = 0; i < n; i++) {
    const x = clean[i];
    const t = s + x;
    if (Math.abs(s) >= Math.abs(x)) {
      c += s - t + x;
    } else {
      c += x - t + s;
    }
    s = t;
  }
  const mean = flushDenormalUnchecked((s + c) / n);
  if (!Number.isFinite(mean)) {
    throw RestorationError.nonFiniteOutput();
  }

  const staged = new Float64Array(n);
  budget.charge(n);
  for (let i = 0; i < n; i++) {
    staged[i] = finishOutputSample(clean[i] - mean);
  }
  writeBackInplace(target, staged);
  return mean;
}

/**
 * Subtract exact Neumaier-compensated mean in-place on a `Float64Array`,
 * returning the removed mean.
 */
export function removeDcMeanInplace(samples: Float64Array): number {
  const buf = validateMutableFloat64Bounds(samples, "sample");
  const budget = new WorkBudget();
  const clean = validateMutableMonoWithBudget(buf, "sample", budget);
  return removeDcMeanStagedWithBudget(buf, clean, budget);
}

/**
 * Offline Neumaier-compensated mean subtraction returning `[cleaned, mean]`.
 */
export function removeDcMean(
  samples: Float64Array | readonly number[],
): [Float64Array, number] {
  const budget = new WorkBudget();
  const out = validateMonoSamplesWithBudget(samples, "sample", budget);
  const mean = removeDcMeanStagedWithBudget(out, out, budget);
  return [out, mean];
}

/** Partial or full configuration options for `PhaseRepairConfig`. */
export interface PhaseRepairConfigOptions {
  readonly maxDelayFrames?: number;
  readonly autoPolarity?: boolean;
  readonly minCorrelation?: number;
}

/** Validated, immutable configuration for stereo polarity & phase alignment. */
export class PhaseRepairConfig {
  readonly maxDelayFrames: number;
  readonly autoPolarity: boolean;
  readonly minCorrelation: number;

  constructor(options: PhaseRepairConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a PhaseRepairConfig object",
      );
    }
    const rawLag = readOwnProp(options, "maxDelayFrames");
    const rawAuto = readOwnProp(options, "autoPolarity");
    const rawMinCorr = readOwnProp(options, "minCorrelation");

    const lag = validateSignedSafeInt(
      "max_delay_frames",
      rawLag === undefined ? 64 : rawLag,
    );
    if (lag < 0 || lag > MAX_PHASE_LAG_FRAMES) {
      throw RestorationError.limitExceeded(
        "MAX_PHASE_LAG_FRAMES",
        lag,
        MAX_PHASE_LAG_FRAMES,
      );
    }
    const autoPolarity = rawAuto === undefined ? true : rawAuto;
    if (typeof autoPolarity !== "boolean") {
      throw RestorationError.invalidParameter(
        "auto_polarity",
        "must be a boolean",
      );
    }
    const minCorrelation = validateFiniteRange(
      "min_correlation",
      rawMinCorr === undefined ? 0.1 : rawMinCorr,
      0.0,
      0.99,
    );

    this.maxDelayFrames = lag;
    this.autoPolarity = autoPolarity;
    this.minCorrelation = minCorrelation;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: PhaseRepairConfig | PhaseRepairConfigOptions,
  ): PhaseRepairConfig {
    if (raw === undefined) {
      return new PhaseRepairConfig();
    }
    if (raw instanceof PhaseRepairConfig) {
      return raw;
    }
    return new PhaseRepairConfig(raw);
  }
}

/** Stereo polarity & delay-skew phase repair processor. */
export class PhaseRepair {
  private readonly _config: PhaseRepairConfig;
  private _lastLag = 0;
  private _lastInverted = false;

  constructor(config?: PhaseRepairConfig | PhaseRepairConfigOptions) {
    this._config = PhaseRepairConfig.from(config);
  }

  /** Configured parameters. */
  config(): PhaseRepairConfig {
    return this._config;
  }

  /** Return lag (in frames) detected during the last `process` call. */
  lastDetectedLag(): number {
    return this._lastLag;
  }

  /** Return whether polarity inversion was applied on the right channel. */
  lastPolarityInverted(): boolean {
    return this._lastInverted;
  }

  /** Align `right` to `left` (polarity + integer lag) atomically. */
  process(
    left: Float64Array | readonly number[],
    right: Float64Array | readonly number[],
  ): [Float64Array, Float64Array] {
    const budget = new WorkBudget();
    const lClean = validateMonoSamplesWithBudget(left, "left", budget);
    const rClean = validateMonoSamplesWithBudget(right, "right", budget);
    if (lClean.length !== rClean.length) {
      throw RestorationError.shapeMismatch(
        `left length ${lClean.length} != right length ${rClean.length}`,
      );
    }
    const n = lClean.length;
    if (n === 0) {
      this._lastLag = 0;
      this._lastInverted = false;
      return [new Float64Array(0), new Float64Array(0)];
    }

    const scanN = Math.min(n, 8_192);
    const maxLag = Math.min(this._config.maxDelayFrames, Math.max(0, scanN - 1));

    let bestLag = 0;
    let bestCorr = 0.0;
    let bestAbs = -1.0;

    for (let lag = -maxLag; lag <= maxLag; lag++) {
      const startL = Math.max(0, lag);
      const startR = Math.max(0, -lag);
      const ov = scanN - Math.abs(lag);
      if (ov <= 0) continue;
      budget.charge(ov);
      let num = 0.0;
      let el = 0.0;
      let er = 0.0;
      for (let i = 0; i < ov; i++) {
        const lv = lClean[startL + i];
        const rv = rClean[startR + i];
        num += lv * rv;
        el += lv * lv;
        er += rv * rv;
      }
      const denom = Math.sqrt(el * er);
      const corr = denom > 1.0e-24 ? num / denom : 0.0;
      const score = Math.abs(corr);
      if (
        score > bestAbs + 1.0e-12 ||
        (Math.abs(score - bestAbs) <= 1.0e-12 && Math.abs(lag) < Math.abs(bestLag))
      ) {
        bestAbs = score;
        bestCorr = corr;
        bestLag = lag;
      }
    }

    let invert: boolean;
    if (bestAbs < this._config.minCorrelation) {
      bestLag = 0;
      invert = false;
    } else {
      invert = this._config.autoPolarity && bestCorr < 0.0;
    }

    const sign = invert ? -1.0 : 1.0;
    const rOut = new Float64Array(n);
    const lOut = new Float64Array(n);
    budget.charge(n);
    for (let i = 0; i < n; i++) {
      const srcIdx = i - bestLag;
      if (srcIdx >= 0 && srcIdx < n) {
        rOut[i] = finishOutputSample(rClean[srcIdx] * sign);
      }
      lOut[i] = finishOutputSample(lClean[i]);
    }

    this._lastLag = bestLag;
    this._lastInverted = invert;
    return [lOut, rOut];
  }
}

/** Repair polarity inversion and inter-channel delay skew on stereo pairs. */
export function repairStereoPhase(
  left: Float64Array | readonly number[],
  right: Float64Array | readonly number[],
  options?: PhaseRepairConfig | PhaseRepairConfigOptions,
): [Float64Array, Float64Array] {
  const proc = new PhaseRepair(options);
  return proc.process(left, right);
}
