/**
 * @module error
 *
 * §1. Validation Bounds, Error Taxonomy, and Numeric Hygiene (`DAW01`).
 *
 * Every public constructor, mutator, and DSP block evaluator in
 * `@coding-adventures/daw-envelope-lfo` routes through these validators so
 * hostile inputs (`NaN`, `±Infinity`, negative durations, non-safe integers,
 * out-of-range rates, oversized blocks, aliased buffers, non-`Float64Array`
 * views, and subnormal floats) fail closed before any state mutation or
 * allocation occurs.
 *
 * Security invariants enforced here:
 * - **CWE-20**: Finite float checks (`Number.isFinite`), safe-integer checks
 *   (`Number.isSafeInteger`), raw-domain bounds checks *before* Flush-to-Zero
 *   (`SUBNORMAL_THRESHOLD = 1.0e-30`) canonicalization, and `Float64Array`
 *   buffer + alias checks.
 * - **CWE-190 / CWE-369**: Bounded duration-to-sample conversion and explicit
 *   zero-divisor guards on sample rate and BPM.
 * - **CWE-400**: Hard resource caps (`MAX_STAGES`, `MAX_MOD_NODES`,
 *   `MAX_MOD_ROUTES`, `MAX_BLOCK_FRAMES`, `MAX_SAMPLE_RATE_HZ`,
 *   `MAX_STAGE_SECONDS`).
 */

/** Maximum number of breakpoints in an `MsegEnvelope` (**CWE-400**). */
export const MAX_STAGES = 32;

/** Maximum number of modulation routes in a `ModulationMatrix` (**CWE-400**). */
export const MAX_MOD_ROUTES = 128;

/** Maximum number of modulation nodes in a `ModulationMatrix` (**CWE-400**). */
export const MAX_MOD_NODES = 128;

/** Maximum number of frames permitted in a single `processBlock` buffer (**CWE-400**). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum supported sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Minimum supported sample rate in Hertz (**CWE-369**). */
export const MIN_SAMPLE_RATE_HZ = 1.0;

/** Maximum duration in seconds for a single envelope or smoother stage (**CWE-190 / CWE-400**). */
export const MAX_STAGE_SECONDS = 3_600.0;

/** Minimum supported tempo in BPM (**CWE-369**). */
export const MIN_BPM = 1.0;

/** Maximum supported tempo in BPM (**CWE-400**). */
export const MAX_BPM = 999.0;

/**
 * Flush-to-zero (FTZ) magnitude threshold (**CWE-20**).
 *
 * Values with `|x| < SUBNORMAL_THRESHOLD` (including IEEE 754 subnormals and `-0.0`)
 * are canonicalized to `+0.0`.
 */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

/** Closed discriminant vocabulary for `EnvelopeLfoError` subclasses. */
export type EnvelopeLfoErrorKind =
  | "NonFiniteInput"
  | "OutOfRange"
  | "ZeroDivision"
  | "NonMonotonicTime"
  | "InvalidLoopOrSustain"
  | "LimitExceeded"
  | "CycleDetected"
  | "NonFiniteOutput"
  | "InvalidBuffer";

/**
 * §2. Structured Error Hierarchy.
 *
 * All exceptions thrown by this package derive from `EnvelopeLfoError`,
 * preserving both `instanceof EnvelopeLfoError` and fine-grained variant
 * subclasses corresponding to `DAW01` and `daw-envelope-lfo.warrant`.
 */
export class EnvelopeLfoError extends Error {
  readonly kind: EnvelopeLfoErrorKind;

  constructor(kind: EnvelopeLfoErrorKind, message: string) {
    super(safeText(message));
    this.kind = safeText(kind) as EnvelopeLfoErrorKind;
    this.name = "EnvelopeLfoError";
    Object.setPrototypeOf(this, new.target.prototype);
  }
}

/** A floating-point input was `NaN`, `+Infinity`, `-Infinity`, or non-numeric (**CWE-20**). */
export class NonFiniteInputError extends EnvelopeLfoError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("NonFiniteInput", `non-finite floating-point input for '${safeField}'`);
    this.field = safeField;
    this.name = "NonFiniteInputError";
  }
}

/** A numeric parameter violated its valid domain (**CWE-20**). */
export class OutOfRangeError extends EnvelopeLfoError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail: string) {
    const safeField = safeText(field);
    const safeDetail = safeText(detail);
    super("OutOfRange", `parameter '${safeField}' out of range: ${safeDetail}`);
    this.field = safeField;
    this.detail = safeDetail;
    this.name = "OutOfRangeError";
  }
}

