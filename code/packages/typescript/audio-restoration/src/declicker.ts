/**
 * De-Click / De-Pop / De-Crackle (`DeClicker`, `DeCrackle`, `AUD03`).
 *
 * ## Literate Design Overview
 *
 * Vinyl pops, digital clock glitches, and switch clicks appear as short-lived
 * high-amplitude excursions from the smooth local waveform slope:
 *
 * 1. **O(N) Ring-Buffer Sliding Slope Estimator**:
 *    A fixed-capacity `Float64Array` ring buffer (`<= MAX_CLICK_WINDOW = 65`)
 *    paired with an insertion-sorted `Float64Array` tracks first differences
 *    `x[j] - x[j - 1]` in `O(W)` per sample — zero `Array.shift()` `O(N^2)`
 *    memmove and zero per-sample allocations (**CWE-407**).
 * 2. **Detrended Local Median + MAD**:
 *    Each window is locally detrended around `med_slope`, then its median `med`
 *    and MAD `mad = median(|d - med|)` flag outliers exceeding
 *    `thresholdSigma * (1.4826 * mad + madFloor)`.
 * 3. **Bounded Interpolation (`<= MAX_CLICK_RUN = 128`)**:
 *    Contiguous runs up to `maxClickLen` are repaired via overshoot-clamped
 *    cubic Hermite interpolation (`"hermite"`) or regularized Levinson-Durbin
 *    bidirectional AR interpolation (`"ar"`). Longer runs are left untouched so
 *    musical transients remain crisp.
 */

import {
  MAX_CLICK_RUN,
  MAX_CLICK_WINDOW,
  RestorationError,
  WorkBudget,
  finishOutputSample,
  flushDenormalUnchecked,
  isPlainRecord,
  readOwnProp,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validateMutableFloat64Bounds,
  validateMutableMonoWithBudget,
  validateSignedSafeInt,
  writeBackInplace,
} from "./error.js";

const MAX_AR_ORDER = 8;

export type DeClickerInterpolationMode = "hermite" | "ar";

/** Partial or full configuration options for `DeClickerConfig`. */
export interface DeClickerConfigOptions {
  readonly thresholdSigma?: number;
  readonly madFloor?: number;
  readonly windowSize?: number;
  readonly maxClickLen?: number;
  readonly interpolationMode?: DeClickerInterpolationMode;
}

/** Validated, immutable configuration for `DeClicker`. */
export class DeClickerConfig {
  readonly thresholdSigma: number;
  readonly madFloor: number;
  readonly windowSize: number;
  readonly maxClickLen: number;
  readonly interpolationMode: DeClickerInterpolationMode;

  constructor(options: DeClickerConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a DeClickerConfig object",
      );
    }
    const rawThresh = readOwnProp(options, "thresholdSigma");
    const rawMad = readOwnProp(options, "madFloor");
    const rawWs = readOwnProp(options, "windowSize");
    const rawMcl = readOwnProp(options, "maxClickLen");
    const rawMode = readOwnProp(options, "interpolationMode");

    const thresholdSigma = validateFiniteRange(
      "threshold_sigma",
      rawThresh === undefined ? 6.0 : rawThresh,
      2.0,
      30.0,
    );
    const madFloor = validateFiniteRange(
      "mad_floor",
      rawMad === undefined ? 1.0e-4 : rawMad,
      1.0e-7,
      0.1,
    );
    const ws = validateSignedSafeInt(
      "window_size",
      rawWs === undefined ? 15 : rawWs,
    );
    if (ws < 0) {
      throw RestorationError.invalidParameter("window_size", "must be >= 5");
    }
    if (ws === 0) {
      throw RestorationError.zeroDimension("window_size");
    }
    if (ws < 5) {
      throw RestorationError.invalidParameter(
        "window_size",
        `window_size ${ws} must be at least 5`,
      );
    }
    if (ws > MAX_CLICK_WINDOW) {
      throw RestorationError.limitExceeded(
        "MAX_CLICK_WINDOW",
        ws,
        MAX_CLICK_WINDOW,
      );
    }
    if (ws % 2 === 0) {
      throw RestorationError.invalidParameter(
        "window_size",
        `window_size must be odd, got ${ws}`,
      );
    }

    const mcl = validateSignedSafeInt(
      "max_click_len",
      rawMcl === undefined ? 64 : rawMcl,
    );
    if (mcl < 0) {
      throw RestorationError.invalidParameter("max_click_len", "must be >= 1");
    }
    if (mcl === 0) {
      throw RestorationError.zeroDimension("max_click_len");
    }
    if (mcl > MAX_CLICK_RUN) {
      throw RestorationError.limitExceeded("MAX_CLICK_RUN", mcl, MAX_CLICK_RUN);
    }

    const mode = rawMode === undefined ? "hermite" : rawMode;
    if (mode !== "hermite" && mode !== "ar") {
      throw RestorationError.invalidParameter(
        "interpolation_mode",
        "must be 'hermite' or 'ar'",
      );
    }

    this.thresholdSigma = thresholdSigma;
    this.madFloor = madFloor;
    this.windowSize = ws;
    this.maxClickLen = mcl;
    this.interpolationMode = mode;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: DeClickerConfig | DeClickerConfigOptions,
  ): DeClickerConfig {
    if (raw === undefined) {
      return new DeClickerConfig();
    }
    if (raw instanceof DeClickerConfig) {
      return raw;
    }
    return new DeClickerConfig(raw);
  }
}

