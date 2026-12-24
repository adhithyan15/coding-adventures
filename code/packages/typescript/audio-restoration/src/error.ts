/**
 * Security bounds, numeric hygiene, shared `WorkBudget`, Jury pole
 * verification, and fail-closed error taxonomy for `audio-restoration` (`AUD03`).
 *
 * ## Literate Design & Security Hardening
 *
 * Every public constructor, processor, and chain entry point enforces upfront
 * bounds and fail-closed validation before allocating buffers or mutating state:
 *
 * - **CWE-20 (Improper Input Validation)**: Non-finite floats (`NaN`, `±Inf`),
 *   out-of-range parameters, excessive sample amplitudes (`|x| > 1.0e6`),
 *   negative zero (`-0.0`), and subnormals (`|x| < 1.0e-30`) are rejected or
 *   canonicalized to `+0.0`. Raw numeric bounds are always checked *before*
 *   Flush-to-Zero canonicalization so `-5e-324` on `[0.0, 1.0]` fails closed.
 * - **CWE-190 / CWE-369 (Integer Overflow / Divide-by-Zero)**: Strict
 *   `Number.isSafeInteger` checks on counts/limits, zero-divisor guards on
 *   `sampleRateHz`, `q`, `ratio`, `a0`, and safe OLA normalization (`COLA_NORM_FLOOR`).
 * - **CWE-400 / CWE-407 (Resource Exhaustion / Algorithmic Complexity)**:
 *   Upfront caps (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`,
 *   `MAX_FFT_SIZE = 8_192`, `MAX_CLICK_RUN = 128`, `MAX_CLIP_RUN = 128`,
 *   `MAX_HUM_HARMONICS = 10`, `MAX_CHAIN_STAGES = 16`, `MAX_WORK_BUDGET = 2^28`)
 *   and shared `WorkBudget` charging across every outer and inner loop.
 * - **CWE-674 (Uncontrolled Recursion)**: Zero recursion across all modules.
 * - **CWE-1321 (Prototype Pollution)**: Own-property-only config reads and
 *   `Float64Array` brand verification (`ArrayBuffer.isView` + `Symbol.toStringTag`).
 */

/** Minimum supported channel count (`1`). */
export const MIN_CHANNELS = 1;

/** Maximum supported channel count (**CWE-400**: `16`). */
export const MAX_CHANNELS = 16;

/** Minimum supported audio sample rate in Hertz (**CWE-20**: `8,000` Hz). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported audio sample rate in Hertz (**CWE-400**: `384,000` Hz). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Maximum frames processed per call (**CWE-400**: `1,048,576` = `2^20`). */
export const MAX_INPUT_FRAMES = 1_048_576;

/** Maximum absolute audio sample amplitude accepted (**CWE-20**: `1.0e6`). */
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;

/** Flush-to-Zero (FTZ) canonicalization threshold (**CWE-20**: `1.0e-30`). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/**
 * Safe COLA overlap-add normalization floor (`1.0e-3`).
 *
 * Prevents dividing IFFT roundoff noise by tiny boundary `sum(w^2)` values
 * on silent edges.
 */
export const COLA_NORM_FLOOR = 1.0e-3;

/** Minimum STFT FFT size (`64`). */
export const MIN_FFT_SIZE = 64;

/** Maximum STFT FFT size (**CWE-400**: `8,192`). */
export const MAX_FFT_SIZE = 8_192;

/** Maximum spectral noise reduction in decibels (`[0.0, 48.0]`). */
export const MAX_REDUCTION_DB = 48.0;

/** Maximum one-sided spectral frequency smoothing radius in bins (`<= 15`). */
export const MAX_FREQ_SMOOTHING_BINS = 15;

/** Maximum strided frames sampled for median noise floor estimation (**CWE-400**). */
export const MAX_NOISE_STAT_FRAMES = 512;

/** Maximum contiguous click run length repaired by `DeClicker` (**CWE-400**: `128`). */
export const MAX_CLICK_RUN = 128;

/** Maximum odd sliding-window width for `DeClicker` (**CWE-400**: `65`). */
export const MAX_CLICK_WINDOW = 65;

/** Maximum contiguous clipped run length repaired by `DeClipper` (**CWE-400**: `128`). */
export const MAX_CLIP_RUN = 128;

/** Minimum peak clipping threshold (`0.1`). */
export const MIN_CLIP_THRESHOLD = 0.1;

/** Maximum peak clipping threshold (`1.0`). */
export const MAX_CLIP_THRESHOLD = 1.0;

/** Maximum harmonic count for `DeHummer` (`1..=10`). */
export const MAX_HUM_HARMONICS = 10;

/** Minimum de-esser sibilance center frequency in Hertz (`2,000.0` Hz). */
export const MIN_DEESS_FREQ_HZ = 2_000.0;