/** A divisor (such as sample rate or BPM) was zero (**CWE-369**). */
export class ZeroDivisionError extends EnvelopeLfoError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("ZeroDivision", `divisor '${safeField}' must be non-zero`);
    this.field = safeField;
    this.name = "ZeroDivisionError";
  }
}

/** An MSEG breakpoint timestamp decreased relative to the previous point (**CWE-20**). */
export class NonMonotonicTimeError extends EnvelopeLfoError {
  readonly index: number;

  constructor(index: number) {
    super(
      "NonMonotonicTime",
      `MSEG breakpoint time at index ${safeFormatValue(index)} is non-monotonic`,
    );
    this.index = index;
    this.name = "NonMonotonicTimeError";
  }
}

/** An MSEG sustain or loop configuration was structurally invalid (**CWE-20 / CWE-835**). */
export class InvalidLoopOrSustainError extends EnvelopeLfoError {
  readonly detail: string;

  constructor(detail: string) {
    const safeDetail = safeText(detail);
    super("InvalidLoopOrSustain", `invalid MSEG loop/sustain configuration: ${safeDetail}`);
    this.detail = safeDetail;
    this.name = "InvalidLoopOrSustainError";
  }
}

/** A bounded resource limit (`MAX_STAGES`, `MAX_MOD_ROUTES`, `MAX_BLOCK_FRAMES`, etc.) was exceeded (**CWE-400**). */
export class LimitExceededError extends EnvelopeLfoError {
  readonly limit: string;
  readonly actual: number;
  readonly max: number;

  constructor(limit: string, actual: number, max: number) {
    const safeLimit = safeText(limit);
    super(
      "LimitExceeded",
      `limit '${safeLimit}' exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(max)}`,
    );
    this.limit = safeLimit;
    this.actual = actual;
    this.max = max;
    this.name = "LimitExceededError";
  }
}

/** Adding a modulation route would introduce a feedback cycle (**CWE-674 / CWE-835**). */
export class CycleDetectedError extends EnvelopeLfoError {
  readonly source: number;
  readonly target: number;

  constructor(source: number, target: number) {
    super(
      "CycleDetected",
      `modulation route ${safeFormatValue(source)} -> ${safeFormatValue(target)} introduces a feedback cycle`,
    );
    this.source = source;
    this.target = target;
    this.name = "CycleDetectedError";
  }
}

/** An internal computation produced a non-finite floating-point value (**CWE-20**). */
export class NonFiniteOutputError extends EnvelopeLfoError {
  constructor() {
    super("NonFiniteOutput", "modulation computation produced non-finite output");
    this.name = "NonFiniteOutputError";
  }
}

/** A block or matrix buffer was not a valid disjoint `Float64Array` (**CWE-20**). */
export class InvalidBufferError extends EnvelopeLfoError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail: string) {
    const safeField = safeText(field);
    const safeDetail = safeText(detail);
    super("InvalidBuffer", `invalid buffer '${safeField}': ${safeDetail}`);
    this.field = safeField;
    this.detail = safeDetail;
    this.name = "InvalidBufferError";
  }
}

/**
 * §3. Safe Error Formatting (`safeFormatValue` / `safeText`).
 *
 * Formats untrusted hostile values (including `Symbol`, `Object.create(null)`,
 * and objects with throwing `toString` / `Symbol.toPrimitive` getters) without
 * ever throwing an uncaught `TypeError`, bounding output length to 128 chars.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  if (typeof value === "symbol") {
    try {
      return value.toString().slice(0, MAX_SAFE_ERROR_VALUE_LENGTH);
    } catch {
      return "[symbol]";
    }
  }
  if (typeof value === "number") {
    if (Object.is(value, -0)) return "-0";
    return String(value).slice(0, MAX_SAFE_ERROR_VALUE_LENGTH);
  }
  if (typeof value === "boolean" || typeof value === "bigint") {
    return String(value).slice(0, MAX_SAFE_ERROR_VALUE_LENGTH);
  }
  if (typeof value === "string") {
    return value.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${value.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : value;
  }
  try {
    const text = String(value);
    return text.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${text.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : text;
  } catch {
    try {
      return Object.prototype.toString.call(value);
    } catch {
      return "[object unknown]";
    }
  }
}

/**
 * §4. Flush-to-Zero (FTZ) and Domain Validation Primitives.
 *
 * Note the strict ordering invariant: every domain validator checks
 * `Number.isFinite` and raw numeric bounds **before** calling
 * `flushDenormalUnchecked`. Thus `-5e-324` is rejected on `[0.0, ...]` or
 * monotonic timestamp checks rather than silently flushing to `+0.0`.
 */

