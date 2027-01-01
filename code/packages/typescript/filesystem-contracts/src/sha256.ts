/**
 * Pure zero-dependency UTF-8 codec and FIPS 180-4 SHA-256 implementation.
 *
 * Keeping hashing and UTF-8 encoding pure inside `filesystem-contracts` ensures
 * zero reliance on Node's `node:crypto` or `Buffer` globals, so contracts and
 * compositional certificate verifiers run identically in Node, browsers, WASM
 * guests, and isolated capability sandboxes.
 */

import { type Result, err, ok } from "./errors.js";

/**
 * Compute exact UTF-8 byte length of `text`, or `-1` if `text` contains an
 * unpaired UTF-16 surrogate code unit.
 */
export function utf8ByteLength(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x80) {
      bytes += 1;
    } else if (code < 0x800) {
      bytes += 2;
    } else if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= text.length) return -1;
      const low = text.charCodeAt(i + 1);
      if (low < 0xdc00 || low > 0xdfff) return -1;
      bytes += 4;
      i += 1;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return -1;
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

/** Strict UTF-8 encoder rejecting unpaired surrogates. */
export function utf8Encode(text: string): Result<Uint8Array, string> {
  const len = utf8ByteLength(text);
  if (len < 0) return err("unpaired UTF-16 surrogate");
  const out = new Uint8Array(len);
  let offset = 0;
  for (let i = 0; i < text.length; i += 1) {
    let cp = text.charCodeAt(i);
    if (cp >= 0xd800 && cp <= 0xdbff) {
      const low = text.charCodeAt(i + 1);
      cp = 0x10000 + ((cp - 0xd800) << 10) + (low - 0xdc00);
      i += 1;
    }
    if (cp < 0x80) {
      out[offset++] = cp;
    } else if (cp < 0x800) {
      out[offset++] = 0xc0 | (cp >> 6);
      out[offset++] = 0x80 | (cp & 0x3f);
    } else if (cp < 0x10000) {
      out[offset++] = 0xe0 | (cp >> 12);
      out[offset++] = 0x80 | ((cp >> 6) & 0x3f);
      out[offset++] = 0x80 | (cp & 0x3f);
    } else {
      out[offset++] = 0xf0 | (cp >> 18);
      out[offset++] = 0x80 | ((cp >> 12) & 0x3f);
      out[offset++] = 0x80 | ((cp >> 6) & 0x3f);
      out[offset++] = 0x80 | (cp & 0x3f);
    }
  }
  return ok(out);
}

/** Strict UTF-8 decoder rejecting overlong sequences, surrogates, and out-of-range scalars. */
export function utf8Decode(bytes: Uint8Array): Result<string, string> {
  const chunks: string[] = [];
  let i = 0;
  while (i < bytes.length) {
    const b0 = bytes[i];
    if (b0 < 0x80) {
      chunks.push(String.fromCharCode(b0));
      i += 1;
    } else if ((b0 & 0xe0) === 0xc0) {
      if (i + 1 >= bytes.length) return err("truncated 2-byte UTF-8 sequence");
      const b1 = bytes[i + 1];
      if ((b1 & 0xc0) !== 0x80) return err("invalid UTF-8 continuation byte");
      const cp = ((b0 & 0x1f) << 6) | (b1 & 0x3f);
      if (cp < 0x80) return err("overlong 2-byte UTF-8 sequence");
      chunks.push(String.fromCharCode(cp));
      i += 2;
    } else if ((b0 & 0xf0) === 0xe0) {
      if (i + 2 >= bytes.length) return err("truncated 3-byte UTF-8 sequence");
      const b1 = bytes[i + 1];
      const b2 = bytes[i + 2];
      if ((b1 & 0xc0) !== 0x80 || (b2 & 0xc0) !== 0x80) {
        return err("invalid UTF-8 continuation byte");
      }
      const cp = ((b0 & 0x0f) << 12) | ((b1 & 0x3f) << 6) | (b2 & 0x3f);
      if (cp < 0x800 || (cp >= 0xd800 && cp <= 0xdfff)) {
        return err("overlong or surrogate 3-byte UTF-8 sequence");
      }
      chunks.push(String.fromCharCode(cp));
      i += 3;
    } else if ((b0 & 0xf8) === 0xf0) {
      if (i + 3 >= bytes.length) return err("truncated 4-byte UTF-8 sequence");
      const b1 = bytes[i + 1];
      const b2 = bytes[i + 2];
      const b3 = bytes[i + 3];
      if ((b1 & 0xc0) !== 0x80 || (b2 & 0xc0) !== 0x80 || (b3 & 0xc0) !== 0x80) {
        return err("invalid UTF-8 continuation byte");
      }
      const cp =
        ((b0 & 0x07) << 18) | ((b1 & 0x3f) << 12) | ((b2 & 0x3f) << 6) | (b3 & 0x3f);
      if (cp < 0x10000 || cp > 0x10ffff) {
        return err("overlong or out-of-range 4-byte UTF-8 sequence");
      }
      const adj = cp - 0x10000;
      chunks.push(String.fromCharCode(0xd800 + (adj >> 10), 0xdc00 + (adj & 0x3ff)));
      i += 4;
    } else {
      return err("invalid UTF-8 leading byte");
    }
  }
  return ok(chunks.join(""));
}