/** Maximum de-esser sibilance center frequency in Hertz (`12,000.0` Hz). */
export const MAX_DEESS_FREQ_HZ = 12_000.0;

/** Minimum de-esser compression ratio (`1.0:1`). */
export const MIN_DEESS_RATIO = 1.0;

/** Maximum de-esser compression ratio (`20.0:1`). */
export const MAX_DEESS_RATIO = 20.0;

/** Minimum 1-pole DC blocker pole radius `R` (`0.95`). */
export const MIN_DC_POLE_R = 0.95;

/** Maximum 1-pole DC blocker pole radius `R` (`0.9999`, bounding `1 - R >= 1e-4`). */
export const MAX_DC_POLE_R = 0.9999;

/** Maximum processing stages in `RestorationChain` (**CWE-400**: `16`). */
export const MAX_CHAIN_STAGES = 16;

/** Shared per-call loop work budget (**CWE-400 / CWE-407**: `2^28 = 268,435,456`). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Maximum stereo phase alignment lag search radius in frames (`1,024`). */
export const MAX_PHASE_LAG_FRAMES = 1_024;

/** Nyquist safety guard ratio (`freq_hz < 0.495 * sample_rate_hz`). */
export const NYQUIST_GUARD_RATIO = 0.495;

const hasOwn = Object.prototype.hasOwnProperty;

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

const MAX_FORMAT_LEN = 128;

/**
 * Safely format an untrusted value for error messages without invoking throwing
 * `Symbol` coercions or user-supplied `.toString()` / `.valueOf()` traps.
 */
export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  const t = typeof value;
  if (t === "boolean" || t === "number" || t === "bigint") {
    return String(value);
  }
  if (t === "symbol") {
    try {
      return Symbol.prototype.toString.call(value);
    } catch {
      return "Symbol(?)";
    }
  }
  if (t === "string") {
    const s = value as string;
    return s.length > MAX_FORMAT_LEN ? s.slice(0, MAX_FORMAT_LEN) + "..." : s;
  }
  if (t === "function") return "[Function]";
  if (Array.isArray(value)) return `[Array(${value.length})]`;
  if (ArrayBuffer.isView(value)) {
    const tag = typedArrayTagGetter?.call(value);
    return typeof tag === "string" ? `[${tag}(${value.byteLength})]` : "[ArrayBufferView]";
  }
  return "[object Object]";
}

/** Sanitize a field/context label to bounded printable text. */
export function safeText(text: unknown, fallback = "value"): string {
  if (typeof text !== "string" || text.length === 0) return fallback;
  return text.length > MAX_FORMAT_LEN ? text.slice(0, MAX_FORMAT_LEN) : text;
}

/** Return true if `value` is a non-null, non-array, non-typed-array plain object. */
export function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return (
    value !== null &&
    value !== undefined &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    !ArrayBuffer.isView(value)
  );
}

/** Read an own property from `obj`, ignoring prototype chain properties (**CWE-1321**). */
export function readOwnProp(obj: object, key: string): unknown {
  return hasOwn.call(obj, key) ? (obj as Record<string, unknown>)[key] : undefined;
}

/** Structured error kind discriminator for `RestorationError`. */
export type RestorationErrorKind =
  | "NonFiniteInput"
  | "InvalidParameter"
  | "ZeroDivision"
  | "ZeroDimension"
  | "LimitExceeded"
  | "ArithmeticOverflow"
  | "UnstableFilter"
  | "ShapeMismatch"
  | "MissingNoiseProfile"
  | "NonFiniteOutput";

export interface RestorationErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly detail?: string;
  readonly limit?: string;
  readonly actual?: number;
  readonly max?: number;
  readonly context?: string;
}

/** Fail-closed error taxonomy for `audio-restoration` (`AUD03`). */
export class RestorationError extends Error {
  readonly kind: RestorationErrorKind;
  readonly field?: string;
  readonly reason?: string;
  readonly detail?: string;
  readonly limit?: string;
  readonly actual?: number;
  readonly max?: number;
  readonly context?: string;

  constructor(
    kind: RestorationErrorKind,
    message: string,
    details: RestorationErrorDetails = {},
  ) {
    super(message);
    this.name = "RestorationError";
    this.kind = kind;
    this.field = details.field;
    this.reason = details.reason;
    this.detail = details.detail;
    this.limit = details.limit;
    this.actual = details.actual;
    this.max = details.max;
    this.context = details.context;
  }

  /** Create a `NonFiniteInput` error (**CWE-20**). */
  static nonFiniteInput(field: string): RestorationError {
    const sf = safeText(field);
    return new RestorationError(
      "NonFiniteInput",
      `non-finite input (NaN/Inf) for '${sf}'`,
      { field: sf },
    );
  }

