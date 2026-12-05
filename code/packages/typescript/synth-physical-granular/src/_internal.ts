/**
 * Package-private internal primitives, CWE-1321 property guards, genuine
 * `Float64Array` checks, overflow-safe interpolation & scaled square accumulators,
 * deterministic `SplitMix64`, and transactional delay lines (`SYN03`).
 *
 * NOT exported from `src/index.ts` or `package.json`.
 */

import {
  CheckedOverflowError,
  InvalidInputError,
  LimitExceededError,
  MAX_BLOCK_FRAMES,
  MAX_BRIDGE_GAIN,
  MAX_STRING_DELAY_SAMPLES,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  flushDenormal,
  safeFormatValue,
  safeText,
} from "./error.js";

const TWO_PI = 2.0 * Math.PI;
const U64_MASK = 0xffff_ffff_ffff_ffffn;
const SPLITMIX_INC = 0x9e37_79b9_7f4a_7c15n;
const SPLITMIX_MUL1 = 0xbf58_476d_1ce4_e5b9n;
const SPLITMIX_MUL2 = 0x94d0_49bb_1331_11ebn;
const POW2_53 = 9_007_199_254_740_992.0;

const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/**
 * Flush stored filter/decay coefficients and canonicalize `-0.0` so no IEEE-754
 * subnormals (`0 < |c| < 1e-30`) are ever retained (**CWE-20**).
 */
