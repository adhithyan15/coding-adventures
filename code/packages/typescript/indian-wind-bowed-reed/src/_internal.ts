/**
 * Internal-only numeric hygiene, prototype-safe property access, and buffer guards (`IND03`).
 *
 * This module is intentionally excluded from `package.json` `"exports"` and
 * `src/index.ts` so unchecked internal helpers are never exposed publicly.
 */

const INTERNAL_SUBNORMAL_THRESHOLD = 1.0e-30;
const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/**
 * Safely format an arbitrary hostile value (including `Symbol`, `Object.create(null)`,
 * and objects with throwing `toString`) into a bounded diagnostic string.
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
 * Safely coerce a diagnostic text argument (`field`, `detail`, `limit`, `message`)
 * to a string, routing non-string hostile values through `safeFormatValue`.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Canonicalize a finite float by flushing `-0.0` and `|x| < 1e-30` to `+0.0`.
 */
export function flushDenormalUnchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < INTERNAL_SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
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
 * objects such as `Object.setPrototypeOf([], Float64Array.prototype)` and views
 * with own shadowing properties for `length`, `byteLength`, `byteOffset`, or
 * `buffer`).
 */
export function isGenuineFloat64Array(x: unknown): x is Float64Array {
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

/**
 * Return true if two `Float64Array` views alias or overlap in their backing `ArrayBuffer`.
 */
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
