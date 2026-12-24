/**
 * Zero-CVE bounds, numeric hygiene, hardened `WorkBudget`, Jury pole checks,
 * single-snapshot buffer validation, and Warrant exact-domain validators for
 * `@coding-adventures/audio-mastering-fx` (`AUD05`).
 *
 * ## Literate Security & Numeric Design
 *
 * Every processor and utility enforces fail-closed invariants before
 * allocating staging buffers or mutating internal state:
 *
 * - **CWE-20 (Improper Input Validation)**: Non-finite floats (`NaN`, `±Inf`),
 *   booleans where numbers are expected, excessive amplitudes (`|x| > 1.0e6`),
 *   and out-of-range parameters are rejected before Flush-to-Zero (FTZ)
 *   canonicalization (`|x| < 1.0e-30` and `-0.0 -> +0.0`).
 * - **CWE-190 / CWE-369 (Overflow / Divide-by-Zero)**: Safe-integer and `BigInt`
 *   `u64` bounds checks precede buffer allocation; zero divisors (`0.0`, `-0.0`,
 *   or magnitudes `< 1.0e-30` in `validatePositiveNonzero`) fail with
 *   `ZeroDivision`.
 * - **CWE-367 (TOCTOU)**: Config records and audio sample sequences are
 *   snapshotted in a single pass (`reads === 1`) after shape and budget checks.
 * - **CWE-400 / CWE-407 (Resource Exhaustion)**: Structural caps
 *   (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`, `MAX_IR_SAMPLES = 960_000`,
 *   `MAX_PARTITIONS = 512`, `MAX_WORK_BUDGET = 268_435_456`) and upfront
 *   `WorkBudget` verification zero `_remaining = 0` on exhaustion without rollback.
 * - **CWE-674 (Uncontrolled Recursion)**: Zero recursion across all modules.
 * - **CWE-1321 (Prototype Pollution)**: `assertPlainRecord`, `readOwnProp`
 *   rejecting `__proto__`/`constructor`/`prototype`, strict `Array.prototype`
 *   checks with own-index hole checks, `isRealFloat64Array` brand checks, and
 *   `Object.freeze` on exported configs, telemetry, profiles, and biquads.
 */

export const MIN_CHANNELS = 1;
export const MAX_CHANNELS = 16;
export const MIN_SAMPLE_RATE_HZ = 8_000.0;
export const MAX_SAMPLE_RATE_HZ = 384_000.0;
export const MAX_INPUT_FRAMES = 1_048_576;
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;
export const MAX_WORK_BUDGET = 268_435_456;
export const SUBNORMAL_THRESHOLD = 1.0e-30;
export const NYQUIST_GUARD_RATIO = 0.45;
export const MIN_GAIN_DB = -144.0;

export const MIN_CONVOLVER_BLOCK_SIZE = 64;
export const MAX_CONVOLVER_BLOCK_SIZE = 4_096;
export const MAX_IR_SAMPLES = 960_000;
export const MAX_PARTITIONS = 512;
export const MAX_FFT_SIZE = 2 * MAX_CONVOLVER_BLOCK_SIZE;

const U64_MAX = 0xffff_ffff_ffff_ffffn;
const MAX_FORMAT_LEN = 128;

const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/** Audio channel types accepted for read-only analysis operations. */
export type ReadonlyAudioChannel = Float64Array | readonly number[];

/** Audio channel types accepted for in-place mutating operations. */
export type MutableAudioChannel = Float64Array | number[];

/** Closed error kind discriminator matching `audio-mastering-fx.warrant`. */
export type MasteringErrorKind =
  | "NonFiniteInput"
  | "OutOfRange"
  | "ZeroDivision"
  | "ZeroDimension"
  | "LimitExceeded"
  | "CheckedOverflow"
  | "WorkBudgetExceeded"
  | "UnstableFilter"
  | "ShapeMismatch"
  | "NonFiniteOutput"
  | "UpstreamError";

/** Structured diagnostic fields attached to `MasteringError`. */
export interface MasteringErrorDetails {
  readonly field?: string;
  readonly detail?: string;
  readonly limit?: string;
  readonly actual?: number;
  readonly max?: number;
  readonly requested?: number;
  readonly remaining?: number;
  readonly source?: string;
}

/**
 * Safely format an untrusted value for error messages without invoking throwing
 * `Symbol` coercions or hostile `.toString()` / `.valueOf()` traps.
 */
export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  const t = typeof value;
  if (t === "boolean" || t === "number" || t === "bigint") {
    const text = String(value);
    return text.length > MAX_FORMAT_LEN
      ? `${text.slice(0, MAX_FORMAT_LEN)}...`
      : text;
  }
  if (t === "symbol") {
    try {
      return Symbol.prototype.toString.call(value).slice(0, MAX_FORMAT_LEN);
    } catch {
      return "Symbol(?)";
    }
  }
  if (t === "string") {
    const s = value as string;
    return s.length > MAX_FORMAT_LEN
      ? `${s.slice(0, MAX_FORMAT_LEN)}...`
      : s;
  }
  if (t === "function") return "[Function]";
  if (Array.isArray(value)) return `[Array(${value.length})]`;
  if (ArrayBuffer.isView(value)) {
    const tag = typedArrayTagGetter?.call(value);
    return typeof tag === "string"
      ? `[${tag}(${value.byteLength})]`
      : "[ArrayBufferView]";
  }
  return "[object Object]";
}

function safeText(text: unknown, fallback = "value"): string {
  if (typeof text !== "string" || text.length === 0) return fallback;
  return text.length > MAX_FORMAT_LEN ? text.slice(0, MAX_FORMAT_LEN) : text;
}

