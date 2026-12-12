/**
 * Sample-accurate parameter automation lanes (`DAW02`).
 *
 * Breakpoints are stored in monotonic non-decreasing timestamp order up to
 * `MAX_AUTOMATION_POINTS` (`65_536`). Segment interpolation supports:
 *
 * - `AutomationCurve.Step`: sample-and-hold until the next breakpoint.
 * - `AutomationCurve.Linear`: overflow-free linear interpolation.
 * - `AutomationCurve.Exponential`: smooth convex/concave exponential curve
 *   (`(exp(k·u) - 1) / (exp(k) - 1)` with `k = 4.0`) that handles signed values
 *   and zero crossings without division by zero.
 */

import { assertFloat64Array } from "./block.js";
import {
  clampNumber,
  flushDenormalUnchecked,
  InvalidInputError,
  LimitExceededError,
  MAX_AUTOMATION_POINTS,
  MAX_AUTOMATION_SECONDS,
  NonFiniteOutputError,
  NonMonotonicTimeError,
  OutOfRangeError,
  readOwnProperty,
  safeFormatValue,
  validateFinite,
  validateFrames,
  validateRawFinite,
  validateSampleRate,
} from "./error.js";

const EXP_CURVE_K = 4.0;

/** Interpolation law applied between an `AutomationPoint` and its successor. */
export enum AutomationCurve {
  /** Hold the starting value until the next breakpoint timestamp. */
  Step = "Step",
  /** Linear ramp between adjacent breakpoints. */
  Linear = "Linear",
  /** Exponential curve between adjacent breakpoints. */
  Exponential = "Exponential",
}

/** Single breakpoint in an `AutomationLane`. */
export interface AutomationPoint {
  /** Timestamp in seconds (`0.0 <= timeSeconds <= MAX_AUTOMATION_SECONDS`, finite). */
  readonly timeSeconds: number;
  /** Finite target parameter value at `timeSeconds`. */
  readonly value: number;
  /** Interpolation curve used for the segment starting at this point. */
  readonly curve: AutomationCurve;
}

function validateTimestamp(field: string, t: unknown): { raw: number; clean: number } {
  const raw = validateRawFinite(field, t);
  if (raw < 0.0 || raw > MAX_AUTOMATION_SECONDS) {
    throw new OutOfRangeError(field, `${raw} not in [0.0, ${MAX_AUTOMATION_SECONDS}]`);
  }
  return { raw, clean: flushDenormalUnchecked(raw) };
}

function validateCurve(curve: unknown): AutomationCurve {
  if (
    curve !== AutomationCurve.Step &&
    curve !== AutomationCurve.Linear &&
    curve !== AutomationCurve.Exponential
  ) {
    throw new InvalidInputError(`invalid AutomationCurve: ${safeFormatValue(curve)}`);
  }
  return curve;
}

function validatePoint(point: unknown): { rawTime: number; clean: AutomationPoint } {
  if (
    point === null ||
    point === undefined ||
    typeof point !== "object" ||
    Array.isArray(point) ||
    ArrayBuffer.isView(point)
  ) {
    throw new InvalidInputError(`automation point must be an object; got ${safeFormatValue(point)}`);
  }
  const ts = validateTimestamp("time_seconds", readOwnProperty(point, "timeSeconds"));
  const value = validateFinite("value", readOwnProperty(point, "value"));
  const curve = validateCurve(readOwnProperty(point, "curve"));
  return {
    rawTime: ts.raw,
    clean: Object.freeze({
      timeSeconds: ts.clean,
      value,
      curve,
    }),
  };
}

/**
 * Overflow-free segment interpolation over `u ∈ [0.0, 1.0]`.
 */