  /** Create an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, reason: string): RestorationError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new RestorationError(
      "InvalidParameter",
      `invalid parameter '${sf}': ${sr}`,
      { field: sf, reason: sr },
    );
  }

  /** Create a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(field: string): RestorationError {
    const sf = safeText(field);
    return new RestorationError(
      "ZeroDivision",
      `zero divisor rejected for '${sf}'`,
      { field: sf },
    );
  }

  /** Create a `ZeroDimension` error (**CWE-20 / CWE-369**). */
  static zeroDimension(field: string): RestorationError {
    const sf = safeText(field);
    return new RestorationError(
      "ZeroDimension",
      `zero dimension rejected for '${sf}'`,
      { field: sf },
    );
  }

  /** Create a `LimitExceeded` error (**CWE-400 / CWE-407**). */
  static limitExceeded(
    limit: string,
    actual: number,
    maxValue: number,
  ): RestorationError {
    const sl = safeText(limit, "LIMIT");
    return new RestorationError(
      "LimitExceeded",
      `limit '${sl}' exceeded: ${actual} > ${maxValue}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Create an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): RestorationError {
    const sc = safeText(context, "arithmetic");
    return new RestorationError(
      "ArithmeticOverflow",
      `arithmetic overflow during ${sc}`,
      { context: sc },
    );
  }

  /** Create an `UnstableFilter` error (**CWE-20**). */
  static unstableFilter(detail: string): RestorationError {
    const sd = safeText(detail, "unstable");
    return new RestorationError(
      "UnstableFilter",
      `filter failed pole stability check: ${sd}`,
      { detail: sd },
    );
  }

  /** Create a `ShapeMismatch` error. */
  static shapeMismatch(detail: string): RestorationError {
    const sd = safeText(detail, "shape mismatch");
    return new RestorationError(
      "ShapeMismatch",
      `audio buffer shape mismatch: ${sd}`,
      { detail: sd },
    );
  }

  /** Create a `MissingNoiseProfile` error. */
  static missingNoiseProfile(): RestorationError {
    return new RestorationError(
      "MissingNoiseProfile",
      "spectral denoiser has no captured noise profile",
    );
  }

  /** Create a `NonFiniteOutput` error. */
  static nonFiniteOutput(): RestorationError {
    return new RestorationError(
      "NonFiniteOutput",
      "DSP computation produced non-finite output",
    );
  }
}

/** Validate a strict safe non-negative integer (`0..=Number.MAX_SAFE_INTEGER`). */
export function validateSafeInt(field: string, value: unknown): number {
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw RestorationError.nonFiniteInput(field);
  }
  if (
    typeof value !== "number" ||
    !Number.isSafeInteger(value) ||
    value < 0
  ) {
    throw RestorationError.invalidParameter(
      field,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a strict safe integer (positive, zero, or negative) within `Number.isSafeInteger`. */
export function validateSignedSafeInt(field: string, value: unknown): number {
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw RestorationError.nonFiniteInput(field);
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw RestorationError.invalidParameter(
      field,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/**
 * Shared per-call computational work budget (**CWE-400 / CWE-407**).
 *
 * Every outer and inner loop charges `WorkBudget` directly without rollback.
 * On exhaustion, `_remaining` is zeroed before throwing `LimitExceeded` so a
 * subsequent call with the same budget cannot proceed past the limit.
 */
export class WorkBudget {
  private _remaining: number;
  private readonly _limit: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    const validLimit = validateSafeInt("limit", limit);
    if (validLimit > MAX_WORK_BUDGET) {
      throw RestorationError.limitExceeded(
        "MAX_WORK_BUDGET",
        validLimit,
        MAX_WORK_BUDGET,
      );
    }
    this._remaining = validLimit;
    this._limit = validLimit;
  }

  /** Remaining work units before hitting `limit`. */
  remaining(): number {
    return this._remaining;
  }

  /** Maximum budget limit. */
  limit(): number {
    return this._limit;
  }

  /**
   * Charge `units` against the remaining budget directly without rollback.
   * Rejects `NaN`, `±Inf`, non-integers, negative values, and `> MAX_SAFE_INTEGER`.
   */
  charge(units: number): void {
    const u = validateSafeInt("units", units);
    if (u > this._remaining) {
      const used = Math.max(0, this._limit - this._remaining);
      this._remaining = 0;
      const actual =
        used <= Number.MAX_SAFE_INTEGER - u ? used + u : Number.MAX_SAFE_INTEGER;
      throw RestorationError.limitExceeded("MAX_WORK_BUDGET", actual, this._limit);
    }
    this._remaining -= u;
  }
}

/** Validate a finite `number` rejecting non-numbers, `NaN`, and `±Inf`. */
function toFiniteNumber(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw RestorationError.nonFiniteInput(field);
  }
  return value;
}

/** Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`. */
export function flushDenormalUnchecked(x: number): number {
  if (typeof x !== "number") {
    throw RestorationError.nonFiniteInput("x");
  }
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/** Validate a finite scalar and canonicalize `-0.0` / subnormals to `+0.0`. */
export function canonicalizeScalar(field: string, x: unknown): number {
  const fx = toFiniteNumber(field, x);
  return flushDenormalUnchecked(fx);
}

/**
 * Validate a finite audio sample within `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`
 * and canonicalize `-0.0` / subnormals to `+0.0`.
 */
export function canonicalizeSample(field: string, x: unknown): number {
  const fx = toFiniteNumber(field, x);
  if (Math.abs(fx) > MAX_SAMPLE_AMPLITUDE) {
    throw RestorationError.invalidParameter(
      field,
      `|${fx}| exceeds MAX_SAMPLE_AMPLITUDE (${MAX_SAMPLE_AMPLITUDE})`,
    );
  }
  return flushDenormalUnchecked(fx);
}

/**
 * Validate a finite scalar within `[lo, hi]`.
 *
 * Raw bounds are checked *before* Flush-to-Zero canonicalization so `-5e-324`
 * fails closed when `lo = 0.0`.
 */
export function validateFiniteRange(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const fx = toFiniteNumber(field, value);
  if (fx < lo || fx > hi) {
    throw RestorationError.invalidParameter(
      field,
      `${fx} out of range [${lo}, ${hi}]`,
    );
  }
  return flushDenormalUnchecked(fx);
}

/**
 * Validate a positive non-zero scalar (`0.0` / `-0.0` -> `ZeroDivision`,
 * outside `[lo, hi]` -> `InvalidParameter`).
 */
export function validatePositiveNonzero(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const fx = toFiniteNumber(field, value);
  if (fx === 0.0) {
    throw RestorationError.zeroDivision(field);
  }
  if (fx < lo || fx > hi) {
    throw RestorationError.invalidParameter(
      field,
      `${fx} out of range [${lo}, ${hi}]`,
    );
  }
  return fx;
}

/** Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`). */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validatePositiveNonzero(
    "sample_rate_hz",
    sampleRateHz,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
  );
  if (!Number.isFinite(1.0 / sr)) {
    throw RestorationError.invalidParameter(
      "sample_rate_hz",
      "reciprocal sample rate is non-finite",
    );
  }
  return sr;
}

/** Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`1..=16`). */
export function validateChannels(channels: unknown): number {
  const ch = validateSignedSafeInt("channels", channels);
  if (ch < 0) {
    throw RestorationError.invalidParameter("channels", "must be >= 1");
  }
  if (ch === 0) {
    throw RestorationError.zeroDimension("channels");
  }
  if (ch > MAX_CHANNELS) {
    throw RestorationError.limitExceeded("MAX_CHANNELS", ch, MAX_CHANNELS);
  }
  return ch;
}

/** Check whether `data` is a genuine, non-detached `Float64Array`. */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  if (
    !ArrayBuffer.isView(data) ||
    !(data instanceof Float64Array) ||
    (typedArrayTagGetter !== undefined && typedArrayTagGetter.call(data) !== "Float64Array") ||
    hasOwn.call(data, "length")
  ) {
    return false;
  }
  const buf = data.buffer as ArrayBuffer & { readonly detached?: boolean };
  if (buf.detached === true) {
    return false;
  }
  return true;
}

/**
 * Validate a read-only audio buffer (`Float64Array` or `readonly number[]`)
 * upfront: rejects strings, non-arrays, other TypedArrays, `> MAX_INPUT_FRAMES`,
 * and non-numeric holes.
 */
export function validateReadonlySamplesBounds(
  samples: unknown,
  field: string,
): Float64Array | readonly number[] {
  if (isRealFloat64Array(samples)) {
    if (samples.length > MAX_INPUT_FRAMES) {
      throw RestorationError.limitExceeded(
        "MAX_INPUT_FRAMES",
        samples.length,
        MAX_INPUT_FRAMES,
      );
    }
    return samples;
  }
  if (
    Array.isArray(samples) &&
    Object.getPrototypeOf(samples) === Array.prototype
  ) {
    if (samples.length > MAX_INPUT_FRAMES) {
      throw RestorationError.limitExceeded(
        "MAX_INPUT_FRAMES",
        samples.length,
        MAX_INPUT_FRAMES,
      );
    }
    return samples;
  }
  throw RestorationError.shapeMismatch(
    `${safeText(field)} must be a Float64Array or number[], got ${safeFormatValue(samples)}`,
  );
}

/**
 * Validate a mutable in-place audio buffer upfront: requires a genuine
 * `Float64Array` with `length <= MAX_INPUT_FRAMES`.
 */
export function validateMutableFloat64Bounds(
  samples: unknown,
  field: string,
): Float64Array {
  if (!isRealFloat64Array(samples)) {
    throw RestorationError.shapeMismatch(
      `${safeText(field)} must be a Float64Array, got ${safeFormatValue(samples)}`,
    );
  }
  if (samples.length > MAX_INPUT_FRAMES) {
    throw RestorationError.limitExceeded(
      "MAX_INPUT_FRAMES",
      samples.length,
      MAX_INPUT_FRAMES,
    );
  }
  return samples;
}

/**
 * Atomically write `staged` into `target` with full rollback if any write fails.
 */
export function writeBackInplace(
  target: Float64Array,
  staged: Float64Array,
): void {
  const n = staged.length;
  if (target.length !== n) {
    throw RestorationError.shapeMismatch(
      `writeback length mismatch: ${target.length} !== ${n}`,
    );
  }
  if (n === 0) return;
  const backup = new Float64Array(target);
  let written = 0;
  try {
    for (let i = 0; i < n; i++) {
      target[i] = staged[i];
      written = i + 1;
    }
  } catch (err) {
    for (let j = 0; j < written; j++) {
      target[j] = backup[j];
    }
    throw err instanceof RestorationError
      ? err
      : RestorationError.shapeMismatch("in-place writeback failed");
  }
}

/**
 * Validate mono input length (`<= MAX_INPUT_FRAMES`), charge `budget` upfront,
 * and verify every element is a valid finite sample (`|x| <= MAX_SAMPLE_AMPLITUDE`).
 */
export function validateMonoSamplesWithBudget(
  samples: Float64Array | readonly number[],
  field: string,
  budget: WorkBudget,
): Float64Array {
  const seq = validateReadonlySamplesBounds(samples, field);
  const n = seq.length;
  budget.charge(n);
  const clean = new Float64Array(n);
  if (isRealFloat64Array(seq)) {
    for (let i = 0; i < n; i++) {
      clean[i] = canonicalizeSample(field, seq[i]);
    }
  } else {
    for (let i = 0; i < n; i++) {
      if (!hasOwn.call(seq, i)) {
        throw RestorationError.nonFiniteInput(field);
      }
      clean[i] = canonicalizeSample(field, seq[i]);
    }
  }
  return clean;
}

/**
 * Validate a mutable `Float64Array` in-place buffer, charge `budget` upfront,
 * and return a sanitized staging copy of its samples.
 */
export function validateMutableMonoWithBudget(
  samples: Float64Array,
  field: string,
  budget: WorkBudget,
): Float64Array {
  const buf = validateMutableFloat64Bounds(samples, field);
  const n = buf.length;
  budget.charge(n);
  const clean = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    clean[i] = canonicalizeSample(field, buf[i]);
  }
  return clean;
}

/**
 * Validate a mutable multi-channel `Float64Array[]` block upfront:
 * checks channel count, `Float64Array` brand per channel, equal frame counts
 * (`<= MAX_INPUT_FRAMES`), non-overlapping backing buffer ranges, charges
 * `budget` before scanning samples, and verifies every sample.
 */
export function validateMutableAudioBlockWithBudget(
  expectedChannels: number,
  channels: unknown,
  budget: WorkBudget,
): number {
  if (
    !Array.isArray(channels) ||
    Object.getPrototypeOf(channels) !== Array.prototype
  ) {
    throw RestorationError.shapeMismatch(
      `channels must be an Array of Float64Array, got ${safeFormatValue(channels)}`,
    );
  }
  if (channels.length !== expectedChannels) {
    throw RestorationError.shapeMismatch(
      `expected ${expectedChannels} channels, got ${channels.length}`,
    );
  }
  const validated: Float64Array[] = [];
  for (let idx = 0; idx < expectedChannels; idx++) {
    if (!hasOwn.call(channels, idx)) {
      throw RestorationError.shapeMismatch(`channels[${idx}] is missing`);
    }
    validated.push(validateMutableFloat64Bounds(channels[idx], `channels[${idx}]`));
  }
  const frames = expectedChannels > 0 ? validated[0].length : 0;
  for (let idx = 0; idx < expectedChannels; idx++) {
    if (validated[idx].length !== frames) {
      throw RestorationError.shapeMismatch(
        `channel ${idx} length ${validated[idx].length} != channel 0 length ${frames}`,
      );
    }
  }
  // Reject aliased or overlapping channel slices on the same ArrayBuffer.
  if (frames > 0) {
    for (let i = 0; i < expectedChannels; i++) {
      const a = validated[i];
      const aStart = a.byteOffset;
      const aEnd = aStart + a.byteLength;
      for (let j = i + 1; j < expectedChannels; j++) {
        const b = validated[j];
        if (a.buffer === b.buffer) {
          const bStart = b.byteOffset;
          const bEnd = bStart + b.byteLength;
          if (aStart < bEnd && bStart < aEnd) {
            throw RestorationError.shapeMismatch(
              `channels[${i}] and channels[${j}] overlap on the same ArrayBuffer`,
            );
          }
        }
      }
    }
  }
  const totalSamples = expectedChannels * frames;
  budget.charge(totalSamples);
  for (let idx = 0; idx < expectedChannels; idx++) {
    const ch = validated[idx];
    for (let i = 0; i < frames; i++) {
      canonicalizeSample("sample", ch[i]);
    }
  }
  return frames;
}

/** Normalized DFII-T 2nd-order biquad coefficients (`a0 = 1.0`) with proven pole radius. */
export interface BiquadCoeffs {
  readonly b0: number;
  readonly b1: number;
  readonly b2: number;
  readonly a1: number;
  readonly a2: number;
  readonly maxPoleRadius: number;
}

/** Per-channel DFII-T filter delay memory. */
export class BiquadState {
  z1 = 0.0;
  z2 = 0.0;