/** Fail-closed error taxonomy for `@coding-adventures/audio-mastering-fx`. */
export class MasteringError extends Error {
  readonly kind: MasteringErrorKind;
  readonly field?: string;
  readonly detail?: string;
  readonly limit?: string;
  readonly actual?: number;
  readonly max?: number;
  readonly requested?: number;
  readonly remaining?: number;
  readonly source?: string;

  constructor(
    kind: MasteringErrorKind,
    message: string,
    details: MasteringErrorDetails = {},
  ) {
    super(safeText(message, kind));
    this.name = "MasteringError";
    Object.setPrototypeOf(this, new.target.prototype);
    this.kind = kind;
    this.field = details.field;
    this.detail = details.detail;
    this.limit = details.limit;
    this.actual = details.actual;
    this.max = details.max;
    this.requested = details.requested;
    this.remaining = details.remaining;
    this.source = details.source;
  }

  /** Create a `NonFiniteInput` error (**CWE-20**). */
  static nonFiniteInput(field: string): MasteringError {
    const sf = safeText(field);
    return new MasteringError(
      "NonFiniteInput",
      `non-finite input (NaN/Inf) for '${sf}'`,
      { field: sf },
    );
  }

  /** Create an `OutOfRange` error (**CWE-20**). */
  static outOfRange(field: string, detail: string): MasteringError {
    const sf = safeText(field);
    const sd = safeText(detail, "out of range");
    return new MasteringError(
      "OutOfRange",
      `parameter '${sf}' out of range: ${sd}`,
      { field: sf, detail: sd },
    );
  }

  /** Create a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(field: string): MasteringError {
    const sf = safeText(field);
    return new MasteringError(
      "ZeroDivision",
      `zero divisor rejected for '${sf}'`,
      { field: sf },
    );
  }

  /** Create a `ZeroDimension` error (**CWE-20 / CWE-369**). */
  static zeroDimension(field: string): MasteringError {
    const sf = safeText(field);
    return new MasteringError(
      "ZeroDimension",
      `zero dimension rejected for '${sf}'`,
      { field: sf },
    );
  }

