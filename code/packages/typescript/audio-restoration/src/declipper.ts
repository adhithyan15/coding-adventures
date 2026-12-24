/**
 * Peak De-Clip (`DeClipper`, `AUD03`) supporting cubic Hermite and
 * bounded Gauss-Seidel Least-Squares (`"ls"`) dome restoration.
 *
 * ## Literate Design Overview
 *
 * Hard-clipped peaks flatten audio crests at `±threshold`, injecting harsh
 * odd-order harmonics. `DeClipper` detects contiguous same-sign clipped runs
 * (`1 <= len <= maxClipRun <= MAX_CLIP_RUN = 128`) bounded by unclipped left
 * and right anchors and reconstructs the missing dome via:
 *
 * - **`"hermite"`**: Slope-constrained cubic Hermite spline matching boundary
 *   slopes `m0`, `m1` with overshoot clamping.
 * - **`"ls"`**: Smoothness-minimizing second-difference biharmonic solver
 *   (`6 u_i = 4(u_{i-1} + u_{i+1}) - (u_{i-2} + u_{i+2})`) iterated via
 *   strictly bounded Gauss-Seidel relaxation (zero recursion, bounded work).
 */

import {
  MAX_CLIP_RUN,
  MAX_CLIP_THRESHOLD,
  MIN_CLIP_THRESHOLD,
  RestorationError,
  WorkBudget,
  dbToLinearClamped,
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

export type DeClipperMethod = "hermite" | "ls";

/** Partial or full configuration options for `DeClipperConfig`. */
export interface DeClipperConfigOptions {
  readonly threshold?: number;
  readonly maxClipRun?: number;
  readonly gainHeadroomDb?: number;
  readonly method?: DeClipperMethod;
}

/** Validated, immutable configuration for `DeClipper`. */
export class DeClipperConfig {
  readonly threshold: number;
  readonly maxClipRun: number;
  readonly gainHeadroomDb: number;
  readonly method: DeClipperMethod;

  constructor(options: DeClipperConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a DeClipperConfig object",
      );
    }
    const rawThresh = readOwnProp(options, "threshold");
    const rawMcr = readOwnProp(options, "maxClipRun");
    const rawGain = readOwnProp(options, "gainHeadroomDb");
    const rawMethod = readOwnProp(options, "method");

    const threshold = validateFiniteRange(
      "threshold",
      rawThresh === undefined ? 0.98 : rawThresh,
      MIN_CLIP_THRESHOLD,
      MAX_CLIP_THRESHOLD,
    );
    const mcr = validateSignedSafeInt(
      "max_clip_run",
      rawMcr === undefined ? MAX_CLIP_RUN : rawMcr,
    );
    if (mcr < 0) {
      throw RestorationError.invalidParameter("max_clip_run", "must be >= 1");
    }
    if (mcr === 0) {
      throw RestorationError.zeroDimension("max_clip_run");
    }
    if (mcr > MAX_CLIP_RUN) {
      throw RestorationError.limitExceeded("MAX_CLIP_RUN", mcr, MAX_CLIP_RUN);
    }
    const gainHeadroomDb = validateFiniteRange(
      "gain_headroom_db",
      rawGain === undefined ? 0.0 : rawGain,
      -24.0,
      0.0,
    );
    const method = rawMethod === undefined ? "hermite" : rawMethod;
    if (method !== "hermite" && method !== "ls") {
      throw RestorationError.invalidParameter(
        "method",
        "must be 'hermite' or 'ls'",
      );
    }

    this.threshold = threshold;
    this.maxClipRun = mcr;
    this.gainHeadroomDb = gainHeadroomDb;
    this.method = method;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: DeClipperConfig | DeClipperConfigOptions,
  ): DeClipperConfig {
    if (raw === undefined) {
      return new DeClipperConfig();
    }
    if (raw instanceof DeClipperConfig) {
      return raw;
    }
    return new DeClipperConfig(raw);
  }
}

function lsSmoothDome(
  y0: number,
  y1: number,
  m0: number,
  m1: number,
  runLen: number,
  signPos: boolean,
  floorThresh: number,
  baseHi: number,
  budget: WorkBudget,
): Float64Array {
  const lSpan = runLen + 1;
  const ext = new Float64Array(runLen + 4);
  ext[0] = y0 - m0;
  ext[1] = y0;
  for (let k = 0; k < runLen; k++) {
    ext[2 + k] = y0 + ((y1 - y0) * (k + 1)) / lSpan;
  }
  ext[2 + runLen] = y1;
  ext[3 + runLen] = y1 + m1;

  const iters = Math.min(64, Math.max(16, runLen * 4));
  for (let iter = 0; iter < iters; iter++) {
    budget.charge(runLen);
    for (let idx = 2; idx < 2 + runLen; idx++) {
      let val =
        (4.0 * (ext[idx - 1] + ext[idx + 1]) -
          (ext[idx - 2] + ext[idx + 2])) /
        6.0;
      if (signPos) {
        val = Math.max(floorThresh, Math.min(baseHi, val));
      } else {
        val = Math.max(-baseHi, Math.min(-floorThresh, val));
      }
      ext[idx] = val;
    }
  }
  return ext.subarray(2, 2 + runLen);
}

