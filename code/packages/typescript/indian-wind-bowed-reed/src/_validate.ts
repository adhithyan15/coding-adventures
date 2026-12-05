/**
 * Internal config-object, boolean, integer, and seed validation helpers (`IND03`).
 *
 * Intentionally excluded from `package.json` `"exports"` and `src/index.ts`.
 */

import { readOwn, safeFormatValue, safeText } from "./_internal.js";
import {
  InvalidInputError,
  InvalidVoiceIndexError,
  NonFiniteInputError,
  OutOfRangeError,
} from "./error.js";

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

/** Validate a boolean configuration flag (**CWE-20**). */
export function validateBoolean(field: string, value: unknown): boolean {
  const safeField = safeText(field);
  if (typeof value !== "boolean") {
    throw new InvalidInputError(
      `parameter '${safeField}' must be a boolean; got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validate a safe integer within `[min, max]` (**CWE-20 / CWE-681**). */
export function validateSafeIntRange(
  field: string,
  value: unknown,
  min: number,
  max: number,
): number {
  const safeField = safeText(field);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `parameter '${safeField}' must be a safe integer; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new NonFiniteInputError(safeField);
  }
  if (!Number.isSafeInteger(value)) {
    throw new OutOfRangeError(safeField, `must be a safe integer, got ${value}`);
  }
  if (value < min || value > max) {
    throw new OutOfRangeError(safeField, `must be in [${min}, ${max}], got ${value}`);
  }
  return value === 0 ? 0 : value;
}

/** Validate an indexed slot `0 <= index < max`, throwing `InvalidVoiceIndexError`. */
export function validateVoiceIndex(field: string, value: unknown, max: number): number {
  const safeField = safeText(field);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `index '${safeField}' must be a safe integer; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new NonFiniteInputError(safeField);
  }
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new OutOfRangeError(safeField, `must be a non-negative safe integer, got ${value}`);
  }
  if (value >= max) {
    throw new InvalidVoiceIndexError(value, max);
  }
  return value === 0 ? 0 : value;
}

const MAX_U64 = 0xffff_ffff_ffff_ffffn;

/** Validate a deterministic 64-bit unsigned PRNG seed (`bigint` in `[0n, 2^64-1]` or non-negative safe integer). */
export function validateU64Seed(field: string, seed: unknown): bigint {
  const safeField = safeText(field);
  if (typeof seed === "bigint") {
    if (seed < 0n || seed > MAX_U64) {
      throw new OutOfRangeError(
        safeField,
        `seed must be in [0, 2^64 - 1], got ${safeFormatValue(seed)}`,
      );
    }
    return seed;
  }
  if (typeof seed === "number") {
    if (!Number.isFinite(seed)) {
      throw new NonFiniteInputError(safeField);
    }
    if (!Number.isSafeInteger(seed) || seed < 0) {
      throw new OutOfRangeError(
        safeField,
        `must be a non-negative safe integer or 64-bit unsigned bigint, got ${seed}`,
      );
    }
    return BigInt(seed === 0 ? 0 : seed);
  }
  throw new InvalidInputError(
    `parameter '${safeField}' must be a 64-bit unsigned bigint or safe integer; got ${safeFormatValue(seed)}`,
  );
}

/** Read an array element via `readOwn` after checking `Array.isArray`. */
export function readArrayElem(arr: readonly unknown[], index: number): unknown {
  return readOwn(arr, String(index));
}