  /** Create a `LimitExceeded` error (**CWE-400**). */
  static limitExceeded(
    limit: string,
    actual: number,
    maxValue: number,
  ): MasteringError {
    const sl = safeText(limit, "LIMIT");
    return new MasteringError(
      "LimitExceeded",
      `limit '${sl}' exceeded: ${actual} > ${maxValue}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Create a `CheckedOverflow` error (**CWE-190**). */
  static checkedOverflow(field: string): MasteringError {
    const sf = safeText(field);
    return new MasteringError(
      "CheckedOverflow",
      `checked integer overflow computing '${sf}'`,
      { field: sf },
    );
  }

  /** Create a `WorkBudgetExceeded` error (**CWE-400**). */
  static workBudgetExceeded(
    requested: number,
    remaining: number,
    limit: number,
  ): MasteringError {
    return new MasteringError(
      "WorkBudgetExceeded",
      `work budget exceeded: requested ${requested} with ${remaining} remaining (limit ${limit})`,
      { requested, remaining, max: limit },
    );
  }

  /** Create an `UnstableFilter` error (**CWE-20**). */
  static unstableFilter(detail: string): MasteringError {
    const sd = safeText(detail, "unstable");
    return new MasteringError(
      "UnstableFilter",
      `filter failed pole stability check: ${sd}`,
      { detail: sd },
    );
  }

  /** Create a `ShapeMismatch` error. */
  static shapeMismatch(detail: string): MasteringError {
    const sd = safeText(detail, "shape mismatch");
    return new MasteringError(
      "ShapeMismatch",
      `audio buffer shape mismatch: ${sd}`,
      { detail: sd },
    );
  }

  /** Create a `NonFiniteOutput` error (**CWE-20**). */
  static nonFiniteOutput(): MasteringError {
    return new MasteringError(
      "NonFiniteOutput",
      "DSP output became non-finite",
    );
  }

  /** Create an `UpstreamError` error. */
  static upstreamError(source: string): MasteringError {
    const ss = safeText(source, "upstream");
    return new MasteringError(
      "UpstreamError",
      `upstream DSP error: ${ss}`,
      { source: ss },
    );
  }
}

/**
 * Validate that `value` is a plain object (`Object.prototype`, `null`, or
 * passing `isValidInstance`) with no own prototype-pollution keys
 * (`__proto__`, `constructor`, `prototype`) (**CWE-1321**).
 */
export function assertPlainRecord(
  value: unknown,
  field: string,
  detail: string,
  isValidInstance?: (v: unknown) => boolean,
): Record<string, unknown> {
  if (
    typeof value !== "object" ||
    value === null ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    throw MasteringError.outOfRange(field, detail);
  }
  const proto = Object.getPrototypeOf(value);
  if (
    proto !== Object.prototype &&
    proto !== null &&
    (isValidInstance === undefined || !isValidInstance(value))
  ) {
    throw MasteringError.outOfRange(field, detail);
  }
  for (const key of FORBIDDEN_PROTO_KEYS) {
    if (hasOwn.call(value, key)) {
      throw MasteringError.outOfRange(
        field,
        `forbidden own property '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/** Read an own property from `obj` once, ignoring prototype chain (**CWE-1321**). */
export function readOwnProp(
  obj: Record<string, unknown>,
  key: string,
): unknown {
  if (FORBIDDEN_PROTO_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key) ? obj[key] : undefined;
}

/** Validate a strict safe non-negative integer (`0..=Number.MAX_SAFE_INTEGER`). */
export function validateSafeInt(field: string, value: unknown): number {
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw MasteringError.nonFiniteInput(field);
  }
  if (
    typeof value !== "number" ||
    !Number.isSafeInteger(value) ||
    value < 0
  ) {
    throw MasteringError.outOfRange(
      field,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a strict safe integer (positive, zero, or negative). */
export function validateSignedSafeInt(field: string, value: unknown): number {
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw MasteringError.nonFiniteInput(field);
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw MasteringError.outOfRange(
      field,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

const validBudgets = new WeakSet<WorkBudget>();

/**
 * Explicit deterministic CPU work budget (**CWE-400**).
 *
 * Enforces `limit <= MAX_WORK_BUDGET` at construction, zeroes `_remaining = 0`
 * before throwing `WorkBudgetExceeded` on exhaustion, and is authenticated via
 * `instanceof WorkBudget` plus a private `WeakSet`.
 */
export class WorkBudget {
  private _remaining: number;
  private readonly _limit: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    const validLimit = validateSafeInt("limit", limit);
    if (validLimit > MAX_WORK_BUDGET) {
      throw MasteringError.limitExceeded(
        "MAX_WORK_BUDGET",
        validLimit,
        MAX_WORK_BUDGET,
      );
    }
    this._remaining = validLimit;
    this._limit = validLimit;
    validBudgets.add(this);
  }

  /** Create a `WorkBudget` initialized to `MAX_WORK_BUDGET`. */
  static defaultMax(): WorkBudget {
    return new WorkBudget(MAX_WORK_BUDGET);
  }

  /** Remaining unspent work units. */
  remaining(): number {
    return this._remaining;
  }

  /** Configured work budget ceiling. */
  limit(): number {
    return this._limit;
  }

  /** Total work units consumed so far. */
  used(): number {
    return Math.max(0, this._limit - this._remaining);
  }

  /** Return an independent copy of this budget snapshot. */
  clone(): WorkBudget {
    const copy = new WorkBudget(this._limit);
    copy._remaining = this._remaining;
    return copy;
  }

  /** Charge `units` against remaining budget, zeroing on exhaustion. */
  charge(units: number): void {
    const u = validateSafeInt("units", units);
    if (u > this._remaining) {
      const rem = this._remaining;
      this._remaining = 0;
      throw MasteringError.workBudgetExceeded(u, rem, this._limit);
    }
    this._remaining -= u;
  }

  /** Zero remaining budget and throw `WorkBudgetExceeded`. */
  failExhausted(requested: number): never {
    const req = validateSafeInt("requested", requested);
    const rem = this._remaining;
    this._remaining = 0;
    throw MasteringError.workBudgetExceeded(req, rem, this._limit);
  }
}

/** Validate that `budget` is a genuine, registered `WorkBudget` instance. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validBudgets.has(budget)) {
    throw MasteringError.outOfRange("budget", "must be a WorkBudget");
  }
  return budget;
}

/** Flush `-0.0`, non-finite floats, and magnitudes `< SUBNORMAL_THRESHOLD` to `+0.0`. */
export function flushDenormalUnchecked(x: unknown): number {
  if (typeof x !== "number") {
    throw MasteringError.nonFiniteInput("x");
  }
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/** Reject non-numbers, `NaN`, and `±Inf` (**CWE-20**). */
export function validateFinite(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw MasteringError.nonFiniteInput(field);
  }
  return value;
}

/** Validate finite scalar and canonicalize `-0.0` / subnormals to `+0.0`. */
export function canonicalizeScalar(field: string, value: unknown): number {
  return flushDenormalUnchecked(validateFinite(field, value));
}

/** Canonicalize an output scalar, rejecting non-finite and `> MAX_SAMPLE_AMPLITUDE`. */
export function canonicalizeSample(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw MasteringError.nonFiniteOutput();
  }
  if (Math.abs(x) > MAX_SAMPLE_AMPLITUDE) {
    throw MasteringError.outOfRange(
      "output_sample",
      `output sample magnitude |${x}| exceeds MAX_SAMPLE_AMPLITUDE (${MAX_SAMPLE_AMPLITUDE})`,
    );
  }
  return flushDenormalUnchecked(x);
}

/** Validate finite input sample `|x| <= MAX_SAMPLE_AMPLITUDE` and FTZ. */
export function validateSample(value: unknown): number {
  const v = validateFinite("sample", value);
  if (Math.abs(v) > MAX_SAMPLE_AMPLITUDE) {
    throw MasteringError.outOfRange(
      "sample",
      `sample magnitude |${v}| exceeds MAX_SAMPLE_AMPLITUDE (${MAX_SAMPLE_AMPLITUDE})`,
    );
  }
  return flushDenormalUnchecked(v);
}

/**
 * Validate a finite scalar within `[lo, hi]` *before* FTZ canonicalization,
 * so `-5e-324` on `[0.0, 1.0]` fails closed.
 */
export function validateRange(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const v = validateFinite(field, value);
  if (v < lo || v > hi) {
    throw MasteringError.outOfRange(field, `must be in [${lo}, ${hi}], got ${v}`);
  }
  return flushDenormalUnchecked(v);
}

/**
 * Validate a strictly positive divisor parameter (`0.0`, `-0.0`, or magnitudes
 * `< SUBNORMAL_THRESHOLD` flush to `0.0` and fail with `ZeroDivision`).
 */
export function validatePositiveNonzero(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const v = flushDenormalUnchecked(validateFinite(field, value));
  if (v === 0.0) {
    throw MasteringError.zeroDivision(field);
  }
  if (v < lo || v > hi) {
    throw MasteringError.outOfRange(field, `must be in [${lo}, ${hi}], got ${v}`);
  }
  return v;
}

/** Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`. */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validatePositiveNonzero(
    "sample_rate_hz",
    sampleRateHz,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
  );
  if (!Number.isFinite(1.0 / sr)) {
    throw MasteringError.outOfRange(
      "sample_rate_hz",
      "reciprocal sample rate is non-finite",
    );
  }
  return sr;
}

/** Check whether `data` is a genuine, non-detached `Float64Array` (**CWE-1321**). */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  if (
    !ArrayBuffer.isView(data) ||
    !(data instanceof Float64Array) ||
    Object.getPrototypeOf(data) !== Float64Array.prototype ||
    (typedArrayTagGetter !== undefined &&
      typedArrayTagGetter.call(data) !== "Float64Array") ||
    hasOwn.call(data, "length") ||
    hasOwn.call(data, "byteLength") ||
    hasOwn.call(data, "byteOffset") ||
    hasOwn.call(data, "set") ||
    hasOwn.call(data, "subarray")
  ) {
    return false;
  }
  const buf = data.buffer as ArrayBuffer & { readonly detached?: boolean };
  if (buf.detached === true) {
    return false;
  }
  return true;
}

/** Check whether `value` is a genuine plain `Array` (`Object.getPrototypeOf === Array.prototype`). */
export function isPlainArray(value: unknown): value is unknown[] {
  return (
    Array.isArray(value) && Object.getPrototypeOf(value) === Array.prototype
  );
}

/**
 * Snapshot a plain JS `Array` once (`reads === 1`) verifying own indices (no holes)
 * (**CWE-1321 / CWE-367**).
 */
export function snapshotPlainArrayElements(
  arr: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] {
  if (!isPlainArray(arr)) {
    throw MasteringError.shapeMismatch(
      `${safeText(field)} must be a plain Array, got ${safeFormatValue(arr)}`,
    );
  }
  const len = arr.length;
  if (len > maxLen) {
    throw MasteringError.limitExceeded(limitName, len, maxLen);
  }
  const out = new Array<unknown>(len);
  for (let i = 0; i < len; i++) {
    if (!hasOwn.call(arr, i)) {
      throw MasteringError.shapeMismatch(
        `${safeText(field)}[${i}] is a sparse hole`,
      );
    }
    out[i] = arr[i];
  }
  return out;
}

/**
 * Validate a read-only audio block's `O(C)` shape and snapshot outer channel
 * references once (`reads === 1`) without touching sample elements yet.
 */
export function validateReadonlyBlockShape(
  expectedChannels: number | null,
  expectedFrames: number | null,
  channels: unknown,
): {
  readonly channels: number;
  readonly frames: number;
  readonly rawChannels: readonly (Float64Array | readonly number[])[];
} {
  if (!isPlainArray(channels)) {
    throw MasteringError.shapeMismatch(
      `channels must be an Array, got ${safeFormatValue(channels)}`,
    );
  }
  const chCount = validateChannels(channels.length);
  if (expectedChannels !== null && chCount !== expectedChannels) {
    throw MasteringError.shapeMismatch(
      `expected ${expectedChannels} channels, got ${chCount}`,
    );
  }
  const rawChannels: Array<Float64Array | readonly number[]> = [];
  for (let idx = 0; idx < chCount; idx++) {
    if (!hasOwn.call(channels, idx)) {
      throw MasteringError.shapeMismatch(`channels[${idx}] is missing`);
    }
    const ch = channels[idx];
    if (isRealFloat64Array(ch) || isPlainArray(ch)) {
      if (ch.length > MAX_INPUT_FRAMES) {
        throw MasteringError.limitExceeded(
          "MAX_INPUT_FRAMES",
          ch.length,
          MAX_INPUT_FRAMES,
        );
      }
      rawChannels.push(ch as Float64Array | readonly number[]);
    } else {
      throw MasteringError.shapeMismatch(
        `channels[${idx}] must be a Float64Array or Array, got ${safeFormatValue(ch)}`,
      );
    }
  }
  const frames = chCount > 0 ? rawChannels[0].length : 0;
  if (expectedFrames !== null && frames !== expectedFrames) {
    throw MasteringError.shapeMismatch(
      `expected ${expectedFrames} frames, got ${frames}`,
    );
  }
  for (let idx = 0; idx < chCount; idx++) {
    if (rawChannels[idx].length !== frames) {
      throw MasteringError.shapeMismatch(
        `channel ${idx} length ${rawChannels[idx].length} does not match channel 0 length ${frames}`,
      );
    }
  }
  return { channels: chCount, frames, rawChannels };
}

/**
 * Validate a mutable multi-channel block's `O(C)` shape, reject aliased or
 * overlapping `Float64Array` slices, and snapshot channel references once.
 */
export function validateMutableBlockShape(
  expectedChannels: number,
  channels: unknown,
): {
  readonly frames: number;
  readonly rawChannels: readonly MutableAudioChannel[];
} {
  if (!isPlainArray(channels)) {
    throw MasteringError.shapeMismatch(
      `channels must be an Array, got ${safeFormatValue(channels)}`,
    );
  }
  if (channels.length !== expectedChannels) {
    throw MasteringError.shapeMismatch(
      `expected ${expectedChannels} channels, got ${channels.length}`,
    );
  }
  const rawChannels: MutableAudioChannel[] = [];
  for (let idx = 0; idx < expectedChannels; idx++) {
    if (!hasOwn.call(channels, idx)) {
      throw MasteringError.shapeMismatch(`channels[${idx}] is missing`);
    }
    const ch = channels[idx];
    if (isRealFloat64Array(ch)) {
      if (ch.length > MAX_INPUT_FRAMES) {
        throw MasteringError.limitExceeded(
          "MAX_INPUT_FRAMES",
          ch.length,
          MAX_INPUT_FRAMES,
        );
      }
      rawChannels.push(ch);
    } else if (isPlainArray(ch)) {
      if (ch.length > MAX_INPUT_FRAMES) {
        throw MasteringError.limitExceeded(
          "MAX_INPUT_FRAMES",
          ch.length,
          MAX_INPUT_FRAMES,
        );
      }
      rawChannels.push(ch as number[]);
    } else {
      throw MasteringError.shapeMismatch(
        `channels[${idx}] must be a Float64Array or Array, got ${safeFormatValue(ch)}`,
      );
    }
  }
  const frames = expectedChannels > 0 ? rawChannels[0].length : 0;
  for (let idx = 0; idx < expectedChannels; idx++) {
    if (rawChannels[idx].length !== frames) {
      throw MasteringError.shapeMismatch(
        `channel ${idx} length ${rawChannels[idx].length} does not match channel 0 length ${frames}`,
      );
    }
  }
  for (let i = 0; i < expectedChannels; i++) {
    const a = rawChannels[i];
    const aIsF64 = isRealFloat64Array(a);
    const aStart = aIsF64 ? a.byteOffset : 0;
    const aEnd = aIsF64 ? aStart + a.byteLength : 0;
    for (let j = i + 1; j < expectedChannels; j++) {
      const b = rawChannels[j];
      if (a === b) {
        throw MasteringError.shapeMismatch(
          `channels[${i}] and channels[${j}] alias the same channel buffer`,
        );
      }
      if (aIsF64 && isRealFloat64Array(b) && a.buffer === b.buffer) {
        const bStart = b.byteOffset;
        const bEnd = bStart + b.byteLength;
        if (aStart < bEnd && bStart < aEnd) {
          throw MasteringError.shapeMismatch(
            `channels[${i}] and channels[${j}] overlap on the same ArrayBuffer`,
          );
        }
      }
    }
  }
  return { frames, rawChannels };
}

/**
 * Check `upfront + innerEst` against `MAX_WORK_BUDGET` and `budget.remaining()`
 * using checked `BigInt` arithmetic before allocating or scanning, then charge
 * `upfront` (`channels * frames`).
 */
export function checkAndChargeBlockBudget(
  budget: WorkBudget,
  channels: number,
  frames: number,
  innerEst: number | bigint,
): void {
  const ch = validateSafeInt("channels", channels);
  const fr = validateSafeInt("frames", frames);
  const estBig =
    typeof innerEst === "bigint"
      ? innerEst
      : BigInt(validateSafeInt("estimated_inner_units", innerEst));
  const upfrontBig = BigInt(ch) * BigInt(fr);
  if (upfrontBig > U64_MAX) {
    throw MasteringError.checkedOverflow("channels * frames");
  }
  const totalBig = upfrontBig + estBig;
  if (totalBig > U64_MAX) {
    throw MasteringError.checkedOverflow("work_budget");
  }
  const maxBig = BigInt(MAX_WORK_BUDGET);
  const remBig = BigInt(budget.remaining());
  if (totalBig > maxBig || totalBig > remBig) {
    const cappedReq =
      totalBig > BigInt(Number.MAX_SAFE_INTEGER)
        ? Number.MAX_SAFE_INTEGER
        : Number(totalBig);
    budget.failExhausted(cappedReq);
  }
  budget.charge(Number(upfrontBig));
}

/**
 * Snapshot read-only channels in a single pass (`reads === 1`) into clean,
 * FTZ-canonicalized `Float64Array[]` buffers, validating finiteness and
 * `|x| <= MAX_SAMPLE_AMPLITUDE`.
 */
export function snapshotReadonlyBlock(
  rawChannels: readonly (Float64Array | readonly number[])[],
  frames: number,
): Float64Array[] {
  const chCount = rawChannels.length;
  const out: Float64Array[] = [];
  for (let c = 0; c < chCount; c++) {
    const src = rawChannels[c];
    const clean = new Float64Array(frames);
    if (isRealFloat64Array(src)) {
      for (let i = 0; i < frames; i++) {
        clean[i] = validateSample(src[i]);
      }
    } else {
      for (let i = 0; i < frames; i++) {
        if (!hasOwn.call(src, i)) {
          throw MasteringError.nonFiniteInput("sample");
        }
        clean[i] = validateSample(src[i]);
      }
    }
    out.push(clean);
  }
  return out;
}

/**
 * Snapshot mutable channels in a single pass (`reads === 1`) into:
 * - `staged`: FTZ-canonicalized `Float64Array[]` for DSP mutation
 * - `originals`: exact pre-mutation `Float64Array[]` for zero-reread rollback
 */
export function snapshotMutableBlock(
  rawChannels: readonly MutableAudioChannel[],
  frames: number,
): {
  readonly staged: Float64Array[];
  readonly originals: Float64Array[];
} {
  const chCount = rawChannels.length;
  const staged: Float64Array[] = [];
  const originals: Float64Array[] = [];
  for (let c = 0; c < chCount; c++) {
    const src = rawChannels[c];
    const clean = new Float64Array(frames);
    const orig = new Float64Array(frames);
    if (isRealFloat64Array(src)) {
      for (let i = 0; i < frames; i++) {
        const raw = src[i];
        clean[i] = validateSample(raw);
        orig[i] = raw;
      }
    } else {
      for (let i = 0; i < frames; i++) {
        if (!hasOwn.call(src, i)) {
          throw MasteringError.nonFiniteInput("sample");
        }
        const raw = src[i];
        clean[i] = validateSample(raw);
        orig[i] = raw;
      }
    }
    staged.push(clean);
    originals.push(orig);
  }
  return { staged, originals };
}

/**
 * Atomically write all staged channel buffers back into caller targets using
 * pre-snapshotted `originals` for rollback on failure (never re-reading caller
 * buffers).
 */
export function writeBackBlockInplace(
  rawChannels: readonly MutableAudioChannel[],
  stagedOut: readonly Float64Array[],
  originals: readonly Float64Array[],
): void {
  const numCh = rawChannels.length;
  let writtenCh = 0;
  let partialIdx = 0;
  try {
    for (let c = 0; c < numCh; c++) {
      const dst = rawChannels[c];
      const src = stagedOut[c];
      const n = src.length;
      partialIdx = 0;
      for (let i = 0; i < n; i++) {
        dst[i] = src[i];
        partialIdx = i + 1;
      }
      writtenCh = c + 1;
    }
  } catch {
    try {
      if (writtenCh < numCh) {
        const dst = rawChannels[writtenCh];
        const bak = originals[writtenCh];
        for (let j = 0; j < partialIdx; j++) {
          dst[j] = bak[j];
        }
      }
      for (let c = 0; c < writtenCh; c++) {
        const dst = rawChannels[c];
        const bak = originals[c];
        for (let j = 0; j < bak.length; j++) {
          dst[j] = bak[j];
        }
      }
    } catch {
      // Best-effort rollback on hostile read-only targets.
    }
    throw MasteringError.shapeMismatch(
      "target sequence does not support float item assignment",
    );
  }
}

/**
 * Verify the Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`,
 * `1 - a1 + a2 > 0`) and exact maximum discrete pole radius `< 1.0`.
 */
export function verifyBiquadPoles(a1: unknown, a2: unknown): number {
  if (typeof a1 !== "number" || !Number.isFinite(a1)) {
    throw MasteringError.unstableFilter("non-finite denominator a1");
  }
  if (typeof a2 !== "number" || !Number.isFinite(a2)) {
    throw MasteringError.unstableFilter("non-finite denominator a2");
  }
  if (Math.abs(a2) >= 1.0 || 1.0 + a1 + a2 <= 0.0 || 1.0 - a1 + a2 <= 0.0) {
    throw MasteringError.unstableFilter(
      `Jury stability triangle violated (a1=${a1}, a2=${a2})`,
    );
  }
  const disc = a1 * a1 - 4.0 * a2;
  let maxRadius: number;
  if (disc < 0.0) {
    if (a2 < 0.0) {
      throw MasteringError.unstableFilter(
        "negative a2 with negative discriminant",
      );
    }
    maxRadius = Math.sqrt(a2);
  } else {
    maxRadius = (Math.abs(a1) + Math.sqrt(disc)) * 0.5;
  }
  if (!Number.isFinite(maxRadius) || maxRadius >= 1.0) {
    throw MasteringError.unstableFilter(`pole radius ${maxRadius} >= 1.0`);
  }
  return maxRadius;
}

/** Normalized DFII-T 2nd-order biquad coefficients (`a0 = 1.0`), frozen. */
export interface BiquadCoeffs {
  readonly b0: number;
  readonly b1: number;
  readonly b2: number;
  readonly a1: number;
  readonly a2: number;
  readonly maxPoleRadius: number;
}

/** Normalize raw biquad coefficients (`b0, b1, b2, a0, a1, a2`), prove `|p| < 1.0`, and freeze. */
export function finalizeBiquad(
  b0: unknown,
  b1: unknown,
  b2: unknown,
  a0: unknown,
  a1: unknown,
  a2: unknown,
): BiquadCoeffs {
  if (typeof a0 !== "number" || !Number.isFinite(a0)) {
    throw MasteringError.nonFiniteInput("a0");
  }
  if (a0 === 0.0) {
    throw MasteringError.zeroDivision("a0");
  }
  if (
    typeof b0 !== "number" ||
    !Number.isFinite(b0) ||
    typeof b1 !== "number" ||
    !Number.isFinite(b1) ||
    typeof b2 !== "number" ||
    !Number.isFinite(b2)
  ) {
    throw MasteringError.unstableFilter("non-finite biquad numerator");
  }
  if (
    typeof a1 !== "number" ||
    !Number.isFinite(a1) ||
    typeof a2 !== "number" ||
    !Number.isFinite(a2)
  ) {
    throw MasteringError.unstableFilter("non-finite denominator coefficients");
  }
  const invA0 = 1.0 / a0;
  const b0n = flushDenormalUnchecked(b0 * invA0);
  const b1n = flushDenormalUnchecked(b1 * invA0);
  const b2n = flushDenormalUnchecked(b2 * invA0);
  const a1n = flushDenormalUnchecked(a1 * invA0);
  const a2n = flushDenormalUnchecked(a2 * invA0);
  const maxPoleRadius = verifyBiquadPoles(a1n, a2n);
  return Object.freeze({
    b0: b0n,
    b1: b1n,
    b2: b2n,
    a1: a1n,
    a2: a2n,
    maxPoleRadius,
  });
}

const validBiquadStates = new WeakSet<BiquadState>();

/** Per-channel DFII-T 2nd-order biquad delay state. */
export class BiquadState {
  z1 = 0.0;
  z2 = 0.0;

  constructor() {
    validBiquadStates.add(this);
  }

  /** Clear filter delay state. */
  reset(): void {
    this.z1 = 0.0;
    this.z2 = 0.0;
  }

  /** Return an independent copy of this filter state. */
  clone(): BiquadState {
    const st = new BiquadState();
    st.z1 = this.z1;
    st.z2 = this.z2;
    return st;
  }

  /** Filter one sample via Direct Form II Transposed with pole & finiteness checks. */
  process(c: BiquadCoeffs, x: number): number {
    const rec = assertPlainRecord(c, "c", "must be a BiquadCoeffs");
    const b0 = readOwnProp(rec, "b0");
    const b1 = readOwnProp(rec, "b1");
    const b2 = readOwnProp(rec, "b2");
    const a1 = readOwnProp(rec, "a1");
    const a2 = readOwnProp(rec, "a2");
    if (
      typeof b0 !== "number" ||
      !Number.isFinite(b0) ||
      typeof b1 !== "number" ||
      !Number.isFinite(b1) ||
      typeof b2 !== "number" ||
      !Number.isFinite(b2)
    ) {
      throw MasteringError.unstableFilter("non-finite biquad numerator");
    }
    const a1n = a1 as number;
    const a2n = a2 as number;
    verifyBiquadPoles(a1n, a2n);
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw MasteringError.nonFiniteInput("x");
    }
    const out = b0 * x + this.z1;
    const nextZ1 = b1 * x - a1n * out + this.z2;
    const nextZ2 = b2 * x - a2n * out;
    if (
      !Number.isFinite(out) ||
      !Number.isFinite(nextZ1) ||
      !Number.isFinite(nextZ2)
    ) {
      throw MasteringError.nonFiniteOutput();
    }
    this.z1 = flushDenormalUnchecked(nextZ1);
    this.z2 = flushDenormalUnchecked(nextZ2);
    return flushDenormalUnchecked(out);
  }

  /** Fast internal DFII-T step when `c` has already been validated & frozen. */
  processTrusted(c: BiquadCoeffs, x: number): number {
    const out = c.b0 * x + this.z1;
    const nextZ1 = c.b1 * x - c.a1 * out + this.z2;
    const nextZ2 = c.b2 * x - c.a2 * out;
    if (
      !Number.isFinite(out) ||
      !Number.isFinite(nextZ1) ||
      !Number.isFinite(nextZ2)
    ) {
      throw MasteringError.nonFiniteOutput();
    }
    this.z1 = flushDenormalUnchecked(nextZ1);
    this.z2 = flushDenormalUnchecked(nextZ2);
    return flushDenormalUnchecked(out);
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof BiquadState) ||
      !validBiquadStates.has(this) ||
      !(other instanceof BiquadState) ||
      !validBiquadStates.has(other)
    ) {
      return false;
    }
    return this.z1 === other.z1 && this.z2 === other.z2;
  }
}