  /** Clear filter delay state. */
  reset(): void {
    this.z1 = 0.0;
    this.z2 = 0.0;
  }

  /** Return an independent copy of this filter delay state. */
  clone(): BiquadState {
    const st = new BiquadState();
    st.z1 = this.z1;
    st.z2 = this.z2;
    return st;
  }

  /** Filter one sample with DFII-T and verify finiteness of output and next state. */
  processSample(c: BiquadCoeffs, x: number): number {
    if (!isPlainRecord(c)) {
      throw RestorationError.invalidParameter(
        "coeffs",
        "must be a BiquadCoeffs object",
      );
    }
    const b0 = readOwnProp(c, "b0");
    const b1 = readOwnProp(c, "b1");
    const b2 = readOwnProp(c, "b2");
    const a1 = readOwnProp(c, "a1");
    const a2 = readOwnProp(c, "a2");
    if (
      typeof b0 !== "number" ||
      !Number.isFinite(b0) ||
      typeof b1 !== "number" ||
      !Number.isFinite(b1) ||
      typeof b2 !== "number" ||
      !Number.isFinite(b2)
    ) {
      throw RestorationError.unstableFilter(
        "non-finite biquad numerator coefficients",
      );
    }
    const a1Num = a1 as number;
    const a2Num = a2 as number;
    verifyBiquadPoles(a1Num, a2Num);
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw RestorationError.nonFiniteInput("x");
    }
    const out = b0 * x + this.z1;
    const nextZ1 = b1 * x - a1Num * out + this.z2;
    const nextZ2 = b2 * x - a2Num * out;
    if (
      !Number.isFinite(out) ||
      !Number.isFinite(nextZ1) ||
      !Number.isFinite(nextZ2)
    ) {
      throw RestorationError.nonFiniteOutput();
    }
    this.z1 = flushDenormalUnchecked(nextZ1);
    this.z2 = flushDenormalUnchecked(nextZ2);
    return flushDenormalUnchecked(out);
  }
}

