/**
 * Microtonal Ornament Curves: *Meend*, *Gamaka*, *Andolan*, *Kan-Swar* (`IND01`).
 *
 * Generates bounded, deterministic continuous pitch-bend (in cents relative to
 * base pitch) and expression curves (`CC74` slide/timbre and channel pressure)
 * with strict finite-float (`CWE-20`) and bounded-point (`CWE-400`) guarantees.
 */

import { VALID_CURVE_POINT_BRAND } from "./_internal.js";
import {
  CapacityExceededError,
  InvalidInputError,
  safeFormatValue,
  validateRange,
  validateSafeIntRange,
} from "./error.js";

/** Maximum number of points generated in any ornament curve (`CWE-400`). */
export const MAX_CURVE_POINTS = 65_536;

/** Maximum duration in seconds for a single ornament curve (`CWE-400`). */
export const MAX_ORNAMENT_DURATION_SECONDS = 60.0;

/** Maximum allowed pitch excursion in cents (`±4800` cents = `±4` octaves). */
export const MAX_ORNAMENT_CENTS = 4800.0;

/** Maximum modulation rate in Hertz for *Gamaka* and *Andolan*. */
export const MAX_MODULATION_RATE_HZ = 50.0;

/** Interpolation shape for *Meend* glides. */
export const MeendKind = Object.freeze({
  Linear: "Linear",
  SmoothCosine: "SmoothCosine",
  EasedQuadratic: "EasedQuadratic",
} as const);

export type MeendKind = (typeof MeendKind)[keyof typeof MeendKind];

const MEEND_EVAL_MAP = new Map<MeendKind, (u: number) => number>([
  [MeendKind.Linear, (u) => u],
  [MeendKind.SmoothCosine, (u) => 0.5 * (1.0 - Math.cos(Math.PI * u))],
  [MeendKind.EasedQuadratic, (u) => u * u],
]);

/** Immutable continuous sample on an ornament pitch/expression trajectory. */
export class CurvePoint {
  readonly #timeSeconds: number;
  readonly #pitchCents: number;
  readonly #timbreCc74: number;
  readonly #pressure: number;

  constructor(
    timeSeconds: number,
    pitchCents: number,
    timbreCc74: number,
    pressure: number,
  ) {
    this.#timeSeconds = validateRange(
      "time_seconds",
      timeSeconds,
      0.0,
      MAX_ORNAMENT_DURATION_SECONDS,
    );
    this.#pitchCents = validateRange(
      "pitch_cents",
      pitchCents,
      -MAX_ORNAMENT_CENTS,
      MAX_ORNAMENT_CENTS,
    );
    this.#timbreCc74 = validateSafeIntRange("timbre_cc74", timbreCc74, 0, 127);
    this.#pressure = validateSafeIntRange("pressure", pressure, 0, 127);
    VALID_CURVE_POINT_BRAND.add(this);
    Object.freeze(this);
  }

  get timeSeconds(): number {
    return this.#timeSeconds;
  }

  get pitchCents(): number {
    return this.#pitchCents;
  }

  get timbreCc74(): number {
    return this.#timbreCc74;
  }

  get pressure(): number {
    return this.#pressure;
  }

  equals(other: unknown): boolean {
    if (
      typeof other !== "object" ||
      other === null ||
      !(other instanceof CurvePoint) ||
      !VALID_CURVE_POINT_BRAND.has(other)
    ) {
      return false;
    }
    return (
      this.#timeSeconds === other.#timeSeconds &&
      this.#pitchCents === other.#pitchCents &&
      this.#timbreCc74 === other.#timbreCc74 &&
      this.#pressure === other.#pressure
    );
  }
}

