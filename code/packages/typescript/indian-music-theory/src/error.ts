/**
 * Error taxonomy, O(1)-bounded UTF-8 error formatting, and Zero-CVE validation
 * primitives for `@coding-adventures/indian-music-theory` (`IND01`).
 *
 * Guarantees:
 * - **CWE-20**: Strict type, finiteness, range, and integer validation at every entry point.
 * - **CWE-190 / CWE-369**: Checked `u64` / `u128` / `i64` bigint bounds and zero-divisor rejection.
 * - **CWE-400**: All error messages are truncated to at most `MAX_ERROR_MESSAGE_BYTES` (`256`)
 *   UTF-8 bytes on a valid Unicode scalar boundary.
 * - **CWE-1321**: `readOwn` and `validatePlainObject` reject prototype-polluted lookups,
 *   and typed-array checks verify genuine `Uint8Array` / `Float64Array` internal slots.
 */

/** Maximum UTF-8 byte length stored in any `MusicTheoryError` message (`CWE-400`). */
export const MAX_ERROR_MESSAGE_BYTES = 256;

/** Unsigned 64-bit integer upper bound (`2^64 - 1`). */
export const U64_MAX = 0xFFFF_FFFF_FFFF_FFFFn;

/** Unsigned 128-bit integer upper bound (`2^128 - 1`). */
export const U128_MAX = (1n << 128n) - 1n;

/** Signed 64-bit integer lower bound (`-2^63`). */
export const I64_MIN = -(1n << 63n);

/** Signed 64-bit integer upper bound (`2^63 - 1`). */
export const I64_MAX = (1n << 63n) - 1n;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

/** Subnormal flush-to-zero threshold (`CWE-20` / DSP denormal protection). */
const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Closed set of `MusicTheoryError` variant tags matching `indian-music-theory.warrant`. */
export const MusicTheoryErrorVariant = Object.freeze({
  InvalidInput: "INVALID_INPUT",
  Overflow: "OVERFLOW",
  MalformedScale: "MALFORMED_SCALE",
  CapacityExceeded: "CAPACITY_EXCEEDED",
} as const);

export type MusicTheoryErrorVariant =
  (typeof MusicTheoryErrorVariant)[keyof typeof MusicTheoryErrorVariant];

/**
 * Compute the UTF-8 byte length of a string iteratively without Node APIs (**CWE-400**).
 */
export function utf8ByteLength(text: string): number {
  if (typeof text !== "string") {
    throw new InvalidInputError(`text must be a string; got ${safeFormatValue(text)}`);
  }
  let bytes = 0;
  let i = 0;
  while (i < text.length) {
    const cp = text.codePointAt(i);
    if (cp === undefined) {
      break;
    }
    if (cp <= 0x7F) {
      bytes += 1;
    } else if (cp <= 0x7FF) {
      bytes += 2;
    } else if (cp <= 0xFFFF) {
      bytes += 3;
    } else {
      bytes += 4;
    }
    i += cp > 0xFFFF ? 2 : 1;
  }
  return bytes;
}

/**
 * Truncate `text` to at most `maxBytes` UTF-8 bytes without splitting surrogate pairs.
 */
export function truncateUtf8Bytes(text: string, maxBytes: number): string {
  if (typeof text !== "string") {
    throw new InvalidInputError(`text must be a string; got ${safeFormatValue(text)}`);
  }
  if (typeof maxBytes !== "number" || !Number.isSafeInteger(maxBytes)) {
    throw new InvalidInputError(`maxBytes must be a safe integer; got ${safeFormatValue(maxBytes)}`);
  }
  if (maxBytes <= 0) {
    return "";
  }
  let bytes = 0;
  let i = 0;
  while (i < text.length) {
    const cp = text.codePointAt(i);
    if (cp === undefined) {
      break;
    }
    const step = cp > 0xFFFF ? 2 : 1;
    const cpBytes = cp <= 0x7F ? 1 : cp <= 0x7FF ? 2 : cp <= 0xFFFF ? 3 : 4;
    if (bytes + cpBytes > maxBytes) {
      return text.slice(0, i);
    }
    bytes += cpBytes;
    i += step;
  }
  return text;
}

