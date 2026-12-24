/**
 * Security bounds, numeric hygiene, shared `WorkBudget`, Jury pole
 * verification, Warrant v0 domain operations, and fail-closed error taxonomy
 * for `@coding-adventures/audio-spectral-editor` (`AUD04`).
 *
 * ## Literate Design & Zero-CVE Hardening
 *
 * Every public constructor, spectral editor, finder, and loudness routine
 * validates inputs upfront before allocating buffers or mutating caller state:
 *
 * - **CWE-20 (Improper Input Validation)**: Non-finite floats (`NaN`, `±Inf`),
 *   out-of-range parameters, excessive sample amplitudes (`|x| > 1.0e6`),
 *   negative zero (`-0.0`), and subnormals (`|x| < 1.0e-30`) are rejected or
 *   canonicalized to `+0.0`. Raw numeric bounds are always checked *before*
 *   Flush-to-Zero canonicalization so `-5e-324` on `[0.0, 1.0]` fails closed.
 * - **CWE-190 / CWE-369 (Integer Overflow / Divide-by-Zero)**: Strict
 *   `Number.isSafeInteger` checks on counts/limits, zero-divisor guards on
 *   `sampleRateHz`, `a0`, `hopSize`, and safe OLA normalization (`COLA_NORM_FLOOR`).
 * - **CWE-400 / CWE-407 (Resource Exhaustion / Algorithmic Complexity)**:
 *   Upfront caps (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`,
 *   `MAX_OUTPUT_FRAMES = 4_194_304`, `MAX_MASKS = 256`, `MAX_FFT_SIZE = 8_192`,
 *   `MAX_FINDER_REGIONS = 65_536`, `MAX_WORK_BUDGET = 2^28`) and shared
 *   `WorkBudget` charging across every outer and inner loop.
 * - **CWE-674 (Uncontrolled Recursion)**: Zero recursion across all modules.
 * - **CWE-1321 (Prototype Pollution)**: Own-property-only config reads
 *   (`assertPlainRecord` + `readOwnProp` rejecting `__proto__`, `constructor`,
 *   `prototype`), exact `Array.prototype` + own-index hole checks before array
 *   copies, and genuine `isRealFloat64Array` verification.
 */

/** Minimum supported channel count (`1`). */
export const MIN_CHANNELS = 1;

/** Maximum supported channel count (**CWE-400**: `16`). */
export const MAX_CHANNELS = 16;

/** Minimum supported audio sample rate in Hertz (**CWE-20**: `8,000` Hz). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported audio sample rate in Hertz (**CWE-400**: `384,000` Hz). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Maximum input frames processed per call (**CWE-400**: `1,048,576` = `2^20`). */
export const MAX_INPUT_FRAMES = 1_048_576;

/** Maximum output frames emitted per call (**CWE-400**: `4,194,304` = `2^22`). */
export const MAX_OUTPUT_FRAMES = 4_194_304;

/** Maximum number of 2D spectral masks or heals per call (**CWE-400**: `256`). */
export const MAX_MASKS = 256;

/** Maximum one-sided frequency feather radius in STFT bins (`<= 64`). */
export const MAX_FEATHER_BINS = 64;

/** Maximum one-sided time feather radius in STFT frames (`<= 32`). */
export const MAX_FEATHER_FRAMES = 32;

/** Maximum spot-healing neighborhood radius in bins/frames (`1..=16`). */
export const MAX_SPOT_RADIUS = 16;

/** Minimum 2D spectral mask gain in decibels (`-96.0` dB). */
export const MIN_GAIN_DB = -96.0;

/** Maximum 2D spectral mask gain in decibels (`+24.0` dB). */
export const MAX_GAIN_DB = 24.0;

/** Minimum peak clipping threshold (`0.1`). */
export const MIN_CLIP_THRESHOLD = 0.1;

/** Maximum peak clipping threshold (`1.0`). */
export const MAX_CLIP_THRESHOLD = 1.0;

/** Minimum STFT FFT size (`64`). */
export const MIN_FFT_SIZE = 64;

/** Maximum STFT FFT size (**CWE-400**: `8,192`). */
export const MAX_FFT_SIZE = 8_192;

/** Safe COLA overlap-add normalization floor (`1.0e-3`). */
export const COLA_NORM_FLOOR = 1.0e-3;

/** Maximum absolute audio sample amplitude accepted (**CWE-20**: `1.0e6`). */
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;

/** Flush-to-Zero (FTZ) canonicalization & zero-energy guard threshold (`1.0e-30`). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Shared per-call computational work budget (**CWE-400 / CWE-407**: `2^28 = 268,435,456`). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Minimum dBFS threshold accepted by finders and silence truncation (`-120.0` dB). */
export const MIN_DB_THRESHOLD = -120.0;

/** Maximum dBFS threshold accepted by finders and silence truncation (`+24.0` dB). */
export const MAX_DB_THRESHOLD = 24.0;

/** Maximum minimum-duration parameter in milliseconds (`600,000.0` ms). */
export const MAX_MIN_DURATION_MS = 600_000.0;

/** Maximum splice crossfade duration in milliseconds (`5,000.0` ms). */
export const MAX_CROSSFADE_MS = 5_000.0;

/** Minimum target LUFS for loudness normalization (`-70.0` LUFS). */
export const MIN_LUFS = -70.0;

