/**
 * §6. Sample-Accurate Parameter Automation Curves
 *
 * Breakpoints are stored in monotonic non-decreasing integer sample order up
 * to `MAX_AUTOMATION_POINTS` (`65,536`) per `AutomationLane`. Supported segment
 * interpolation curves:
 *
 * - `Step`: sample-and-hold on `[p0.samplePos, p1.samplePos)`.
 * - `Linear`: exact normalized ramp between endpoints.
 * - `Exponential`: safe-clamped zero-crossing-safe normalized exponential shape
 *   `(exp(k * u) - 1) / (exp(k) - 1)` (`k` finite, clamped to `[-20.0, 20.0]`).
 * - `Logarithmic`: safe-clamped zero-crossing-safe normalized logarithmic shape
 *   `ln(1 + k * u) / ln(1 + k)` (`k >= 0.0`, clamped to `[0.0, 100.0]`).
 * - `CubicBezier`: `(x1, y1, x2, y2)` in `[0.0, 1.0]^4`, solving `x(t) = u`
 *   iteratively via Newton-Raphson with bracketed bisection fallback capped at
 *   `MAX_BEZIER_ITERATIONS` (`64`, **CWE-835**).
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  AllocTracker,
  MAX_AUTOMATION_POINTS,
  MAX_AUTOMATION_VALUE,
  MAX_BEZIER_ITERATIONS,
  MAX_RENDER_BLOCK_FRAMES,
  RoutingError,
  U64_MAX,
  assertAllocTracker,
  assertPlainRecord,
  canonicalizeF64,
  checkedAllocBytes,
  copyDenseArray,
  flushFtzF64,
  readOwnProp,
  safeFormatValue,
  validateDenseArrayHeader,
  validateFiniteF64,
  validateMutableSampleBuffer,
  validateMutableSampleBufferHeader,
  validateNonNegSafeInt,
  validateU64OrSafeInt,
} from "./error.js";
import { validateAutomationSegmentU64 } from "./warrant_ops.js";

const EXP_CLAMP_MAX = 20.0;
const LOG_CLAMP_MAX = 100.0;
const CURVE_EPS = 1.0e-6;
const BEZIER_TOLERANCE = 1.0e-12;
const AUTOMATION_POINT_BYTES = 48;

/** Supported automation curve kinds. */
export type AutomationCurveKind =
  | "Step"
  | "Linear"
  | "Exponential"
  | "Logarithmic"
  | "CubicBezier";

const VALID_CURVE_KINDS = new Set<string>([
  "Step",
  "Linear",
  "Exponential",
  "Logarithmic",
  "CubicBezier",
]);

const validAutomationCurves = new WeakSet<AutomationCurve>();
const validAutomationPoints = new WeakSet<AutomationPoint>();
const validAutomationLanes = new WeakSet<AutomationLane>();

function validateUnitCoord(field: string, value: unknown): number {
  const raw = validateFiniteF64(field, value);
  if (raw < 0.0 || raw > 1.0) {
    throw RoutingError.invalidParameter(
      field,
      `Bezier coordinate must lie in [0.0, 1.0], got ${safeFormatValue(value)}`,
    );
  }
  return flushFtzF64(raw, field);
}

/** Optional configuration for `AutomationCurve` constructor. */
export interface AutomationCurveParams {
  readonly kind?: AutomationCurveKind;
  readonly steepness?: number;
  readonly x1?: number;
  readonly y1?: number;
  readonly x2?: number;
  readonly y2?: number;
}

/** Interpolation curve applied from an `AutomationPoint` to its successor. */
export class AutomationCurve {
  readonly kind: AutomationCurveKind;
  readonly steepness: number;
  readonly x1: number;
  readonly y1: number;
  readonly x2: number;
  readonly y2: number;

  static readonly Step: AutomationCurve = new AutomationCurve({ kind: "Step" });
  static readonly Linear: AutomationCurve = new AutomationCurve({
    kind: "Linear",
  });

