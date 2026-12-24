/**
 * Pure-TypeScript FIPS 180-4 SHA-256 and Castagnoli CRC32C checksums (`AUD10`).
 *
 * Zero external dependencies and zero `node:crypto` usage: keeps
 * `@coding-adventures/audio-project-bundle` completely self-contained with
 * explicit `WorkBudget` accounting and `WeakSet`-authenticated streaming state.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  BundleError,
  MAX_ALLOC_BYTES,
  safeFormatValue,
  validateBytesInput,
  validateU32,
} from "./error.js";

const BLOCK_LEN = 64;

const SHA256_INIT = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);

const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5,
  0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
  0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
  0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
  0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
  0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
  0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
  0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
  0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function rotr32(x: number, n: number): number {
  return (x >>> n) | (x << (32 - n));
}

function compressBlock(
  state: Uint32Array,
  block: Uint8Array,
  offset: number,
  w: Uint32Array,
): void {
  for (let i = 0; i < 16; i++) {
    const j = offset + i * 4;
    w[i] =
      ((block[j] << 24) |
        (block[j + 1] << 16) |
        (block[j + 2] << 8) |
        block[j + 3]) >>>
      0;
  }
  for (let i = 16; i < 64; i++) {
    const w15 = w[i - 15];
    const w2 = w[i - 2];
    const s0 = rotr32(w15, 7) ^ rotr32(w15, 18) ^ (w15 >>> 3);
    const s1 = rotr32(w2, 17) ^ rotr32(w2, 19) ^ (w2 >>> 10);
    w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
  }

  let a = state[0];
  let b = state[1];
  let c = state[2];
  let d = state[3];
  let e = state[4];
  let f = state[5];
  let g = state[6];
  let h = state[7];

  for (let i = 0; i < 64; i++) {
    const s1 = rotr32(e, 6) ^ rotr32(e, 11) ^ rotr32(e, 25);
    const ch = (e & f) ^ (~e & g);
    const temp1 = (h + s1 + ch + SHA256_K[i] + w[i]) >>> 0;
    const s0 = rotr32(a, 2) ^ rotr32(a, 13) ^ rotr32(a, 22);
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

  state[0] = (state[0] + a) >>> 0;
  state[1] = (state[1] + b) >>> 0;
  state[2] = (state[2] + c) >>> 0;
  state[3] = (state[3] + d) >>> 0;
  state[4] = (state[4] + e) >>> 0;
  state[5] = (state[5] + f) >>> 0;
  state[6] = (state[6] + g) >>> 0;
  state[7] = (state[7] + h) >>> 0;
}

const validHashers = new WeakSet<Sha256Hasher>();

/** Streaming FIPS 180-4 SHA-256 hasher (`WeakSet`-authenticated). */
export class Sha256Hasher {
  readonly #state: Uint32Array;
  readonly #buffer: Uint8Array;
  readonly #scratchW: Uint32Array;
  #bufLen: number;
  #totalBytes: bigint;

  constructor() {
    this.#state = new Uint32Array(SHA256_INIT);
    this.#buffer = new Uint8Array(BLOCK_LEN);
    this.#scratchW = new Uint32Array(64);
    this.#bufLen = 0;
    this.#totalBytes = 0n;
    validHashers.add(this);
    Object.freeze(this);
  }