/**
 * Fixed-capacity ring-buffer sliding median & MAD tracker.
 *
 * Uses a `Float64Array` circular ring buffer (`O(1)` eviction, zero
 * `Array.shift()`) and a pre-allocated sorted `Float64Array` of at most
 * `MAX_CLICK_WINDOW = 65` elements.
 */
class SlidingMedianMad {
  private readonly _ring: Float64Array;
  private readonly _sorted: Float64Array;
  private readonly _capacity: number;
  private _head = 0;
  private _len = 0;

  constructor(capacity: number) {
    this._capacity = capacity;
    this._ring = new Float64Array(capacity);
    this._sorted = new Float64Array(capacity);
  }

  private lowerBound(target: number, n: number): number {
    let lo = 0;
    let hi = n;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this._sorted[mid] < target) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    return lo;
  }

  push(val: number): void {
    if (this._len === this._capacity) {
      const old = this._ring[this._head];
      this._ring[this._head] = val;
      this._head = (this._head + 1) % this._capacity;
      const remIdx = this.lowerBound(old, this._len);
      if (remIdx < this._len) {
        for (let i = remIdx; i < this._len - 1; i++) {
          this._sorted[i] = this._sorted[i + 1];
        }
        this._len -= 1;
      }
    } else {
      const tail = (this._head + this._len) % this._capacity;
      this._ring[tail] = val;
    }

    const insIdx = this.lowerBound(val, this._len);
    for (let i = this._len; i > insIdx; i--) {
      this._sorted[i] = this._sorted[i - 1];
    }
    this._sorted[insIdx] = val;
    this._len += 1;
  }

  median(): number {
    const m = this._len;
    if (m === 0) return 0.0;
    const mid = m >> 1;
    return m % 2 === 1
      ? this._sorted[mid]
      : 0.5 * (this._sorted[mid - 1] + this._sorted[mid]);
  }
}

function medianOf(buf: Float64Array, len: number): number {
  const view = buf.subarray(0, len);
  view.sort();
  const mid = len >> 1;
  return len % 2 === 1
    ? view[mid]
    : 0.5 * (view[mid - 1] + view[mid]);
}

function fitArLevinson(
  context: Float64Array,
  order: number,
  budget: WorkBudget,
): Float64Array {
  const n = context.length;
  const p = Math.min(order, Math.max(1, Math.floor(n / 3)));
  const r = new Float64Array(p + 1);
  for (let lag = 0; lag <= p; lag++) {
    budget.charge(n - lag);
    let acc = 0.0;
    for (let i = lag; i < n; i++) {
      acc += context[i] * context[i - lag];
    }
    r[lag] = acc;
  }
  if (r[0] <= 1.0e-18) {
    return new Float64Array(p);
  }
  r[0] *= 1.001;

  let a = new Float64Array(p + 1);
  let e = r[0];
  for (let k = 1; k <= p; k++) {
    budget.charge(k);
    let acc = r[k];
    for (let j = 1; j < k; j++) {
      acc -= a[j] * r[k - j];
    }
    const refl =
      e > 1.0e-18 ? Math.max(-0.95, Math.min(0.95, acc / e)) : 0.0;
    const aNext = new Float64Array(a);
    aNext[k] = refl;
    for (let j = 1; j < k; j++) {
      aNext[j] = a[j] - refl * a[k - j];
    }
    a = aNext;
    e *= Math.max(1.0e-6, 1.0 - refl * refl);
  }
  return a.subarray(1);
}