/** Convert finite decibels to linear amplitude `10^(db / 20)`. */
export function dbToLinear(db: unknown): number {
  const d = validateFinite("db", db);
  const lin = Math.pow(10.0, d / 20.0);
  if (!Number.isFinite(lin)) {
    throw MasteringError.outOfRange(
      "db",
      `linear conversion overflowed for ${d} dB`,
    );
  }
  return flushDenormalUnchecked(lin);
}

/** Convert linear amplitude to dBFS floored at `MIN_GAIN_DB` (`-144.0`). */
export function linearToDbFloored(amp: unknown): number {
  const fx = validateFinite("amp", amp);
  if (fx <= 0.0) {
    return MIN_GAIN_DB;
  }
  const db = 20.0 * Math.log10(fx);
  if (!Number.isFinite(db)) {
    throw MasteringError.nonFiniteOutput();
  }
  return flushDenormalUnchecked(Math.max(db, MIN_GAIN_DB));
}

/** Compute exponential smoothing coefficient `exp(-1 / (ms * 0.001 * fs))`. */
export function timeConstantCoeff(ms: number, sampleRateHz: number): number {
  const validMs = validateFinite("ms", ms);
  if (validMs < 0.0) {
    throw MasteringError.outOfRange("ms", `must be >= 0.0, got ${validMs}`);
  }
  const cleanMs = flushDenormalUnchecked(validMs);
  const rate = validateSampleRate(sampleRateHz);
  if (cleanMs === 0.0) {
    return 0.0;
  }
  const samples = cleanMs * 0.001 * rate;
  if (!Number.isFinite(samples)) {
    throw MasteringError.checkedOverflow("ms");
  }
  const c = Math.exp(-1.0 / samples);
  return Math.min(1.0, Math.max(0.0, c));
}