  /** Feed a byte buffer into the SHA-256 state. */
  update(data: Uint8Array): void {
    const clean = validateBytesInput(
      data,
      "sha256",
      MAX_ALLOC_BYTES,
      "MAX_ALLOC_BYTES",
    );
    const n = clean.byteLength;
    if (n === 0) {
      return;
    }
    this.#totalBytes += BigInt(n);
    let offset = 0;

    if (this.#bufLen > 0) {
      const take = Math.min(BLOCK_LEN - this.#bufLen, n);
      this.#buffer.set(clean.subarray(0, take), this.#bufLen);
      this.#bufLen += take;
      offset += take;
      if (this.#bufLen === BLOCK_LEN) {
        compressBlock(this.#state, this.#buffer, 0, this.#scratchW);
        this.#bufLen = 0;
      }
    }

    while (offset + BLOCK_LEN <= n) {
      compressBlock(this.#state, clean, offset, this.#scratchW);
      offset += BLOCK_LEN;
    }

    if (offset < n) {
      const rem = n - offset;
      this.#buffer.set(clean.subarray(offset), 0);
      this.#bufLen = rem;
    }
  }

  /** Finalize FIPS 180-4 padding and return 32-byte digest without mutating `this`. */
  finalize(): Uint8Array {
    const state = new Uint32Array(this.#state);
    const w = new Uint32Array(64);
    let block = new Uint8Array(BLOCK_LEN);
    const bufLen = this.#bufLen;
    if (bufLen > 0) {
      block.set(this.#buffer.subarray(0, bufLen), 0);
    }
    block[bufLen] = 0x80;
    if (bufLen + 1 > 56) {
      compressBlock(state, block, 0, w);
      block = new Uint8Array(BLOCK_LEN);
    }
    const bitLen = (this.#totalBytes * 8n) & 0xffff_ffff_ffff_ffffn;
    const view = new DataView(block.buffer, block.byteOffset, block.byteLength);
    view.setBigUint64(56, bitLen, false);
    compressBlock(state, block, 0, w);

    const out = new Uint8Array(32);
    const outView = new DataView(out.buffer, out.byteOffset, out.byteLength);
    for (let i = 0; i < 8; i++) {
      outView.setUint32(i * 4, state[i], false);
    }
    return out;
  }
}

/** Validate `Sha256Hasher` brand via `instanceof` + `WeakSet`. */
export function assertSha256Hasher(value: unknown): Sha256Hasher {
  if (!(value instanceof Sha256Hasher) || !validHashers.has(value)) {
    throw BundleError.invalidInput(
      "hasher",
      `expected Sha256Hasher, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Compute the 32-byte FIPS 180-4 SHA-256 digest of `data`. */
export function sha256Bytes(data: Uint8Array): Uint8Array {
  const h = new Sha256Hasher();
  h.update(data);
  return h.finalize();
}

/** Compute 32-byte SHA-256 of `data`, charging `budget` upfront. */
export function sha256BytesBudgeted(
  data: Uint8Array,
  budget?: WorkBudget,
): Uint8Array {
  const b = resolveWorkBudget(budget);
  const clean = validateBytesInput(
    data,
    "sha256",
    MAX_ALLOC_BYTES,
    "MAX_ALLOC_BYTES",
  );
  const blocks = Math.max(1, Math.ceil(clean.byteLength / BLOCK_LEN));
  b.charge(blocks);
  return sha256Bytes(clean);
}

/** Encode a 32-byte digest as canonical 64-char lowercase hexadecimal. */
export function encodeHexLower(digest: Uint8Array): string {
  const clean = validateBytesInput(digest, "sha256", 32, "MAX_ASSET_ID_BYTES");
  if (clean.byteLength !== 32) {
    throw BundleError.invalidInput(
      "sha256",
      `expected 32-byte digest, got ${clean.byteLength} bytes`,
    );
  }
  let out = "";
  for (let i = 0; i < 32; i++) {
    out += clean[i].toString(16).padStart(2, "0");
  }
  return out;
}

function decodeLowerHexNibble(code: number): number {
  if (code >= 0x30 && code <= 0x39) {
    return code - 0x30;
  }
  if (code >= 0x61 && code <= 0x66) {
    return code - 0x61 + 10;
  }
  throw BundleError.invalidInput(
    "sha256",
    "digest must be strict lowercase hex [0-9a-f]",
  );
}

/** Decode a strict 64-character lowercase hexadecimal SHA-256 string. */
export function decodeHexDigest(hexStr: unknown): Uint8Array {
  if (typeof hexStr !== "string") {
    throw BundleError.invalidInput(
      "sha256",
      `expected string, got ${safeFormatValue(hexStr)}`,
    );
  }
  if (hexStr.length !== 64) {
    throw BundleError.invalidInput(
      "sha256",
      `expected 64 lowercase hex chars, got ${hexStr.length}`,
    );
  }
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    const hi = decodeLowerHexNibble(hexStr.charCodeAt(i * 2));
    const lo = decodeLowerHexNibble(hexStr.charCodeAt(i * 2 + 1));
    out[i] = (hi << 4) | lo;
  }
  return out;
}

/** Compute lowercase hexadecimal FIPS 180-4 SHA-256 digest of `data`. */
export function sha256Hex(data: Uint8Array): string {
  return encodeHexLower(sha256Bytes(data));
}

/** Compute lowercase hexadecimal SHA-256 of `data`, charging `budget`. */
export function sha256HexBudgeted(
  data: Uint8Array,
  budget?: WorkBudget,
): string {
  const b = resolveWorkBudget(budget);
  const digest = sha256BytesBudgeted(data, b);
  b.chargeAlloc(64);
  return encodeHexLower(digest);
}

function buildCrc32cTable(): Uint32Array {
  const table = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let crc = i >>> 0;
    for (let bit = 0; bit < 8; bit++) {
      if ((crc & 1) !== 0) {
        crc = ((crc >>> 1) ^ 0x82f63b78) >>> 0;
      } else {
        crc = crc >>> 1;
      }
    }
    table[i] = crc >>> 0;
  }
  return table;
}

const CRC32C_TABLE = buildCrc32cTable();

/**
 * Update a running Castagnoli CRC32C state (uninverted, init `0xFFFF_FFFF`).
 */
export function crc32cUpdate(crc: number, data: Uint8Array): number {
  let state = validateU32("crc", crc);
  const clean = validateBytesInput(
    data,
    "crc32c",
    MAX_ALLOC_BYTES,
    "MAX_ALLOC_BYTES",
  );
  for (let i = 0; i < clean.byteLength; i++) {
    state = ((state >>> 8) ^ CRC32C_TABLE[(state ^ clean[i]) & 0xff]) >>> 0;
  }
  return state >>> 0;
}

/** Compute Castagnoli CRC32C over `data` (polynomial `0x82F63B78`). */
export function crc32c(data: Uint8Array): number {
  return (crc32cUpdate(0xffff_ffff, data) ^ 0xffff_ffff) >>> 0;
}

/** Compute Castagnoli CRC32C over `data`, charging `budget` upfront. */
export function crc32cBudgeted(data: Uint8Array, budget?: WorkBudget): number {
  const b = resolveWorkBudget(budget);
  const clean = validateBytesInput(
    data,
    "crc32c",
    MAX_ALLOC_BYTES,
    "MAX_ALLOC_BYTES",
  );
  const work = Math.max(1, Math.ceil(clean.byteLength / 64));
  b.charge(work);
  return crc32c(clean);
}