/**
 * Safely format an arbitrary hostile value (`Symbol`, `null`, `Object.create(null)`,
 * objects with throwing `toString()` or `[Symbol.toPrimitive]()`) into a bounded string.
 */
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
  if (typeof value === "number" || typeof value === "boolean" || typeof value === "bigint") {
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
 * Safely coerce any diagnostic text value to a string, routing non-strings
 * through `safeFormatValue` so template interpolations never throw `TypeError`.
 */
export function safeText(value: unknown): string {
  return typeof value === "string" ? value : safeFormatValue(value);
}

/**
 * Bound an error message to at most `MAX_ERROR_MESSAGE_BYTES` (`256`) UTF-8 bytes
 * on a valid Unicode scalar boundary (`CWE-400`).
 */
export function boundErrorMessage(message: unknown): string {
  const raw = safeText(message);
  if (utf8ByteLength(raw) <= MAX_ERROR_MESSAGE_BYTES) {
    return raw;
  }
  const ellipsis = "...";
  const prefix = truncateUtf8Bytes(raw, MAX_ERROR_MESSAGE_BYTES - ellipsis.length);
  return `${prefix}${ellipsis}`;
}

/**
 * Read an own property from an object or array without consulting `Object.prototype` (**CWE-1321**).
 */
export function readOwn(obj: object, key: string): unknown {
  if (obj === null || obj === undefined || (typeof obj !== "object" && typeof obj !== "function")) {
    throw new InvalidInputError(`target must be an object; got ${safeFormatValue(obj)}`);
  }
  if (typeof key !== "string") {
    throw new InvalidInputError(`property key must be a string; got ${safeFormatValue(key)}`);
  }
  return Object.prototype.hasOwnProperty.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

/**
 * Validate that a caller-supplied value is a non-null plain object (`Object.prototype` or `null` prototype)
 * and not an array or typed-array view (**CWE-20 / CWE-1321**).
 */
export function validatePlainObject(name: string, value: unknown): object {
  const safeName = safeText(name);
  if (
    value === null ||
    value === undefined ||
    typeof value !== "object" ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    throw new InvalidInputError(
      `${safeName} must be a plain object; got ${safeFormatValue(value)}`,
    );
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) {
    throw new InvalidInputError(`${safeName} must be a plain object`);
  }
  return value;
}

const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Uint8Array.prototype),
  Symbol.toStringTag,
)?.get;

function isGenuineTypedArray(x: unknown, expectedTag: string): boolean {
  if (!ArrayBuffer.isView(x)) {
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
    return TYPED_ARRAY_TAG_GETTER.call(x) === expectedTag;
  }
  return false;
}

/** Verify that `x` is a genuine `Uint8Array` (rejecting spoofed prototypes). */
export function isUint8Array(x: unknown): x is Uint8Array {
  return x instanceof Uint8Array && isGenuineTypedArray(x, "Uint8Array");
}

/** Verify that `x` is a genuine `Float64Array` (rejecting spoofed prototypes). */
export function isFloat64Array(x: unknown): x is Float64Array {
  return x instanceof Float64Array && isGenuineTypedArray(x, "Float64Array");
}

/** Base error class thrown by all `@coding-adventures/indian-music-theory` APIs. */
export class MusicTheoryError extends Error {
  readonly variant: MusicTheoryErrorVariant;

  constructor(variant: MusicTheoryErrorVariant, message: unknown) {
    const bounded = boundErrorMessage(message);
    super(bounded);
    this.name = "MusicTheoryError";
    this.variant = variant;
  }

  /** Construct an `InvalidInputError` with O(1) bounded UTF-8 message length. */
  static invalidInput(message: unknown): InvalidInputError {
    return new InvalidInputError(message);
  }

  /** Construct an `OverflowError` with O(1) bounded UTF-8 message length. */
  static overflow(message: unknown): OverflowError {
    return new OverflowError(message);
  }

  /** Construct a `MalformedScaleError` with O(1) bounded UTF-8 message length. */
  static malformedScale(message: unknown): MalformedScaleError {
    return new MalformedScaleError(message);
  }

  /** Construct a `CapacityExceededError` with O(1) bounded UTF-8 message length. */
  static capacityExceeded(message: unknown): CapacityExceededError {
    return new CapacityExceededError(message);
  }
}

/** Parameter out of range, non-finite float, or invalid argument type (**CWE-20**). */
export class InvalidInputError extends MusicTheoryError {
  constructor(message: unknown) {
    super(MusicTheoryErrorVariant.InvalidInput, message);
    this.name = "InvalidInputError";
  }
}

/** Checked integer or rational arithmetic overflow or numeric underflow (**CWE-190**). */
export class OverflowError extends MusicTheoryError {
  constructor(message: unknown) {
    super(MusicTheoryErrorVariant.Overflow, message);
    this.name = "OverflowError";
  }
}

/** Malformed Scala `.scl` document or syntax error (**CWE-20**). */
export class MalformedScaleError extends MusicTheoryError {
  constructor(message: unknown) {
    super(MusicTheoryErrorVariant.MalformedScale, message);
    this.name = "MalformedScaleError";
  }
}

/** Pre-flight byte, degree, curve-point, or MPE event capacity limit exceeded (**CWE-400**). */
export class CapacityExceededError extends MusicTheoryError {
  constructor(message: unknown) {
    super(MusicTheoryErrorVariant.CapacityExceeded, message);
    this.name = "CapacityExceededError";
  }
}

