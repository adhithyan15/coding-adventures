/**
 * Internal-only Zero-CVE validation, buffer aliasing, CWE-1321 property-read,
 * and FTZ canonicalization helpers (`src/_internal.ts` is not exported).
 */

import {
  InvalidInputError,
  LengthMismatchError,
  MAX_STRING_FREQ_HZ,
  MIN_STRING_FREQ_HZ,
  NonFiniteInputError,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  safeFormatValue,
  safeText,
  validateBlockLen,
  validateFinite,
  validateSeed,
} from "./error.js";

export { validateSeed };

/**
 * Clamp a derived string harmonic frequency into `[MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ]`.
 */
export function clampStringFreqHz(freqHz: number): number {
  return Math.max(MIN_STRING_FREQ_HZ, Math.min(MAX_STRING_FREQ_HZ, freqHz));
}

/**
 * Canonicalize a finite float by flushing subnormals (`|x| < 1e-30`) and `-0.0` to `+0.0`.
 */
export function flushDenormalUnchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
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
 * Validate a non-null plain object configuration container (**CWE-20 / CWE-1321**).
 */
export function validateConfigObject(name: string, cfg: unknown): object {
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

/**
 * Validate a boolean flag (**CWE-20**).
 */
export function validateBoolean(field: string, value: unknown): boolean {
  const safeField = safeText(field);
  if (typeof value !== "boolean") {
    throw new InvalidInputError(
      `parameter '${safeField}' must be a boolean; got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Validate a non-negative safe integer (**CWE-20 / CWE-681**).
 */
export function validateSafeNonNegInt(field: string, value: unknown): number {
  const safeField = safeText(field);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `parameter '${safeField}' must be a safe integer; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new NonFiniteInputError(safeField);
  }
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new OutOfRangeError(
      safeField,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/**
 * Validate a plain array of finite numbers using `readOwn` to block sparse/prototype pollution.
 */
export function validateNumberArray(field: string, value: unknown): number[] {
  const safeField = safeText(field);
  if (!Array.isArray(value)) {
    throw new InvalidInputError(
      `parameter '${safeField}' must be an array of numbers; got ${safeFormatValue(value)}`,
    );
  }
  const out: number[] = [];
  for (let i = 0; i < value.length; i++) {
    const elem = readOwn(value, String(i));
    out.push(validateFinite(safeField, elem));
  }
  return out;
}

const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/**
 * Verify that `x` is a genuine `Float64Array` view (rejecting prototype-spoofed
 * objects such as `Object.setPrototypeOf([], Float64Array.prototype)` or `DataView`).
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

/**
 * Return true if two non-empty `Float64Array` views overlap in memory.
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

/**
 * Validate a mutable `Float64Array` output buffer (`length <= MAX_BLOCK_SAMPLES`).
 */
export function validateMutableOutputBlock(output: unknown): Float64Array {
  if (!isFloat64Array(output)) {
    throw new InvalidInputError(
      `output must be a Float64Array; got ${safeFormatValue(output)}`,
    );
  }
  validateBlockLen(output.length);
  return output;
}

/**
 * Validate a read-only `Float64Array` input block matching `expectedLen`, rejecting
 * aliasing against `mutableOutput` when `expectedLen > 0`, and ensuring all entries are finite.
 */
export function validateInputBlockAgainstOutput(
  field: string,
  input: unknown,
  mutableOutput: Float64Array,
): Float64Array {
  const safeField = safeText(field);
  if (!isFloat64Array(input)) {
    throw new InvalidInputError(
      `${safeField} must be a Float64Array; got ${safeFormatValue(input)}`,
    );
  }
  if (input.length !== mutableOutput.length) {
    throw new LengthMismatchError(safeField, mutableOutput.length, input.length);
  }
  if (mutableOutput.length > 0 && float64BuffersAlias(input, mutableOutput)) {
    throw new InvalidInputError(
      `${safeField} and output Float64Array buffers must not alias or overlap`,
    );
  }
  for (let i = 0; i < input.length; i++) {
    if (!Number.isFinite(input[i])) {
      throw new NonFiniteInputError(safeField);
    }
  }
  return input;
}

/**
 * Transactionally stage `output.length` samples into a temporary `Float64Array`,
 * rolling back DSP state via `restore(snapshot)` if an error is thrown, and only
 * committing to `output` after the full block completes without error.
 */
export function renderStagedInto<S>(
  output: Float64Array,
  snapshot: () => S,
  restore: (snap: S) => void,
  renderSample: (index: number) => number,
): void {
  if (output.length === 0) {
    return;
  }
  const staged = new Float64Array(output.length);
  const snap = snapshot();
  try {
    for (let i = 0; i < output.length; i++) {
      staged[i] = renderSample(i);
    }
  } catch (err) {
    restore(snap);
    throw err;
  }
  Float64Array.prototype.set.call(output, staged);
}
