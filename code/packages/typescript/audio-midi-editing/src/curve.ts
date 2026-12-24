/**
 * Strictly iterative MPE/CC curve thinning (Ramer-Douglas-Peucker) and
 * bounded curve interpolation for `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * ## Security Discipline
 *
 * - **Zero Recursion (CWE-674)**: Uses an explicit array-backed segment stack.
 * - **Bounded Loops & Work (CWE-835 / CWE-400 / CWE-407)**: Enforces
 *   `steps < 2 * N` via `rdpStepBudgetNat` and charges every interior distance
 *   scan directly against `WorkBudget`, failing closed on `O(N^2)` staircases.
 * - **Zero Division Guard (CWE-369)**: Handles coincident or vertical endpoint
 *   ticks (`dx === 0`) via Euclidean point-to-point distance.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  ELEMENT_BYTES_BOOL,
  ELEMENT_BYTES_CURVE_POINT,
  ELEMENT_BYTES_INDEX_PAIR,
  ELEMENT_BYTES_U64,
  MAX_CURVE_POINTS,
  MAX_CURVE_VALUE,
  MAX_INTERP_POINTS,
  MidiEditError,
  SUBNORMAL_THRESHOLD,
  canonicalizeF64,
  readDenseElement,
  safeFormatValue,
  validateFiniteRange,
  validatePlainArrayLength,
  validateTick,
} from "./error.js";
import { rdpStepBudgetNat } from "./warrant_ops.js";

const validCurvePoints = new WeakSet<CurvePoint>();

/** A single tick-indexed control/MPE automation curve point. */
export class CurvePoint {
  readonly tick: number;
  readonly value: number;

  constructor(tick: number, value: number) {
    const t = validateTick("tick", tick);
    const v = validateFiniteRange(
      "value",
      value,
      -MAX_CURVE_VALUE,
      MAX_CURVE_VALUE,
    );
    this.tick = t;
    this.value = v;
    validCurvePoints.add(this);
    Object.freeze(this);
  }

  /** Construct and validate a `CurvePoint`. */
  static new(tick: number, value: number): CurvePoint {
    return new CurvePoint(tick, value);
  }
}

export function assertCurvePoint(value: unknown): CurvePoint {
  if (!(value instanceof CurvePoint) || !validCurvePoints.has(value)) {
    throw MidiEditError.invalidParameter(
      "point",
      `expected CurvePoint, got ${safeFormatValue(value)}`,
    );
  }
  return new CurvePoint(value.tick, value.value);
}

/** Interpolation kernel for resampling or evaluating MPE/CC curves. */
export enum CurveInterpolation {
  Linear = "Linear",
  Smoothstep = "Smoothstep",
  CubicCatmullRom = "CubicCatmullRom",
}

function validateCurvePoints(
  points: readonly CurvePoint[],
  strictlyIncreasing: boolean,
  budget: WorkBudget,
): CurvePoint[] {
  const len = validatePlainArrayLength(
    points,
    "points",
    MAX_CURVE_POINTS,
    "MAX_CURVE_POINTS",
  );
  if (len === 0) {
    throw MidiEditError.invalidParameter(
      "points",
      "curve must contain at least 1 point",
    );
  }
  budget.reserveOutput(len, ELEMENT_BYTES_CURVE_POINT, len);
  const out: CurvePoint[] = new Array(len);
  const arr = points as readonly unknown[];
  for (let idx = 0; idx < len; idx++) {
    const valid = assertCurvePoint(readDenseElement(arr, idx, "points"));
    if (idx > 0) {
      const prev = out[idx - 1].tick;
      if (strictlyIncreasing && valid.tick <= prev) {
        throw MidiEditError.invalidParameter(
          "points",
          `curve ticks must be strictly increasing at index ${idx}: ${valid.tick} <= ${prev}`,
        );
      }
      if (!strictlyIncreasing && valid.tick < prev) {
        throw MidiEditError.invalidParameter(
          "points",
          `curve ticks must be monotonic non-decreasing at index ${idx}: ${valid.tick} < ${prev}`,
        );
      }
    }
    out[idx] = valid;
  }
  return out;
}