function arInterpolateRun(
  samples: Float64Array,
  start: number,
  end: number,
  loClamp: number,
  hiClamp: number,
  budget: WorkBudget,
): Float64Array {
  const n = samples.length;
  const runLen = end - start;
  const leftStart = Math.max(0, start - 32);
  const leftLen = start - leftStart;
  const rightEnd = Math.min(n, end + 32);
  const rightLen = rightEnd - end;

  if (leftLen < 4 || rightLen < 4) {
    const out = new Float64Array(runLen);
    const y0 = samples[start - 1];
    const y1 = samples[end];
    for (let k = 0; k < runLen; k++) {
      out[k] = y0 + ((y1 - y0) * (k + 1)) / (runLen + 1);
    }
    return out;
  }

  const leftCtx = new Float64Array(leftLen);
  for (let i = 0; i < leftLen; i++) {
    leftCtx[i] = flushDenormalUnchecked(samples[leftStart + i]);
  }
  const rightCtx = new Float64Array(rightLen);
  const rightRev = new Float64Array(rightLen);
  for (let i = 0; i < rightLen; i++) {
    const v = flushDenormalUnchecked(samples[end + i]);
    rightCtx[i] = v;
    rightRev[rightLen - 1 - i] = v;
  }

  const order = Math.min(
    MAX_AR_ORDER,
    leftLen >> 1,
    rightLen >> 1,
  );
  const arFwd = fitArLevinson(leftCtx, order, budget);
  const arBwd = fitArLevinson(rightRev, order, budget);

  const fwdHist = new Float64Array(order + runLen);
  for (let i = 0; i < order; i++) {
    fwdHist[i] = leftCtx[leftLen - order + i];
  }
  const fwdPred = new Float64Array(runLen);
  budget.charge(runLen * order);
  for (let k = 0; k < runLen; k++) {
    let val = 0.0;
    const base = order + k;
    for (let j = 0; j < arFwd.length; j++) {
      val += arFwd[j] * fwdHist[base - 1 - j];
    }
    val = Math.max(loClamp, Math.min(hiClamp, val));
    fwdPred[k] = val;
    fwdHist[base] = val;
  }

  const bwdHist = new Float64Array(order + runLen);
  for (let i = 0; i < order; i++) {
    bwdHist[i] = rightCtx[order - 1 - i];
  }
  const bwdPred = new Float64Array(runLen);
  budget.charge(runLen * order);
  for (let k = 0; k < runLen; k++) {
    let val = 0.0;
    const base = order + k;
    for (let j = 0; j < arBwd.length; j++) {
      val += arBwd[j] * bwdHist[base - 1 - j];
    }
    val = Math.max(loClamp, Math.min(hiClamp, val));
    bwdPred[runLen - 1 - k] = val;
    bwdHist[base] = val;
  }

  const out = new Float64Array(runLen);
  for (let k = 0; k < runLen; k++) {
    const w = (k + 1) / (runLen + 1);
    out[k] = (1.0 - w) * fwdPred[k] + w * bwdPred[k];
  }
  return out;
}

/** Sliding-window `O(N)` De-Click / De-Pop processor (`AUD03`). */
export class DeClicker {
  private readonly _config: DeClickerConfig;
  private _lastRepairedSamples = 0;

  constructor(config?: DeClickerConfig | DeClickerConfigOptions) {
    this._config = DeClickerConfig.from(config);
  }

  /** Configured parameters. */
  config(): DeClickerConfig {
    return this._config;
  }

  /** Number of samples repaired during the most recent successful call. */
  lastRepairedSamples(): number {
    return this._lastRepairedSamples;
  }

  /** Return a copy for staged execution. */
  clone(): DeClicker {
    const copy = new DeClicker(this._config);
    copy._lastRepairedSamples = this._lastRepairedSamples;
    return copy;
  }

  /** Process a mono slice, returning a newly allocated de-clicked `Float64Array`. */
  process(samples: Float64Array | readonly number[]): Float64Array {
    const budget = new WorkBudget();
    const out = validateMonoSamplesWithBudget(samples, "sample", budget);
    this.processWithBudget(out, budget);
    return out;
  }

  /** Process a mono `Float64Array` slice in-place atomically. */
  processInplace(samples: Float64Array): void {
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const budget = new WorkBudget();
    this.processWithBudget(buf, budget);
  }

