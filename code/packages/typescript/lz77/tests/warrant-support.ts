/**
 * Shared by the two Warrant bindings (KILN22 section 10.4).
 *
 * `code/specs/contracts/lz77/lz77.warrant` states lz77's behaviour. The
 * TypeScript Warrant compiler cannot read it (it stops at the header line, see
 * KILN22 section 14, Q7), so `warrant_examples.test.ts` and
 * `property.test.ts` write each body by hand. NOTHING HERE IS GENERATED FROM
 * THE FILE: the gate only checks that every name in the file has a test.
 *
 * Two things live here: the shape of a `Result`, as the file writes it, and the
 * file's small reference models (`frame`, `admit`, `step`), re-written in
 * TypeScript so that the implementation can be compared with them.
 */

import { Lz77Error, type Lz77ErrorCode, type Token } from "../src/lz77.js";

/** `Result<T, Lz77Error>` of the Warrant file. */
export type Result<T> = { ok: T } | { err: Lz77ErrorCode | "NOT_AN_LZ77_ERROR" };

/** Runs a call and reports what it did, never what was thrown. */
export function outcome<T>(call: () => T): Result<T> {
  try {
    return { ok: call() };
  } catch (error) {
    return { err: error instanceof Lz77Error ? error.code : "NOT_AN_LZ77_ERROR" };
  }
}

export const ok = <T>(value: T): Result<T> => ({ ok: value });
export const err = (code: Lz77ErrorCode): Result<never> => ({ err: code });

/** The file writes byte strings in hex: `b"4142"` is "AB". */
export function hex(text: string): Uint8Array {
  return Uint8Array.from({ length: text.length / 2 }, (_, i) =>
    Number.parseInt(text.slice(2 * i, 2 * i + 2), 16),
  );
}

export const rep = (byte: number, count: number): Uint8Array => new Uint8Array(count).fill(byte);

export function concat(...parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

export function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((value, i) => value === b[i]);
}

/** Two `Result`s are equal when both are the same error, or the same value. */
export function same(a: Result<unknown>, b: Result<unknown>): boolean {
  if ("err" in a || "err" in b) return "err" in a && "err" in b && a.err === b.err;
  return sameValue(a.ok, b.ok);
}

/** Bytes, numbers, and lists of tokens: the only values the file compares. */
export function sameValue(a: unknown, b: unknown): boolean {
  if (a instanceof Uint8Array || b instanceof Uint8Array) {
    return a instanceof Uint8Array && b instanceof Uint8Array && sameBytes(a, b);
  }
  if (Array.isArray(a) || Array.isArray(b)) {
    return (
      Array.isArray(a) && Array.isArray(b) && a.length === b.length &&
      a.every((item, i) => sameValue(item, b[i]))
    );
  }
  if (typeof a === "object" && a !== null && typeof b === "object" && b !== null) {
    const keys = Object.keys(a);
    return (
      keys.length === Object.keys(b).length &&
      keys.every((key) => sameValue((a as never)[key], (b as never)[key]))
    );
  }
  return a === b;
}

// ---- The file's reference models ---------------------------------------------

/** `frame(data_len, declared, max_tokens)`: what the header check must answer. */
export function frame(dataLen: number, declared: number, maxTokens: number): Result<number> {
  if (dataLen < 4) return err("MALFORMED_HEADER");
  if (declared > maxTokens) return err("TOKEN_LIMIT_EXCEEDED");
  if (dataLen < 4 + 4 * declared) return err("TRUNCATED_INPUT");
  if (dataLen > 4 + 4 * declared) return err("TRAILING_BYTES");
  return ok(declared);
}

/** `admit(offset, length, produced, max_output_bytes)`: the size after a token. */
export function admit(
  offset: number,
  length: number,
  produced: number,
  maxOutputBytes: number,
): Result<number> {
  if (length > 255) return err("INVALID_TOKEN");
  if (offset > 4096) return err("OFFSET_OUT_OF_RANGE");
  if ((length === 0 && offset > 0) || (length > 0 && (offset === 0 || offset > produced))) {
    return err("OFFSET_OUT_OF_RANGE");
  }
  if (produced + length + 1 > maxOutputBytes) return err("OUTPUT_LIMIT_EXCEEDED");
  return ok(produced + length + 1);
}

/** `copy_match(out, offset, length)`: an overlapping copy repeats its period. */
export function copyMatch(out: Uint8Array, offset: number, length: number): Uint8Array {
  const period = out.subarray(out.length - offset);
  return Uint8Array.from({ length }, (_, i) => period[i % offset]!);
}

/** `step(out, offset, length, c)`: the output after one admitted token. */
export function step(
  out: Uint8Array,
  offset: number,
  length: number,
  nextChar: number,
): Uint8Array {
  const copied = length === 0 ? new Uint8Array() : copyMatch(out, offset, length);
  return concat(out, copied, Uint8Array.of(nextChar));
}

/** A model decoder built from `admit` and `step`, to compare the real one with. */
export function modelDecode(
  tokens: readonly Token[],
  seed: Uint8Array,
  maxOutputBytes: number,
): Result<Uint8Array> {
  if (seed.length > maxOutputBytes) return err("OUTPUT_LIMIT_EXCEEDED");
  let out: Uint8Array = seed.slice();
  for (const { offset, length, nextChar } of tokens) {
    const size = admit(offset, length, out.length, maxOutputBytes);
    if ("err" in size) return size;
    out = step(out, offset, length, nextChar);
  }
  return ok(out);
}