function interpolateSegment(v0: number, v1: number, u: number, curve: AutomationCurve): number {
  if (v0 === v1) {
    return flushDenormalUnchecked(v0);
  }
  let s: number;
  switch (curve) {
    case AutomationCurve.Step:
      s = u >= 1.0 ? 1.0 : 0.0;
      break;
    case AutomationCurve.Linear:
      s = u;
      break;
    case AutomationCurve.Exponential: {
      const denom = Math.expm1(EXP_CURVE_K);
      s = clampNumber(Math.expm1(EXP_CURVE_K * u) / denom, 0.0, 1.0);
      break;
    }
  }
  if (s === 0.0) {
    return flushDenormalUnchecked(v0);
  }
  if (s === 1.0) {
    return flushDenormalUnchecked(v1);
  }

  const diff = v1 - v0;
  // Convex combination avoids `(v1 - v0)` overflow for large opposite-sign values.
  const raw = Number.isFinite(diff) ? v0 + diff * s : (1.0 - s) * v0 + s * v1;
  if (!Number.isFinite(raw)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(raw);
}

/** Iterative binary search returning the first index `i` where `points[i].timeSeconds > t`. */
function partitionPoint(points: readonly AutomationPoint[], t: number): number {
  let lo = 0;
  let hi = points.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (points[mid].timeSeconds <= t) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

/** Sample-accurate parameter automation lane bounded by `MAX_AUTOMATION_POINTS`. */
export class AutomationLane {
  readonly #defaultValue: number;
  readonly #points: AutomationPoint[];
  #lastRawTime: number | null;

  /** Create an empty `AutomationLane` that evaluates to `defaultValue`. */
  constructor(defaultValue: number) {
    this.#defaultValue = validateFinite("default_value", defaultValue);
    this.#points = [];
    this.#lastRawTime = null;
  }

  /** Construct an `AutomationLane` from validated monotonic breakpoints. */
  static fromPoints(defaultValue: number, points: readonly AutomationPoint[]): AutomationLane {
    const lane = new AutomationLane(defaultValue);
    if (!Array.isArray(points)) {
      throw new InvalidInputError(
        `points must be an array of AutomationPoint; got ${safeFormatValue(points)}`
      );
    }
    if (points.length > MAX_AUTOMATION_POINTS) {
      throw new LimitExceededError("MAX_AUTOMATION_POINTS", points.length, MAX_AUTOMATION_POINTS);
    }
    let prevRaw: number | null = null;
    for (let idx = 0; idx < points.length; idx++) {
      const validated = validatePoint(points[idx]);
      if (prevRaw !== null && validated.rawTime < prevRaw) {
        throw new NonMonotonicTimeError(idx);
      }
      prevRaw = validated.rawTime;
      lane.#points.push(validated.clean);
    }
    lane.#lastRawTime = prevRaw;
    return lane;
  }

  /** Default value emitted when the lane has no breakpoints. */
  get defaultValue(): number {
    return this.#defaultValue;
  }

  /** Validated breakpoints in non-decreasing timestamp order (snapshot copy). */
  get points(): readonly AutomationPoint[] {
    return this.#points.slice();
  }

  /** Append a breakpoint, enforcing capacity, finiteness, and monotonic time. */
  addPoint(point: AutomationPoint): void {
    if (this.#points.length >= MAX_AUTOMATION_POINTS) {
      throw new LimitExceededError(
        "MAX_AUTOMATION_POINTS",
        this.#points.length + 1,
        MAX_AUTOMATION_POINTS
      );
    }
    const validated = validatePoint(point);
    if (this.#lastRawTime !== null && validated.rawTime < this.#lastRawTime) {
      throw new NonMonotonicTimeError(this.#points.length);
    }
    this.#lastRawTime = validated.rawTime;
    this.#points.push(validated.clean);
  }

  /**
   * Evaluate the automation lane at `timeSeconds`.
   *
   * - Before the first point, returns the first point's value.
   * - At or after the last point, returns the last point's value.
   * - Uses iterative binary search (`O(log N)`) and overflow-free segment interpolation.
   */
  valueAtTime(timeSeconds: number): number {
    const ts = validateTimestamp("time_seconds", timeSeconds);
    return this.#evaluateUnboundedUpper(ts.clean);
  }

  /**
   * Render a sample-accurate block of automation values starting at `startTimeSeconds`.
   *
   * Evaluates `t[i] = startTimeSeconds + i / sampleRateHz`.
   * Atomic: `out` is only mutated after every sample evaluates cleanly.
   */
  renderBlock(startTimeSeconds: number, sampleRateHz: number, out: Float64Array): void {
    const ts = validateTimestamp("start_time_seconds", startTimeSeconds);
    const sr = validateSampleRate(sampleRateHz);
    assertFloat64Array(out, "out");
    const frames = validateFrames(out.length);

    const rendered = new Float64Array(frames);
    const t0 = ts.clean;
    for (let i = 0; i < frames; i++) {
      const t = t0 + i / sr;
      if (!Number.isFinite(t)) {
        throw new NonFiniteOutputError();
      }
      rendered[i] = this.#evaluateUnboundedUpper(t);
    }
    out.set(rendered);
  }

  #evaluateUnboundedUpper(t: number): number {
    if (!Number.isFinite(t) || t < 0.0) {
      throw new NonFiniteOutputError();
    }
    if (this.#points.length === 0) {
      return this.#defaultValue;
    }
    if (t < this.#points[0].timeSeconds) {
      return this.#points[0].value;
    }
    const lastIdx = this.#points.length - 1;
    if (t >= this.#points[lastIdx].timeSeconds) {
      return this.#points[lastIdx].value;
    }

    // `idx` is the first point strictly after `t`; thus `idx >= 1`.
    const idx = partitionPoint(this.#points, t);
    const p0 = this.#points[idx - 1];
    const p1 = this.#points[idx];
    const dt = p1.timeSeconds - p0.timeSeconds;
    if (dt <= 0.0 || !Number.isFinite(dt)) {
      return p0.value;
    }
    const u = clampNumber((t - p0.timeSeconds) / dt, 0.0, 1.0);
    return interpolateSegment(p0.value, p1.value, u, p0.curve);
  }
}