  /** Process a mono `Float64Array` slice in-place charging `budget`. */
  processWithBudget(samples: Float64Array, budget: WorkBudget): void {
    if (!(budget instanceof WorkBudget)) {
      throw RestorationError.invalidParameter("budget", "must be a WorkBudget");
    }
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const clean = validateMutableMonoWithBudget(buf, "sample", budget);
    const n = clean.length;
    if (n === 0) {
      this._lastRepairedSamples = 0;
      return;
    }
    if (n < 5) {
      const staged = new Float64Array(n);
      budget.charge(n);
      for (let i = 0; i < n; i++) {
        staged[i] = flushDenormalUnchecked(clean[i]);
      }
      writeBackInplace(buf, staged);
      this._lastRepairedSamples = 0;
      return;
    }

    const w = this._config.windowSize;
    const half = w >> 1;
    const effW = Math.min(w, n);
    const winD = new SlidingMedianMad(effW);

    const diffAt = (idx: number): number => {
      if (idx === 0) {
        return clean[1] - clean[0];
      }
      return clean[idx] - clean[idx - 1];
    };

    for (let j = 0; j < effW; j++) {
      budget.charge(1);
      winD.push(diffAt(j));
    }

    budget.charge(n);
    const flagged = new Uint8Array(n);
    const detrended = new Float64Array(effW);
    const deviations = new Float64Array(effW);

    for (let i = 0; i < n; i++) {
      let lo: number;
      let hi: number;
      if (n <= w || i <= half) {
        lo = 0;
        hi = effW - 1;
      } else if (i + half < n) {
        hi = i + half;
        winD.push(diffAt(hi));
        lo = i - half;
      } else {
        lo = n - effW;
        hi = n - 1;
      }

      const slope = winD.median();
      const m = hi - lo + 1;
      budget.charge(m);
      for (let j = 0; j < m; j++) {
        detrended[j] = clean[lo + j] - slope * (lo + j - i);
      }
      const med = medianOf(detrended, m);
      for (let j = 0; j < m; j++) {
        deviations[j] = Math.abs(detrended[j] - med);
      }
      const mad = medianOf(deviations, m);
      const scale = 1.4826 * mad + this._config.madFloor;
      if (Math.abs(clean[i] - med) > this._config.thresholdSigma * scale) {
        flagged[i] = 1;
      }
    }

    const staged = new Float64Array(clean);
    let repairedCount = 0;
    let idx = 0;
    while (idx < n) {
      budget.charge(1);
      if (flagged[idx] === 0) {
        idx += 1;
        continue;
      }
      const start = idx;
      while (idx < n && flagged[idx] !== 0) {
        budget.charge(1);
        idx += 1;
      }
      const end = idx;
      const runLen = end - start;
      if (runLen > this._config.maxClickLen) {
        continue;
      }

      if (start > 0 && end < n) {
        const y0 = clean[start - 1];
        const y1 = clean[end];
        const m0 =
          start >= 2 && flagged[start - 2] === 0 ? y0 - clean[start - 2] : 0.0;
        const m1 =
          end + 1 < n && flagged[end + 1] === 0 ? clean[end + 1] - y1 : 0.0;
        const lSpan = runLen + 1;
        const margin = 0.5 * Math.abs(y1 - y0) + Math.max(Math.abs(m0), Math.abs(m1));
        const loClamp = Math.min(y0, y1) - margin;
        const hiClamp = Math.max(y0, y1) + margin;

        if (this._config.interpolationMode === "ar") {
          const vals = arInterpolateRun(
            clean,
            start,
            end,
            loClamp,
            hiClamp,
            budget,
          );
          for (let k = 0; k < runLen; k++) {
            staged[start + k] = finishOutputSample(vals[k]);
            repairedCount += 1;
          }
        } else {
          for (let k = 0; k < runLen; k++) {
            budget.charge(1);
            const t = (k + 1) / lSpan;
            const t2 = t * t;
            const t3 = t2 * t;
            const h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            const h10 = t3 - 2.0 * t2 + t;
            const h01 = -2.0 * t3 + 3.0 * t2;
            const h11 = t3 - t2;
            const rawV =
              h00 * y0 + h10 * (lSpan * m0) + h01 * y1 + h11 * (lSpan * m1);
            const val = Math.max(loClamp, Math.min(hiClamp, rawV));
            staged[start + k] = finishOutputSample(val);
            repairedCount += 1;
          }
        }
      } else if (end < n) {
        const anchor = finishOutputSample(clean[end]);
        budget.charge(runLen);
        for (let k = start; k < end; k++) {
          staged[k] = anchor;
          repairedCount += 1;
        }
      } else if (start > 0) {
        const anchor = finishOutputSample(clean[start - 1]);
        budget.charge(runLen);
        for (let k = start; k < end; k++) {
          staged[k] = anchor;
          repairedCount += 1;
        }
      }
    }

    writeBackInplace(buf, staged);
    this._lastRepairedSamples = repairedCount;
  }
}

