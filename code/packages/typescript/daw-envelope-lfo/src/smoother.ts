/**
 * @module smoother
 *
 * §1. Zipper-Free Parameter Smoothers with FTZ Subnormal Flushing (`DAW01`).
 *
 * Provides two real-time parameter interpolation primitives:
 * - `OnePoleSmoother`: exponential RC one-pole smoother governed by
 *   $$y[n] = \text{target} + \alpha \cdot (y[n-1] - \text{target}), \quad \alpha = \exp\!\left(\frac{-1}{\tau f_s}\right)$$
 *   with overflow-safe convex combination fallback when $|y[n-1] - \text{target}|$
 *   exceeds `Number.MAX_VALUE`, snapping cleanly to `target` within
 *   `SETTLE_EPSILON = 1e-12` and flushing subnormals via FTZ.
 * - `LinearRampSmoother`: sample-accurate fixed-duration linear ramp over
 *   $N = \text{round}(\tau f_s)$ samples with mid-ramp retiming support and
 *   zero-duration snap guard (**CWE-369**).
 */

import {
  durationToSamples,
  flushDenormalUnchecked,
  NonFiniteOutputError,
  validateFinite,
  validateFloat64Buffer,
  validateSampleRate,
  validateStageDuration,
} from "./error.js";

const SETTLE_EPSILON = 1.0e-12;

function computeOnePoleCoeff(sampleRateHz: number, timeSeconds: number): number {
  if (timeSeconds === 0.0) {
    return 0.0;
  }
  const samples = timeSeconds * sampleRateHz;
  if (samples <= 0.0 || !Number.isFinite(samples)) {
    return 0.0;
  }
  return flushDenormalUnchecked(Math.exp(-1.0 / samples));
}

function computeLinearRampStep(current: number, target: number, rampSamples: number): number {
  const n = rampSamples;
  const diff = target - current;
  let step: number;
  if (Number.isFinite(diff)) {
    step = diff / n;
  } else if (rampSamples >= 2) {
    step = target / n - current / n;
  } else {
    step = 0.0;
  }
  if (!Number.isFinite(step)) {
    throw new NonFiniteOutputError();
  }
  return step;
}

/**
 * Exponential one-pole parameter smoother (`y[n] = target + coeff * (y[n-1] - target)`).
 */
export class OnePoleSmoother {
  #sampleRateHz: number;
  #timeSeconds: number;
  #coeff: number;
  #current: number;
  #target: number;

  /**
   * Construct a `OnePoleSmoother` initialized at `initialValue`.
   */
  constructor(sampleRateHz: number, timeSeconds: number, initialValue: number) {
    const rate = validateSampleRate(sampleRateHz);
    const time = validateStageDuration("time_seconds", timeSeconds);
    const init = flushDenormalUnchecked(validateFinite("initial_value", initialValue));
    this.#sampleRateHz = rate;
    this.#timeSeconds = time;
    this.#coeff = computeOnePoleCoeff(rate, time);
    this.#current = init;
    this.#target = init;
  }

  /** Set a new target value without snapping `current` (unless `timeSeconds == 0`). */
  setTarget(target: number): void {
    const t = flushDenormalUnchecked(validateFinite("target", target));
    this.#target = t;
    if (this.#coeff === 0.0) {
      this.#current = t;
    }
  }