export function flushCoeff(c: number): number {
  if (c === 0.0 || Math.abs(c) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return c;
}

/**
 * Read an own property from a plain object or array without consulting
 * `Object.prototype` (**CWE-1321**).
 */
export function readOwn(obj: object, key: string): unknown {
  return Object.prototype.hasOwnProperty.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

/**
 * Verify that `x` is a genuine `Float64Array` view (rejecting prototype-spoofed
 * objects such as `Object.setPrototypeOf([], Float64Array.prototype)`).
 */
export function isFloat64Array(x: unknown): x is Float64Array {
  if (!ArrayBuffer.isView(x) || !(x instanceof Float64Array)) {
    return false;
  }
  if (
    Object.prototype.hasOwnProperty.call(x, "length") ||
    Object.prototype.hasOwnProperty.call(x, "byteLength") ||
    Object.prototype.hasOwnProperty.call(x, "byteOffset") ||
    Object.prototype.hasOwnProperty.call(x, "buffer")
  ) {
    return false;
  }
  if (TYPED_ARRAY_TAG_GETTER !== undefined) {
    return TYPED_ARRAY_TAG_GETTER.call(x) === "Float64Array";
  }
  return true;
}

/** Return true if two `Float64Array` views overlap in memory. */
export function float64BuffersAlias(a: Float64Array, b: Float64Array): boolean {
  if (a === b) {
    return true;
  }
  if (a.buffer === b.buffer) {
    const aEnd = a.byteOffset + a.byteLength;
    const bEnd = b.byteOffset + b.byteLength;
    if (a.byteOffset < bEnd && b.byteOffset < aEnd) {
      return true;
    }
  }
  return false;
}

/** Validate a genuine `Float64Array` buffer (**CWE-20**). */
export function validateFloat64Buffer(field: string, value: unknown): Float64Array {
  if (!isFloat64Array(value)) {
    throw new InvalidInputError(
      `parameter '${safeText(field)}' must be a Float64Array; got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validate a non-null plain object configuration container (**CWE-20 / CWE-1321**). */
export function validatePlainObject(name: string, cfg: unknown): object {
  const safeName = safeText(name);
  if (
    cfg === null ||
    cfg === undefined ||
    typeof cfg !== "object" ||
    Array.isArray(cfg) ||
    ArrayBuffer.isView(cfg)
  ) {
    throw new InvalidInputError(
      `${safeName} must be a plain configuration object; got ${safeFormatValue(cfg)}`,
    );
  }
  const proto = Object.getPrototypeOf(cfg);
  if (proto !== Object.prototype && proto !== null) {
    throw new InvalidInputError(`${safeName} must be a plain configuration object`);
  }
  return cfg;
}

/** Validate a deterministic 64-bit unsigned seed (`bigint` in `[0, 2^64-1]` or safe non-negative integer). */
export function validateSeedU64(field: string, value: unknown): bigint {
  const safeField = safeText(field);
  if (typeof value === "bigint") {
    if (value < 0n || value > U64_MASK) {
      throw new OutOfRangeError(safeField, `seed must be in [0, 2^64 - 1], got ${value}`);
    }
    return value;
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value)) {
      throw new NonFiniteInputError(safeField);
    }
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new OutOfRangeError(
        safeField,
        `seed must be a non-negative safe integer or uint64 bigint, got ${value}`,
      );
    }
    return BigInt(value);
  }
  throw new InvalidInputError(
    `parameter '${safeField}' must be a uint64 bigint or safe integer; got ${safeFormatValue(value)}`,
  );
}

/** Validate every sample in a `Float64Array` is finite (**CWE-20**). */
export function validateSliceFinite(field: string, slice: Float64Array): void {
  const safeField = safeText(field);
  for (let i = 0; i < slice.length; i++) {
    if (!Number.isFinite(slice[i])) {
      throw new NonFiniteInputError(safeField);
    }
  }
}

/** Validate block frame length `<= MAX_BLOCK_FRAMES` (**CWE-400**). */
export function validateBlockFrames(frames: number): number {
  if (!Number.isSafeInteger(frames) || frames < 0) {
    throw new ShapeMismatchError(`invalid frame length ${safeFormatValue(frames)}`);
  }
  if (frames > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES);
  }
  return frames === 0 ? 0 : frames;
}

/**
 * Compute 1-pole lowpass pole `a = exp(-2 * pi * cutoffHz / sampleRateHz)`
 * clamped to `[0.0, MAX_BRIDGE_GAIN]` with FTZ coefficient flushing.
 */
export function lowpassPoleFromHz(cutoffHz: number, sampleRateHz: number): number {
  const raw = Math.exp((-TWO_PI * cutoffHz) / sampleRateHz);
  const clamped = Math.max(0.0, Math.min(MAX_BRIDGE_GAIN, raw));
  return flushCoeff(clamped);
}

/** Overflow-safe convex linear interpolation `(1.0 - t) * a + t * b` for `t in [0.0, 1.0]` (**CWE-681**). */
export function convexMix(a: number, b: number, t: number): number {
  if (!Number.isFinite(a) || !Number.isFinite(b) || !Number.isFinite(t)) {
    throw new NonFiniteOutputError();
  }
  if (t <= 0.0) {
    return flushDenormal(a);
  }
  if (t >= 1.0) {
    return flushDenormal(b);
  }
  const maxAbs = Math.max(Math.abs(a), Math.abs(b));
  let mixed: number;
  if (maxAbs > 1.0e300) {
    const half = (1.0 - t) * (a * 0.5) + t * (b * 0.5);
    const limit = Number.MAX_VALUE * 0.5;
    if (half >= limit) {
      mixed = Number.MAX_VALUE;
    } else if (half <= -limit) {
      mixed = -Number.MAX_VALUE;
    } else {
      mixed = half * 2.0;
    }
  } else {
    mixed = (1.0 - t) * a + t * b;
  }
  return flushDenormal(mixed);
}

function eval4TapScaled(
  ym1: number,
  y0: number,
  y1: number,
  y2: number,
  wm1: number,
  w0: number,
  w1: number,
  w2: number,
): number {
  const maxAbs = Math.max(Math.abs(ym1), Math.abs(y0), Math.abs(y1), Math.abs(y2));
  let val: number;
  if (maxAbs > 1.0e290) {
    const scaled =
      wm1 * (ym1 * 0.25) + w0 * (y0 * 0.25) + w1 * (y1 * 0.25) + w2 * (y2 * 0.25);
    const limit = Number.MAX_VALUE * 0.25;
    if (scaled >= limit) {
      val = Number.MAX_VALUE;
    } else if (scaled <= -limit) {
      val = -Number.MAX_VALUE;
    } else {
      val = scaled * 4.0;
    }
  } else {
    val = wm1 * ym1 + w0 * y0 + w1 * y1 + w2 * y2;
  }
  return flushDenormal(val);
}

/** Overflow-safe 4-point cubic Hermite interpolation over `[ym1, y0, y1, y2]` at `t in [0.0, 1.0)` (**CWE-681**). */
export function hermiteInterp(
  ym1: number,
  y0: number,
  y1: number,
  y2: number,
  t: number,
): number {
  if (
    !Number.isFinite(ym1) ||
    !Number.isFinite(y0) ||
    !Number.isFinite(y1) ||
    !Number.isFinite(y2) ||
    !Number.isFinite(t)
  ) {
    throw new NonFiniteOutputError();
  }
  const oneMT = 1.0 - t;
  const t2 = t * t;
  const t3 = t2 * t;
  const wm1 = -0.5 * t * oneMT * oneMT;
  const w0 = 1.0 - 2.5 * t2 + 1.5 * t3;
  const w1 = 0.5 * t + 2.0 * t2 - 1.5 * t3;
  const w2 = -0.5 * t2 * oneMT;
  return eval4TapScaled(ym1, y0, y1, y2, wm1, w0, w1, w2);
}

/**
 * Overflow-safe 4-point centered cubic Lagrange interpolation over `[ym1, y0, y1, y2]`
 * at fractional offset `mu in [0.0, 1.0)` between `y0` and `y1` (**CWE-681**).
 */
export function lagrangeCubicInterp(
  ym1: number,
  y0: number,
  y1: number,
  y2: number,
  mu: number,
): number {
  if (
    !Number.isFinite(ym1) ||
    !Number.isFinite(y0) ||
    !Number.isFinite(y1) ||
    !Number.isFinite(y2) ||
    !Number.isFinite(mu)
  ) {
    throw new NonFiniteOutputError();
  }
  const mM1 = mu - 1.0;
  const mM2 = mu - 2.0;
  const mP1 = mu + 1.0;
  const wm1 = (-mu * mM1 * mM2) / 6.0;
  const w0 = mP1 * mM1 * mM2 * 0.5;
  const w1 = -mP1 * mu * mM2 * 0.5;
  const w2 = (mP1 * mu * mM1) / 6.0;
  return eval4TapScaled(ym1, y0, y1, y2, wm1, w0, w1, w2);
}

/**
 * Overflow-safe scaled accumulator for sum of weighted squares `sum w_i * x_i^2`.
 */
export class ScaledSqAccum {
  #scale = 0.0;
  #scaledSum = 0.0;

  addWeightedSq(weight: number, val: number): void {
    if (weight <= 0.0 || !Number.isFinite(val)) {
      return;
    }
    const abs = Math.abs(val);
    if (abs === 0.0) {
      return;
    }
    if (this.#scale === 0.0) {
      this.#scale = abs;
      this.#scaledSum = weight;
    } else if (abs <= this.#scale) {
      const ratio = abs / this.#scale;
      this.#scaledSum += weight * ratio * ratio;
    } else {
      const ratio = this.#scale / abs;
      this.#scaledSum = this.#scaledSum * ratio * ratio + weight;
      this.#scale = abs;
    }
  }

  finish(): number {
    if (this.#scale === 0.0 || this.#scaledSum <= 0.0) {
      return 0.0;
    }
    const halfProd = this.#scale * this.#scaledSum;
    let total: number;
    if (Number.isFinite(halfProd)) {
      const prod = this.#scale * halfProd;
      total = Number.isFinite(prod) ? prod : Number.MAX_VALUE;
    } else {
      total = Number.MAX_VALUE;
    }
    return total < SUBNORMAL_THRESHOLD ? 0.0 : total;
  }
}

/**
 * Deterministic 64-bit SplitMix64 PRNG (bit-exact across platforms).
 */
export class SplitMix64 {
  #state: bigint;

  constructor(seed: bigint) {
    this.#state = BigInt.asUintN(64, seed);
  }

  clone(): SplitMix64 {
    return new SplitMix64(this.#state);
  }

  nextU64(): bigint {
    this.#state = BigInt.asUintN(64, this.#state + SPLITMIX_INC);
    let z = this.#state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SPLITMIX_MUL1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SPLITMIX_MUL2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  /** Uniform `f64` in `[0.0, 1.0)`. */
  nextUnit(): number {
    return Number(this.nextU64() >> 11n) / POW2_53;
  }

  /** Uniform `f64` in `[-1.0, 1.0)`. */
  nextBipolar(): number {
    return this.nextUnit() * 2.0 - 1.0;
  }
}

/** Bounded ring delay line with checked sizing and transactional staging support. */
export class RingDelayLine {
  readonly #buf: Float64Array;
  #writeIdx: number;
  readonly #maxDelaySamples: number;

  constructor(maxDelaySamples: number) {
    if (!Number.isSafeInteger(maxDelaySamples) || maxDelaySamples < 0) {
      throw new CheckedOverflowError("delay_line_len");
    }
    if (maxDelaySamples > MAX_STRING_DELAY_SAMPLES) {
      throw new LimitExceededError(
        "MAX_STRING_DELAY_SAMPLES",
        maxDelaySamples,
        MAX_STRING_DELAY_SAMPLES,
      );
    }
    const allocLen = maxDelaySamples + 8;
    if (!Number.isSafeInteger(allocLen)) {
      throw new CheckedOverflowError("delay_line_len");
    }
    this.#buf = new Float64Array(allocLen);
    this.#writeIdx = 0;
    this.#maxDelaySamples = maxDelaySamples === 0 ? 0 : maxDelaySamples;
  }

  get maxDelaySamples(): number {
    return this.#maxDelaySamples;
  }

  clone(): RingDelayLine {
    const copy = new RingDelayLine(this.#maxDelaySamples);
    copy.#buf.set(this.#buf);
    copy.#writeIdx = this.#writeIdx;
    return copy;
  }

  reset(): void {
    this.#buf.fill(0.0);
    this.#writeIdx = 0;
  }

  push(sample: number): void {
    const buf = this.#buf;
    const len = buf.length;
    const idx = this.#writeIdx % len;
    buf[idx] = flushCoeff(sample);
    this.#writeIdx = (idx + 1) % len;
  }

  readInt(delaySamples: number): number {
    if (delaySamples <= 0) {
      return 0.0;
    }
    const len = this.#buf.length;
    const d = Math.min(delaySamples, this.#maxDelaySamples + 4);
    const idx = (this.#writeIdx + len - (d % len)) % len;
    return this.#buf[idx];
  }

  accumulateEnergy(activeWindow: number, accum: ScaledSqAccum): void {
    const count = Math.min(activeWindow, this.#maxDelaySamples);
    for (let d = 1; d <= count; d++) {
      accum.addWeightedSq(1.0, this.readInt(d));
    }
  }

  commit(staged: Float64Array, count: number): void {
    for (let i = 0; i < count; i++) {
      this.push(staged[i]);
    }
  }
}

/** Staged write view over `RingDelayLine` ensuring transactional rollback on error. */
export class StagedDelayView {
  readonly #base: RingDelayLine;
  readonly #staged: Float64Array;
  #count = 0;

  constructor(base: RingDelayLine, expectedFrames: number) {
    this.#base = base;
    this.#staged = new Float64Array(expectedFrames);
  }

  get count(): number {
    return this.#count;
  }

  get buffer(): Float64Array {
    return this.#staged;
  }

  readInt(delaySamples: number): number {
    if (delaySamples <= 0) {
      return 0.0;
    }
    const n = this.#count;
    if (delaySamples <= n) {
      return this.#staged[n - delaySamples];
    }
    return this.#base.readInt(delaySamples - n);
  }

  readLagrangeCubic(delaySamples: number): number {
    const maxD = this.#base.maxDelaySamples;
    const d = Math.max(1.0, Math.min(maxD, delaySamples));
    if (d < 2.0) {
      const y0 = this.readInt(1);
      const y1 = this.readInt(2);
      return convexMix(y0, y1, d - 1.0);
    }
    const intD = Math.floor(d);
    const mu = d - intD;
    if (mu === 0.0) {
      return flushDenormal(this.readInt(intD));
    }
    const ym1 = this.readInt(intD - 1);
    const y0 = this.readInt(intD);
    const y1 = this.readInt(intD + 1);
    const y2 = this.readInt(intD + 2);
    return lagrangeCubicInterp(ym1, y0, y1, y2, mu);
  }

  push(sample: number): void {
    const clean = flushDenormal(sample);
    const staged = this.#staged;
    const idx = Math.trunc(this.#count);
    staged[idx] = clean;
    this.#count = idx + 1;
  }
}