/** Partial or full configuration options for `DeCrackleConfig`. */
export interface DeCrackleConfigOptions {
  readonly thresholdSigma?: number;
  readonly madFloor?: number;
  readonly windowSize?: number;
  readonly maxCrackleLen?: number;
}

/** Validated, immutable configuration for `DeCrackle` (dense micro-impulse removal). */
export class DeCrackleConfig {
  readonly thresholdSigma: number;
  readonly madFloor: number;
  readonly windowSize: number;
  readonly maxCrackleLen: number;

  constructor(options: DeCrackleConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a DeCrackleConfig object",
      );
    }
    const rawThresh = readOwnProp(options, "thresholdSigma");
    const rawMad = readOwnProp(options, "madFloor");
    const rawWs = readOwnProp(options, "windowSize");
    const rawMcl = readOwnProp(options, "maxCrackleLen");

    const thresholdSigma = validateFiniteRange(
      "threshold_sigma",
      rawThresh === undefined ? 4.0 : rawThresh,
      2.0,
      30.0,
    );
    const madFloor = validateFiniteRange(
      "mad_floor",
      rawMad === undefined ? 1.0e-4 : rawMad,
      1.0e-7,
      0.1,
    );
    const ws = validateSignedSafeInt(
      "window_size",
      rawWs === undefined ? 9 : rawWs,
    );
    if (ws < 0) {
      throw RestorationError.invalidParameter("window_size", "must be >= 5");
    }
    if (ws === 0) {
      throw RestorationError.zeroDimension("window_size");
    }
    if (ws < 5) {
      throw RestorationError.invalidParameter(
        "window_size",
        `window_size ${ws} must be at least 5`,
      );
    }
    if (ws > MAX_CLICK_WINDOW) {
      throw RestorationError.limitExceeded(
        "MAX_CLICK_WINDOW",
        ws,
        MAX_CLICK_WINDOW,
      );
    }
    if (ws % 2 === 0) {
      throw RestorationError.invalidParameter(
        "window_size",
        `window_size must be odd, got ${ws}`,
      );
    }
    const mcl = validateSignedSafeInt(
      "max_crackle_len",
      rawMcl === undefined ? 3 : rawMcl,
    );
    if (mcl < 1 || mcl > 8) {
      throw RestorationError.invalidParameter(
        "max_crackle_len",
        `${mcl} out of [1, 8]`,
      );
    }

    this.thresholdSigma = thresholdSigma;
    this.madFloor = madFloor;
    this.windowSize = ws;
    this.maxCrackleLen = mcl;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: DeCrackleConfig | DeCrackleConfigOptions,
  ): DeCrackleConfig {
    if (raw === undefined) {
      return new DeCrackleConfig();
    }
    if (raw instanceof DeCrackleConfig) {
      return raw;
    }
    return new DeCrackleConfig(raw);
  }
}

/** Specialized short-run AR/median impulse suppressor for vinyl crackle. */
export class DeCrackle {
  private readonly _config: DeCrackleConfig;
  private readonly _inner: DeClicker;

  constructor(config?: DeCrackleConfig | DeCrackleConfigOptions) {
    const cfg = DeCrackleConfig.from(config);
    this._config = cfg;
    this._inner = new DeClicker(
      new DeClickerConfig({
        thresholdSigma: cfg.thresholdSigma,
        madFloor: cfg.madFloor,
        windowSize: cfg.windowSize,
        maxClickLen: cfg.maxCrackleLen,
        interpolationMode: "ar",
      }),
    );
  }

  /** Configured parameters. */
  config(): DeCrackleConfig {
    return this._config;
  }

  /** Number of crackle samples repaired during the last successful call. */
  lastRepairedSamples(): number {
    return this._inner.lastRepairedSamples();
  }

  /** Process a mono slice, suppressing micro-impulses and returning a `Float64Array`. */
  process(samples: Float64Array | readonly number[]): Float64Array {
    return this._inner.process(samples);
  }

  /** Process a mono `Float64Array` slice in-place atomically. */
  processInplace(samples: Float64Array): void {
    this._inner.processInplace(samples);
  }
}