/** Convert validated milliseconds in `[0.0, maxMs]` to discrete frames. */
export function msToSamples(
  field: string,
  ms: number,
  maxMs: number,
  sampleRateHz: number,
): number {
  const validatedMs = validateRange(field, ms, 0.0, maxMs);
  const rate = validateSampleRate(sampleRateHz);
  if (validatedMs === 0.0) {
    return 0;
  }
  const raw = validatedMs * 0.001 * rate;
  if (!Number.isFinite(raw) || raw < 0.0) {
    throw MasteringError.checkedOverflow(field);
  }
  return Math.round(raw);
}

// ---- Warrant v1 exact-domain validators (audio-mastering-fx.warrant) -------

/** Warrant exact-domain `validate_channels(ch)` check (`1..=16`). */
export function validateChannels(channels: unknown): number {
  const ch = validateSignedSafeInt("channels", channels);
  if (ch < 0) {
    throw MasteringError.outOfRange("channels", "must be >= 1");
  }
  if (ch === 0) {
    throw MasteringError.zeroDimension("channels");
  }
  if (ch > MAX_CHANNELS) {
    throw MasteringError.limitExceeded("MAX_CHANNELS", ch, MAX_CHANNELS);
  }
  return ch;
}

/** Warrant exact-domain `validate_input_frames(frames)` check (`0..=1_048_576`). */
export function validateInputFrames(frames: unknown): number {
  const f = validateSignedSafeInt("frames", frames);
  if (f < 0) {
    throw MasteringError.outOfRange("frames", "must be >= 0");
  }
  if (f > MAX_INPUT_FRAMES) {
    throw MasteringError.limitExceeded(
      "MAX_INPUT_FRAMES",
      f,
      MAX_INPUT_FRAMES,
    );
  }
  return f;
}

