/**
 * Package-internal FourCC, binary `DataView`, and `WeakSet` brand helpers (`AUD06`).
 *
 * This module is NOT exported from `src/index.ts`.
 */

import { ContainerError, MAX_TEXT_BYTES, safeFormatValue, safeText } from "./error.js";

/** Validate a 4-byte Latin-1 FourCC string (`0x00..=0xff`). */
export function validateFourcc(field: string, value: unknown): string {
  const sf = safeText(field);
  if (typeof value !== "string" || value.length !== 4) {
    throw ContainerError.invalidParameter(
      sf,
      `FourCC must be a 4-character string, got ${safeFormatValue(value)}`,
    );
  }
  for (let i = 0; i < 4; i++) {
    if (value.charCodeAt(i) > 0xff) {
      throw ContainerError.invalidParameter(
        sf,
        `FourCC character at index ${i} exceeds 0xFF`,
      );
    }
  }
  return value;
}

/** Read a 4-byte FourCC string from `bytes` starting at `offset`. */
export function fourccFromBytes(bytes: Uint8Array, offset: number): string {
  return String.fromCharCode(
    bytes[offset],
    bytes[offset + 1],
    bytes[offset + 2],
    bytes[offset + 3],
  );
}

/** Write a validated 4-character FourCC string into `dst` at `offset`. */
export function writeFourcc(dst: Uint8Array, offset: number, fourcc: string): void {
  dst[offset] = fourcc.charCodeAt(0);
  dst[offset + 1] = fourcc.charCodeAt(1);
  dst[offset + 2] = fourcc.charCodeAt(2);
  dst[offset + 3] = fourcc.charCodeAt(3);
}

/** Create a `DataView` scoped precisely to a `Uint8Array`'s byte window. */
export function viewOf(bytes: Uint8Array): DataView {
  return new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
}

/** Safe bounded ASCII/Latin-1 slice for error diagnostics (`<= MAX_TEXT_BYTES`). */
export function latin1FourccSafe(bytes: Uint8Array, offset: number): string {
  const end = Math.min(bytes.byteLength, offset + 4, offset + MAX_TEXT_BYTES);
  let out = "";
  for (let i = offset; i < end; i++) {
    const b = bytes[i];
    out += b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : "?";
  }
  return out;
}