/** Reject non-number, `NaN`, and `±Infinity` values (**CWE-20**). */
export function validateFinite(field: string, value: unknown): number {
  const safeField = safeText(field);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `${safeField} must be a finite number; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new InvalidInputError(
      `${safeField} must be finite, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a finite number within `[lo, hi]` with subnormal and `-0.0` flushing (**CWE-20**). */
export function validateRange(field: string, value: unknown, lo: number, hi: number): number {
  const safeField = safeText(field);
  const min = validateFinite("min", lo);
  const max = validateFinite("max", hi);
  if (min > max) {
    throw new InvalidInputError(`${safeField} has invalid range bounds [${min}, ${max}]`);
  }
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new InvalidInputError(
      `${safeField} must be finite and within [${min}, ${max}], got ${safeFormatValue(value)}`,
    );
  }
  if (value < min || value > max) {
    throw new InvalidInputError(
      `${safeField} must be finite and within [${min}, ${max}], got ${value}`,
    );
  }
  const flushed = Math.abs(value) < SUBNORMAL_THRESHOLD ? 0.0 : value;
  if (flushed < min || flushed > max) {
    throw new InvalidInputError(
      `${safeField} must be finite and within [${min}, ${max}] after subnormal flush, got ${value}`,
    );
  }
  return flushed === 0 ? 0 : flushed;
}

/** Validate a safe integer within `[lo, hi]` (**CWE-20**). */
export function validateSafeIntRange(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const safeField = safeText(field);
  const min = validateFinite("min", lo);
  const max = validateFinite("max", hi);
  if (!Number.isSafeInteger(min) || !Number.isSafeInteger(max) || min > max) {
    throw new InvalidInputError(`${safeField} has invalid integer bounds [${min}, ${max}]`);
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new InvalidInputError(
      `${safeField} must be a safe integer in [${min}, ${max}], got ${safeFormatValue(value)}`,
    );
  }
  if (value < min || value > max) {
    throw new InvalidInputError(
      `${safeField} must be in [${min}, ${max}], got ${value}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a boolean parameter (**CWE-20**). */
export function validateBoolean(field: string, value: unknown): boolean {
  const safeField = safeText(field);
  if (typeof value !== "boolean") {
    throw new InvalidInputError(
      `${safeField} must be a boolean; got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validate an unsigned integer (`number` safe integer or `bigint`) within `[0, maxBound]`. */
function validateBigUintBounded(field: string, value: unknown, maxBound: bigint, label: string): bigint {
  const safeField = safeText(field);
  if (typeof value === "bigint") {
    if (value < 0n || value > maxBound) {
      throw new InvalidInputError(
        `${safeField} must be a valid ${label}, got ${safeFormatValue(value)}`,
      );
    }
    return value;
  }
  if (typeof value === "number") {
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new InvalidInputError(
        `${safeField} must be a non-negative safe integer or ${label} bigint, got ${safeFormatValue(value)}`,
      );
    }
    const big = BigInt(value);
    if (big > maxBound) {
      throw new InvalidInputError(
        `${safeField} exceeds ${label} bound, got ${safeFormatValue(value)}`,
      );
    }
    return big;
  }
  throw new InvalidInputError(
    `${safeField} must be a non-negative integer or bigint, got ${safeFormatValue(value)}`,
  );
}

/** Validate an unsigned 64-bit integer (`number` or `bigint`) in `[0, U64_MAX]`. */
export function validateU64(field: string, value: unknown): bigint {
  return validateBigUintBounded(field, value, U64_MAX, "u64");
}

/** Validate an unsigned 128-bit integer (`number` or `bigint`) in `[0, U128_MAX]`. */
export function validateU128(field: string, value: unknown): bigint {
  return validateBigUintBounded(field, value, U128_MAX, "u128");
}

/** Validate a signed 64-bit integer (`number` or `bigint`) in `[I64_MIN, I64_MAX]`. */
export function validateI64(field: string, value: unknown): bigint {
  const safeField = safeText(field);
  if (typeof value === "bigint") {
    if (value < I64_MIN || value > I64_MAX) {
      throw new InvalidInputError(
        `${safeField} must be within signed 64-bit range, got ${safeFormatValue(value)}`,
      );
    }
    return value;
  }
  if (typeof value === "number") {
    if (!Number.isSafeInteger(value)) {
      throw new InvalidInputError(
        `${safeField} must be a safe integer or i64 bigint, got ${safeFormatValue(value)}`,
      );
    }
    return BigInt(value);
  }
  throw new InvalidInputError(
    `${safeField} must be an integer or bigint, got ${safeFormatValue(value)}`,
  );
}