/**
 * Verify the Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
 * and exact maximum discrete pole radius `max(|p1|, |p2|) < 1.0`.
 */
export function verifyBiquadPoles(a1: number, a2: number): number {
  if (
    typeof a1 !== "number" ||
    !Number.isFinite(a1) ||
    typeof a2 !== "number" ||
    !Number.isFinite(a2)
  ) {
    throw RestorationError.unstableFilter("non-finite denominator coefficients");
  }
  if (Math.abs(a2) >= 1.0 || 1.0 + a1 + a2 <= 0.0 || 1.0 - a1 + a2 <= 0.0) {
    throw RestorationError.unstableFilter(
      `Jury stability triangle violated (a1=${a1}, a2=${a2})`,
    );
  }
  const disc = a1 * a1 - 4.0 * a2;
  let maxRadius: number;
  if (disc < 0.0) {
    maxRadius = Math.sqrt(Math.max(0.0, a2));
  } else {
    maxRadius = (Math.abs(a1) + Math.sqrt(disc)) * 0.5;
  }
  if (!Number.isFinite(maxRadius) || maxRadius >= 1.0) {
    throw RestorationError.unstableFilter(`pole radius ${maxRadius} >= 1.0`);
  }
  return maxRadius;
}

/** Normalize raw RBJ biquad coefficients (`b0, b1, b2, a0, a1, a2`) and prove `|p| < 1.0`. */
export function finalizeBiquad(
  b0: number,
  b1: number,
  b2: number,
  a0: number,
  a1: number,
  a2: number,
): BiquadCoeffs {
  if (typeof a0 !== "number" || !Number.isFinite(a0)) {
    throw RestorationError.nonFiniteInput("a0");
  }
  if (a0 === 0.0) {
    throw RestorationError.zeroDivision("a0");
  }
  if (
    typeof b0 !== "number" ||
    !Number.isFinite(b0) ||
    typeof b1 !== "number" ||
    !Number.isFinite(b1) ||
    typeof b2 !== "number" ||
    !Number.isFinite(b2)
  ) {
    throw RestorationError.unstableFilter(
      "non-finite biquad numerator coefficients",
    );
  }
  if (
    typeof a1 !== "number" ||
    !Number.isFinite(a1) ||
    typeof a2 !== "number" ||
    !Number.isFinite(a2)
  ) {
    throw RestorationError.unstableFilter(
      "non-finite denominator coefficients",
    );
  }
  const invA0 = 1.0 / a0;
  const b0n = b0 * invA0;
  const b1n = b1 * invA0;
  const b2n = b2 * invA0;
  const a1n = a1 * invA0;
  const a2n = a2 * invA0;
  if (
    !Number.isFinite(b0n) ||
    !Number.isFinite(b1n) ||
    !Number.isFinite(b2n)
  ) {
    throw RestorationError.unstableFilter(
      "non-finite biquad numerator coefficients",
    );
  }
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

/** Verify finiteness, clamp to `MAX_SAMPLE_AMPLITUDE`, and FTZ-flush to `+0.0`. */
export function finishOutputSample(x: number): number {
  if (typeof x !== "number") {
    throw RestorationError.nonFiniteInput("x");
  }
  if (!Number.isFinite(x)) {
    throw RestorationError.nonFiniteOutput();
  }
  const clamped = Math.max(-MAX_SAMPLE_AMPLITUDE, Math.min(MAX_SAMPLE_AMPLITUDE, x));
  return flushDenormalUnchecked(clamped);
}

/** Convert decibels to linear gain clamped to `[0.0, MAX_SAMPLE_AMPLITUDE]`. */
export function dbToLinearClamped(db: number): number {
  if (typeof db !== "number" || !Number.isFinite(db)) {
    throw RestorationError.nonFiniteInput("db");
  }
  if (db <= -160.0) {
    return 0.0;
  }
  const val = Math.pow(10.0, db / 20.0);
  if (!Number.isFinite(val)) {
    return MAX_SAMPLE_AMPLITUDE;
  }
  return Math.max(0.0, Math.min(MAX_SAMPLE_AMPLITUDE, val));
}

// ---- Warrant exact-domain validators matching audio-restoration.warrant ------

/** Warrant exact-domain sample rate check (`[8000, 384000]`). */
export function validateSampleRateInt(rateHz: unknown): number {
  const r = validateSignedSafeInt("rate_hz", rateHz);
  if (r === 0) {
    throw RestorationError.zeroDivision("sample_rate_hz");
  }
  if (r < 8_000 || r > 384_000) {
    throw RestorationError.invalidParameter(
      "sample_rate_hz",
      `${r} out of [8000, 384000]`,
    );
  }
  return r;
}

/** Warrant exact-domain input frame bound check (`[0, MAX_INPUT_FRAMES]`). */
export function validateInputFrames(frames: unknown): number {
  const f = validateSignedSafeInt("frames", frames);
  if (f < 0) {
    throw RestorationError.invalidParameter("frames", "must be >= 0");
  }
  if (f > MAX_INPUT_FRAMES) {
    throw RestorationError.limitExceeded("MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES);
  }
  return f;
}

/** Warrant exact-domain FFT size check (power of two in `[64, 8192]`). */
export function validateFftSize(fftSize: unknown): number {
  const nf = validateSignedSafeInt("fft_size", fftSize);
  if (nf === 0) {
    throw RestorationError.zeroDimension("fft_size");
  }
  if (nf > MAX_FFT_SIZE) {
    throw RestorationError.limitExceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE);
  }
  if (nf < MIN_FFT_SIZE || (nf & (nf - 1)) !== 0) {
    throw RestorationError.invalidParameter(
      "fft_size",
      `${nf} must be power of two in [${MIN_FFT_SIZE}, ${MAX_FFT_SIZE}]`,
    );
  }
  return nf;
}

/** Warrant exact-domain centi-dB reduction check (`[0, 4800]`). */
export function validateReductionCdb(cdb: unknown): number {
  const v = validateSignedSafeInt("cdb", cdb);
  if (v < 0 || v > 4_800) {
    throw RestorationError.invalidParameter("reduction_cdb", `${v} out of [0, 4800]`);
  }
  return v;
}

/** Warrant exact-domain frequency smoothing radius check (`[0, 15]`). */
export function validateFreqSmoothing(bins: unknown): number {
  const b = validateSignedSafeInt("bins", bins);
  if (b < 0) {
    throw RestorationError.invalidParameter("bins", "must be >= 0");
  }
  if (b > MAX_FREQ_SMOOTHING_BINS) {
    throw RestorationError.limitExceeded(
      "MAX_FREQ_SMOOTHING_BINS",
      b,
      MAX_FREQ_SMOOTHING_BINS,
    );
  }
  return b;
}

/** Warrant exact-domain click run length check (`[1, 128]`). */
export function validateClickRun(runLen: unknown): number {
  const rl = validateSignedSafeInt("run_len", runLen);
  if (rl <= 0) {
    throw RestorationError.zeroDimension("run_len");
  }
  if (rl > MAX_CLICK_RUN) {
    throw RestorationError.limitExceeded("MAX_CLICK_RUN", rl, MAX_CLICK_RUN);
  }
  return rl;
}

/** Warrant exact-domain clip run length check (`[1, 128]`). */
export function validateClipRun(runLen: unknown): number {
  const rl = validateSignedSafeInt("run_len", runLen);
  if (rl <= 0) {
    throw RestorationError.zeroDimension("run_len");
  }
  if (rl > MAX_CLIP_RUN) {
    throw RestorationError.limitExceeded("MAX_CLIP_RUN", rl, MAX_CLIP_RUN);
  }
  return rl;
}

/** Warrant exact-domain clip threshold milli-unit check (`[100, 1000]`). */
export function validateClipThresholdMilli(threshMilli: unknown): number {
  const tm = validateSignedSafeInt("thresh_milli", threshMilli);
  if (tm < 100 || tm > 1_000) {
    throw RestorationError.invalidParameter(
      "thresh_milli",
      `${tm} out of [100, 1000]`,
    );
  }
  return tm;
}

/** Warrant exact-domain hum harmonic count check (`[1, 10]`). */
export function validateHumHarmonics(harmonics: unknown): number {
  const h = validateSignedSafeInt("harmonics", harmonics);
  if (h <= 0) {
    throw RestorationError.zeroDimension("harmonics");
  }
  if (h > MAX_HUM_HARMONICS) {
    throw RestorationError.limitExceeded("MAX_HUM_HARMONICS", h, MAX_HUM_HARMONICS);
  }
  return h;
}

/** Warrant exact-domain de-esser frequency & Nyquist check. */
export function validateDeessFreqHz(freqHz: unknown, rateHz: unknown): number {
  const f = validateSignedSafeInt("freq_hz", freqHz);
  const r = validateSignedSafeInt("rate_hz", rateHz);
  if (r === 0) {
    throw RestorationError.zeroDivision("rate_hz");
  }
  if (r < 8_000 || r > 384_000) {
    throw RestorationError.invalidParameter("rate_hz", `${r} out of [8000, 384000]`);
  }
  if (f < 2_000 || f > 12_000 || f * 1_000 >= 495 * r) {
    throw RestorationError.invalidParameter(
      "freq_hz",
      `${f} out of range or violates Nyquist guard for ${r} Hz`,
    );
  }
  return f;
}

/** Warrant exact-domain de-esser centi-ratio check (`[100, 2000]`). */
export function validateDeessRatioCenti(ratioCenti: unknown): number {
  const rc = validateSignedSafeInt("ratio_centi", ratioCenti);
  if (rc === 0) {
    throw RestorationError.zeroDivision("ratio_centi");
  }
  if (rc < 100 || rc > 2_000) {
    throw RestorationError.invalidParameter(
      "ratio_centi",
      `${rc} out of [100, 2000]`,
    );
  }
  return rc;
}

/** Warrant exact-domain DC pole bps check (`[9500, 9999]`). */
export function validateDcPoleBps(rBps: unknown): number {
  const rb = validateSignedSafeInt("r_bps", rBps);
  if (rb < 9_500 || rb > 9_999) {
    throw RestorationError.invalidParameter("r_bps", `${rb} out of [9500, 9999]`);
  }
  return rb;
}

/** Warrant pure `chargeWorkBudget(remaining, units)` helper. */
export function chargeWorkBudget(remaining: unknown, units: unknown): number {
  const rem = validateSafeInt("remaining", remaining);
  const u = validateSafeInt("units", units);
  if (u > rem) {
    throw RestorationError.limitExceeded("MAX_WORK_BUDGET", u, rem);
  }
  return rem - u;
}

/** Warrant pure `flushSubnormalAbs(absScaled, threshold)` helper. */
export function flushSubnormalAbs(absScaled: unknown, threshold: unknown): number {
  const a = validateSafeInt("abs_scaled", absScaled);
  const t = validateSafeInt("threshold", threshold);
  return a < t ? 0 : a;
}
