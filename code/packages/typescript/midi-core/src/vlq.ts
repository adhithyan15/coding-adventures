/**
 * Strict 4-byte MIDI Variable-Length Quantity (VLQ) codec (DAW03).
 *
 * MIDI SMF encodes delta-times and chunk payload lengths as big-endian 7-bit
 * groups where bit 7 (`0x80`) marks continuation and the final byte has bit 7
 * cleared. A valid SMF VLQ has length `1..=4` bytes and encodes an unsigned
 * 28-bit integer in `[0, 0x0FFF_FFFF]`:
 *
 * ```text
 *   1 byte : 0xxxxxxx                                     (0 ..= 127)
 *   2 bytes: 1xxxxxxx 0xxxxxxx                            (128 ..= 16_383)
 *   3 bytes: 1xxxxxxx 1xxxxxxx 0xxxxxxx                   (16_384 ..= 2_097_151)
 *   4 bytes: 1xxxxxxx 1xxxxxxx 1xxxxxxx 0xxxxxxx          (2_097_152 ..= 268_435_455)
 * ```
 *
 * # Security Guarantees
 * - **CWE-835 (Infinite Loops)**: `decodeVlq` uses a fixed `0..4` bounded
 *   iterative loop and immediately throws `VlqTooLongError` if the fourth byte
 *   still has its continuation bit set.
 * - **CWE-125 (Out-of-Bounds Read)**: Truncated or empty streams throw
 *   `UnexpectedEofError`.
 * - **CWE-190 (Integer Overflow)**: `encodeVlq` rejects values outside
 *   `0..=MAX_VLQ_VALUE` (`0x0FFF_FFFF`) or non-safe-integers.
 */

import {
  InvalidParameterError,
  MAX_VLQ_BYTES,
  MAX_VLQ_VALUE,
  UnexpectedEofError,
  VlqOverflowError,
  VlqTooLongError,
  inspectUint8Array,
  requireSafeIntInRange,
  safeFormatValue,
} from "./error.js";

/** Result of `decodeVlqChecked`: decoded 28-bit value and byte count consumed. */
export interface VlqDecoded {
  /** Decoded unsigned 28-bit value (`0..=0x0FFF_FFFF`). */
  readonly value: number;
  /** Number of input bytes consumed (`1..=4`). */
  readonly consumed: number;
}

/**
 * Validate and extract a canonical 28-bit VLQ integer (`0..=0x0FFF_FFFF`).
 * Throws `InvalidParameterError` for non-integers / negative / >MAX_SAFE_INTEGER,
 * and `VlqOverflowError` for integers > `MAX_VLQ_VALUE`.
 */
function validateVlqValue(value: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw new InvalidParameterError(
      "value",
      `VLQ value must be a non-negative safe integer, got ${safeFormatValue(value)}`
    );
  }
  if (value > MAX_VLQ_VALUE) {
    throw new VlqOverflowError(value);
  }
  return value;
}

/**
 * Compute the 1..4 canonical big-endian VLQ bytes for a validated 28-bit integer.
 */
function encodeVlqBytes(v: number): number[] {
  if (v < 0x80) {
    return [v];
  }
  if (v < 0x4000) {
    return [((v >>> 7) & 0x7f) | 0x80, v & 0x7f];
  }
  if (v < 0x20_0000) {
    return [((v >>> 14) & 0x7f) | 0x80, ((v >>> 7) & 0x7f) | 0x80, v & 0x7f];
  }
  return [
    ((v >>> 21) & 0x7f) | 0x80,
    ((v >>> 14) & 0x7f) | 0x80,
    ((v >>> 7) & 0x7f) | 0x80,
    v & 0x7f,
  ];
}

/**
 * Encode a 28-bit unsigned integer into a canonical 1..=4 byte MIDI VLQ `Uint8Array`.
 */
export function encodeVlq(value: number): Uint8Array {
  const v = validateVlqValue(value);
  return new Uint8Array(encodeVlqBytes(v));
}

/**
 * Write a canonical 1..=4 byte MIDI VLQ encoding of `value` into `out`.
 *
 * - When `out` is a `number[]`, appends the encoded bytes (matching Rust `&mut Vec<u8>`).
 * - When `out` is a `Uint8Array`, writes at `offset` (default `0`).
 *
 * Returns the number of bytes written (`1..=4`) without mutating `out` on error.
 */
export function encodeVlqInto(
  value: number,
  out: number[] | Uint8Array,
  offset: number = 0
): number {
  const v = validateVlqValue(value);
  const bytes = encodeVlqBytes(v);
  if (Array.isArray(out)) {
    for (let i = 0; i < bytes.length; i++) {
      out.push(bytes[i]);
    }
    return bytes.length;
  }
  const { bytes: target, length } = inspectUint8Array("out", out);
  const off = requireSafeIntInRange("offset", offset, 0, length);
  if (off + bytes.length > length) {
    throw new UnexpectedEofError("VLQ output buffer");
  }
  Uint8Array.prototype.set.call(target, bytes, off);
  return bytes.length;
}

/**
 * Internal bounded 4-byte VLQ decoder over `[offset, end)` of a verified `Uint8Array`.
 * Not re-exported from `index.ts`.
 */
export function decodeVlqSlice(
  bytes: Uint8Array,
  offset: number,
  end: number
): [number, number] {
  const { bytes: verified, length } = inspectUint8Array("bytes", bytes);
  const off = requireSafeIntInRange("offset", offset, 0, length);
  const sliceEnd = requireSafeIntInRange("end", end, off, length);
  const limit = Math.min(sliceEnd - off, MAX_VLQ_BYTES);
  let value = 0;
  for (let idx = 0; idx < limit; idx++) {
    const byte = verified[off + idx];
    value = ((value << 7) | (byte & 0x7f)) >>> 0;
    if ((byte & 0x80) === 0) {
      return [value, idx + 1];
    }
    if (idx + 1 === MAX_VLQ_BYTES) {
      throw new VlqTooLongError();
    }
  }
  throw new UnexpectedEofError("VLQ");
}

/**
 * Decode a strict 1..=4 byte MIDI VLQ from `input` (starting at `offset`, default `0`).
 *
 * Returns `[value, bytesConsumed]`. Rejects empty or truncated inputs with
 * `UnexpectedEofError` and >4-byte continuation sequences with `VlqTooLongError`.
 */
export function decodeVlq(input: Uint8Array, offset: number = 0): [number, number] {
  const { bytes, length } = inspectUint8Array("input", input);
  const off = requireSafeIntInRange("offset", offset, 0, length);
  return decodeVlqSlice(bytes, off, length);
}

/**
 * Decode a strict 1..=4 byte MIDI VLQ into a frozen `VlqDecoded` record
 * (`{ value, consumed }`, Warrant-bound API).
 */
export function decodeVlqChecked(input: Uint8Array, offset: number = 0): VlqDecoded {
  const [value, consumed] = decodeVlq(input, offset);
  return Object.freeze({ value, consumed });
}
