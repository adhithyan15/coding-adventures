/**
 * Security bounds, numeric hygiene validators, and fail-closed errors for
 * `@coding-adventures/audio-waveform-peaks` (`AUD07`).
 *
 * ## Literate Security Model
 *
 * Every public constructor, chunk append, dirty-range update, and LOD query
 * enforces upfront resource limits, checked integer arithmetic, prototype-pollution
 * guards, and Flush-to-Zero (FTZ) sample canonicalization:
 *
 * - **CWE-20 (Improper Input Validation)**: Rejects `NaN`, `+/-Infinity`,
 *   non-numbers (`boolean`, `string`, `null`, `undefined`, objects), and samples
 *   with `|x| > MAX_SAMPLE_AMPLITUDE`; flushes `-0.0` and subnormal magnitudes
 *   (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
 * - **CWE-190 / CWE-191 / CWE-789 (Overflow / Uncontrolled Allocation)**:
 *   Checked safe-integer and `bigint` `U64` arithmetic before every index
 *   calculation and buffer allocation, plus an explicit cumulative
 *   `MAX_ALLOC_BYTES` (`512 MiB`) cap.
 * - **CWE-369 (Divide By Zero)**: Explicit `PeaksError.zeroDivision` on zero
 *   divisors (`num_buckets == 0`, `stride == 0`, `hop_length == 0`,
 *   `n_fft == 0`, `tile_frames == 0`, `tile_bins == 0`, `max_width == 0`,
 *   `max_height == 0`).
 * - **CWE-400 / CWE-407 / CWE-835 (Resource Exhaustion)**: Strict caps on
 *   levels (`20`), channels (`16`), source frames (`2^28`), chunk frames
 *   (`2^20`), tiles (`65,536`), query bins (`16,384`), and work budget (`2^28`).
 * - **CWE-674 / CWE-1321 / CWE-1333**: Zero recursion, `Map`-only lookups,
 *   own-property & typed-array brand checks, and zero regular expressions.
 */

/** Minimum supported audio channel count (`1`). */
export const MIN_CHANNELS = 1;

/** Maximum supported audio channel count (**CWE-400**: `16`). */
export const MAX_CHANNELS = 16;

/** Maximum number of mipmap levels (`20`, strides `2^k` for `k in 0..20`). */
export const MAX_LEVELS = 20;

/** Maximum source audio frames per channel (**CWE-400**: `2^28 = 268,435,456`). */
export const MAX_SOURCE_FRAMES = 268_435_456;

/** Maximum frames accepted in a single chunk or dirty-range update (**CWE-400**: `2^20 = 1,048,576`). */
export const MAX_CHUNK_FRAMES = 1_048_576;

/** Maximum total 2D spectrogram LOD tiles across all levels (**CWE-400**: `65,536`). */
export const MAX_TILES = 65_536;

/** Maximum query buckets, FFT size, or spectrogram render grid width/height (**CWE-400**: `16,384`). */
export const MAX_QUERY_BINS = 16_384;

/** Maximum single or cumulative checked allocation budget in bytes (**CWE-789**: `512 MiB`). */
export const MAX_ALLOC_BYTES = 512 * 1024 * 1024;

/** Maximum work budget units per operation or shared `WorkBudget` (**CWE-400 / CWE-407**: `2^28`). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Flush-to-Zero (FTZ) canonicalization threshold in binary64 (**CWE-20**: `1.0e-30`). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Flush-to-Zero (FTZ) canonicalization threshold in binary32 (**CWE-20**: `1.0e-30`). */
export const SUBNORMAL_THRESHOLD_F32 = 1.0e-30;

/** Maximum absolute binary64 sample amplitude accepted on input (**CWE-20**: `1.0e6`). */
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;

/** Maximum absolute binary32 sample amplitude accepted on input (**CWE-20**: `1.0e6`). */
export const MAX_SAMPLE_AMPLITUDE_F32 = 1.0e6;

/** Minimum supported sample rate in Hertz (**CWE-20**: `8,000` Hz). */
export const MIN_SAMPLE_RATE_HZ = 8_000;

/** Maximum supported sample rate in Hertz (**CWE-400**: `384,000` Hz). */
export const MAX_SAMPLE_RATE_HZ = 384_000;