/** Maximum target LUFS for loudness normalization (`0.0` LUFS). */
export const MAX_LUFS = 0.0;

/** Minimum true-peak ceiling in dBTP (`-48.0` dBTP). */
export const MIN_TRUE_PEAK_DBTP = -48.0;

/** Maximum true-peak ceiling in dBTP (`0.0` dBTP). */
export const MAX_TRUE_PEAK_DBTP = 0.0;

/** Maximum detected regions returned by a single finder call (**CWE-400**: `65,536`). */
export const MAX_FINDER_REGIONS = 65_536;

const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const validBudgets = new WeakSet<WorkBudget>();
const validBiquadCoeffs = new WeakSet<BiquadCoeffs>();
const TYPED_ARRAY_OWN_OVERRIDES = [
  "length",
  "byteLength",
  "byteOffset",
  "set",
  "subarray",
  "slice",
] as const;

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
    return String(value).slice(0, MAX_FORMAT_LEN);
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

/** Structured error kind discriminator for `SpectralEditorError`. */
export type SpectralEditorErrorKind =
  | "NonFiniteInput"
  | "InvalidParameter"
  | "ZeroDivision"
  | "ZeroDimension"
  | "LimitExceeded"
  | "ArithmeticOverflow"
  | "ShapeMismatch"
  | "UnstableFilter"
  | "InsufficientSignal"
  | "NonFiniteOutput";

export interface SpectralEditorErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly detail?: string;
  readonly limit?: string;
  readonly actual?: number;
  readonly max?: number;
  readonly context?: string;
}

/** Fail-closed error taxonomy for `audio-spectral-editor` (`AUD04`). */
export class SpectralEditorError extends Error {
  readonly kind: SpectralEditorErrorKind;
  readonly field?: string;
  readonly reason?: string;
  readonly detail?: string;
  readonly limit?: string;
  readonly actual?: number;
  readonly max?: number;
  readonly context?: string;