  /** Update the smoothing time constant in seconds. */
  setTime(timeSeconds: number): void {
    const time = validateStageDuration("time_seconds", timeSeconds);
    const coeff = computeOnePoleCoeff(this.#sampleRateHz, time);
    this.#timeSeconds = time;
    this.#coeff = coeff;
    if (coeff === 0.0) {
      this.#current = this.#target;
    }
  }

  /** Immediately snap both `current` and `target` to `value`. */
  reset(value: number): void {
    const v = flushDenormalUnchecked(validateFinite("value", value));
    this.#current = v;
    this.#target = v;
  }

  /** Current smoothed value. */
  current(): number {
    return this.#current;
  }

  /** Current target value. */
  target(): number {
    return this.#target;
  }

  /** Configured smoothing time constant in seconds. */
  timeSeconds(): number {
    return this.#timeSeconds;
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Whether `current` has converged within `1e-12` of `target`. */
  isSettled(): boolean {
    return Math.abs(this.#current - this.#target) <= SETTLE_EPSILON;
  }

  /** Advance by one sample and return the smoothed value. */
  nextSample(): number {
    if (this.#coeff === 0.0 || Math.abs(this.#current - this.#target) <= SETTLE_EPSILON) {
      this.#current = this.#target;
      return this.#current;
    }
    const rawDiff = this.#current - this.#target;
    let next: number;
    if (Number.isFinite(rawDiff)) {
      const diff = flushDenormalUnchecked(rawDiff);
      next = flushDenormalUnchecked(this.#target + this.#coeff * diff);
    } else {
      // Opposite-sign extreme floats (e.g. -MAX_VALUE to +MAX_VALUE):
      // evaluate convex combination directly to avoid difference overflow.
      next = flushDenormalUnchecked(
        (1.0 - this.#coeff) * this.#target + this.#coeff * this.#current,
      );
    }
    this.#current = next;
    return this.#current;
  }

  /** Fill `output` (`Float64Array`) with smoothed samples, bounded by `MAX_BLOCK_FRAMES`. */
  processBlock(output: Float64Array): void {
    const buf = validateFloat64Buffer(output, "output");
    for (let i = 0; i < buf.length; i++) {
      buf[i] = this.nextSample();
    }
  }
}

/**
 * Sample-accurate linear ramp parameter smoother.
 */
export class LinearRampSmoother {
  #sampleRateHz: number;
  #timeSeconds: number;
  #rampSamples: number;
  #remaining: number = 0;
  #current: number;
  #target: number;
  #step: number = 0.0;

  /**
   * Construct a `LinearRampSmoother` initialized at `initialValue`.
   */
  constructor(sampleRateHz: number, timeSeconds: number, initialValue: number) {
    const rate = validateSampleRate(sampleRateHz);
    const time = validateStageDuration("time_seconds", timeSeconds);
    const rampSamples = durationToSamples("time_seconds", time, rate);
    const init = flushDenormalUnchecked(validateFinite("initial_value", initialValue));
    this.#sampleRateHz = rate;
    this.#timeSeconds = time;
    this.#rampSamples = rampSamples;
    this.#current = init;
    this.#target = init;
  }

  /** Set a new target value, ramping linearly over `rampSamples` (or snapping if `0`). */
  setTarget(target: number): void {
    const t = flushDenormalUnchecked(validateFinite("target", target));
    if (this.#rampSamples === 0) {
      this.#target = t;
      this.#current = t;
      this.#remaining = 0;
      this.#step = 0.0;
      return;
    }
    const step = computeLinearRampStep(this.#current, t, this.#rampSamples);
    this.#target = t;
    this.#remaining = this.#rampSamples;
    this.#step = step;
  }

  /** Update the ramp duration in seconds, recomputing remaining step if mid-ramp. */
  setTime(timeSeconds: number): void {
    const time = validateStageDuration("time_seconds", timeSeconds);
    const rampSamples = durationToSamples("time_seconds", time, this.#sampleRateHz);
    if (rampSamples === 0) {
      this.#timeSeconds = time;
      this.#rampSamples = 0;
      this.#current = this.#target;
      this.#remaining = 0;
      this.#step = 0.0;
      return;
    }
    if (this.#remaining > 0) {
      const step = computeLinearRampStep(this.#current, this.#target, rampSamples);
      this.#remaining = rampSamples;
      this.#step = step;
    }
    this.#timeSeconds = time;
    this.#rampSamples = rampSamples;
  }

  /** Immediately snap both `current` and `target` to `value`. */
  reset(value: number): void {
    const v = flushDenormalUnchecked(validateFinite("value", value));
    this.#current = v;
    this.#target = v;
    this.#remaining = 0;
    this.#step = 0.0;
  }

  /** Current ramped value. */
  current(): number {
    return this.#current;
  }

  /** Current target value. */
  target(): number {
    return this.#target;
  }

  /** Configured ramp duration in seconds. */
  timeSeconds(): number {
    return this.#timeSeconds;
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Whether the ramp has finished (`remaining == 0`). */
  isSettled(): boolean {
    return this.#remaining === 0;
  }

  /** Advance by one sample and return the linearly interpolated value. */
  nextSample(): number {
    if (this.#remaining === 0) {
      return this.#current;
    }
    if (this.#remaining === 1) {
      this.#remaining = 0;
      this.#step = 0.0;
      this.#current = this.#target;
      return this.#current;
    }
    this.#remaining -= 1;
    this.#current = flushDenormalUnchecked(this.#current + this.#step);
    return this.#current;
  }

  /** Fill `output` (`Float64Array`) with linearly ramped samples, bounded by `MAX_BLOCK_FRAMES`. */
  processBlock(output: Float64Array): void {
    const buf = validateFloat64Buffer(output, "output");
    for (let i = 0; i < buf.length; i++) {
      buf[i] = this.nextSample();
    }
  }
}