/** Maximum unsigned 64-bit integer (`2^64 - 1`) for Warrant v1 `U64` ops. */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Maximum unsigned 32-bit integer (`2^32 - 1`). */
export const U32_MAX = 0xffff_ffff;

/** Maximum finite binary32 magnitude (`(2 - 2^-23) * 2^127`). */
export const F32_MAX = 3.4028234663852886e38;

/** Accounting size per `WaveformPeak` (`min`, `max`, `rms` in f32 = 12 bytes). */
export const WAVEFORM_PEAK_BYTES = 12;

/** Accounting size per `SpectrogramCell` (`magMin`, `magMax`, `magRms`, `dbMax` = 16 bytes). */
export const SPECTROGRAM_CELL_BYTES = 16;

/** Accounting size per binary32 sample (4 bytes). */
export const FLOAT32_BYTES = 4;

/** Tolerance for comparing sample rates expressed as floats. */
export const INTEGER_TOLERANCE = 1.0e-9;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

const typedArrayByteLengthGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  "byteLength",
)?.get;

const dataViewByteLengthGetter = Object.getOwnPropertyDescriptor(
  DataView.prototype,
  "byteLength",
)?.get;

const TYPED_ARRAY_OWN_FORBIDDEN = [
  "length",
  "byteLength",
  "byteOffset",
  "buffer",
  "subarray",
  "indexOf",
  "slice",
  "set",
] as const;

/** Accepted numeric sample sequence containers (`Float64Array`, `Float32Array`, or dense `number[]`). */
export type SampleSequence = Float64Array | Float32Array | readonly number[];

/** Machine-readable Warrant v1 error codes matching `audio-waveform-peaks.warrant`. */
export type PeaksErrorCode =
  | "INVALID_PARAMETER"
  | "ZERO_DIVISION"
  | "ARITHMETIC_OVERFLOW"
  | "LIMIT_EXCEEDED"
  | "OUT_OF_BOUNDS"
  | "WORK_BUDGET_EXHAUSTED"
  | "STFT_FAILURE"
  | "PCM_FAILURE";

/** Structured error discriminator matching the Rust/Python `PeaksError` taxonomy. */
export type PeaksErrorKind =
  | "InvalidParameter"
  | "ZeroDivision"
  | "ArithmeticOverflow"
  | "LimitExceeded"
  | "OutOfBounds"
  | "WorkBudgetExhausted"
  | "StftFailure"
  | "PcmFailure";

/** Optional structured metadata attached to a `PeaksError`. */
export interface PeaksErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly context?: string;
  readonly limit?: string;
  readonly actual?: number | bigint;
  readonly max?: number | bigint;
  readonly requested?: number;
  readonly remaining?: number;
  readonly detail?: string;
}

const KIND_TO_CODE = new Map<PeaksErrorKind, PeaksErrorCode>([
  ["InvalidParameter", "INVALID_PARAMETER"],
  ["ZeroDivision", "ZERO_DIVISION"],
  ["ArithmeticOverflow", "ARITHMETIC_OVERFLOW"],
  ["LimitExceeded", "LIMIT_EXCEEDED"],
  ["OutOfBounds", "OUT_OF_BOUNDS"],
  ["WorkBudgetExhausted", "WORK_BUDGET_EXHAUSTED"],
  ["StftFailure", "STFT_FAILURE"],
  ["PcmFailure", "PCM_FAILURE"],
]);

/**
 * Safely format untrusted values in O(1) without invoking user-controlled
 * `.toString()` / `.valueOf()` traps or throwing on `Symbol` / null-prototype objects.
 */