  constructor(
    kind: SpectralEditorErrorKind,
    message: string,
    details: SpectralEditorErrorDetails = {},
  ) {
    super(message);
    this.name = "SpectralEditorError";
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
  static nonFiniteInput(field: string): SpectralEditorError {
    const sf = safeText(field);
    return new SpectralEditorError(
      "NonFiniteInput",
      `non-finite input (NaN/Inf) for '${sf}'`,
      { field: sf },
    );
  }

  /** Create an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, reason: string): SpectralEditorError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new SpectralEditorError(
      "InvalidParameter",
      `invalid parameter '${sf}': ${sr}`,
      { field: sf, reason: sr },
    );
  }

  /** Create a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(field: string): SpectralEditorError {
    const sf = safeText(field);
    return new SpectralEditorError(
      "ZeroDivision",
      `zero divisor rejected for '${sf}'`,
      { field: sf },
    );
  }

  /** Create a `ZeroDimension` error (**CWE-20 / CWE-369**). */
  static zeroDimension(field: string): SpectralEditorError {
    const sf = safeText(field);
    return new SpectralEditorError(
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
  ): SpectralEditorError {
    const sl = safeText(limit, "LIMIT");
    return new SpectralEditorError(
      "LimitExceeded",
      `limit '${sl}' exceeded: ${actual} > ${maxValue}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Create an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): SpectralEditorError {
    const sc = safeText(context, "arithmetic");
    return new SpectralEditorError(
      "ArithmeticOverflow",
      `arithmetic overflow during ${sc}`,
      { context: sc },
    );
  }

  /** Create a `ShapeMismatch` error (**CWE-20**). */
  static shapeMismatch(detail: string): SpectralEditorError {
    const sd = safeText(detail, "shape mismatch");
    return new SpectralEditorError(
      "ShapeMismatch",
      `audio buffer shape mismatch: ${sd}`,
      { detail: sd },
    );
  }

  /** Create an `UnstableFilter` error (**CWE-20**). */
  static unstableFilter(detail: string): SpectralEditorError {
    const sd = safeText(detail, "unstable");
    return new SpectralEditorError(
      "UnstableFilter",
      `filter failed pole stability check: ${sd}`,
      { detail: sd },
    );
  }

  /** Create an `InsufficientSignal` error. */
  static insufficientSignal(detail: string): SpectralEditorError {
    const sd = safeText(detail, "insufficient signal");
    return new SpectralEditorError(
      "InsufficientSignal",
      `insufficient signal for operation: ${sd}`,
      { detail: sd },
    );
  }

  /** Create a `NonFiniteOutput` error (**CWE-20**). */
  static nonFiniteOutput(): SpectralEditorError {
    return new SpectralEditorError(
      "NonFiniteOutput",
      "DSP computation produced non-finite output",
    );
  }
}

/**
 * Validate that `value` is a plain record (`Object.prototype`, `null`, or
 * verified instance) with no own `__proto__`, `constructor`, or `prototype`
 * keys (**CWE-1321**).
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
    throw SpectralEditorError.invalidParameter(field, detail);
  }
  const proto = Object.getPrototypeOf(value);
  if (
    proto !== Object.prototype &&
    proto !== null &&
    (isValidInstance === undefined || !isValidInstance(value))
  ) {
    throw SpectralEditorError.invalidParameter(field, detail);
  }
  for (const key of FORBIDDEN_PROTO_KEYS) {
    if (hasOwn.call(value, key)) {
      throw SpectralEditorError.invalidParameter(
        field,
        `forbidden own property '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/** Read an own property from `obj`, ignoring prototype chain (**CWE-1321**). */
export function readOwnProp(
  obj: Record<string, unknown>,
  key: string,
): unknown {
  if (FORBIDDEN_PROTO_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key) ? obj[key] : undefined;
}

/** Validate a strict non-negative safe integer (`0..=Number.MAX_SAFE_INTEGER`). */
export function validateSafeInt(field: string, value: unknown): number {
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw SpectralEditorError.nonFiniteInput(field);
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw SpectralEditorError.invalidParameter(
      field,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a strict safe integer (`Number.isSafeInteger`). */
export function validateSignedSafeInt(field: string, value: unknown): number {
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw SpectralEditorError.nonFiniteInput(field);
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw SpectralEditorError.invalidParameter(
      field,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/**
 * Shared per-call computational work budget (**CWE-400 / CWE-407**).
 *
 * Charged upfront on `channels * frames` and on every outer and inner loop.
 * Exhaustion zeroes `_remaining = 0` before throwing `LimitExceeded` and never
 * rolls back spent work.
 */
export class WorkBudget {
  private _remaining: number;
  private readonly _limit: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    const validLimit = validateSafeInt("limit", limit);
    if (validLimit > MAX_WORK_BUDGET) {
      throw SpectralEditorError.limitExceeded(
        "MAX_WORK_BUDGET",
        validLimit,
        MAX_WORK_BUDGET,
      );
    }
    this._remaining = validLimit;
    this._limit = validLimit;
    validBudgets.add(this);
  }

  /** Remaining work units before hitting `limit`. */
  remaining(): number {
    return this._remaining;
  }

  /** Configured maximum work budget. */
  limit(): number {
    return this._limit;
  }

  /**
   * Charge `units` directly against the remaining budget without rollback.
   * Rejects `NaN`, `±Inf`, non-integers, negative values, and `> MAX_SAFE_INTEGER`.
   */
  charge(units: number): void {
    const u = validateSafeInt("units", units);
    if (u > this._remaining) {
      const used = Math.max(0, this._limit - this._remaining);
      this._remaining = 0;
      const actual =
        used <= Number.MAX_SAFE_INTEGER - u ? used + u : Number.MAX_SAFE_INTEGER;
      throw SpectralEditorError.limitExceeded("MAX_WORK_BUDGET", actual, this._limit);
    }
    this._remaining -= u;
  }
}

/** Validate that `budget` is a genuine registered `WorkBudget` instance. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validBudgets.has(budget)) {
    throw SpectralEditorError.invalidParameter(
      "budget",
      "must be a WorkBudget instance",
    );
  }
  return budget;
}

function toFiniteNumber(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw SpectralEditorError.nonFiniteInput(field);
  }
  return value;
}

/** Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`. */
export function flushDenormalUnchecked(x: number): number {
  if (typeof x !== "number") {
    throw SpectralEditorError.nonFiniteInput("x");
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
    throw SpectralEditorError.invalidParameter(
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
    throw SpectralEditorError.invalidParameter(
      field,
      `${fx} out of range [${lo}, ${hi}]`,
    );
  }
  return flushDenormalUnchecked(fx);
}

/**
 * Validate a positive non-zero scalar (`0.0` / `-0.0` -> `ZeroDivision`,
 * outside `[lo, hi]` -> `InvalidParameter`), checking raw bounds before FTZ.
 */
export function validatePositiveNonzero(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const fx = toFiniteNumber(field, value);
  if (fx === 0.0) {
    throw SpectralEditorError.zeroDivision(field);
  }
  if (fx < lo || fx > hi) {
    throw SpectralEditorError.invalidParameter(
      field,
      `${fx} out of range [${lo}, ${hi}]`,
    );
  }
  return flushDenormalUnchecked(fx);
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
    throw SpectralEditorError.invalidParameter(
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
    throw SpectralEditorError.invalidParameter("channels", "must be >= 1");
  }
  if (ch === 0) {
    throw SpectralEditorError.zeroDimension("channels");
  }
  if (ch > MAX_CHANNELS) {
    throw SpectralEditorError.limitExceeded("MAX_CHANNELS", ch, MAX_CHANNELS);
  }
  return ch;
}

/** Check whether `data` is a genuine, non-detached, non-subclassed `Float64Array`. */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  if (
    !ArrayBuffer.isView(data) ||
    !(data instanceof Float64Array) ||
    Object.getPrototypeOf(data) !== Float64Array.prototype ||
    (typedArrayTagGetter !== undefined &&
      typedArrayTagGetter.call(data) !== "Float64Array")
  ) {
    return false;
  }
  for (const prop of TYPED_ARRAY_OWN_OVERRIDES) {
    if (hasOwn.call(data, prop)) {
      return false;
    }
  }
  const buf = data.buffer as ArrayBuffer & { readonly detached?: boolean };
  if (buf.detached === true) {
    return false;
  }
  return true;
}

function assertDisjointFloat64Targets(targets: readonly Float64Array[]): void {
  for (let i = 0; i < targets.length; i++) {
    const a = targets[i];
    const aStart = a.byteOffset;
    const aEnd = aStart + a.byteLength;
    for (let j = i + 1; j < targets.length; j++) {
      const b = targets[j];
      if (a === b) {
        throw SpectralEditorError.shapeMismatch(
          `aliased mutable Float64Array channels at indices ${i} and ${j}`,
        );
      }
      if (a.buffer === b.buffer) {
        const bStart = b.byteOffset;
        const bEnd = bStart + b.byteLength;
        if (aStart < bEnd && bStart < aEnd) {
          throw SpectralEditorError.shapeMismatch(
            `overlapping ArrayBuffer views on mutable channels ${i} and ${j}`,
          );
        }
      }
    }
  }
}

/** Check whether `value` is a genuine plain `Array` (`Object.getPrototypeOf(v) === Array.prototype`). */
export function isPlainArray(value: unknown): value is readonly unknown[] {
  return Array.isArray(value) && Object.getPrototypeOf(value) === Array.prototype;
}

/**
 * Validate sequence type (genuine `Float64Array` or plain `Array`) and length
 * upfront (`<= maxLen`) before any allocation or element scan (**CWE-400 / CWE-1321**).
 */
export function validateSequenceBounds(
  samples: unknown,
  field: string,
  maxLen: number = MAX_INPUT_FRAMES,
  limitName = "MAX_INPUT_FRAMES",
): Float64Array | readonly unknown[] {
  if (isRealFloat64Array(samples)) {
    if (samples.length > maxLen) {
      throw SpectralEditorError.limitExceeded(limitName, samples.length, maxLen);
    }
    return samples;
  }
  if (isPlainArray(samples)) {
    if (samples.length > maxLen) {
      throw SpectralEditorError.limitExceeded(limitName, samples.length, maxLen);
    }
    return samples;
  }
  throw SpectralEditorError.shapeMismatch(
    `${safeText(field)} must be a Float64Array or plain Array, got ${safeFormatValue(samples)}`,
  );
}

/**
 * Snapshot mono input into a validated `Float64Array` with single-read TOCTOU
 * protection, own-index hole detection, and upfront `WorkBudget` charging.
 */
export function validateMonoSamplesWithBudget(
  samples: unknown,
  field: string,
  budget: WorkBudget,
): Float64Array {
  assertWorkBudget(budget);
  const seq = validateSequenceBounds(samples, field);
  const frames = seq.length;
  if (frames === 0) {
    throw SpectralEditorError.zeroDimension(field);
  }
  budget.charge(frames);
  const clean = new Float64Array(frames);
  if (isRealFloat64Array(seq)) {
    for (let i = 0; i < frames; i++) {
      clean[i] = canonicalizeSample(field, seq[i]);
    }
  } else {
    for (let i = 0; i < frames; i++) {
      if (!hasOwn.call(seq, i)) {
        throw SpectralEditorError.shapeMismatch(
          `${safeText(field)} sparse array hole at index ${i}`,
        );
      }
      clean[i] = canonicalizeSample(field, seq[i]);
    }
  }
  return clean;
}

/**
 * Validate a multi-channel block upfront, snapshot every sample once into
 * `Float64Array[]`, and charge `channels * frames` against `budget`.
 */
export function validateAudioBlockWithBudget(
  channels: unknown,
  minChannels: number,
  maxChannels: number,
  budget: WorkBudget,
): { readonly channels: Float64Array[]; readonly frames: number } {
  assertWorkBudget(budget);
  if (!isPlainArray(channels)) {
    throw SpectralEditorError.shapeMismatch(
      `channels must be a plain Array, got ${safeFormatValue(channels)}`,
    );
  }
  const nCh = channels.length;
  if (nCh === 0) {
    throw SpectralEditorError.zeroDimension("channels");
  }
  if (nCh < minChannels) {
    throw SpectralEditorError.invalidParameter(
      "channels",
      `expected at least ${minChannels} channel(s), got ${nCh}`,
    );
  }
  if (nCh > maxChannels) {
    throw SpectralEditorError.limitExceeded("MAX_CHANNELS", nCh, maxChannels);
  }

  const seqs: Array<Float64Array | readonly unknown[]> = [];
  for (let c = 0; c < nCh; c++) {
    if (!hasOwn.call(channels, c)) {
      throw SpectralEditorError.shapeMismatch(`channels sparse hole at index ${c}`);
    }
    seqs.push(validateSequenceBounds(channels[c], `channels[${c}]`));
  }

  const frames = seqs[0].length;
  if (frames === 0) {
    throw SpectralEditorError.zeroDimension("frames");
  }
  for (let c = 1; c < nCh; c++) {
    if (seqs[c].length !== frames) {
      throw SpectralEditorError.shapeMismatch(
        `channel ${c} length ${seqs[c].length} !== channel 0 length ${frames}`,
      );
    }
  }

  const totalSamples = nCh * frames;
  if (!Number.isSafeInteger(totalSamples)) {
    throw SpectralEditorError.arithmeticOverflow("audio_block_samples");
  }
  budget.charge(totalSamples);

  const cleanBlock: Float64Array[] = [];
  for (let c = 0; c < nCh; c++) {
    const seq = seqs[c];
    const clean = new Float64Array(frames);
    if (isRealFloat64Array(seq)) {
      for (let i = 0; i < frames; i++) {
        clean[i] = canonicalizeSample("sample", seq[i]);
      }
    } else {
      for (let i = 0; i < frames; i++) {
        if (!hasOwn.call(seq, i)) {
          throw SpectralEditorError.shapeMismatch(
            `channels[${c}] sparse array hole at index ${i}`,
          );
        }
        clean[i] = canonicalizeSample("sample", seq[i]);
      }
    }
    cleanBlock.push(clean);
  }
  return { channels: cleanBlock, frames };
}

/**
 * Validate a mutable multi-channel block (`Float64Array[]`) upfront, snapshot
 * every sample once, and charge `channels * frames` against `budget`.
 */
export function validateMutableAudioBlockWithBudget(
  channels: unknown,
  minChannels: number,
  maxChannels: number,
  budget: WorkBudget,
): { readonly targets: Float64Array[]; readonly clean: Float64Array[]; readonly frames: number } {
  assertWorkBudget(budget);
  if (!isPlainArray(channels)) {
    throw SpectralEditorError.shapeMismatch(
      `channels must be a plain Array of Float64Array, got ${safeFormatValue(channels)}`,
    );
  }
  const nCh = channels.length;
  if (nCh === 0) {
    throw SpectralEditorError.zeroDimension("channels");
  }
  if (nCh < minChannels) {
    throw SpectralEditorError.invalidParameter(
      "channels",
      `expected at least ${minChannels} channel(s), got ${nCh}`,
    );
  }
  if (nCh > maxChannels) {
    throw SpectralEditorError.limitExceeded("MAX_CHANNELS", nCh, maxChannels);
  }

  const targets: Float64Array[] = [];
  for (let c = 0; c < nCh; c++) {
    if (!hasOwn.call(channels, c)) {
      throw SpectralEditorError.shapeMismatch(`channels sparse hole at index ${c}`);
    }
    const ch = channels[c];
    if (!isRealFloat64Array(ch)) {
      throw SpectralEditorError.shapeMismatch(
        `channels[${c}] must be a Float64Array, got ${safeFormatValue(ch)}`,
      );
    }
    if (ch.length > MAX_INPUT_FRAMES) {
      throw SpectralEditorError.limitExceeded(
        "MAX_INPUT_FRAMES",
        ch.length,
        MAX_INPUT_FRAMES,
      );
    }
    targets.push(ch);
  }

  const frames = targets[0].length;
  if (frames === 0) {
    throw SpectralEditorError.zeroDimension("frames");
  }
  for (let c = 1; c < nCh; c++) {
    if (targets[c].length !== frames) {
      throw SpectralEditorError.shapeMismatch(
        `channel ${c} length ${targets[c].length} !== channel 0 length ${frames}`,
      );
    }
  }
  assertDisjointFloat64Targets(targets);

  const totalSamples = nCh * frames;
  if (!Number.isSafeInteger(totalSamples)) {
    throw SpectralEditorError.arithmeticOverflow("audio_block_samples");
  }
  budget.charge(totalSamples);

  const clean: Float64Array[] = [];
  for (let c = 0; c < nCh; c++) {
    const src = targets[c];
    const buf = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      buf[i] = canonicalizeSample("sample", src[i]);
    }
    clean.push(buf);
  }
  return { targets, clean, frames };
}

/**
 * Atomically write multi-channel `staged` buffers back into `targets`,
 * restoring all channels on any error.
 */
export function writeBackBlockInplace(
  targets: readonly Float64Array[],
  staged: readonly Float64Array[],
): void {
  if (!isPlainArray(targets) || !isPlainArray(staged)) {
    throw SpectralEditorError.shapeMismatch(
      "writeBackBlockInplace requires plain Arrays of Float64Array",
    );
  }
  if (targets.length !== staged.length) {
    throw SpectralEditorError.shapeMismatch(
      `writeback channel count mismatch: ${targets.length} !== ${staged.length}`,
    );
  }
  const nCh = targets.length;
  for (let c = 0; c < nCh; c++) {
    if (!hasOwn.call(targets, c) || !hasOwn.call(staged, c)) {
      throw SpectralEditorError.shapeMismatch(`writeback sparse array hole at ${c}`);
    }
    if (!isRealFloat64Array(targets[c]) || !isRealFloat64Array(staged[c])) {
      throw SpectralEditorError.shapeMismatch(
        `writeback channel ${c} must be a genuine Float64Array`,
      );
    }
    if (targets[c].length !== staged[c].length) {
      throw SpectralEditorError.shapeMismatch(
        `writeback length mismatch on channel ${c}: ${targets[c].length} !== ${staged[c].length}`,
      );
    }
  }
  assertDisjointFloat64Targets(targets);

  const backups: Float64Array[] = [];
  for (let c = 0; c < nCh; c++) {
    backups.push(new Float64Array(targets[c]));
  }
  let completed = 0;
  let writtenInCurrent = 0;
  try {
    for (let c = 0; c < nCh; c++) {
      const dst = targets[c];
      const src = staged[c];
      writtenInCurrent = 0;
      for (let i = 0; i < src.length; i++) {
        dst[i] = src[i];
        writtenInCurrent = i + 1;
      }
      completed = c + 1;
    }
  } catch (err) {
    for (let j = 0; j < writtenInCurrent; j++) {
      targets[completed][j] = backups[completed][j];
    }
    for (let prev = 0; prev < completed; prev++) {
      targets[prev].set(backups[prev]);
    }
    throw err instanceof SpectralEditorError
      ? err
      : SpectralEditorError.shapeMismatch("in-place writeback failed");
  }
}

/** Finalize an output sample: verify finiteness, clamp within `±MAX_SAMPLE_AMPLITUDE`, and FTZ-flush. */
export function finishOutputSample(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw SpectralEditorError.nonFiniteOutput();
  }
  const clamped = Math.max(-MAX_SAMPLE_AMPLITUDE, Math.min(MAX_SAMPLE_AMPLITUDE, x));
  return flushDenormalUnchecked(clamped);
}

/** Convert decibels to linear amplitude (`10^(db / 20)`). */
export function dbToLinear(db: number): number {
  if (typeof db !== "number" || !Number.isFinite(db)) {
    throw SpectralEditorError.nonFiniteInput("db");
  }
  return Math.pow(10.0, db / 20.0);
}

/** Perform one Neumaier compensated summation step, returning `[nextSum, nextComp]`. */
export function neumaierAdd(total: number, comp: number, x: number): [number, number] {
  const fTotal = toFiniteNumber("total", total);
  let fComp = toFiniteNumber("comp", comp);
  const fX = toFiniteNumber("x", x);
  const t = fTotal + fX;
  if (Math.abs(fTotal) >= Math.abs(fX)) {
    fComp += (fTotal - t) + fX;
  } else {
    fComp += (fX - t) + fTotal;
  }
  if (!Number.isFinite(t) || !Number.isFinite(fComp)) {
    throw SpectralEditorError.nonFiniteOutput();
  }
  return [t, fComp];
}

/** Normalized DFII-T 2nd-order biquad coefficients (`a0 = 1.0`) with proven pole radius. */
export class BiquadCoeffs {
  readonly b0: number;
  readonly b1: number;
  readonly b2: number;
  readonly a1: number;
  readonly a2: number;
  readonly maxPoleRadius: number;

  constructor(
    b0: number,
    b1: number,
    b2: number,
    a1: number,
    a2: number,
    maxPoleRadius: number,
  ) {
    this.b0 = canonicalizeScalar("b0", b0);
    this.b1 = canonicalizeScalar("b1", b1);
    this.b2 = canonicalizeScalar("b2", b2);
    this.a1 = canonicalizeScalar("a1", a1);
    this.a2 = canonicalizeScalar("a2", a2);
    if (typeof maxPoleRadius !== "number" || !Number.isFinite(maxPoleRadius)) {
      throw SpectralEditorError.unstableFilter("non-finite maxPoleRadius");
    }
    const actualR = verifyBiquadPoles(this.a1, this.a2);
    if (maxPoleRadius < 0.0 || maxPoleRadius >= 1.0) {
      throw SpectralEditorError.unstableFilter(
        `pole radius ${maxPoleRadius} out of [0.0, 1.0)`,
      );
    }
    this.maxPoleRadius = Math.max(actualR, maxPoleRadius);
    Object.freeze(this);
    validBiquadCoeffs.add(this);
  }
}

/** Per-channel DFII-T biquad delay memory. */
export class BiquadState {
  z1 = 0.0;
  z2 = 0.0;

  /** Reset delay memory to zero. */
  reset(): void {
    this.z1 = 0.0;
    this.z2 = 0.0;
  }

  /** Return a copy of the delay state. */
  clone(): BiquadState {
    const st = new BiquadState();
    st.z1 = this.z1;
    st.z2 = this.z2;
    return st;
  }

  /** Process one sample through DFII-T with full input/coeff/pole validation. */
  processSample(c: BiquadCoeffs, x: number): number {
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw SpectralEditorError.nonFiniteInput("x");
    }
    let coeffs: BiquadCoeffs;
    if (c instanceof BiquadCoeffs && validBiquadCoeffs.has(c)) {
      coeffs = c;
    } else {
      const rec = assertPlainRecord(c, "coeffs", "must be BiquadCoeffs");
      const b0 = readOwnProp(rec, "b0");
      const b1 = readOwnProp(rec, "b1");
      const b2 = readOwnProp(rec, "b2");
      const a1 = readOwnProp(rec, "a1");
      const a2 = readOwnProp(rec, "a2");
      const mpr = readOwnProp(rec, "maxPoleRadius");
      if (
        typeof b0 !== "number" ||
        typeof b1 !== "number" ||
        typeof b2 !== "number" ||
        typeof a1 !== "number" ||
        typeof a2 !== "number" ||
        typeof mpr !== "number"
      ) {
        throw SpectralEditorError.invalidParameter(
          "coeffs",
          "biquad coefficients must be finite numbers",
        );
      }
      coeffs = new BiquadCoeffs(b0, b1, b2, a1, a2, mpr);
    }
    const out = coeffs.b0 * x + this.z1;
    const nextZ1 = coeffs.b1 * x - coeffs.a1 * out + this.z2;
    const nextZ2 = coeffs.b2 * x - coeffs.a2 * out;
    if (
      !Number.isFinite(out) ||
      !Number.isFinite(nextZ1) ||
      !Number.isFinite(nextZ2)
    ) {
      throw SpectralEditorError.nonFiniteOutput();
    }
    this.z1 = flushDenormalUnchecked(nextZ1);
    this.z2 = flushDenormalUnchecked(nextZ2);
    return flushDenormalUnchecked(out);
  }
}

/**
 * Verify the Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
 * and return exact maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0`.
 */
export function verifyBiquadPoles(a1: unknown, a2: unknown): number {
  if (
    typeof a1 !== "number" ||
    typeof a2 !== "number" ||
    !Number.isFinite(a1) ||
    !Number.isFinite(a2)
  ) {
    throw SpectralEditorError.unstableFilter(
      "non-finite biquad denominator coefficients",
    );
  }
  if (Math.abs(a2) >= 1.0 || 1.0 + a1 + a2 <= 0.0 || 1.0 - a1 + a2 <= 0.0) {
    throw SpectralEditorError.unstableFilter(
      `Jury stability triangle violated (a1=${a1}, a2=${a2})`,
    );
  }
  const disc = a1 * a1 - 4.0 * a2;
  const maxRadius =
    disc < 0.0 ? Math.sqrt(a2) : (Math.abs(a1) + Math.sqrt(disc)) * 0.5;
  if (!Number.isFinite(maxRadius) || maxRadius >= 1.0) {
    throw SpectralEditorError.unstableFilter(`pole radius ${maxRadius} >= 1.0`);
  }
  return maxRadius;
}

/** Normalize raw biquad coefficients (`b0, b1, b2, a0, a1, a2`) and prove `|p| < 1.0`. */
export function finalizeBiquad(
  b0: unknown,
  b1: unknown,
  b2: unknown,
  a0: unknown,
  a1: unknown,
  a2: unknown,
): BiquadCoeffs {
  if (
    typeof b0 !== "number" ||
    typeof b1 !== "number" ||
    typeof b2 !== "number" ||
    typeof a0 !== "number" ||
    typeof a1 !== "number" ||
    typeof a2 !== "number"
  ) {
    throw SpectralEditorError.nonFiniteInput("biquad");
  }
  if (a0 === 0.0) {
    throw SpectralEditorError.zeroDivision("a0");
  }
  if (!Number.isFinite(a0)) {
    throw SpectralEditorError.unstableFilter("non-finite biquad a0");
  }
  if (
    !Number.isFinite(b0) ||
    !Number.isFinite(b1) ||
    !Number.isFinite(b2) ||
    !Number.isFinite(a1) ||
    !Number.isFinite(a2)
  ) {
    throw SpectralEditorError.unstableFilter("non-finite biquad coefficients");
  }
  const invA0 = 1.0 / a0;
  const b0n = b0 * invA0;
  const b1n = b1 * invA0;
  const b2n = b2 * invA0;
  const a1n = a1 * invA0;
  const a2n = a2 * invA0;
  if (!Number.isFinite(b0n) || !Number.isFinite(b1n) || !Number.isFinite(b2n)) {
    throw SpectralEditorError.unstableFilter(
      "non-finite biquad numerator coefficients",
    );
  }
  const maxPoleRadius = verifyBiquadPoles(a1n, a2n);
  return new BiquadCoeffs(b0n, b1n, b2n, a1n, a2n, maxPoleRadius);
}

// ---- Warrant exact-domain helpers matching audio-spectral-editor.warrant ----

/** Warrant `validate_sample_rate(rate_hz)` integer domain check. */
export function validateSampleRateInt(rateHz: unknown): number {
  const r = validateSignedSafeInt("rate_hz", rateHz);
  if (r === 0) {
    throw SpectralEditorError.zeroDivision("sample_rate_hz");
  }
  if (r < 8_000 || r > 384_000) {
    throw SpectralEditorError.invalidParameter(
      "sample_rate_hz",
      `${r} out of [8000, 384000]`,
    );
  }
  return r;
}

/** Warrant `validate_input_frames(frames)` domain check (`0..=MAX_INPUT_FRAMES`). */
export function validateInputFrames(frames: unknown): number {
  const f = validateSignedSafeInt("frames", frames);
  if (f < 0) {
    throw SpectralEditorError.invalidParameter("frames", "must be >= 0");
  }
  if (f > MAX_INPUT_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_INPUT_FRAMES",
      f,
      MAX_INPUT_FRAMES,
    );
  }
  return f;
}

/** Warrant `validate_output_frames(frames)` domain check (`0..=MAX_OUTPUT_FRAMES`). */
export function validateOutputFrames(frames: unknown): number {
  const f = validateSignedSafeInt("frames", frames);
  if (f < 0) {
    throw SpectralEditorError.invalidParameter("frames", "must be >= 0");
  }
  if (f > MAX_OUTPUT_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      f,
      MAX_OUTPUT_FRAMES,
    );
  }
  return f;
}

/** Warrant `validate_mask_count(masks)` domain check (`0..=MAX_MASKS`). */
export function validateMaskCount(masks: unknown): number {
  const m = validateSignedSafeInt("masks", masks);
  if (m < 0) {
    throw SpectralEditorError.invalidParameter("masks", "must be >= 0");
  }
  if (m > MAX_MASKS) {
    throw SpectralEditorError.limitExceeded("MAX_MASKS", m, MAX_MASKS);
  }
  return m;
}

/** Warrant `validate_feather_bins(bins)` domain check (`0..=MAX_FEATHER_BINS`). */
export function validateFeatherBins(bins: unknown): number {
  const b = validateSignedSafeInt("bins", bins);
  if (b < 0) {
    throw SpectralEditorError.invalidParameter("bins", "must be >= 0");
  }
  if (b > MAX_FEATHER_BINS) {
    throw SpectralEditorError.limitExceeded(
      "MAX_FEATHER_BINS",
      b,
      MAX_FEATHER_BINS,
    );
  }
  return b;
}

/** Warrant `validate_feather_frames(frames)` domain check (`0..=MAX_FEATHER_FRAMES`). */
export function validateFeatherFrames(frames: unknown): number {
  const f = validateSignedSafeInt("frames", frames);
  if (f < 0) {
    throw SpectralEditorError.invalidParameter("frames", "must be >= 0");
  }
  if (f > MAX_FEATHER_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_FEATHER_FRAMES",
      f,
      MAX_FEATHER_FRAMES,
    );
  }
  return f;
}

/** Warrant `validate_spot_radius(radius)` domain check (`1..=MAX_SPOT_RADIUS`). */
export function validateSpotRadius(radius: unknown): number {
  const r = validateSignedSafeInt("radius", radius);
  if (r < 0) {
    throw SpectralEditorError.invalidParameter("radius", "must be >= 1");
  }
  if (r === 0) {
    throw SpectralEditorError.zeroDimension("radius");
  }
  if (r > MAX_SPOT_RADIUS) {
    throw SpectralEditorError.limitExceeded("MAX_SPOT_RADIUS", r, MAX_SPOT_RADIUS);
  }
  return r;
}

/** Warrant `validate_mask_gain_cdb(cdb)` domain check (`[-9600, 2400]`). */
export function validateMaskGainCdb(cdb: unknown): number {
  const c = validateSignedSafeInt("cdb", cdb);
  if (c < -9_600 || c > 2_400) {
    throw SpectralEditorError.invalidParameter("cdb", `${c} out of [-9600, 2400]`);
  }
  return c;
}

/** Warrant `validate_clip_threshold_milli` domain check (`[100, 1000]`). */
export function validateClipThresholdMilli(threshMilli: unknown): number {
  const tm = validateSignedSafeInt("thresh_milli", threshMilli);
  if (tm < 100 || tm > 1_000) {
    throw SpectralEditorError.invalidParameter(
      "thresh_milli",
      `${tm} out of [100, 1000]`,
    );
  }
  return tm;
}

/** Warrant `validate_min_run(run_len)` domain check (`[1, MAX_INPUT_FRAMES]`). */
export function validateMinRun(runLen: unknown): number {
  const rl = validateSignedSafeInt("run_len", runLen);
  if (rl < 0) {
    throw SpectralEditorError.invalidParameter("run_len", "must be >= 1");
  }
  if (rl === 0) {
    throw SpectralEditorError.zeroDimension("run_len");
  }
  if (rl > MAX_INPUT_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_INPUT_FRAMES",
      rl,
      MAX_INPUT_FRAMES,
    );
  }
  return rl;
}

/** Warrant `validate_spectral_region_frames` domain check. */
export function validateSpectralRegionFrames(
  startFrame: unknown,
  endFrame: unknown,
  totalFrames: unknown,
): number {
  const sf = validateSignedSafeInt("start_frame", startFrame);
  const ef = validateSignedSafeInt("end_frame", endFrame);
  const tf = validateSignedSafeInt("total_frames", totalFrames);
  if (tf < 0) {
    throw SpectralEditorError.invalidParameter("total_frames", "must be >= 0");
  }
  if (tf > MAX_INPUT_FRAMES) {
    throw SpectralEditorError.limitExceeded(
      "MAX_INPUT_FRAMES",
      tf,
      MAX_INPUT_FRAMES,
    );
  }
  if (sf < 0 || ef < 0 || sf >= ef || ef > tf) {
    throw SpectralEditorError.invalidParameter(
      "end_frame",
      `invalid region [${sf}, ${ef}) for total_frames=${tf}`,
    );
  }
  return ef - sf;
}

/** Warrant pure `charge_work_budget(remaining, units)` helper. */
export function chargeWorkBudget(remaining: unknown, units: unknown): number {
  const rem = validateSignedSafeInt("remaining", remaining);
  const u = validateSignedSafeInt("units", units);
  if (rem < 0 || u < 0) {
    throw SpectralEditorError.invalidParameter("work_budget", "must be non-negative");
  }
  if (u > rem) {
    throw SpectralEditorError.limitExceeded("MAX_WORK_BUDGET", u, rem);
  }
  return rem - u;
}

/** Warrant pure `flush_subnormal_abs(abs_scaled, threshold)` helper. */
export function flushSubnormalAbs(absScaled: unknown, threshold: unknown): number {
  const a = validateSignedSafeInt("abs_scaled", absScaled);
  const t = validateSignedSafeInt("threshold", threshold);
  if (a < 0 || t < 0) {
    throw SpectralEditorError.invalidParameter("abs_scaled", "must be non-negative");
  }
  return a < t ? 0 : a;
}