function perpendicularDistance(
  p: CurvePoint,
  a: CurvePoint,
  b: CurvePoint,
): number {
  const dx = b.tick - a.tick;
  const dy = b.value - a.value;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= SUBNORMAL_THRESHOLD) {
    const px = Math.abs(p.tick - a.tick);
    const py = p.value - a.value;
    return Math.hypot(px, py);
  }
  const px = p.tick - a.tick;
  const py = p.value - a.value;
  const cross = Math.abs(dy * px - dx * py);
  return cross / Math.sqrt(lenSq);
}

/** Thin an MPE/CC curve using strictly iterative stack-based RDP. */
export function thinCurveRdp(
  points: readonly CurvePoint[],
  epsilon: number,
  budget?: WorkBudget,
): CurvePoint[] {
  const eps = validateFiniteRange("epsilon", epsilon, 0.0, MAX_CURVE_VALUE);
  const b = resolveWorkBudget(budget);
  const valid = validateCurvePoints(points, false, b);
  const n = valid.length;
  if (n <= 2) {
    return valid;
  }

  b.reserveOutput(n, ELEMENT_BYTES_BOOL, n);
  const keep = new Uint8Array(n);
  keep[0] = 1;
  keep[n - 1] = 1;

  b.reserveOutput(n, ELEMENT_BYTES_INDEX_PAIR, 0);
  const stack: [number, number][] = [[0, n - 1]];

  let steps = 0n;
  const nBig = BigInt(n);
  while (stack.length > 0) {
    const [lo, hi] = stack.pop()!;
    steps = rdpStepBudgetNat(nBig, steps, BigInt(stack.length));

    if (hi <= lo + 1) {
      continue;
    }
    const interior = hi - lo - 1;
    b.charge(interior);

    const ptA = valid[lo];
    const ptB = valid[hi];
    let bestIdx = lo + 1;
    let maxDist = -1.0;

    for (let idx = lo + 1; idx < hi; idx++) {
      const d = perpendicularDistance(valid[idx], ptA, ptB);
      if (d > maxDist) {
        maxDist = d;
        bestIdx = idx;
      }
    }

    if (maxDist > eps) {
      keep[bestIdx] = 1;
      if (stack.length + 2 > n) {
        throw MidiEditError.outOfBounds("RDP stack capacity exceeded");
      }
      stack.push([lo, bestIdx]);
      stack.push([bestIdx, hi]);
    }
  }

  let keptCount = 0;
  for (let i = 0; i < n; i++) {
    if (keep[i] === 1) keptCount++;
  }
  b.reserveOutput(keptCount, ELEMENT_BYTES_CURVE_POINT, keptCount);
  const out: CurvePoint[] = new Array(keptCount);
  let k = 0;
  for (let i = 0; i < n; i++) {
    if (keep[i] === 1) {
      out[k++] = valid[i];
    }
  }
  return out;
}

function bitLength32(n: number): number {
  return n <= 0 ? 0 : 32 - Math.clz32(n);
}

function bisectRight(ticks: readonly number[], x: number): number {
  let lo = 0;
  let hi = ticks.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (x < ticks[mid]) {
      hi = mid;
    } else {
      lo = mid + 1;
    }
  }
  return lo;
}