/** Bounded cubic Hermite / Least-Squares De-Clipper (`AUD03`). */
export class DeClipper {
  private readonly _config: DeClipperConfig;
  private readonly _postGain: number;
  private _lastRepairedSamples = 0;

  constructor(config?: DeClipperConfig | DeClipperConfigOptions) {
    const cfg = DeClipperConfig.from(config);
    this._config = cfg;
    this._postGain = dbToLinearClamped(cfg.gainHeadroomDb);
  }

  /** Configured parameters. */
  config(): DeClipperConfig {
    return this._config;
  }

  /** Number of samples reconstructed during the last successful call. */
  lastRepairedSamples(): number {
    return this._lastRepairedSamples;
  }

  /** Return a copy for staged execution. */
  clone(): DeClipper {
    const copy = new DeClipper(this._config);
    copy._lastRepairedSamples = this._lastRepairedSamples;
    return copy;
  }

  /** Process a mono slice, returning a newly allocated de-clipped `Float64Array`. */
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
    const origClean = validateMutableMonoWithBudget(buf, "sample", budget);
    const n = origClean.length;
    if (n === 0) {
      this._lastRepairedSamples = 0;
      return;
    }

    const thresh = this._config.threshold;
    budget.charge(n);
    const staged = new Float64Array(origClean);
    let repaired = 0;
    let idx = 0;

    while (idx < n) {
      budget.charge(1);
      const s = staged[idx];
      if (Math.abs(s) < thresh) {
        idx += 1;
        continue;
      }
      const signPos = s >= 0.0;
      const start = idx;
      while (
        idx < n &&
        Math.abs(staged[idx]) >= thresh &&
        (staged[idx] >= 0.0) === signPos
      ) {
        budget.charge(1);
        idx += 1;
      }
      const end = idx;
      const runLen = end - start;
      if (runLen > this._config.maxClipRun || start === 0 || end >= n) {
        continue;
      }

      const y0 = origClean[start - 1];
      const y1 = origClean[end];
      const m0 =
        start >= 2 && Math.abs(origClean[start - 2]) < thresh
          ? y0 - origClean[start - 2]
          : 0.0;
      const m1 =
        end + 1 < n && Math.abs(origClean[end + 1]) < thresh
          ? origClean[end + 1] - y1
          : 0.0;

      const lSpan = runLen + 1;
      const maxDelta = 0.5 * lSpan * (Math.abs(m0) + Math.abs(m1));
      let runPeak = thresh;
      for (let j = start; j < end; j++) {
        const av = Math.abs(staged[j]);
        if (av > runPeak) runPeak = av;
      }
      const baseHi = Math.max(Math.abs(y0), Math.abs(y1), runPeak) + maxDelta;

      if (this._config.method === "ls") {
        const dome = lsSmoothDome(
          y0,
          y1,
          m0,
          m1,
          runLen,
          signPos,
          thresh,
          baseHi,
          budget,
        );
        for (let k = 0; k < runLen; k++) {
          staged[start + k] = dome[k];
          repaired += 1;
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
          const raw =
            h00 * y0 + h10 * (lSpan * m0) + h01 * y1 + h11 * (lSpan * m1);
          const orig = staged[start + k];
          let constrained: number;
          if (signPos) {
            const floor = m0 > 0.0 && m1 < 0.0 ? orig : -baseHi;
            constrained = Math.max(floor, Math.min(baseHi, raw));
          } else {
            const ceil = m0 < 0.0 && m1 > 0.0 ? orig : baseHi;
            constrained = Math.max(-baseHi, Math.min(ceil, raw));
          }
          staged[start + k] = constrained;
          repaired += 1;
        }
      }
    }

    const applyGain = Math.abs(this._postGain - 1.0) > 1.0e-15;
    budget.charge(n);
    const finalOut = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      const v = applyGain ? staged[i] * this._postGain : staged[i];
      finalOut[i] = finishOutputSample(flushDenormalUnchecked(v));
    }

    writeBackInplace(buf, finalOut);
    this._lastRepairedSamples = repaired;
  }
}