export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  const t = typeof value;
  if (t === "number" || t === "boolean" || t === "bigint") {
    const s = String(value);
    return s.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${s.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : s;
  }
  if (t === "symbol") {
    try {
      const s = Symbol.prototype.toString.call(value);
      return s.length > MAX_SAFE_ERROR_VALUE_LENGTH
        ? `${s.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
        : s;
    } catch {
      return "[symbol]";
    }
  }
  if (t === "string") {
    const s = value as string;
    return s.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${s.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : s;
  }
  if (t === "function") return "[Function]";
  try {
    if (Array.isArray(value)) {
      if (Object.getPrototypeOf(value) === Array.prototype) {
        const lenDesc = Object.getOwnPropertyDescriptor(value, "length");
        if (
          lenDesc !== undefined &&
          lenDesc.get === undefined &&
          typeof lenDesc.value === "number"
        ) {
          return `[Array(${lenDesc.value})]`;
        }
      }
      return "[Array]";
    }
  } catch {
    return "[Array]";
  }
  try {
    if (ArrayBuffer.isView(value)) {
      if (
        !hasOwnTypedArrayOverride(value) &&
        !hasOwn.call(value, "byteLength")
      ) {
        const proto = Object.getPrototypeOf(value);
        if (proto === DataView.prototype) {
          const byteLen = dataViewByteLengthGetter?.call(value);
          return typeof byteLen === "number"
            ? `[DataView(${byteLen})]`
            : "[ArrayBufferView]";
        }
        const tag = typedArrayTagGetter?.call(value);
        const byteLen = typedArrayByteLengthGetter?.call(value);
        if (typeof tag === "string" && typeof byteLen === "number") {
          return `[${tag}(${byteLen})]`;
        }
      }
      return "[ArrayBufferView]";
    }
  } catch {
    return "[ArrayBufferView]";
  }
  return "[object Object]";
}

/** Sanitize untrusted diagnostic fragments to bounded strings. */
export function safeText(value: unknown, fallback = "value"): string {
  if (typeof value === "string") {
    if (value.length === 0) return fallback;
    return value.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? value.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)
      : value;
  }
  return safeFormatValue(value);
}

/**
 * Fail-closed error class for `@coding-adventures/audio-waveform-peaks` (`AUD07`).
 */
export class PeaksError extends Error {
  readonly kind: PeaksErrorKind;
  readonly code: PeaksErrorCode;
  readonly field?: string;
  readonly reason?: string;
  readonly context?: string;
  readonly limit?: string;
  readonly actual?: number | bigint;
  readonly max?: number | bigint;
  readonly requested?: number;
  readonly remaining?: number;
  readonly detail?: string;

  constructor(
    kind: PeaksErrorKind,
    message: string,
    details: PeaksErrorDetails = {},
  ) {
    super(safeText(message, kind));
    this.name = "PeaksError";
    this.kind = kind;
    this.code = KIND_TO_CODE.get(kind) ?? "INVALID_PARAMETER";
    this.field = details.field;
    this.reason = details.reason;
    this.context = details.context;
    this.limit = details.limit;
    this.actual = details.actual;
    this.max = details.max;
    this.requested = details.requested;
    this.remaining = details.remaining;
    this.detail = details.detail;
  }

  /** Construct an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, reason: string): PeaksError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new PeaksError(
      "InvalidParameter",
      `invalid parameter '${sf}': ${sr}`,
      { field: sf, reason: sr },
    );
  }

  /** Construct a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(context: string): PeaksError {
    const sc = safeText(context, "division");
    return new PeaksError("ZeroDivision", `zero divisor in ${sc}`, {
      context: sc,
    });
  }

  /** Construct an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): PeaksError {
    const sc = safeText(context, "arithmetic");
    return new PeaksError(
      "ArithmeticOverflow",
      `arithmetic overflow during ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `LimitExceeded` error (**CWE-400 / CWE-789**). */
  static limitExceeded(
    limit: string,
    actual: number | bigint,
    maxValue: number | bigint,
  ): PeaksError {
    const sl = safeText(limit, "LIMIT");
    return new PeaksError(
      "LimitExceeded",
      `${sl} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(maxValue)}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Construct an `OutOfBounds` error (**CWE-20**). */
  static outOfBounds(context: string): PeaksError {
    const sc = safeText(context, "bounds");
    return new PeaksError(
      "OutOfBounds",
      `out-of-bounds access in ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `WorkBudgetExhausted` error (**CWE-400 / CWE-407**). */
  static workBudgetExhausted(requested: number, remaining: number): PeaksError {
    return new PeaksError(
      "WorkBudgetExhausted",
      `work budget exhausted: requested ${requested} units with ${remaining} remaining`,
      { requested, remaining },
    );
  }

  /** Construct a `StftFailure` error. */
  static stftFailure(message: string): PeaksError {
    const sd = safeText(message, "STFT error");
    return new PeaksError("StftFailure", `STFT computation failed: ${sd}`, {
      detail: sd,
    });
  }

  /** Construct a `PcmFailure` error. */
  static pcmFailure(message: string): PeaksError {
    const sd = safeText(message, "PCM error");
    return new PeaksError("PcmFailure", `PCM audio conversion failed: ${sd}`, {
      detail: sd,
    });
  }
}

/** Plain-object prototype-pollution guard (**CWE-1321**). */
export function assertPlainRecord(
  value: unknown,
  field: string,
): Record<string, unknown> {
  const sf = safeText(field);
  if (
    value === null ||
    value === undefined ||
    typeof value !== "object" ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    throw PeaksError.invalidParameter(
      sf,
      `must be a plain object, got ${safeFormatValue(value)}`,
    );
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) {
    throw PeaksError.invalidParameter(
      sf,
      "must have Object.prototype or null prototype",
    );
  }
  for (const key of FORBIDDEN_KEYS) {
    if (hasOwn.call(value, key)) {
      throw PeaksError.invalidParameter(
        sf,
        `forbidden prototype-pollution key '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/** Read an own property from `obj`, rejecting prototype-chain & forbidden keys (**CWE-1321**). */
export function readOwnProp(obj: object, key: string): unknown {
  if (FORBIDDEN_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key) ? (obj as Record<string, unknown>)[key] : undefined;
}

/**
 * Validate a plain `Array` header and length `<= maxLen` in O(1) without
 * copying or invoking element `[i]` getters (**CWE-400 / CWE-1321**).
 */
export function validateDenseArrayHeader(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): number {
  const sf = safeText(field);
  let isPlainArr = false;
  let lenDesc: PropertyDescriptor | undefined;
  try {
    if (
      Array.isArray(value) &&
      Object.getPrototypeOf(value) === Array.prototype
    ) {
      isPlainArr = true;
      lenDesc = Object.getOwnPropertyDescriptor(value, "length");
    }
  } catch {
    isPlainArr = false;
  }
  if (!isPlainArr) {
    throw PeaksError.invalidParameter(
      sf,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  if (
    lenDesc === undefined ||
    lenDesc.get !== undefined ||
    typeof lenDesc.value !== "number" ||
    !Number.isSafeInteger(lenDesc.value) ||
    lenDesc.value < 0
  ) {
    throw PeaksError.invalidParameter(sf, "invalid array length");
  }
  const len = lenDesc.value;
  if (len > maxLen) {
    throw PeaksError.limitExceeded(limitName, len, maxLen);
  }
  return len;
}

/** Read element `idx` from a validated plain Array, rejecting sparse holes (**CWE-400**). */
export function readDenseElement(
  arr: readonly unknown[],
  idx: number,
  field: string,
): unknown {
  if (!hasOwn.call(arr, idx)) {
    throw PeaksError.invalidParameter(
      safeText(field),
      `sparse array hole at index ${idx}`,
    );
  }
  return arr[idx];
}

/**
 * Validate a dense plain `Array` within `maxLen` upfront (avoiding sparse-array
 * allocation bombs) and return a shallow single-snapshot copy (**CWE-400 / CWE-1321**).
 */
export function copyDenseArray(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] {
  const sf = safeText(field);
  const len = validateDenseArrayHeader(value, sf, maxLen, limitName);
  const arr = value as readonly unknown[];
  const out: unknown[] = new Array(len);
  for (let i = 0; i < len; i++) {
    out[i] = readDenseElement(arr, i, sf);
  }
  return out;
}

function hasOwnTypedArrayOverride(data: ArrayBufferView): boolean {
  for (let i = 0; i < TYPED_ARRAY_OWN_FORBIDDEN.length; i++) {
    if (hasOwn.call(data, TYPED_ARRAY_OWN_FORBIDDEN[i])) {
      return true;
    }
  }
  return false;
}

function isRealTypedArray(
  data: unknown,
  expectedProto: object,
  expectedTag: string,
): boolean {
  if (
    !ArrayBuffer.isView(data) ||
    Object.getPrototypeOf(data) !== expectedProto ||
    hasOwnTypedArrayOverride(data)
  ) {
    return false;
  }
  if (typedArrayTagGetter !== undefined) {
    try {
      if (typedArrayTagGetter.call(data) !== expectedTag) {
        return false;
      }
    } catch {
      return false;
    }
  }
  const buf = data.buffer as ArrayBuffer & { readonly detached?: boolean };
  if (buf.detached === true) {
    return false;
  }
  return true;
}

/**
 * Return `true` when `data` is a genuine, non-detached `Uint8Array` with exact
 * `Uint8Array.prototype`, verified `Symbol.toStringTag`, and no own property
 * overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealUint8Array(data: unknown): data is Uint8Array {
  return isRealTypedArray(data, Uint8Array.prototype, "Uint8Array");
}

/**
 * Return `true` when `data` is a genuine, non-detached `Float64Array` with exact
 * `Float64Array.prototype`, verified `Symbol.toStringTag`, and no own property
 * overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  return isRealTypedArray(data, Float64Array.prototype, "Float64Array");
}

/**
 * Return `true` when `data` is a genuine, non-detached `Float32Array` with exact
 * `Float32Array.prototype`, verified `Symbol.toStringTag`, and no own property
 * overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealFloat32Array(data: unknown): data is Float32Array {
  return isRealTypedArray(data, Float32Array.prototype, "Float32Array");
}

/**
 * Return `true` when `data` is a genuine, non-detached `Int32Array` with exact
 * `Int32Array.prototype`.
 */
export function isRealInt32Array(data: unknown): data is Int32Array {
  return isRealTypedArray(data, Int32Array.prototype, "Int32Array");
}

/** Validate a non-negative JavaScript safe integer (`0 <= x <= Number.MAX_SAFE_INTEGER`). */
export function validateNonNegSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw PeaksError.invalidParameter(
      sf,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a signed JavaScript safe integer (`Number.isSafeInteger(value)`). */
export function validateSignedSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw PeaksError.invalidParameter(
      sf,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate an unsigned 64-bit `bigint` (`0n <= x <= U64_MAX`). */
export function validateU64(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw PeaksError.invalidParameter(
      sf,
      `must be a bigint u64, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n || value > U64_MAX) {
    throw PeaksError.arithmeticOverflow(sf);
  }
  return value;
}

/** Validate a finite numeric scalar (rejecting `NaN`, `±Inf`, and non-numbers). */
export function validateFiniteNumber(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw PeaksError.invalidParameter(
      sf,
      `must be a finite number, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** O(1)-validated sample sequence header descriptor (`Float64Array`, `Float32Array`, or `Array`). */
export interface SequenceHeader {
  readonly kind: "f64" | "f32" | "array";
  readonly length: number;
  readonly typedView?: Float64Array | Float32Array;
  readonly rawArray?: readonly unknown[];
}

/**
 * Validate a sample sequence container and `0 <= length <= maxLen` in O(1)
 * without copying or touching plain-Array element `[i]` getters (**CWE-400**).
 */
export function validateSequenceHeader(
  seq: unknown,
  field: string,
  maxLen: number,
  limitName?: string,
): SequenceHeader {
  const sf = safeText(field);
  const ln = limitName ?? sf;
  if (isRealFloat64Array(seq)) {
    const clean = new Float64Array(seq.buffer, seq.byteOffset, seq.length);
    if (clean.length > maxLen) {
      throw PeaksError.limitExceeded(ln, clean.length, maxLen);
    }
    return { kind: "f64", length: clean.length, typedView: clean };
  }
  if (isRealFloat32Array(seq)) {
    const clean = new Float32Array(seq.buffer, seq.byteOffset, seq.length);
    if (clean.length > maxLen) {
      throw PeaksError.limitExceeded(ln, clean.length, maxLen);
    }
    return { kind: "f32", length: clean.length, typedView: clean };
  }
  const len = validateDenseArrayHeader(seq, sf, maxLen, ln);
  return { kind: "array", length: len, rawArray: seq as readonly unknown[] };
}

/**
 * Validate a numeric sample sequence (`Float64Array`, `Float32Array`, or dense
 * plain `Array`), enforcing `maxLen` upfront before copying (**CWE-20 / CWE-400**).
 */
export function validateSequenceBounds(
  seq: unknown,
  field: string,
  maxLen: number,
  limitName?: string,
): Float64Array | Float32Array | unknown[] {
  const header = validateSequenceHeader(seq, field, maxLen, limitName);
  if (header.kind !== "array") {
    return header.typedView!;
  }
  const sf = safeText(field);
  const ln = limitName ?? sf;
  return copyDenseArray(seq, sf, maxLen, ln);
}

/**
 * Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD_F32`) to `+0.0`.
 */
export function flushFtzF32(x: unknown): number {
  const fx = validateFiniteNumber("sample", x);
  if (Math.abs(fx) > F32_MAX) {
    throw PeaksError.invalidParameter(
      "sample",
      `value ${fx} overflows f32 range`,
    );
  }
  if (fx === 0.0 || Math.abs(fx) < SUBNORMAL_THRESHOLD_F32) {
    return 0.0;
  }
  return fx;
}

/**
 * Validate and canonicalize an `f32` audio sample.
 * Rejects non-numbers, `NaN`, `±Infinity`, and `|x| > MAX_SAMPLE_AMPLITUDE_F32`,
 * flushing `-0.0` and `|x| < 1.0e-30` to `+0.0`.
 */
export function canonicalizeSampleF32(field: string, x: unknown): number {
  const sf = safeText(field);
  const fx = validateFiniteNumber(sf, x);
  if (Math.abs(fx) > MAX_SAMPLE_AMPLITUDE_F32) {
    throw PeaksError.invalidParameter(
      sf,
      `amplitude |${fx}| exceeds MAX_SAMPLE_AMPLITUDE (${MAX_SAMPLE_AMPLITUDE_F32})`,
    );
  }
  if (fx === 0.0 || Math.abs(fx) < SUBNORMAL_THRESHOLD_F32) {
    return 0.0;
  }
  return fx;
}

/**
 * Validate an `f64` sample against `MAX_SAMPLE_AMPLITUDE` and FTZ (`1.0e-30`).
 */
export function canonicalizeSampleF64ToF32(field: string, x: unknown): number {
  const sf = safeText(field);
  const fx = validateFiniteNumber(sf, x);
  if (Math.abs(fx) > MAX_SAMPLE_AMPLITUDE) {
    throw PeaksError.invalidParameter(
      sf,
      `amplitude |${fx}| exceeds MAX_SAMPLE_AMPLITUDE (${MAX_SAMPLE_AMPLITUDE})`,
    );
  }
  if (fx === 0.0 || Math.abs(fx) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return fx;
}

/** Validate a channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`1..=16`). */
export function validateChannelCount(channels: unknown): number {
  const ch = validateSignedSafeInt("channels", channels);
  if (ch < MIN_CHANNELS) {
    throw PeaksError.invalidParameter("channels", "channel count must be >= 1");
  }
  if (ch > MAX_CHANNELS) {
    throw PeaksError.limitExceeded("MAX_CHANNELS", ch, MAX_CHANNELS);
  }
  return ch;
}

/** Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`8,000..=384,000`). */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validateSignedSafeInt("sample_rate_hz", sampleRateHz);
  if (sr < MIN_SAMPLE_RATE_HZ || sr > MAX_SAMPLE_RATE_HZ) {
    throw PeaksError.invalidParameter(
      "sample_rate_hz",
      `${sr} Hz out of range [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return sr;
}

/**
 * Verify byte budget for `count` elements of `elemSize` bytes against `U64_MAX`
 * and cumulative `MAX_ALLOC_BYTES` (`512 MiB`) before allocating (**CWE-190 / CWE-789**).
 */
export function checkedAllocCount(
  count: number | bigint,
  elemSize: number | bigint,
  context: string,
): number {
  const sc = safeText(context, "allocation");
  const cntBig = typeof count === "bigint"
    ? validateU64(sc, count)
    : BigInt(validateNonNegSafeInt(sc, count));
  const eszBig = typeof elemSize === "bigint"
    ? validateU64(sc, elemSize)
    : BigInt(validateNonNegSafeInt(sc, elemSize));
  const totalBytes = cntBig * eszBig;
  if (totalBytes > U64_MAX) {
    throw PeaksError.arithmeticOverflow(sc);
  }
  if (totalBytes > BigInt(MAX_ALLOC_BYTES)) {
    throw PeaksError.limitExceeded(
      "MAX_ALLOC_BYTES",
      totalBytes,
      BigInt(MAX_ALLOC_BYTES),
    );
  }
  if (cntBig > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw PeaksError.arithmeticOverflow(sc);
  }
  return Number(cntBig);
}