function interpolateValidatedCurve(
  valid: readonly CurvePoint[],
  sampleTicks: readonly number[],
  kind: CurveInterpolation,
  budget: WorkBudget,
): CurvePoint[] {
  if (
    kind !== CurveInterpolation.Linear &&
    kind !== CurveInterpolation.Smoothstep &&
    kind !== CurveInterpolation.CubicCatmullRom
  ) {
    throw MidiEditError.invalidParameter(
      "kind",
      `expected CurveInterpolation, got ${safeFormatValue(kind)}`,
    );
  }
  const tickLen = validatePlainArrayLength(
    sampleTicks,
    "sample_ticks",
    MAX_INTERP_POINTS,
    "MAX_INTERP_POINTS",
  );
  const n = valid.length;
  const logCost = bitLength32(n) + 1;
  const workCost = tickLen * logCost;
  budget.reserveOutput(tickLen, ELEMENT_BYTES_CURVE_POINT, workCost);

  const validTicks: number[] = new Array(n);
  for (let i = 0; i < n; i++) {
    validTicks[i] = valid[i].tick;
  }

  const out: CurvePoint[] = new Array(tickLen);
  const ticksArr = sampleTicks as readonly unknown[];
  for (let idx = 0; idx < tickLen; idx++) {
    const tick = validateTick(
      "sample_tick",
      readDenseElement(ticksArr, idx, "sample_ticks"),
    );
    let val: number;
    if (n === 1 || tick <= validTicks[0]) {
      val = valid[0].value;
    } else if (tick >= validTicks[n - 1]) {
      val = valid[n - 1].value;
    } else {
      const rightIdx = bisectRight(validTicks, tick);
      const i0 = Math.max(0, rightIdx - 1);
      const i1 = Math.min(rightIdx, n - 1);
      if (i0 === i1 || valid[i1].tick === valid[i0].tick) {
        val = valid[i0].value;
      } else {
        const span = valid[i1].tick - valid[i0].tick;
        const t = Math.max(0.0, Math.min(1.0, (tick - valid[i0].tick) / span));
        const y0 = valid[i0].value;
        const y1 = valid[i1].value;
        if (kind === CurveInterpolation.Linear) {
          val = y0 + (y1 - y0) * t;
        } else if (kind === CurveInterpolation.Smoothstep) {
          const s = t * t * (3.0 - 2.0 * t);
          val = y0 + (y1 - y0) * s;
        } else {
          const ym1 = valid[Math.max(0, i0 - 1)].value;
          const y2 = valid[Math.min(i1 + 1, n - 1)].value;
          const t2 = t * t;
          const t3 = t2 * t;
          val =
            0.5 *
            (2.0 * y0 +
              (-ym1 + y1) * t +
              (2.0 * ym1 - 5.0 * y0 + 4.0 * y1 - y2) * t2 +
              (-ym1 + 3.0 * y0 - 3.0 * y1 + y2) * t3);
        }
      }
    }
    const canon = canonicalizeF64("interpolated_value", val);
    const clamped = Math.max(-MAX_CURVE_VALUE, Math.min(MAX_CURVE_VALUE, canon));
    out[idx] = new CurvePoint(tick, clamped);
  }
  return out;
}

/** Evaluate a strictly-increasing curve at explicit `sampleTicks`. */
export function interpolateCurve(
  points: readonly CurvePoint[],
  sampleTicks: readonly number[],
  kind: CurveInterpolation,
  budget?: WorkBudget,
): CurvePoint[] {
  const b = resolveWorkBudget(budget);
  const valid = validateCurvePoints(points, true, b);
  return interpolateValidatedCurve(valid, sampleTicks, kind, b);
}

/** Uniformly resample a strictly-increasing curve every `stepTicks` (`>= 1`). */
export function resampleCurveUniform(
  points: readonly CurvePoint[],
  stepTicks: number,
  kind: CurveInterpolation,
  budget?: WorkBudget,
): CurvePoint[] {
  const st = validateTick("step_ticks", stepTicks);
  if (st === 0) {
    throw MidiEditError.zeroDivision("step_ticks");
  }
  const b = resolveWorkBudget(budget);
  const valid = validateCurvePoints(points, true, b);
  const first = valid[0].tick;
  const last = valid[valid.length - 1].tick;
  const span = last - first;
  const count = Math.floor(span / st) + 1;
  if (count > MAX_INTERP_POINTS) {
    throw MidiEditError.limitExceeded(
      "MAX_INTERP_POINTS",
      count,
      MAX_INTERP_POINTS,
    );
  }
  b.reserveOutput(count, ELEMENT_BYTES_U64, count);
  const ticks: number[] = new Array(count);
  for (let i = 0; i < count; i++) {
    ticks[i] = validateTick("resample_tick", first + i * st);
  }
  return interpolateValidatedCurve(valid, ticks, kind, b);
}