/** Warrant exact-domain `validate_work_budget(ch, frames, ops)` check. */
export function validateWorkBudget(
  ch: unknown,
  frames: unknown,
  ops: unknown,
): number {
  const c = validateSignedSafeInt("ch", ch);
  const f = validateSignedSafeInt("frames", frames);
  const o = validateSignedSafeInt("ops", ops);
  if (c < 0 || f < 0 || o < 0) {
    throw MasteringError.outOfRange("work_budget", "must be >= 0");
  }
  if (c === 0) {
    throw MasteringError.zeroDimension("channels");
  }
  if (c > MAX_CHANNELS) {
    throw MasteringError.limitExceeded("MAX_CHANNELS", c, MAX_CHANNELS);
  }
  if (f > MAX_INPUT_FRAMES) {
    throw MasteringError.limitExceeded(
      "MAX_INPUT_FRAMES",
      f,
      MAX_INPUT_FRAMES,
    );
  }
  const samples = BigInt(c) * BigInt(f);
  if (samples > U64_MAX) {
    throw MasteringError.checkedOverflow("channels * frames");
  }
  const total = samples * BigInt(o);
  if (total > U64_MAX) {
    throw MasteringError.checkedOverflow("work_total");
  }
  if (total > BigInt(MAX_WORK_BUDGET)) {
    const actual =
      total > BigInt(Number.MAX_SAFE_INTEGER)
        ? Number.MAX_SAFE_INTEGER
        : Number(total);
    throw MasteringError.workBudgetExceeded(
      actual,
      MAX_WORK_BUDGET,
      MAX_WORK_BUDGET,
    );
  }
  return Number(total);
}