const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function rotr(x: number, n: number): number {
  return (x >>> n) | (x << (32 - n));
}

/**
 * Compute the lowercase 64-character hexadecimal FIPS 180-4 SHA-256 digest of
 * `input` (UTF-8 string or raw `Uint8Array`).
 */
export function sha256Hex(input: string | Uint8Array): string {
  let data: Uint8Array;
  if (typeof input === "string") {
    const encoded = utf8Encode(input);
    if (!encoded.ok) {
      throw new Error(`sha256Hex: ${encoded.error}`);
    }
    data = encoded.value;
  } else {
    data = input;
  }

  let h0 = 0x6a09e667;
  let h1 = 0xbb67ae85;
  let h2 = 0x3c6ef372;
  let h3 = 0xa54ff53a;
  let h4 = 0x510e527f;
  let h5 = 0x9b05688c;
  let h6 = 0x1f83d9ab;
  let h7 = 0x5be0cd19;

  const rem = (data.length + 9) % 64;
  const padZeroes = rem === 0 ? 0 : 64 - rem;
  const padded = new Uint8Array(data.length + 9 + padZeroes);
  padded.set(data, 0);
  padded[data.length] = 0x80;

  const bitLenHi = Math.floor((data.length * 8) / 0x100000000);
  const bitLenLo = (data.length * 8) >>> 0;
  const tail = padded.length - 8;
  padded[tail] = (bitLenHi >>> 24) & 0xff;
  padded[tail + 1] = (bitLenHi >>> 16) & 0xff;
  padded[tail + 2] = (bitLenHi >>> 8) & 0xff;
  padded[tail + 3] = bitLenHi & 0xff;
  padded[tail + 4] = (bitLenLo >>> 24) & 0xff;
  padded[tail + 5] = (bitLenLo >>> 16) & 0xff;
  padded[tail + 6] = (bitLenLo >>> 8) & 0xff;
  padded[tail + 7] = bitLenLo & 0xff;

  const w = new Uint32Array(64);
  for (let offset = 0; offset < padded.length; offset += 64) {
    for (let i = 0; i < 16; i += 1) {
      const idx = offset + i * 4;
      w[i] =
        ((padded[idx] << 24) |
          (padded[idx + 1] << 16) |
          (padded[idx + 2] << 8) |
          padded[idx + 3]) >>>
        0;
    }
    for (let i = 16; i < 64; i += 1) {
      const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }

    let a = h0;
    let b = h1;
    let c = h2;
    let d = h3;
    let e = h4;
    let f = h5;
    let g = h6;
    let h = h7;

    for (let i = 0; i < 64; i += 1) {
      const s1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + s1 + ch + SHA256_K[i] + w[i]) >>> 0;
      const s0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (s0 + maj) >>> 0;

      h = g;
      g = f;
      f = e;
      e = (d + temp1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) >>> 0;
    }

    h0 = (h0 + a) >>> 0;
    h1 = (h1 + b) >>> 0;
    h2 = (h2 + c) >>> 0;
    h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0;
    h5 = (h5 + f) >>> 0;
    h6 = (h6 + g) >>> 0;
    h7 = (h7 + h) >>> 0;
  }

  return [h0, h1, h2, h3, h4, h5, h6, h7]
    .map((word) => word.toString(16).padStart(8, "0"))
    .join("");
}