function validateCurveCommon(durationSeconds: unknown, sampleCount: unknown): {
  duration: number;
  count: number;
} {
  if (
    typeof durationSeconds !== "number" ||
    !Number.isFinite(durationSeconds) ||
    durationSeconds <= 0.0 ||
    durationSeconds > MAX_ORNAMENT_DURATION_SECONDS
  ) {
    throw new InvalidInputError(
      `duration_seconds must be finite and in (0, ${MAX_ORNAMENT_DURATION_SECONDS}], got ${safeFormatValue(durationSeconds)}`,
    );
  }
  if (typeof sampleCount !== "number" || !Number.isSafeInteger(sampleCount) || sampleCount < 0) {
    throw new InvalidInputError(
      `sample_count must be a positive safe integer; got ${safeFormatValue(sampleCount)}`,
    );
  }
  if (sampleCount === 0) {
    throw new InvalidInputError("sample_count must be >= 1");
  }
  if (sampleCount > MAX_CURVE_POINTS) {
    throw new CapacityExceededError(
      `sample_count ${sampleCount} exceeds MAX_CURVE_POINTS (${MAX_CURVE_POINTS})`,
    );
  }
  return { duration: durationSeconds, count: sampleCount };
}

function validateCents(name: string, cents: unknown): number {
  return validateRange(name, cents, -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
}

function normalizedPhase(index: number, sampleCount: number): number {
  return sampleCount <= 1 ? 0.0 : index / (sampleCount - 1);
}

function clamp(v: number, lo: number, hi: number): number {
  return v < lo ? lo : v > hi ? hi : v;
}

function unitToMidi7(v: number): number {
  const clamped = clamp(v, 0.0, 1.0);
  const rounded = Math.round(clamped * 127.0);
  return rounded === 0 ? 0 : rounded;
}

/** Generate a continuous *Meend* (portamento glide) curve from `startCents` to `endCents`. */
export function generateMeendCurve(
  startCents: number,
  endCents: number,
  durationSeconds: number,
  sampleCount: number,
  kind: MeendKind,
): CurvePoint[] {
  const sCents = validateCents("start_cents", startCents);
  const eCents = validateCents("end_cents", endCents);
  const { duration, count } = validateCurveCommon(durationSeconds, sampleCount);
  const evalFn = MEEND_EVAL_MAP.get(kind);
  if (evalFn === undefined) {
    throw new InvalidInputError(`invalid MeendKind: ${safeFormatValue(kind)}`);
  }

  const out: CurvePoint[] = [];
  for (let i = 0; i < count; i++) {
    const u = normalizedPhase(i, count);
    const alpha = evalFn(u);
    const pitchCents = clamp(
      sCents + (eCents - sCents) * alpha,
      -MAX_ORNAMENT_CENTS,
      MAX_ORNAMENT_CENTS,
    );
    const timbreCc74 = unitToMidi7(0.25 + 0.5 * alpha);
    const pressure = unitToMidi7(0.5 + 0.35 * Math.sin(Math.PI * u));
    out.push(new CurvePoint(u * duration, pitchCents, timbreCc74, pressure));
  }
  return out;
}

/** Generate a *Gamaka* (*Kampita*) periodic pitch oscillation around `centerCents`. */
export function generateGamakaCurve(
  centerCents: number,
  depthCents: number,
  rateHz: number,
  durationSeconds: number,
  sampleCount: number,
): CurvePoint[] {
  const center = validateCents("center_cents", centerCents);
  const depth = validateRange("depth_cents", depthCents, 0.0, 1200.0);
  const rate = validateRange("rate_hz", rateHz, 0.0, MAX_MODULATION_RATE_HZ);
  const { duration, count } = validateCurveCommon(durationSeconds, sampleCount);

  const out: CurvePoint[] = [];
  for (let i = 0; i < count; i++) {
    const u = normalizedPhase(i, count);
    const t = u * duration;
    const env = Math.sin(Math.PI * u);
    const lfo = Math.sin(2.0 * Math.PI * rate * t);
    const pitchCents = clamp(
      center + depth * env * lfo,
      -MAX_ORNAMENT_CENTS,
      MAX_ORNAMENT_CENTS,
    );
    const timbreCc74 = unitToMidi7(0.5 + 0.35 * lfo);
    const pressure = unitToMidi7(0.45 + 0.45 * env);
    out.push(new CurvePoint(t, pitchCents, timbreCc74, pressure));
  }
  return out;
}

/** Generate an *Andolan* (slow, gentle microtonal vibrato) curve around `centerCents`. */
export function generateAndolanCurve(
  centerCents: number,
  depthCents: number,
  rateHz: number,
  durationSeconds: number,
  sampleCount: number,
): CurvePoint[] {
  const center = validateCents("center_cents", centerCents);
  const depth = validateRange("andolan depth_cents", depthCents, 0.0, 200.0);
  const rate = validateRange("andolan rate_hz", rateHz, 0.0, 10.0);
  const { duration, count } = validateCurveCommon(durationSeconds, sampleCount);

  const out: CurvePoint[] = [];
  for (let i = 0; i < count; i++) {
    const u = normalizedPhase(i, count);
    const t = u * duration;
    const wave = 0.5 * (1.0 - Math.cos(2.0 * Math.PI * rate * t));
    const pitchCents = clamp(
      center + depth * wave,
      -MAX_ORNAMENT_CENTS,
      MAX_ORNAMENT_CENTS,
    );
    const timbreCc74 = unitToMidi7(0.4 + 0.3 * wave);
    const pressure = unitToMidi7(0.55 + 0.25 * wave);
    out.push(new CurvePoint(t, pitchCents, timbreCc74, pressure));
  }
  return out;
}

/** Generate a *Kan-Swar* (grace-note deflection) curve settling onto `mainCents`. */
export function generateKanSwarCurve(
  graceCents: number,
  mainCents: number,
  graceFraction: number,
  durationSeconds: number,
  sampleCount: number,
): CurvePoint[] {
  const grace = validateCents("grace_cents", graceCents);
  const main = validateCents("main_cents", mainCents);
  const frac = validateRange("grace_fraction", graceFraction, 0.01, 0.5);
  const { duration, count } = validateCurveCommon(durationSeconds, sampleCount);

  const out: CurvePoint[] = [];
  for (let i = 0; i < count; i++) {
    const u = normalizedPhase(i, count);
    let pitchCents: number;
    if (u < frac) {
      const local = u / frac;
      const blend = 0.5 * (1.0 - Math.cos(Math.PI * local));
      pitchCents = clamp(
        grace + (main - grace) * blend,
        -MAX_ORNAMENT_CENTS,
        MAX_ORNAMENT_CENTS,
      );
    } else {
      pitchCents = clamp(main, -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS);
    }
    const pressure = u < frac ? 96 : 72;
    const timbreCc74 = u < frac ? 90 : 64;
    out.push(new CurvePoint(u * duration, pitchCents, timbreCc74, pressure));
  }
  return out;
}

/**
 * Extract the continuous pitch deviations (in cents) of an ornament curve into
 * a genuine `Float64Array` buffer (`CWE-400` bounded to `MAX_CURVE_POINTS`).
 */
export function curvePitchCentsToFloat64(curve: readonly CurvePoint[]): Float64Array {
  if (!Array.isArray(curve)) {
    throw new InvalidInputError(`curve must be an array; got ${safeFormatValue(curve)}`);
  }
  if (curve.length > MAX_CURVE_POINTS) {
    throw new CapacityExceededError(
      `curve length ${curve.length} exceeds MAX_CURVE_POINTS (${MAX_CURVE_POINTS})`,
    );
  }
  const out = new Float64Array(curve.length);
  for (let i = 0; i < curve.length; i++) {
    const pt = curve[i];
    if (
      typeof pt !== "object" ||
      pt === null ||
      !(pt instanceof CurvePoint) ||
      !VALID_CURVE_POINT_BRAND.has(pt)
    ) {
      throw new InvalidInputError(`curve[${i}] must be a valid CurvePoint; got ${safeFormatValue(pt)}`);
    }
    out[i] = pt.pitchCents;
  }
  return out;
}