/** Warrant exact-domain `validate_convolver_bounds(ir_len, block_size)` check. */
export function validateConvolverBounds(
  irLen: unknown,
  blockSize: unknown,
): boolean {
  const ir = validateSignedSafeInt("ir_len", irLen);
  const b = validateSignedSafeInt("block_size", blockSize);
  if (ir < 0 || b < 0) {
    throw MasteringError.outOfRange("convolver", "must be >= 0");
  }
  if (ir === 0) {
    throw MasteringError.zeroDimension("ir_len");
  }
  if (ir > MAX_IR_SAMPLES) {
    throw MasteringError.limitExceeded("MAX_IR_SAMPLES", ir, MAX_IR_SAMPLES);
  }
  if (
    b !== 64 &&
    b !== 128 &&
    b !== 256 &&
    b !== 512 &&
    b !== 1_024 &&
    b !== 2_048 &&
    b !== 4_096
  ) {
    throw MasteringError.outOfRange(
      "block_size",
      `block_size must be a power of two in [64, 4096], got ${b}`,
    );
  }
  if (ir > MAX_PARTITIONS * b) {
    const parts = Math.floor((ir + b - 1) / b);
    throw MasteringError.limitExceeded("MAX_PARTITIONS", parts, MAX_PARTITIONS);
  }
  return true;
}

