/**
 * @module curve
 *
 * §1. Curve Shaping and Deterministic SplitMix64 PRNG (`DAW01`).
 *
 * Each normalized stage progress $u \in [0, 1]$ is mapped through a strictly
 * increasing transfer function with exact endpoints $f(0) = 0$ and $f(1) = 1$
 * using steepness constant $k = 4.0$:
 *
 * - **Linear**:      $f(u) = u$
 * - **Exponential**: $f(u) = (\exp(k u) - 1) / (\exp(k) - 1)$
 * - **Logarithmic**: $f(u) = (1 - \exp(-k u)) / (1 - \exp(-k))$
 *
 * Outputs are clamped to $[0, 1]$ and flushed through `flushDenormalUnchecked`
 * so subnormal tails are canonicalized to $+0.0$.
 */

import {
  flushDenormalUnchecked,
  OutOfRangeError,
  safeFormatValue,
} from "./error.js";

/** Shaping curvature applied to normalized stage progress `u ∈ [0.0, 1.0]`. */
export enum CurveShape {
  /** Constant-rate linear interpolation. */
  Linear = "Linear",
  /** Convex exponential progression (slow start, steep late transition). */
  Exponential = "Exponential",
  /** Concave logarithmic progression (fast initial move, gentle tail). */
  Logarithmic = "Logarithmic",
}

const VALID_CURVE_SHAPES: ReadonlySet<string> = new Set([
  CurveShape.Linear,
  CurveShape.Exponential,
  CurveShape.Logarithmic,
]);

const CURVE_K = 4.0;
const EXP_K_M1 = Math.expm1(CURVE_K);
const LOG_DENOM = 1.0 - Math.exp(-CURVE_K);

/**
 * Validate a `CurveShape` enum value against the closed vocabulary.
 */
export function validateCurveShape(field: string, value: unknown): CurveShape {
  if (typeof value !== "string" || !VALID_CURVE_SHAPES.has(value)) {
    throw new OutOfRangeError(field, `invalid CurveShape: ${safeFormatValue(value)}`);
  }
  return value as CurveShape;
}

/**
 * Evaluate a `CurveShape` over normalized progress `u ∈ [0.0, 1.0]`.
 *
 * Non-finite inputs evaluate safely to `0.0`; inputs outside `[0.0, 1.0]` are
 * clamped before shaping.
 */
export function shapeUnit(u: number, curve: CurveShape): number {
  const validCurve = validateCurveShape("curve", curve);
  if (typeof u !== "number" || !Number.isFinite(u)) {
    return 0.0;
  }
  const t = u < 0.0 ? 0.0 : u > 1.0 ? 1.0 : u;
  let raw: number;
  switch (validCurve) {
    case CurveShape.Linear:
      raw = t;
      break;
    case CurveShape.Exponential:
      raw = Math.expm1(CURVE_K * t) / EXP_K_M1;
      break;
    case CurveShape.Logarithmic:
      raw = (1.0 - Math.exp(-CURVE_K * t)) / LOG_DENOM;
      break;
  }
  const clamped = raw < 0.0 ? 0.0 : raw > 1.0 ? 1.0 : raw;
  return flushDenormalUnchecked(clamped);
}

/**
 * §2. Deterministic 64-bit SplitMix64 PRNG.
 *
 * Used by Sample-and-Hold LFOs with zero external entropy dependencies.
 * Matches the canonical TF01 / `test-bootstrap` / Rust `daw-envelope-lfo`
 * constants bit-for-bit using 64-bit `BigInt` modular arithmetic:
 * - Gamma: `0x9e37_79b9_7f4a_7c15`
 * - Multipliers: `0xbf58_476d_1ce4_e5b9`, `0x94d0_49bb_1331_11eb`
 */
const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SCRAMBLE_1 = 0xbf58_476d_1ce4_e5b9n;
const SCRAMBLE_2 = 0x94d0_49bb_1331_11ebn;
const U64_MAX = 0xffff_ffff_ffff_ffffn;
const TWO_POW_53 = 9_007_199_254_740_992;

/**
 * Validate a 64-bit unsigned seed (`bigint` in `[0, 2^64 - 1]` or non-negative safe integer `number`).
 */
export function validateSeed(seed: unknown): bigint {
  if (typeof seed === "bigint") {
    if (seed < 0n || seed > U64_MAX) {
      throw new OutOfRangeError("seed", `bigint seed must be in [0, 2^64 - 1], got ${safeFormatValue(seed)}`);
    }
    return seed;
  }
  if (typeof seed === "number") {
    if (!Number.isFinite(seed) || !Number.isSafeInteger(seed) || seed < 0) {
      throw new OutOfRangeError(
        "seed",
        `numeric seed must be a non-negative safe integer, got ${safeFormatValue(seed)}`,
      );
    }
    return BigInt(seed);
  }
  throw new OutOfRangeError("seed", `expected bigint or non-negative safe integer, got ${safeFormatValue(seed)}`);
}

/** Deterministic 64-bit SplitMix64 generator. */
export class SplitMix64 {
  #state: bigint;

  constructor(seed: bigint | number) {
    this.#state = BigInt.asUintN(64, validateSeed(seed));
  }

  /** Advance state by `GOLDEN_GAMMA` and return the mixed 64-bit word. */
  nextU64(): bigint {
    this.#state = BigInt.asUintN(64, this.#state + GOLDEN_GAMMA);
    let z = this.#state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SCRAMBLE_1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SCRAMBLE_2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  /** Uniform bipolar sample in `[-1.0, 1.0)` with FTZ canonicalization. */
  nextBipolarF64(): number {
    const bits = Number(this.nextU64() >> 11n);
    const unit = bits / TWO_POW_53;
    return flushDenormalUnchecked(unit * 2.0 - 1.0);
  }
}