  constructor(params: AutomationCurveParams = {}) {
    const rec = assertPlainRecord(params, "params");
    const rawKind = readOwnProp(rec, "kind");
    const kind = rawKind === undefined ? "Linear" : rawKind;
    if (typeof kind !== "string" || !VALID_CURVE_KINDS.has(kind)) {
      throw RoutingError.invalidParameter(
        "kind",
        `unsupported curve kind ${safeFormatValue(kind)}`,
      );
    }
    this.kind = kind as AutomationCurveKind;

    const rawSteepness = readOwnProp(rec, "steepness");
    const rawX1 = readOwnProp(rec, "x1");
    const rawY1 = readOwnProp(rec, "y1");
    const rawX2 = readOwnProp(rec, "x2");
    const rawY2 = readOwnProp(rec, "y2");

    const steepnessInput = rawSteepness === undefined ? 0.0 : rawSteepness;
    const x1Input = rawX1 === undefined ? 0.0 : rawX1;
    const y1Input = rawY1 === undefined ? 0.0 : rawY1;
    const x2Input = rawX2 === undefined ? 0.0 : rawX2;
    const y2Input = rawY2 === undefined ? 0.0 : rawY2;

    let st = flushFtzF64(steepnessInput, "steepness");
    let cx1 = flushFtzF64(x1Input, "x1");
    let cy1 = flushFtzF64(y1Input, "y1");
    let cx2 = flushFtzF64(x2Input, "x2");
    let cy2 = flushFtzF64(y2Input, "y2");

    if (kind === "Exponential") {
      st = flushFtzF64(
        Math.max(-EXP_CLAMP_MAX, Math.min(EXP_CLAMP_MAX, st)),
        "steepness",
      );
    } else if (kind === "Logarithmic") {
      const rawSt = validateFiniteF64("steepness", steepnessInput);
      if (rawSt < 0.0) {
        throw RoutingError.invalidParameter(
          "steepness",
          `logarithmic steepness must be >= 0.0, got ${rawSt}`,
        );
      }
      st = flushFtzF64(Math.min(rawSt, LOG_CLAMP_MAX), "steepness");
    } else if (kind === "CubicBezier") {
      cx1 = validateUnitCoord("x1", x1Input);
      cy1 = validateUnitCoord("y1", y1Input);
      cx2 = validateUnitCoord("x2", x2Input);
      cy2 = validateUnitCoord("y2", y2Input);
    }

    this.steepness = st;
    this.x1 = cx1;
    this.y1 = cy1;
    this.x2 = cx2;
    this.y2 = cy2;
    validAutomationCurves.add(this);
    Object.freeze(this);
  }

  /** Return a step (sample-and-hold) curve. */
  static step(): AutomationCurve {
    return AutomationCurve.Step;
  }

  /** Return a linear ramp curve. */
  static linear(): AutomationCurve {
    return AutomationCurve.Linear;
  }

  /** Construct an exponential curve (`steepness` clamped to `[-20, 20]`). */
  static exponential(steepness: number): AutomationCurve {
    return new AutomationCurve({ kind: "Exponential", steepness });
  }

  /** Construct an exponential curve (PascalCase alias). */
  static Exponential(steepness: number): AutomationCurve {
    return AutomationCurve.exponential(steepness);
  }

  /** Construct a logarithmic curve (`steepness` in `[0, 100]`). */
  static logarithmic(steepness: number): AutomationCurve {
    return new AutomationCurve({ kind: "Logarithmic", steepness });
  }

  /** Construct a logarithmic curve (PascalCase alias). */
  static Logarithmic(steepness: number): AutomationCurve {
    return AutomationCurve.logarithmic(steepness);
  }

  /** Construct a cubic Bezier easing curve with coordinates in `[0.0, 1.0]`. */
  static cubicBezier(
    x1: number,
    y1: number,
    x2: number,
    y2: number,
  ): AutomationCurve {
    return new AutomationCurve({ kind: "CubicBezier", x1, y1, x2, y2 });
  }

  /** Construct a cubic Bezier easing curve (PascalCase alias). */
  static CubicBezier(
    x1: number,
    y1: number,
    x2: number,
    y2: number,
  ): AutomationCurve {
    return AutomationCurve.cubicBezier(x1, y1, x2, y2);
  }

  /** Validate and canonicalize curve parameters (**CWE-20**). */
  validated(): AutomationCurve {
    return new AutomationCurve({
      kind: this.kind,
      steepness: this.steepness,
      x1: this.x1,
      y1: this.y1,
      x2: this.x2,
      y2: this.y2,
    });
  }
}

