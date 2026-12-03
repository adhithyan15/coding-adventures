/**
 * Internal-only helpers for `@coding-adventures/indian-percussion` (`IND04`).
 *
 * This module is intentionally omitted from `src/index.ts` and `package.json` `"exports"`.
 */

const INTERNAL_SUBNORMAL_THRESHOLD = 1.0e-30;

const FLOAT64_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

const UINT8_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Uint8Array.prototype),
  Symbol.toStringTag,
)?.get;

/**
 * Flush `-0.0` and magnitudes strictly below `1.0e-30` to canonical `+0.0`.
 * Internal hot-path helper only; never exported publicly.
 */
export function flushDenormalUnchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < INTERNAL_SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Clamp `x` into `[lo, hi]`. Internal helper for already-validated finite scalars.
 */
export function clampScalar(x: number, lo: number, hi: number): number {
  if (x < lo) return lo;
  if (x > hi) return hi;
  return x;
}

/**
 * Read an own property from an object or array without consulting `Object.prototype` (**CWE-1321**).
 */
export function readOwn(obj: object, key: string): unknown {
  return Object.prototype.hasOwnProperty.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

/**
 * Return `true` iff `x` is a non-null, non-array, non-typed-array plain object
 * (`Object.prototype` or `null` prototype).
 */
export function isPlainObject(x: unknown): x is object {
  if (
    x === null ||
    x === undefined ||
    typeof x !== "object" ||
    Array.isArray(x) ||
    ArrayBuffer.isView(x)
  ) {
    return false;
  }
  const proto = Object.getPrototypeOf(x);
  return proto === Object.prototype || proto === null;
}

function hasShadowedTypedArrayProps(x: object): boolean {
  return (
    Object.prototype.hasOwnProperty.call(x, "length") ||
    Object.prototype.hasOwnProperty.call(x, "byteLength") ||
    Object.prototype.hasOwnProperty.call(x, "byteOffset") ||
    Object.prototype.hasOwnProperty.call(x, "buffer")
  );
}

/**
 * Verify that `x` is a genuine `Float64Array` view (rejecting prototype-spoofed
 * arrays/typed arrays and views with own shadowing length/buffer properties).
 */
export function isFloat64Array(x: unknown): x is Float64Array {
  if (!ArrayBuffer.isView(x) || !(x instanceof Float64Array) || hasShadowedTypedArrayProps(x)) {
    return false;
  }
  if (FLOAT64_TAG_GETTER !== undefined) {
    return FLOAT64_TAG_GETTER.call(x) === "Float64Array";
  }
  return true;
}

/**
 * Verify that `x` is a genuine `Uint8Array` view (rejecting prototype-spoofed objects,
 * non-Uint8Array views, and views with own shadowing length/buffer properties).
 */
export function isUint8Array(x: unknown): x is Uint8Array {
  if (!ArrayBuffer.isView(x) || !(x instanceof Uint8Array) || hasShadowedTypedArrayProps(x)) {
    return false;
  }
  if (UINT8_TAG_GETTER !== undefined) {
    return UINT8_TAG_GETTER.call(x) === "Uint8Array";
  }
  return true;
}

/**
 * Return `true` if two `Float64Array` views overlap in memory.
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
 * Measure UTF-8 byte length (bounded fast-fail for huge strings) and encode ASCII/UTF-8 bytes
 * deterministically without Node `Buffer` or regexes.
 */
export function stringToUtf8BytesBounded(
  input: string,
  maxBytes: number,
): { readonly ok: true; readonly bytes: Uint8Array } | { readonly ok: false; readonly actualBytes: number } {
  // Fast CWE-400 guard: every UTF-16 code unit produces at least 1 UTF-8 byte.
  if (input.length > maxBytes) {
    // Compute exact UTF-8 length only for moderately sized strings to avoid scanning huge payloads.
    if (input.length > 262_144) {
      return { ok: false, actualBytes: input.length };
    }
  }

  let byteLen = 0;
  for (let i = 0; i < input.length; i++) {
    const code = input.charCodeAt(i);
    if (code < 0x80) {
      byteLen += 1;
    } else if (code < 0x800) {
      byteLen += 2;
    } else if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < input.length ? input.charCodeAt(i + 1) : 0;
      if (next >= 0xdc00 && next <= 0xdfff) {
        byteLen += 4;
        i += 1;
      } else {
        byteLen += 3;
      }
    } else {
      byteLen += 3;
    }
  }

  if (byteLen > maxBytes) {
    return { ok: false, actualBytes: byteLen };
  }

  const out = new Uint8Array(byteLen);
  let pos = 0;
  for (let i = 0; i < input.length; i++) {
    const code = input.charCodeAt(i);
    if (code < 0x80) {
      out[pos++] = code;
    } else if (code < 0x800) {
      out[pos++] = 0xc0 | (code >> 6);
      out[pos++] = 0x80 | (code & 0x3f);
    } else if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < input.length ? input.charCodeAt(i + 1) : 0;
      if (next >= 0xdc00 && next <= 0xdfff) {
        const cp = 0x10000 + (((code - 0xd800) << 10) | (next - 0xdc00));
        out[pos++] = 0xf0 | (cp >> 18);
        out[pos++] = 0x80 | ((cp >> 12) & 0x3f);
        out[pos++] = 0x80 | ((cp >> 6) & 0x3f);
        out[pos++] = 0x80 | (cp & 0x3f);
        i += 1;
      } else {
        out[pos++] = 0xe0 | (code >> 12);
        out[pos++] = 0x80 | ((code >> 6) & 0x3f);
        out[pos++] = 0x80 | (code & 0x3f);
      }
    } else {
      out[pos++] = 0xe0 | (code >> 12);
      out[pos++] = 0x80 | ((code >> 6) & 0x3f);
      out[pos++] = 0x80 | (code & 0x3f);
    }
  }
  return { ok: true, bytes: out };
}

/**
 * Internal `WeakMap` friend channels for `ModalBank` hot-path in-place modulation
 * and stroke weight assignment without exposing internal methods on `ModalBank.prototype`.
 */
export const modalBankModulateInPlace = new WeakMap<
  object,
  (ratio: number, decayScale: number) => void
>();

export const modalBankSetWeightsInPlace = new WeakMap<
  object,
  (weights: readonly number[], decayScale: number) => void
>();

/**
 * Transactional atomic block renderer shared across all instrument classes and `TalaRenderer`.
 * Validates `output` via `validateBuf`, runs `processSample()` on a staged clone into a
 * temporary `Float64Array`, and only commits `output` and internal state if all samples succeed.
 */
export function renderBlockAtomic<T extends { processSample(): number }>(
  cloneFn: () => T,
  commit: (staged: T) => void,
  output: unknown,
  validateBuf: (buf: unknown) => Float64Array,
): void {
  const out = validateBuf(output);
  if (out.length === 0) {
    return;
  }
  const staged = cloneFn();
  const tmp = new Float64Array(out.length);
  for (let i = 0; i < out.length; i++) {
    tmp[i] = staged.processSample();
  }
  out.set(tmp);
  commit(staged);
}