/** Warrant exact-domain `validate_crossovers_hz(f0, f1, f2, max_hz)` check. */
export function validateCrossoversHz(
  f0: unknown,
  f1: unknown,
  f2: unknown,
  maxHz: unknown,
): boolean {
  const v0 = validateSignedSafeInt("f0", f0);
  const v1 = validateSignedSafeInt("f1", f1);
  const v2 = validateSignedSafeInt("f2", f2);
  const vm = validateSignedSafeInt("max_hz", maxHz);
  if (v0 < 0 || v1 < 0 || v2 < 0 || vm < 0) {
    throw MasteringError.outOfRange("crossover_hz", "must be >= 0");
  }
  if (v0 < 20 || v2 > vm) {
    throw MasteringError.outOfRange(
      "crossover_hz",
      `crossovers [${v0}, ${v1}, ${v2}] out of [20, ${vm}]`,
    );
  }
  if (v0 >= v1 || v1 >= v2) {
    throw MasteringError.outOfRange(
      "crossover_hz",
      `crossovers [${v0}, ${v1}, ${v2}] not strictly ascending`,
    );
  }
  return true;
}

/** Warrant exact-domain `validate_graphic_gain_cdb(gain_cdb)` check (`[-1800, 1800]`). */
export function validateGraphicGainCdb(gainCdb: unknown): number {
  const g = validateSignedSafeInt("gain_cdb", gainCdb);
  if (g < -1_800 || g > 1_800) {
    throw MasteringError.outOfRange(
      "gain_cdb",
      `must be in [-1800, 1800], got ${g}`,
    );
  }
  return g;
}

/** Warrant exact-domain `validate_multiband_ratio_centi(ratio_centi)` check (`[100, 2000]`). */
export function validateMultibandRatioCenti(ratioCenti: unknown): number {
  const r = validateSignedSafeInt("ratio_centi", ratioCenti);
  if (r < 0) {
    throw MasteringError.outOfRange("ratio_centi", "must be >= 0");
  }
  if (r === 0) {
    throw MasteringError.zeroDivision("ratio_centi");
  }
  if (r < 100 || r > 2_000) {
    throw MasteringError.outOfRange(
      "ratio_centi",
      `must be in [100, 2000], got ${r}`,
    );
  }
  return r;
}

/** Warrant exact-domain `validate_duck_db_centi(duck_cdb)` check (`[0, 4800]`). */
export function validateDuckDbCenti(duckCdb: unknown): number {
  const d = validateSignedSafeInt("duck_cdb", duckCdb);
  if (d < 0 || d > 4_800) {
    throw MasteringError.outOfRange(
      "duck_cdb",
      `must be in [0, 4800], got ${d}`,
    );
  }
  return d;
}

/** Warrant exact-domain `validate_ms_width_milli(width_milli)` check (`[0, 2000]`). */
export function validateMsWidthMilli(widthMilli: unknown): number {
  const w = validateSignedSafeInt("width_milli", widthMilli);
  if (w < 0 || w > 2_000) {
    throw MasteringError.outOfRange(
      "width_milli",
      `must be in [0, 2000], got ${w}`,
    );
  }
  return w;
}

/** Warrant exact-domain `validate_wet_dry_milli(wet_milli)` check (`[0, 1000]`). */
export function validateWetDryMilli(wetMilli: unknown): number {
  const w = validateSignedSafeInt("wet_milli", wetMilli);
  if (w < 0 || w > 1_000) {
    throw MasteringError.outOfRange(
      "wet_milli",
      `must be in [0, 1000], got ${w}`,
    );
  }
  return w;
}