/** Validate that `value` is a genuine `AutomationCurve` via `instanceof` + `WeakSet`. */
export function assertAutomationCurve(value: unknown): AutomationCurve {
  if (!(value instanceof AutomationCurve) || !validAutomationCurves.has(value)) {
    throw RoutingError.invalidParameter(
      "curve",
      `expected AutomationCurve, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Single validated breakpoint inside an `AutomationLane`. */
export class AutomationPoint {
  readonly samplePos: number;
  readonly value: number;
  readonly curve: AutomationCurve;

  constructor(
    samplePos: number,
    value: number,
    curve: AutomationCurve = AutomationCurve.Linear,
  ) {
    this.samplePos = validateNonNegSafeInt("sample_pos", samplePos);
    this.value = canonicalizeF64("value", value, MAX_AUTOMATION_VALUE);
    this.curve = assertAutomationCurve(curve).validated();
    validAutomationPoints.add(this);
    Object.freeze(this);
  }

  /** Construct and validate a new `AutomationPoint`. */
  static new(
    samplePos: number,
    value: number,
    curve: AutomationCurve = AutomationCurve.Linear,
  ): AutomationPoint {
    return new AutomationPoint(samplePos, value, curve);
  }
}

/** Validate that `value` is a genuine `AutomationPoint` via `instanceof` + `WeakSet`. */
export function assertAutomationPoint(value: unknown): AutomationPoint {
  if (!(value instanceof AutomationPoint) || !validAutomationPoints.has(value)) {
    throw RoutingError.invalidParameter(
      "point",
      `expected AutomationPoint, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Bounded iterative Newton-Raphson + bracketed bisection solver for cubic Bezier
 * `x(t) = u` over `t in [0.0, 1.0]`, capped at `MAX_BEZIER_ITERATIONS` (`64`, **CWE-835**).
 */
function solveCubicBezierBudgeted(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  u: number,
  budget?: WorkBudget,
): number {
  let lo = 0.0;
  let hi = 1.0;
  let t = Math.max(0.0, Math.min(1.0, u));

  for (let iter = 0; iter < MAX_BEZIER_ITERATIONS; iter++) {
    if (budget !== undefined) {
      budget.charge(1);
    }
    const omt = 1.0 - t;
    const omt2 = omt * omt;
    const t2 = t * t;
    const x = 3.0 * omt2 * t * x1 + 3.0 * omt * t2 * x2 + t2 * t;
    const err = x - u;
    if (Math.abs(err) <= BEZIER_TOLERANCE) {
      break;
    }
    if (err < 0.0) {
      lo = t;
    } else {
      hi = t;
    }
    const dx =
      3.0 * omt2 * x1 + 6.0 * omt * t * (x2 - x1) + 3.0 * t2 * (1.0 - x2);
    if (Math.abs(dx) > BEZIER_TOLERANCE) {
      const newton = t - err / dx;
      if (Number.isFinite(newton) && newton > lo && newton < hi) {
        t = newton;
      } else {
        t = 0.5 * (lo + hi);
      }
    } else {
      t = 0.5 * (lo + hi);
    }
  }

  const omt = 1.0 - t;
  const y = 3.0 * omt * omt * t * y1 + 3.0 * omt * t * t * y2 + t * t * t;
  return Math.max(0.0, Math.min(1.0, y));
}

function interpolateSegmentBudgeted(
  v0: number,
  v1: number,
  u: number,
  curve: AutomationCurve,
  budget?: WorkBudget,
): number {
  if (budget !== undefined) {
    budget.charge(1);
  }
  const cV0 = canonicalizeF64("v0", v0, MAX_AUTOMATION_VALUE);
  const cV1 = canonicalizeF64("v1", v1, MAX_AUTOMATION_VALUE);
  const cCurve = assertAutomationCurve(curve).validated();
  const fu = validateFiniteF64("u", u);
  const uClamped = Math.max(0.0, Math.min(1.0, fu));

  if (uClamped === 0.0) {
    return cV0;
  }
  if (uClamped === 1.0 && cCurve.kind !== "Step") {
    return cV1;
  }

  let w: number;
  if (cCurve.kind === "Step") {
    return cV0;
  } else if (cCurve.kind === "Linear") {
    w = uClamped;
  } else if (cCurve.kind === "Exponential") {
    const k = cCurve.steepness;
    if (Math.abs(k) < CURVE_EPS) {
      w = uClamped;
    } else {
      const denom = Math.expm1(k);
      if (Math.abs(denom) < 1.0e-15 || !Number.isFinite(denom)) {
        w = uClamped;
      } else {
        w = Math.max(0.0, Math.min(1.0, Math.expm1(k * uClamped) / denom));
      }
    }
  } else if (cCurve.kind === "Logarithmic") {
    const k = cCurve.steepness;
    if (k < CURVE_EPS) {
      w = uClamped;
    } else {
      const denom = Math.log1p(k);
      if (Math.abs(denom) < 1.0e-15 || !Number.isFinite(denom)) {
        w = uClamped;
      } else {
        w = Math.max(0.0, Math.min(1.0, Math.log1p(k * uClamped) / denom));
      }
    }
  } else {
    w = solveCubicBezierBudgeted(
      cCurve.x1,
      cCurve.y1,
      cCurve.x2,
      cCurve.y2,
      uClamped,
      budget,
    );
  }

  const interpolated = cV0 + (cV1 - cV0) * w;
  const lo = Math.min(cV0, cV1);
  const hi = Math.max(cV0, cV1);
  return flushFtzF64(Math.max(lo, Math.min(hi, interpolated)));
}

/** Evaluate normalized `[0.0, 1.0]` curve weight and interpolate `[v0, v1]`. */
export function interpolateSegment(
  v0: number,
  v1: number,
  u: number,
  curve: AutomationCurve,
): number {
  return interpolateSegmentBudgeted(v0, v1, u, curve);
}

function partitionPointLe(
  points: readonly AutomationPoint[],
  samplePos: bigint,
): number {
  let lo = 0;
  let hi = points.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (BigInt(points[mid].samplePos) <= samplePos) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

function partitionPointLt(
  points: readonly AutomationPoint[],
  samplePos: bigint,
): number {
  let lo = 0;
  let hi = points.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (BigInt(points[mid].samplePos) < samplePos) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

function bitLengthPositive(n: number): number {
  let bits = 0;
  let v = n;
  while (v > 0) {
    bits += 1;
    v = v >> 1;
  }
  return Math.max(bits, 1);
}

/**
 * Sample-accurate parameter automation lane bounded by `MAX_AUTOMATION_POINTS`
 * and `MAX_ALLOC_BYTES`.
 */
export class AutomationLane {
  readonly #defaultValue: number;
  readonly #points: AutomationPoint[] = [];
  #bezierCount = 0;
  #allocatedBytes = 0;

  constructor(defaultValue = 0.0) {
    this.#defaultValue = canonicalizeF64(
      "default_value",
      defaultValue,
      MAX_AUTOMATION_VALUE,
    );
    validAutomationLanes.add(this);
  }

  /** Create an empty `AutomationLane` evaluating to `defaultValue`. */
  static new(defaultValue = 0.0): AutomationLane {
    return new AutomationLane(defaultValue);
  }

  /** Construct an `AutomationLane` from monotonic breakpoints while charging `budget`. */
  static fromPoints(
    defaultValue: number,
    points: readonly AutomationPoint[],
    budget?: WorkBudget,
  ): AutomationLane {
    return AutomationLane.#buildFromPoints(defaultValue, points, budget);
  }

  /** Construct a tracked `AutomationLane` from monotonic breakpoints. */
  static fromPointsTracked(
    defaultValue: number,
    points: readonly AutomationPoint[],
    budget: WorkBudget | undefined,
    alloc: AllocTracker,
  ): AutomationLane {
    assertAllocTracker(alloc);
    return AutomationLane.#buildFromPoints(defaultValue, points, budget, alloc);
  }

  static #buildFromPoints(
    defaultValue: number,
    points: readonly AutomationPoint[],
    budget?: WorkBudget,
    alloc?: AllocTracker,
  ): AutomationLane {
    const b = resolveWorkBudget(budget);
    const dv = canonicalizeF64(
      "default_value",
      defaultValue,
      MAX_AUTOMATION_VALUE,
    );
    const ptsLen = validateDenseArrayHeader(
      points,
      "points",
      MAX_AUTOMATION_POINTS,
      "MAX_AUTOMATION_POINTS",
    );
    const byteCount = checkedAllocBytes(
      ptsLen,
      AUTOMATION_POINT_BYTES,
      "automation points",
    );
    const needed = Math.max(ptsLen, 1);
    b.checkAvailable(needed);
    if (alloc !== undefined) {
      alloc.checkReserve(byteCount);
    }
    const ptsSeq = copyDenseArray(
      points,
      "points",
      MAX_AUTOMATION_POINTS,
      "MAX_AUTOMATION_POINTS",
    );
    if (ptsSeq.length !== ptsLen) {
      throw RoutingError.invalidParameter(
        "points",
        "points length changed during validation",
      );
    }

    const lane = new AutomationLane(dv);
    if (ptsSeq.length === 0) {
      b.charge(1);
      return lane;
    }

    let prevSample: number | undefined = undefined;
    let bezierCount = 0;
    for (let idx = 0; idx < ptsSeq.length; idx++) {
      b.charge(1);
      const rawP = assertAutomationPoint(ptsSeq[idx]);
      const cp = new AutomationPoint(rawP.samplePos, rawP.value, rawP.curve);
      if (prevSample !== undefined && cp.samplePos < prevSample) {
        throw RoutingError.invalidParameter(
          "sample_pos",
          `non-monotonic sample position at index ${idx}: ${cp.samplePos} < ${prevSample}`,
        );
      }
      if (cp.curve.kind === "CubicBezier") {
        bezierCount += 1;
      }
      prevSample = cp.samplePos;
      lane.#points.push(cp);
    }

    if (alloc !== undefined) {
      alloc.reserve(byteCount);
    }
    lane.#bezierCount = bezierCount;
    lane.#allocatedBytes = byteCount;
    return lane;
  }

  /** Default value emitted when the lane contains zero breakpoints. */
  defaultValue(): number {
    return this.#defaultValue;
  }

  /** Validated breakpoints in monotonic non-decreasing sample order. */
  points(): readonly AutomationPoint[] {
    return Object.freeze([...this.#points]);
  }

  /** Tracked heap bytes currently used by stored breakpoints. */
  allocatedBytes(): number {
    return this.#allocatedBytes;
  }

  /** Append one validated breakpoint atomically. */
  addPoint(point: AutomationPoint): void {
    this.#addPointInner(point);
  }

  /** Append one validated breakpoint atomically while updating `alloc`. */
  addPointTracked(point: AutomationPoint, alloc: AllocTracker): void {
    assertAllocTracker(alloc);
    this.#addPointInner(point, alloc);
  }

  #addPointInner(point: AutomationPoint, alloc?: AllocTracker): void {
    if (this.#points.length >= MAX_AUTOMATION_POINTS) {
      throw RoutingError.limitExceeded(
        "MAX_AUTOMATION_POINTS",
        this.#points.length + 1,
        MAX_AUTOMATION_POINTS,
      );
    }
    const rawP = assertAutomationPoint(point);
    const cp = new AutomationPoint(rawP.samplePos, rawP.value, rawP.curve);
    if (this.#points.length > 0) {
      const last = this.#points[this.#points.length - 1];
      if (cp.samplePos < last.samplePos) {
        throw RoutingError.invalidParameter(
          "sample_pos",
          `non-monotonic sample position ${cp.samplePos} < ${last.samplePos}`,
        );
      }
    }
    const nextBytes = checkedAllocBytes(
      this.#points.length + 1,
      AUTOMATION_POINT_BYTES,
      "automation points",
    );
    const delta = Math.max(0, nextBytes - this.#allocatedBytes);
    if (alloc !== undefined) {
      alloc.reserve(delta);
    }
    if (cp.curve.kind === "CubicBezier") {
      this.#bezierCount += 1;
    }
    this.#points.push(cp);
    this.#allocatedBytes = nextBytes;
  }

  /** Clear all breakpoints without modifying external `AllocTracker`. */
  clear(): void {
    this.#points.length = 0;
    this.#bezierCount = 0;
    this.#allocatedBytes = 0;
  }

  /** Release tracked allocation bytes and clear breakpoints. */
  releaseTracked(alloc: AllocTracker): void {
    assertAllocTracker(alloc);
    alloc.release(this.#allocatedBytes);
    this.clear();
  }

  /**
   * Evaluate the lane at exact integer `samplePos`, charging binary-search
   * steps and actual `CubicBezier` solver iterations to `budget`.
   */
  evaluateAt(samplePos: number | bigint, budget?: WorkBudget): number {
    const b = resolveWorkBudget(budget);
    const pos = validateU64OrSafeInt("sample_pos", samplePos);
    if (this.#points.length === 0) {
      b.checkAvailable(1);
      b.charge(1);
      return this.#defaultValue;
    }
    const searchCost = bitLengthPositive(this.#points.length);
    b.checkAvailable(searchCost);
    b.charge(searchCost);

    const segIdx = partitionPointLe(this.#points, pos);
    return this.#evalWithSegIdx(pos, segIdx, b);
  }

  /**
   * Fill `out` over `[startSample, startSample + out.length)`.
   *
   * Validates `out.length <= MAX_RENDER_BLOCK_FRAMES`, checked `U64` end sample,
   * and upfront `WorkBudget` before staging output; leaves `out` completely
   * untouched on any error.
   */
  evaluateRange(
    startSample: number | bigint,
    out: number[] | Float64Array,
    budget?: WorkBudget,
  ): void {
    const b = resolveWorkBudget(budget);
    const start = validateU64OrSafeInt("start_sample", startSample);
    const nFrames = validateMutableSampleBufferHeader(
      out,
      "out",
      MAX_RENDER_BLOCK_FRAMES,
      "MAX_RENDER_BLOCK_FRAMES",
    );
    const endSample = start + BigInt(nFrames);
    if (endSample > U64_MAX) {
      throw RoutingError.arithmeticOverflow(
        "automation evaluate_range end sample",
      );
    }

    if (nFrames === 0) {
      b.checkAvailable(1);
      b.charge(1);
      return;
    }

    if (this.#points.length === 0) {
      b.checkAvailable(nFrames);
      const outBuf = validateMutableSampleBuffer(
        out,
        "out",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      if (outBuf.length !== nFrames) {
        throw RoutingError.invalidParameter(
          "out",
          "output buffer length changed during validation",
        );
      }
      b.charge(nFrames);
      const dv = this.#defaultValue;
      for (let i = 0; i < nFrames; i++) {
        outBuf[i] = dv;
      }
      return;
    }

    const searchCost = bitLengthPositive(this.#points.length);
    const minNeeded = searchCost * 2 + nFrames;
    b.checkAvailable(minNeeded);
    const outBuf = validateMutableSampleBuffer(
      out,
      "out",
      MAX_RENDER_BLOCK_FRAMES,
      "MAX_RENDER_BLOCK_FRAMES",
    );
    if (outBuf.length !== nFrames) {
      throw RoutingError.invalidParameter(
        "out",
        "output buffer length changed during validation",
      );
    }

    b.charge(searchCost);
    let segIdx = partitionPointLe(this.#points, start);
    b.charge(searchCost);
    const endSegIdx = partitionPointLt(this.#points, endSample);
    const segAdvances = Math.max(0, endSegIdx - segIdx);

    const perSampleWorst =
      this.#bezierCount > 0 ? 1 + MAX_BEZIER_ITERATIONS : 1;
    const remainingWorst = nFrames * perSampleWorst + segAdvances;
    b.checkAvailable(remainingWorst);

    const staged = new Float64Array(nFrames);
    const pts = this.#points;
    const numPts = pts.length;
    for (let i = 0; i < nFrames; i++) {
      const sample = start + BigInt(i);
      while (segIdx < numPts && BigInt(pts[segIdx].samplePos) <= sample) {
        b.charge(1);
        segIdx += 1;
      }
      staged[i] = this.#evalWithSegIdx(sample, segIdx, b);
    }

    for (let i = 0; i < nFrames; i++) {
      outBuf[i] = staged[i];
    }
  }

  #evalWithSegIdx(
    samplePos: bigint,
    segIdx: number,
    budget?: WorkBudget,
  ): number {
    if (this.#points.length === 0) {
      if (budget !== undefined) {
        budget.charge(1);
      }
      return this.#defaultValue;
    }
    if (segIdx === 0) {
      if (budget !== undefined) {
        budget.charge(1);
      }
      return this.#points[0].value;
    }
    if (segIdx >= this.#points.length) {
      if (budget !== undefined) {
        budget.charge(1);
      }
      return this.#points[this.#points.length - 1].value;
    }
    const p0 = this.#points[segIdx - 1];
    const p1 = this.#points[segIdx];
    const span = validateAutomationSegmentU64(
      BigInt(p0.samplePos),
      BigInt(p1.samplePos),
      samplePos,
      BigInt(this.#points.length),
    );
    const u = Math.max(
      0.0,
      Math.min(1.0, Number(span.offset) / Number(span.segmentLen)),
    );
    return interpolateSegmentBudgeted(p0.value, p1.value, u, p0.curve, budget);
  }
}

/** Validate that `value` is a genuine `AutomationLane` via `instanceof` + `WeakSet`. */
export function assertAutomationLane(value: unknown): AutomationLane {
  if (!(value instanceof AutomationLane) || !validAutomationLanes.has(value)) {
    throw RoutingError.invalidParameter(
      "lane",
      `expected AutomationLane, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