/**
 * Canonicalize a finite float by flushing subnormals (`|x| < SUBNORMAL_THRESHOLD`)
 * and `-0.0` to `+0.0`.
 */
export function flushDenormalUnchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Flush IEEE 754 subnormals, `-0.0`, and tiny denormal tails (`|x| < SUBNORMAL_THRESHOLD`)
 * to canonical `+0.0`. Throws `NonFiniteOutputError` if `x` is non-finite or non-numeric.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(x);
}

/**
 * Reject non-number, `NaN`, and `±Infinity` inputs (**CWE-20**).
 */
export function validateFinite(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new NonFiniteInputError(field);
  }
  return value;
}

/**
 * Reject non-number, non-finite, fractional, or unsafe integer values (**CWE-20 / CWE-190**).
 */
export function validateSafeInt(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new NonFiniteInputError(field);
  }
  if (!Number.isSafeInteger(value)) {
    throw new OutOfRangeError(field, `must be a safe integer, got ${safeFormatValue(value)}`);
  }
  return value;
}

/**
 * Validate that `sampleRateHz` is finite, non-zero, and within
 * `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
 */
export function validateSampleRate(sampleRateHz: unknown): number {
  const rate = validateFinite("sample_rate_hz", sampleRateHz);
  if (rate === 0.0) {
    throw new ZeroDivisionError("sample_rate_hz");
  }
  if (rate < MIN_SAMPLE_RATE_HZ || rate > MAX_SAMPLE_RATE_HZ) {
    throw new OutOfRangeError(
      "sample_rate_hz",
      `must be in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}], got ${safeFormatValue(rate)}`,
    );
  }
  if (!Number.isFinite(1.0 / rate)) {
    throw new OutOfRangeError("sample_rate_hz", "reciprocal sample rate is non-finite");
  }
  return rate;
}

/**
 * Validate a normalized parameter in `[0.0, 1.0]`, checking raw bounds before FTZ.
 */
export function validateUnitInterval(field: string, value: unknown): number {
  const v = validateFinite(field, value);
  if (v < 0.0 || v > 1.0) {
    throw new OutOfRangeError(
      field,
      `must be in [0.0, 1.0], got ${safeFormatValue(v)}`,
    );
  }
  return flushDenormalUnchecked(v);
}

/**
 * Validate a non-negative stage duration in `[0.0, MAX_STAGE_SECONDS]`,
 * checking raw bounds before FTZ.
 */
export function validateStageDuration(field: string, seconds: unknown): number {
  const v = validateFinite(field, seconds);
  if (v < 0.0) {
    throw new OutOfRangeError(field, `must be >= 0.0, got ${safeFormatValue(v)}`);
  }
  if (v > MAX_STAGE_SECONDS) {
    throw new OutOfRangeError(
      field,
      `must be <= ${MAX_STAGE_SECONDS}, got ${safeFormatValue(v)}`,
    );
  }
  return flushDenormalUnchecked(v);
}

/**
 * Convert a validated duration in seconds to a discrete sample count with
 * safe-integer overflow guards (**CWE-190**).
 */
export function durationToSamples(
  field: string,
  seconds: unknown,
  sampleRateHz: unknown,
): number {
  const secs = validateStageDuration(field, seconds);
  const rate = validateSampleRate(sampleRateHz);
  if (secs === 0.0) {
    return 0;
  }
  const raw = secs * rate;
  if (!Number.isFinite(raw) || raw < 0.0) {
    throw new OutOfRangeError(field, "duration * sample_rate overflowed");
  }
  const rounded = Math.round(raw);
  const maxSamples = Math.round(MAX_STAGE_SECONDS * MAX_SAMPLE_RATE_HZ);
  if (rounded > maxSamples || !Number.isSafeInteger(rounded)) {
    throw new OutOfRangeError(field, "discrete sample count exceeds maximum bound");
  }
  return rounded;
}

/**
 * Checked summation of discrete sample counts (**CWE-190 / CWE-400**).
 */
