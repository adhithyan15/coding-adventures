/**
 * Package-internal WeakMap bridge and prototype-pollution guards (`AUD01`).
 *
 * This module is NOT re-exported from `src/index.ts` and is unreachable via
 * `package.json` `"exports"`. External callers always receive defensive
 * `Float64Array` copies from `AudioSource`, while `render.ts` reads the
 * validated immutable backing buffers in O(1) without full-buffer cloning.
 */

import type { AudioSource } from "./buffer.js";
import {
  InvalidParameterError,
  LimitExceededError,
  safeFormatValue,
  safeText,
} from "./error.js";

const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);

const sourceChannelsMap = new WeakMap<AudioSource, readonly Float64Array[]>();

/** Register internal immutable channel arrays for an `AudioSource`. */
export function registerSourceChannels(
  source: AudioSource,
  channels: readonly Float64Array[],
): void {
  sourceChannelsMap.set(source, channels);
}

/** Borrow internal immutable channel arrays for an `AudioSource` (read-only inside package). */
export function getSourceChannelsInternal(source: AudioSource): readonly Float64Array[] {
  const chs = sourceChannelsMap.get(source);
  if (!chs) {
    throw new Error("internal AudioSource channel registration missing");
  }
  return chs;
}

/** Return true if `value` is a non-null, non-array, non-typed-array object. */
export function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return (
    value !== null &&
    value !== undefined &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    !ArrayBuffer.isView(value)
  );
}

/** Read an own property from `obj`, ignoring `Object.prototype` (**CWE-1321**). */
export function readOwnProp(obj: object, key: string): unknown {
  if (FORBIDDEN_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key) ? (obj as Record<string, unknown>)[key] : undefined;
}

/**
 * Validate that `value` is a genuine dense plain `Array` (no holes, no subclass
 * or prototype-inherited elements) within `maxLen` and return a shallow copy
 * containing only own indexed elements (**CWE-400 / CWE-770 / CWE-1321**).
 */
export function copyDenseArray(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] {
  const safeField = safeText(field);
  if (!Array.isArray(value) || Object.getPrototypeOf(value) !== Array.prototype) {
    throw new InvalidParameterError(
      safeField,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  const len = value.length;
  if (len > maxLen) {
    throw new LimitExceededError(limitName, len, maxLen);
  }
  const out: unknown[] = [];
  for (let i = 0; i < len; i++) {
    if (!hasOwn.call(value, i)) {
      throw new InvalidParameterError(safeField, `sparse array hole at index ${i}`);
    }
    out.push(value[i]);
  }
  return out;
}