export function checkedSumSamples(counts: readonly number[]): number {
  if (!Array.isArray(counts)) {
    throw new OutOfRangeError(
      "sample_counts",
      `expected array of sample counts, got ${safeFormatValue(counts)}`,
    );
  }
  const len = counts.length;
  if (len > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", len, MAX_BLOCK_FRAMES);
  }
  let total = 0;
  for (let i = 0; i < len; i++) {
    if (!Object.prototype.hasOwnProperty.call(counts, i)) {
      throw new OutOfRangeError("sample_count", `sparse array hole at index ${i}`);
    }
    const c = validateSafeInt("sample_count", counts[i]);
    if (c < 0) {
      throw new OutOfRangeError("sample_count", "sample count must be a non-negative safe integer");
    }
    const next = total + c;
    if (!Number.isSafeInteger(next)) {
      throw new OutOfRangeError("sample_count", "total sample count overflowed safe integer");
    }
    total = next;
  }
  return total;
}

/**
 * Validate that a `processBlock` frame length does not exceed `MAX_BLOCK_FRAMES` (**CWE-400**).
 */
export function validateBlockLen(len: number): void {
  const safeLen = validateSafeInt("block_length", len);
  if (safeLen < 0) {
    throw new OutOfRangeError("block_length", `must be >= 0, got ${safeFormatValue(safeLen)}`);
  }
  if (safeLen > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", safeLen, MAX_BLOCK_FRAMES);
  }
}

function isGenuineFloat64Array(buf: unknown): buf is Float64Array {
  return ArrayBuffer.isView(buf) && buf instanceof Float64Array;
}

/**
 * Validate that `buf` is a genuine `Float64Array` within `MAX_BLOCK_FRAMES`.
 * Rejects `null`, `undefined`, plain JS arrays, prototype-spoofed arrays,
 * `DataView`, `Float32Array`, etc.
 */
export function validateFloat64Buffer(buf: unknown, field: string): Float64Array {
  if (!isGenuineFloat64Array(buf)) {
    throw new InvalidBufferError(
      field,
      `expected Float64Array, got ${safeFormatValue(buf === null ? null : typeof buf)}`,
    );
  }
  validateBlockLen(buf.length);
  return buf;
}

/**
 * Validate two `Float64Array` buffers of exact length `expectedLen` and reject
 * aliased or overlapping views on the same backing `ArrayBuffer` when `expectedLen > 0`.
 */
export function validateDisjointFloat64Buffers(
  baseValues: unknown,
  outValues: unknown,
  expectedLen: number,
): readonly [Float64Array, Float64Array] {
  validateBlockLen(expectedLen);
  if (!isGenuineFloat64Array(baseValues)) {
    throw new InvalidBufferError(
      "base_values",
      `expected Float64Array, got ${safeFormatValue(baseValues === null ? null : typeof baseValues)}`,
    );
  }
  if (!isGenuineFloat64Array(outValues)) {
    throw new InvalidBufferError(
      "out_values",
      `expected Float64Array, got ${safeFormatValue(outValues === null ? null : typeof outValues)}`,
    );
  }
  if (baseValues.length !== expectedLen) {
    throw new OutOfRangeError(
      "base_values",
      `expected ${expectedLen} entries, got ${baseValues.length}`,
    );
  }
  if (outValues.length !== expectedLen) {
    throw new OutOfRangeError(
      "out_values",
      `expected ${expectedLen} entries, got ${outValues.length}`,
    );
  }
  if (expectedLen > 0) {
    if (baseValues === outValues) {
      throw new InvalidBufferError(
        "out_values",
        "baseValues and outValues must not alias the same Float64Array",
      );
    }
    if (baseValues.buffer === outValues.buffer) {
      const baseStart = baseValues.byteOffset;
      const baseEnd = baseStart + baseValues.byteLength;
      const outStart = outValues.byteOffset;
      const outEnd = outStart + outValues.byteLength;
      if (baseStart < outEnd && outStart < baseEnd) {
        throw new InvalidBufferError(
          "out_values",
          "baseValues and outValues must not overlap on the same ArrayBuffer",
        );
      }
    }
  }
  return [baseValues, outValues];
}

/**
 * Validate that a configuration value is a non-null, non-array object.
 */
export function validateConfigObject(field: string, value: unknown): object {
  if (
    value === null ||
    value === undefined ||
    typeof value !== "object" ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    throw new OutOfRangeError(field, `expected configuration object, got ${safeFormatValue(value)}`);
  }
  return value;
}

/**
 * Safely read an own property from a validated object, returning `fallback`
 * when absent (`undefined` or not an own property) so prototype chains are never consulted.
 */
export function readOwnProperty<T>(obj: object, key: string, fallback: T): unknown {
  if (Object.prototype.hasOwnProperty.call(obj, key)) {
    const val = (obj as Record<string, unknown>)[key];
    return val === undefined ? fallback : val;
  }
  return fallback;
}
