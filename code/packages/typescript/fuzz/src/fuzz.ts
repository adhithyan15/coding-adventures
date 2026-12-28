/**
 * Coverage-Guided Fuzz Engine (VER06 / VER06b)
 *
 * Zero-dependency Level 2 coverage-guided fuzz testing engine providing a
 * deterministic mutator algebra, 65,536-bit coverage bitmap feedback, seed
 * energy scheduling, crash deduplication via normalized FNV-1a stack hashing,
 * crashing input minimization, closed failure vocabulary, and privacy-preserving
 * TAP reporting.
 */

// --- Intrinsics captured when the module loads ------------------------------
//
// A fuzz target runs in this process and may patch built-ins.  Whatever guards
// a report or a limit is therefore looked up once, here, before any target has
// run (VER06b §9.2, §9.3), and kept in one frozen record.
//
// Code that guards something reads built-ins only through such a record, and it
// receives the record as a parameter.  That is the seam the tests use: they
// pass a fake record and watch the behaviour follow it, so no test ever has to
// patch a global (CI-S16 R2).  `INTRINSICS` is the production default.
//
// `call.bind(f)` turns `x.f(a)` into `g(x, a)`.

const uncurry = Function.prototype.call.bind(Function.prototype.bind, Function.prototype.call) as (
  method: Function,
) => Function;

/**
 * The built-ins themselves, unwrapped.  Methods are called with their receiver
 * by the factory that uses them.  Exported for the tests; the package index
 * does not re-export it.
 */
export const INTRINSICS = Object.freeze({
  charCodeAt: String.prototype.charCodeAt,
  fromCharCode: String.fromCharCode,
  isArray: Array.isArray as (value: unknown) => boolean,
  isSafeInteger: Number.isSafeInteger as (value: unknown) => boolean,
  defineProperty: Reflect.defineProperty,
  hasOwn: Object.hasOwn,
  utf8Encoder: new TextEncoder(),
  encode: TextEncoder.prototype.encode,
  /** The getter behind a typed array's `length`, whatever own `length` it carries. */
  typedLength: Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array.prototype), "length")!
    .get!,
});

export type Intrinsics = typeof INTRINSICS;

// --- PRNG & Hashing (SplitMix64 & FNV-1a) -----------------------------------

const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SCRAMBLE_1 = 0xbf58_476d_1ce4_e5b9n;
const SCRAMBLE_2 = 0x94d0_49bb_1331_11ebn;

export class SplitMix64 {
  private state: bigint;

  constructor(seed: bigint | number) {
    // BigInt(1.5) throws an error that names no parameter, and BigInt("5")
    // silently converts.  Neither is a seed (VER06b §9.3).
    if (typeof seed !== "bigint" && !INTRINSICS.isSafeInteger(seed)) {
      throw new RangeError("seed must be a bigint or a safe integer");
    }
    this.state = BigInt.asUintN(64, BigInt(seed));
  }

  nextU64(): bigint {
    this.state = BigInt.asUintN(64, this.state + GOLDEN_GAMMA);
    let z = this.state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SCRAMBLE_1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SCRAMBLE_2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  bounded(n: number | bigint): number {
    const bn = BigInt(n);
    if (bn <= 1n) return 0;
    if (bn > 0x1_0000_0000n) {
      throw new Error(`bounded(n) needs 1 <= n <= 2^32, got ${n}`);
    }
    const threshold = BigInt.asUintN(64, -bn) % bn;
    while (true) {
      const x = this.nextU64();
      if (x >= threshold) {
        return Number(x % bn);
      }
    }
  }
}

export function fnv1a64(data: Uint8Array): bigint {
  let hash = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  for (let i = 0; i < data.length; i++) {
    hash ^= BigInt(data[i]);
    hash = BigInt.asUintN(64, hash * prime);
  }
  return hash;
}

// --- Closed Failure Vocabulary (VER06 §5.1, §6) -----------------------------

export const FID_FUZZ_CRASH = "fuzz-crash";
export const FID_FUZZ_TIMEOUT = "fuzz-timeout";
export const FID_FUZZ_OOM = "fuzz-oom";
export const FID_FUZZ_LEAK = "fuzz-leak";
export const FID_FUZZ_PANIC = "fuzz-panic";

export const FUZZ_FAILURE_IDS: ReadonlySet<string> = new Set<string>([
  FID_FUZZ_CRASH,
  FID_FUZZ_TIMEOUT,
  FID_FUZZ_OOM,
  FID_FUZZ_LEAK,
  FID_FUZZ_PANIC,
]);

/**
 * Check if a failure ID is in the closed fuzz vocabulary (VER06 §5.1).
 */
export function isFuzzFailureId(id: string): boolean {
  return FUZZ_FAILURE_IDS.has(id);
}

// --- Mutator Algebra (VER06 §3) ---------------------------------------------

/**
 * A flip window of `count` positions that wraps around a buffer of `length`
 * positions.  Flipping twice is flipping not at all, so only the parity of the
 * visits matters (VER06 §9.2):
 *
 *   count = 11, length = 4, base = 1
 *   visits per position:  2 full passes (8) + positions 1, 2, 3 (the rest)
 *   two passes cancel; only positions 1, 2, 3 are flipped
 *
 * The work is therefore at most two passes over the buffer, never `count`
 * steps, so a huge count cannot hang the caller.
 */
function flipWindow(length: number, base: number, count: number, flip: (pos: number) => void): void {
  const rest = count % length;
  // Exact for every safe integer, unlike Math.floor(count / length).
  const fullPasses = (count - rest) / length;
  if (fullPasses % 2 === 1) {
    for (let pos = 0; pos < length; pos++) flip(pos);
  }
  for (let i = 0; i < rest; i++) flip((base + i) % length);
}

/**
 * Refuse anything but a whole number from 0 to `max`.  Nothing is coerced:
 * `Number.isSafeInteger` is false for strings, `NaN` and `Infinity`.
 */
function requireInteger(name: string, value: number, max: number = Number.MAX_SAFE_INTEGER): void {
  if (!Number.isSafeInteger(value) || value < 0 || value > max) {
    throw new RangeError(`${name} must be a safe integer from 0 to ${max}`);
  }
}

/**
 * Invert `count` consecutive bits starting at `bitOffset` modulo total bit length.
 * If `data` is empty, returns an empty Uint8Array.
 */
export function bitFlip(data: Uint8Array, bitOffset: number, count: number = 1): Uint8Array {
  requireInteger("bitOffset", bitOffset);
  requireInteger("count", count);
  if (data.length === 0) {
    return new Uint8Array(0);
  }
  const buf = new Uint8Array(data);
  const totalBits = buf.length * 8;
  const base = bitOffset % totalBits;
  flipWindow(totalBits, base, count, (pos) => {
    buf[Math.floor(pos / 8)] ^= 1 << (pos % 8);
  });
  return buf;
}

/**
 * Invert `count` consecutive bytes via XOR 0xFF starting at `byteOffset` modulo total byte length.
 * If `data` is empty, returns an empty Uint8Array.
 */
export function byteFlip(data: Uint8Array, byteOffset: number, count: number = 1): Uint8Array {
  requireInteger("byteOffset", byteOffset);
  requireInteger("count", count);
  if (data.length === 0) {
    return new Uint8Array(0);
  }
  const buf = new Uint8Array(data);
  const totalBytes = buf.length;
  const base = byteOffset % totalBytes;
  flipWindow(totalBytes, base, count, (pos) => {
    buf[pos] ^= 0xff;
  });
  return buf;
}

/**
 * Add signed `delta` modulo `2^(8 * width)` to integer at `byteOffset`.
 * Supports widths 1, 2, 4, and 8 bytes in "little" or "big" endianness.
 * If `data.length < width`, returns a copy of `data` unchanged.
 */
export function byteArithmetic(
  data: Uint8Array,
  byteOffset: number,
  delta: number | bigint,
  width: number = 1,
  endian: "little" | "big" | string = "little"
): Uint8Array {
  requireInteger("byteOffset", byteOffset);
  if (data.length < width) {
    return new Uint8Array(data);
  }
  const buf = new Uint8Array(data);
  const offset = byteOffset % (buf.length - width + 1);
  const isLittle = endian !== "big";
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const bigDelta = BigInt(delta);

  switch (width) {
    case 1: {
      const val = BigInt(buf[offset]);
      const newVal = BigInt.asUintN(8, val + bigDelta);
      buf[offset] = Number(newVal);
      break;
    }
    case 2: {
      const val = BigInt(view.getUint16(offset, isLittle));
      const newVal = BigInt.asUintN(16, val + bigDelta);
      view.setUint16(offset, Number(newVal), isLittle);
      break;
    }
    case 4: {
      const val = BigInt(view.getUint32(offset, isLittle));
      const newVal = BigInt.asUintN(32, val + bigDelta);
      view.setUint32(offset, Number(newVal), isLittle);
      break;
    }
    case 8: {
      const val = view.getBigUint64(offset, isLittle);
      const newVal = BigInt.asUintN(64, val + bigDelta);
      view.setBigUint64(offset, newVal, isLittle);
      break;
    }
    default:
      break;
  }
  return buf;
}

/**
 * Overwrite `width` bytes at `byteOffset` with boundary interest value `val`.
 * Supports widths 1, 2, 4, and 8 bytes in "little" or "big" endianness.
 * If `data.length < width`, returns a copy of `data` unchanged.
 */
export function boundaryInsert(
  data: Uint8Array,
  byteOffset: number,
  width: number,
  val: number | bigint,
  endian: "little" | "big" | string = "little"
): Uint8Array {
  requireInteger("byteOffset", byteOffset);
  if (data.length < width) {
    return new Uint8Array(data);
  }
  const buf = new Uint8Array(data);
  const offset = byteOffset % (buf.length - width + 1);
  const isLittle = endian !== "big";
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const bigVal = BigInt(val);

  switch (width) {
    case 1: {
      buf[offset] = Number(BigInt.asUintN(8, bigVal));
      break;
    }
    case 2: {
      view.setUint16(offset, Number(BigInt.asUintN(16, bigVal)), isLittle);
      break;
    }
    case 4: {
      view.setUint32(offset, Number(BigInt.asUintN(32, bigVal)), isLittle);
      break;
    }
    case 8: {
      view.setBigUint64(offset, BigInt.asUintN(64, bigVal), isLittle);
      break;
    }
    default:
      break;
  }
  return buf;
}

/**
 * Delete `length` bytes at `offset % len(data)`.
 * Clamps length to the remaining buffer size. If `data` is empty or `length <= 0`,
 * returns a copy of `data` unchanged.
 */
export function blockDelete(data: Uint8Array, offset: number, length: number): Uint8Array {
  if (data.length === 0 || length <= 0) {
    return new Uint8Array(data);
  }
  const actualOffset = ((offset % data.length) + data.length) % data.length;
  const actualLength = Math.min(length, data.length - actualOffset);
  const out = new Uint8Array(data.length - actualLength);
  out.set(data.subarray(0, actualOffset), 0);
  out.set(data.subarray(actualOffset + actualLength), actualOffset);
  return out;
}

/**
 * Insert `insertBytes` at `offset % (len(data) + 1)`.
 * If `data` is empty, returns a copy of `insertBytes`.
 */
export function blockInsert(data: Uint8Array, offset: number, insertBytes: Uint8Array): Uint8Array {
  if (data.length === 0) {
    return new Uint8Array(insertBytes);
  }
  const actualOffset = ((offset % (data.length + 1)) + (data.length + 1)) % (data.length + 1);
  const out = new Uint8Array(data.length + insertBytes.length);
  out.set(data.subarray(0, actualOffset), 0);
  out.set(insertBytes, actualOffset);
  out.set(data.subarray(actualOffset), actualOffset + insertBytes.length);
  return out;
}

/**
 * Duplicate `length` bytes starting at `srcOffset` and insert them at `dstOffset`.
 * Clamps copied length to buffer boundary. If `data` is empty or `length <= 0`,
 * returns a copy of `data` unchanged.
 */
export function blockDuplicate(
  data: Uint8Array,
  srcOffset: number,
  length: number,
  dstOffset: number
): Uint8Array {
  if (data.length === 0 || length <= 0) {
    return new Uint8Array(data);
  }
  const actualSrc = ((srcOffset % data.length) + data.length) % data.length;
  const actualLen = Math.min(length, data.length - actualSrc);
  const chunk = data.subarray(actualSrc, actualSrc + actualLen);
  const actualDst = ((dstOffset % (data.length + 1)) + (data.length + 1)) % (data.length + 1);

  const out = new Uint8Array(data.length + actualLen);
  out.set(data.subarray(0, actualDst), 0);
  out.set(chunk, actualDst);
  out.set(data.subarray(actualDst), actualDst + actualLen);
  return out;
}

/**
 * Splice prefix of `target` before `targetSplit` with suffix of `donor` from `donorSplit`.
 */
export function splice(
  target: Uint8Array,
  donor: Uint8Array,
  targetSplit: number,
  donorSplit: number
): Uint8Array {
  const tSplit = Math.max(0, Math.min(targetSplit, target.length));
  const dSplit = Math.max(0, Math.min(donorSplit, donor.length));
  const out = new Uint8Array(tSplit + (donor.length - dSplit));
  out.set(target.subarray(0, tSplit), 0);
  out.set(donor.subarray(dSplit), tSplit);
  return out;
}

/**
 * Deterministic compound mutation sequence using SplitMix64 PRNG (VER06 §3.7).
 * Executes `steps` mutator invocations chosen uniformly by `rng.bounded(7)`.
 */
export function mutateSequence(data: Uint8Array, seed: bigint | number, steps: number): Uint8Array {
  const rng = new SplitMix64(seed);
  let current: Uint8Array = new Uint8Array(data);

  for (let i = 0; i < steps; i++) {
    if (current.length === 0) {
      current = new Uint8Array([0]);
    }
    const opChoice = rng.bounded(7);
    switch (opChoice) {
      case 0: {
        const bitOff = rng.bounded(current.length * 8);
        current = bitFlip(current, bitOff, 1);
        break;
      }
      case 1: {
        const byteOff = rng.bounded(current.length);
        current = byteFlip(current, byteOff, 1);
        break;
      }
      case 2: {
        const deltas = [-35, -8, -1, 1, 8, 35];
        const delta = deltas[rng.bounded(deltas.length)];
        const byteOff = rng.bounded(current.length);
        current = byteArithmetic(current, byteOff, delta, 1, "little");
        break;
      }
      case 3: {
        const interest = [0, 1, 127, 128, 255];
        const val = interest[rng.bounded(interest.length)];
        const byteOff = rng.bounded(current.length);
        current = boundaryInsert(current, byteOff, 1, val, "little");
        break;
      }
      case 4: {
        if (current.length > 1) {
          const maxDel = Math.max(1, Math.floor(current.length / 2));
          const delLen = 1 + rng.bounded(maxDel);
          const off = rng.bounded(current.length);
          current = blockDelete(current, off, delLen);
        }
        break;
      }
      case 5: {
        const insByte = new Uint8Array([rng.bounded(256)]);
        const off = rng.bounded(current.length + 1);
        current = blockInsert(current, off, insByte);
        break;
      }
      default: {
        if (current.length > 1) {
          const maxDup = Math.max(1, Math.floor(current.length / 2));
          const dupLen = 1 + rng.bounded(maxDup);
          const srcOff = rng.bounded(current.length);
          const dstOff = rng.bounded(current.length + 1);
          current = blockDuplicate(current, srcOff, dupLen, dstOff);
        }
        break;
      }
    }
  }
  return current;
}

// --- Corpus Admission & Coverage Bitmap (VER06 §4) ---------------------------

/**
 * Pure check whether `traceEdges` discovers any novel edge absent from `existingEdges`.
 * Returns `[admitted, newEdgesCount]`.
 */
export function corpusAdmit(existingEdges: number[], traceEdges: number[]): [boolean, number] {
  const existing = new Set<number>(existingEdges);
  const uniqueNew = new Set<number>();
  for (const edge of traceEdges) {
    if (!existing.has(edge)) {
      uniqueNew.add(edge);
    }
  }
  if (uniqueNew.size > 0) {
    return [true, uniqueNew.size];
  }
  return [false, 0];
}

export const COVERAGE_MAP_SIZE = 65536;
export const COVERAGE_BYTES = COVERAGE_MAP_SIZE / 8; // 8192

/**
 * Shared 65,536-bit execution coverage bitmap (VER06 §4.1).
 */
export class CoverageBitmap {
  readonly bytes: Uint8Array;

  constructor() {
    this.bytes = new Uint8Array(COVERAGE_BYTES);
  }

  /**
   * Record that edge `edge` (modulo 65,536) was executed.
   */
  recordEdge(edge: number): void {
    const e = ((edge % COVERAGE_MAP_SIZE) + COVERAGE_MAP_SIZE) % COVERAGE_MAP_SIZE;
    const byteIdx = Math.floor(e / 8);
    const bitMask = 1 << (e % 8);
    this.bytes[byteIdx] |= bitMask;
  }

  /**
   * Check whether edge `edge` has been covered.
   */
  hasEdge(edge: number): boolean {
    const e = ((edge % COVERAGE_MAP_SIZE) + COVERAGE_MAP_SIZE) % COVERAGE_MAP_SIZE;
    const byteIdx = Math.floor(e / 8);
    const bitMask = 1 << (e % 8);
    return (this.bytes[byteIdx] & bitMask) !== 0;
  }

  /**
   * Admit execution trace edges: updates bitmap with unseen edges.
   * Returns `[hasNew, countNew]`.
   */
  admitTrace(trace: number[]): [boolean, number] {
    let countNew = 0;
    for (const edge of trace) {
      const e = ((edge % COVERAGE_MAP_SIZE) + COVERAGE_MAP_SIZE) % COVERAGE_MAP_SIZE;
      const byteIdx = Math.floor(e / 8);
      const bitMask = 1 << (e % 8);
      if ((this.bytes[byteIdx] & bitMask) === 0) {
        this.bytes[byteIdx] |= bitMask;
        countNew++;
      }
    }
    return [countNew > 0, countNew];
  }

  /**
   * Total number of distinct covered edges.
   */
  count(): number {
    let total = 0;
    for (let i = 0; i < this.bytes.length; i++) {
      let b = this.bytes[i];
      while (b > 0) {
        total += b & 1;
        b >>= 1;
      }
    }
    return total;
  }

  /**
   * Merge cumulative coverage from another bitmap.
   */
  merge(other: CoverageBitmap): void {
    for (let i = 0; i < this.bytes.length; i++) {
      this.bytes[i] |= other.bytes[i];
    }
  }
}

// --- Crash Deduplication & Privacy-Preserving TAP (VER06 §5, VER00 §7.3) -----

/**
 * Bounds on what one crash may make the engine hash and keep (VER06b §9.2).
 * A recursion crash can carry a hundred thousand frames; the first 64 name it.
 */
export const MAX_CRASH_FRAMES = 64;
export const MAX_CRASH_TEXT_UNITS = 256;

/**
 * The two functions that read what a target reports about a crash, built over
 * one set of intrinsics.  Nothing in here looks a built-in method up at call
 * time.  Exported for the tests; the package index does not re-export it.
 */
export function createCrashReader(intr: Intrinsics = INTRINSICS) {
  const { fromCharCode, isArray, isSafeInteger, defineProperty, hasOwn } = intr;
  const charCodeAt = uncurry(intr.charCodeAt) as (text: string, index: number) => number;
  const encodeUtf8 = uncurry(intr.encode) as (encoder: TextEncoder, text: string) => Uint8Array;

  /**
   * The first 256 code units of `text`, rebuilt one at a time.  `text.slice`
   * would do for length, but V8 may keep the whole parent string alive behind a
   * slice, and then the cap would not bound memory.
   */
  function boundedText(text: unknown): string {
    if (typeof text !== "string") {
      throw new TypeError("crash kind and frames must be strings");
    }
    const units = text.length < MAX_CRASH_TEXT_UNITS ? text.length : MAX_CRASH_TEXT_UNITS;
    let out = "";
    for (let i = 0; i < units; i++) out += fromCharCode(charCodeAt(text, i));
    return out;
  }

  /**
   * A private, bounded copy of a crash's details, as a plain array of our own.
   *
   * The target's array is only ever *read*: its `length` once, then at most 64
   * elements, once each.  No Array method is called on it.  Even the captured
   * `Array.prototype.slice` would not do, because it builds its result with
   * whatever `frames.constructor[Symbol.species]` names:
   *
   *   frames.constructor = { [Symbol.species]: () => aHugeProxy };
   *   slice(frames, 0, 64)   ->  aHugeProxy, claiming any length it likes
   *
   * A hole is refused rather than read, since reading one asks the prototype
   * chain.  Elements are defined, not assigned, so no setter on
   * `Array.prototype` sees them.
   */
  function boundCrash(kind: unknown, frames: unknown): { kind: string; frames: string[] } {
    if (!isArray(frames)) {
      throw new TypeError("crash frames must be an array");
    }
    const source = frames as unknown[];
    // An array's own `length` is always a number, but a Proxy over an array
    // passes `isArray` and may answer anything, or throw.
    let length: unknown;
    try {
      length = source.length;
    } catch {
      throw new TypeError("crash frames must have a readable length");
    }
    if (typeof length !== "number" || !isSafeInteger(length) || length < 0) {
      throw new TypeError("crash frames must have a whole, non-negative length");
    }
    const count = length < MAX_CRASH_FRAMES ? length : MAX_CRASH_FRAMES;
    const copy: string[] = [];
    for (let i = 0; i < count; i++) {
      if (!hasOwn(source, i)) {
        throw new TypeError("crash frames must not have holes");
      }
      // A null prototype, so a polluted `Object.prototype.get` cannot turn this
      // data descriptor into an invalid mixed one.
      defineProperty(copy, i, {
        __proto__: null,
        value: boundedText(source[i]),
        writable: true,
        enumerable: true,
        configurable: true,
      } as PropertyDescriptor);
    }
    return { kind: boundedText(kind), frames: copy };
  }

  /**
   * Compute 8-hex-digit normalized crash signature hash (VER06 §5.2).
   * Hashes `kind:frame_1:frame_2:...` with FNV-1a 64-bit and formats lower 32 bits.
   * Only the bounded details are hashed (VER06b §9.2), so a signature can always
   * be recomputed from a stored record.  The text is joined by hand and encoded
   * with the encoder captured at load.
   */
  function crashSignature(kind: string, frames: string[]): string {
    const bounded = boundCrash(kind, frames);
    let raw = `${bounded.kind}:`;
    for (let i = 0; i < bounded.frames.length; i++) {
      raw += i === 0 ? bounded.frames[i] : `:${bounded.frames[i]}`;
    }
    const h = fnv1a64(encodeUtf8(intr.utf8Encoder, raw));
    const lower32 = Number(h & 0xffff_ffffn);
    return lower32.toString(16).padStart(8, "0");
  }

  return Object.freeze({ boundCrash, crashSignature });
}

const { boundCrash, crashSignature: signCrash } = createCrashReader();

/**
 * Compute 8-hex-digit normalized crash signature hash (VER06 §5.2), over the
 * bounded details only.  See `createCrashReader`.
 */
export const crashSignature: (kind: string, frames: string[]) => string = signCrash;

/**
 * Check if two crash reports share an identical normalized signature.
 */
export function isDuplicateCrash(
  crashA: { kind: string; frames: string[] },
  crashB: { kind: string; frames: string[] }
): boolean {
  return crashSignature(crashA.kind, crashA.frames) === crashSignature(crashB.kind, crashB.frames);
}

// Character classes, by code unit:  0-9 = 48-57, A-Z = 65-90, a-z = 97-122.
const isDigit = (c: number): boolean => c >= 48 && c <= 57;
/** `[A-Za-z0-9._/-]` */
const isIdUnit = (c: number): boolean =>
  isDigit(c) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || (c >= 45 && c <= 47) || c === 95;
/** `[0-9a-f]` */
const isHexUnit = (c: number): boolean => isDigit(c) || (c >= 97 && c <= 102);

/**
 * Build the TAP formatter over one set of intrinsics.  The whole sanitiser is
 * inside, so what it calls can be read off this one function.  Exported for
 * the tests; the package index does not re-export it.
 */
export function createTapFormatter(intr: Intrinsics = INTRINSICS) {
  const { isSafeInteger } = intr;
  const charCodeAt = uncurry(intr.charCodeAt) as (text: string, index: number) => number;

  /**
   * Keep the code units `allowed` accepts and print `_` for every other one.
   * The types are not enforced at run time, so anything but a string primitive
   * is a single `_`, and none of its methods is called.
   */
  function onlyUnits(value: unknown, allowed: (unit: number) => boolean): string {
    if (typeof value !== "string") return "_";
    let out = "";
    for (let i = 0; i < value.length; i++) {
      out += allowed(charCodeAt(value, i)) ? value[i] : "_";
    }
    return out;
  }

  /**
   * Format privacy-preserving TAP failure line (VER00 §7.3 / VER06 §5.2).
   * Contains NO raw input bytes: only test number, target ID, failure vocabulary ID, and sig hash.
   *
   * Every argument is reduced to its own small alphabet (VER06 §9.3).  Without
   * that, a newline in a target ID could start a second, forged line ("ok 2"),
   * and a "#" could mark the failure as "# TODO" or "# SKIP":
   *
   *   "a\nok 2 - b"  ->  "a_ok_2_-_b"
   *
   * No RegExp and no String method looked up at call time: a target that
   * patches `String.prototype.replace` cannot switch the sanitiser off.
   */
  return function formatTapFailure(
    testNum: number,
    targetId: string,
    failureId: string,
    sigHash: string
  ): string {
    const num = isSafeInteger(testNum) && testNum >= 0 ? testNum : 0;
    return `not ok ${num} - ${onlyUnits(targetId, isIdUnit)} [${onlyUnits(failureId, isIdUnit)}:${onlyUnits(sigHash, isHexUnit)}]`;
  };
}

/** The TAP failure line over the captured intrinsics.  See `createTapFormatter`. */
export const formatTapFailure = createTapFormatter();

// --- Energy Scheduling (VER06 §4.3) -----------------------------------------

/**
 * Compute power schedule energy (mutation budget) for a corpus seed.
 * energy(S) = base_energy * (1 + new_edges / total_edges) / sqrt(len)
 */
export function calculateEnergy(
  baseEnergy: number,
  seedLen: number,
  newEdges: number,
  totalEdges: number
): number {
  const base = Math.max(1, baseEnergy);
  const edgeBonus = totalEdges > 0 ? 1.0 + newEdges / totalEdges : 1.0;
  const lenFactor = Math.sqrt(Math.max(1, seedLen));
  const energy = Math.round((base * edgeBonus) / lenFactor);
  return Math.max(1, energy);
}

// --- Crash Minimization & Engine Runner (VER06 §5.3, §7) ---------------------

/**
 * Outcome of a single target invocation.
 */
export type FuzzOutcome =
  | { status: "pass" }
  | { status: "crash"; kind: string; frames: string[] }
  | { status: "timeout" }
  | { status: "oom" };

/**
 * Configuration options for a bounded fuzz campaign.
 */
export interface FuzzOptions {
  maxIterations?: number;
  seed?: bigint | number;
  maxInputLen?: number;
  baseEnergy?: number;
  /** Target calls the crash minimiser may make in all (VER06b §9.4). */
  maxMinimizeCalls?: number;
}

/**
 * Deduplicated crash record.
 */
export interface CrashRecord {
  signature: string;
  kind: string;
  frames: string[];
  /** Empty when `inputOmitted`; otherwise the shortest input kept. */
  minimalInput: Uint8Array;
  /** No input for this signature fitted the byte caps (VER06b §9.2). */
  inputOmitted: boolean;
  hits: number;
}

/**
 * How the target calls of one phase ended.  `calls` is always the sum of the
 * other four (VER06b §9.1), so no execution goes unaccounted.
 */
export interface FuzzPhaseStats {
  calls: number;
  pass: number;
  crash: number;
  timeout: number;
  oom: number;
}

/**
 * Most distinct crash signatures a campaign keeps records for.  A target whose
 * signatures never repeat would otherwise grow memory with every iteration.
 */
export const MAX_RECORDED_CRASHES = 1024;

/** Input bytes one record may keep, and all records together (VER06b §9.2). */
export const MAX_CRASH_INPUT_BYTES = 1_048_576;
export const MAX_CRASH_INPUT_TOTAL_BYTES = 33_554_432;

/** Bytes one initial seed, and the whole initial corpus, may hold. */
export const MAX_SEED_BYTES = 1_048_576;
export const MAX_CORPUS_BYTES = 16_777_216;

/**
 * Summary report returned after a bounded fuzzing run.
 */
export interface FuzzReport {
  /** Mutation calls made; the same number as `mutation.calls`. */
  iterations: number;
  admittedSeeds: number;
  totalEdges: number;
  /** One record per signature, at most `MAX_RECORDED_CRASHES` of them. */
  crashes: CrashRecord[];
  /** Outcomes of the initial seeds. */
  triage: FuzzPhaseStats;
  /** Outcomes of the mutants. */
  mutation: FuzzPhaseStats;
  /** Outcomes of the calls made while reducing crashing inputs. */
  minimization: FuzzPhaseStats;
  /** The caller's corpus was empty, so one zero byte stood in for it. */
  usedFallbackSeed: boolean;
  /**
   * True only if the caller supplied a seed, at least one mutant ran, and every
   * call passed.  A campaign that only timed out is not a clean one.
   */
  clean: boolean;
  /** Crash outcomes whose new signature arrived after the record table filled. */
  unrecordedCrashOutcomes: number;
}

/**
 * The edges a bitmap holds, in ascending order.
 *
 * A target records a handful of edges out of 65,536, and this runs after every
 * passing call, so asking about each edge in turn would be nearly all of a
 * campaign's time. A byte that is zero holds no edge and is skipped whole.
 */
function edgesOf(coverage: CoverageBitmap): number[] {
  const edges: number[] = [];
  coverage.bytes.forEach((byte, index) => {
    if (byte === 0) return;
    for (let bit = 0; bit < 8; bit++) {
      if ((byte & (1 << bit)) !== 0) edges.push(index * 8 + bit);
    }
  });
  return edges;
}

/**
 * Copy the caller's corpus, array and bytes, and check it against the byte
 * budget, all before the first target call.  The copied array means a target
 * that appends to the caller's array cannot lengthen triage.  The copied bytes
 * mean a seed cannot change size after it was measured: a view over a resizable
 * `ArrayBuffer` grows with its buffer, a copy does not.
 *
 * Exported for the tests; the package index does not re-export it.
 */
export function admitSeeds(initialCorpus: Uint8Array[], intr: Intrinsics = INTRINSICS): Uint8Array[] {
  const typedLength = uncurry(intr.typedLength) as (array: unknown) => number;
  if (!intr.isArray(initialCorpus)) {
    throw new TypeError("the initial corpus must be an array");
  }
  const seeds: Uint8Array[] = [];
  let total = 0;
  const count = initialCorpus.length;
  for (let i = 0; i < count; i++) {
    const seed = initialCorpus[i];
    let size: number;
    try {
      size = typedLength(seed);
    } catch {
      throw new TypeError(`initial seed ${i} must be a Uint8Array`);
    }
    if (size > MAX_SEED_BYTES) {
      throw new RangeError(`initial seed ${i} is over ${MAX_SEED_BYTES} bytes`);
    }
    total += size;
    if (total > MAX_CORPUS_BYTES) {
      throw new RangeError(`the initial corpus is over ${MAX_CORPUS_BYTES} bytes`);
    }
    // Copied only once it is known to fit.
    seeds.push(new Uint8Array(seed));
  }
  return seeds;
}

/** The two fields of a record that saving an input writes. */
type SavedInput = Pick<CrashRecord, "minimalInput" | "inputOmitted">;

/**
 * The byte accounting for saved crash inputs, one instance per campaign.  The
 * returned function keeps a copy of `input` for `record` if it is shorter than
 * what the record has and fits both byte caps (VER06b §9.2).
 *
 * Both lengths are read with the typed-array intrinsic.  The `length` a typed
 * array shows is a getter on a shared prototype (or an own property over it),
 * and a target that changed it could otherwise walk the running total down and
 * save without limit.
 *
 * Exported so that the caps can be tested with inputs of any size; the package
 * index does not re-export it.
 */
export function createInputKeeper(
  intr: Intrinsics = INTRINSICS,
): (record: SavedInput, input: Uint8Array) => void {
  const typedLength = uncurry(intr.typedLength) as (array: unknown) => number;
  // Bytes held by all records' inputs together.
  let savedBytes = 0;
  return (record, input) => {
    const size = typedLength(input);
    const held = typedLength(record.minimalInput);
    if (!record.inputOmitted && size >= held) return;
    const total = savedBytes - held + size;
    if (size > MAX_CRASH_INPUT_BYTES || total > MAX_CRASH_INPUT_TOTAL_BYTES) return;
    savedBytes = total;
    record.minimalInput = new Uint8Array(input);
    record.inputOmitted = false;
  };
}

/** Add one returned status to a ledger.  An unknown one is a broken target. */
function countOutcome(stats: FuzzPhaseStats, status: FuzzOutcome["status"]): void {
  stats.calls++;
  switch (status) {
    case "pass":
    case "crash":
    case "timeout":
    case "oom":
      stats[status]++;
      break;
    default:
      throw new TypeError("target returned an unknown fuzz outcome");
  }
}

/**
 * Minimize a crashing input while preserving its exact crash signature (VER06 §5.3).
 *
 * 1. Tries block deletion of chunks (halving chunk sizes).
 * 2. Tries byte zeroing on individual non-essential bytes.
 *
 * `testFn` is called at most `maxCalls` times.  The loops test the limit before
 * building a candidate, so a spent budget costs no further copying.
 */
export function minimizeCrashingInput(
  input: Uint8Array,
  targetSig: string,
  testFn: (candidate: Uint8Array) => FuzzOutcome,
  maxCalls: number = Number.POSITIVE_INFINITY
): Uint8Array {
  let calls = 0;
  let current: Uint8Array = new Uint8Array(input);
  if (current.length === 0) {
    return current;
  }

  // Pass 1: recursive block deletion with halving chunk sizes
  let chunkSize = Math.floor(current.length / 2);
  while (chunkSize > 0 && calls < maxCalls) {
    let offset = 0;
    while (offset < current.length && calls < maxCalls) {
      const actualLen = Math.min(chunkSize, current.length - offset);
      const candidate: Uint8Array = new Uint8Array(current.length - actualLen);
      candidate.set(current.subarray(0, offset), 0);
      candidate.set(current.subarray(offset + actualLen), offset);

      calls++;
      const outcome = testFn(candidate);
      if (outcome.status === "crash") {
        if (crashSignature(outcome.kind, outcome.frames) === targetSig) {
          current = candidate;
          continue;
        }
      }
      offset += chunkSize;
    }
    chunkSize = Math.floor(chunkSize / 2);
  }

  // Pass 2: byte zeroing / normalization
  for (let i = 0; i < current.length && calls < maxCalls; i++) {
    if (current[i] === 0) {
      continue;
    }
    const originalByte = current[i];
    current[i] = 0;
    calls++;
    const outcome = testFn(current);
    let matched = false;
    if (outcome.status === "crash") {
      if (crashSignature(outcome.kind, outcome.frames) === targetSig) {
        matched = true;
      }
    }
    if (!matched) {
      current[i] = originalByte;
    }
  }

  return current;
}

/**
 * Seed entry held in the active corpus.
 */
export interface CorpusSeed {
  data: Uint8Array;
  newEdges: number;
  generation: number;
}

/**
 * Run a coverage-guided fuzz campaign over `initialCorpus` seeds (VER06 §7).
 */
export function fuzzTarget(
  initialCorpus: Uint8Array[],
  opts: FuzzOptions = {},
  target: (input: Uint8Array, cov: CoverageBitmap) => FuzzOutcome
): FuzzReport {
  const maxIterations = opts.maxIterations ?? 1000;
  const seed = opts.seed ?? 42;
  const maxInputLen = opts.maxInputLen ?? 4096;
  const baseEnergy = opts.baseEnergy ?? 10;
  const maxMinimizeCalls = opts.maxMinimizeCalls ?? 1000;
  // Before any target call (VER06b §9.0).  A NaN energy would otherwise leave
  // the loop below spinning without ever making a mutation call.
  requireInteger("maxIterations", maxIterations, 100_000);
  requireInteger("maxInputLen", maxInputLen, 1_048_576);
  requireInteger("baseEnergy", baseEnergy, 65_536);
  requireInteger("maxMinimizeCalls", maxMinimizeCalls, 100_000);

  const rng = new SplitMix64(seed);
  const cumulativeCoverage = new CoverageBitmap();
  const corpus: CorpusSeed[] = [];
  // Keyed by signature: constant-time lookup, and iteration keeps first-seen order.
  const crashes = new Map<string, CrashRecord>();
  let unrecordedCrashOutcomes = 0;
  const triage: FuzzPhaseStats = { calls: 0, pass: 0, crash: 0, timeout: 0, oom: 0 };
  const mutation: FuzzPhaseStats = { calls: 0, pass: 0, crash: 0, timeout: 0, oom: 0 };

  const offerInput = createInputKeeper();

  // One record per signature (VER06 §5.2), whether the crash came from an
  // initial seed, a mutant or the minimiser.  The shortest input seen is the one
  // kept.  `hit` is false for the minimiser's calls, which are not campaign
  // executions (VER06b §9.4).
  const recordCrash = (rawKind: string, rawFrames: string[], input: Uint8Array, hit = true): void => {
    // Bounded private copies: a target may reuse its frames array.
    const { kind, frames } = boundCrash(rawKind, rawFrames);
    const signature = crashSignature(kind, frames);
    let record = crashes.get(signature);
    if (record === undefined) {
      if (crashes.size >= MAX_RECORDED_CRASHES) {
        unrecordedCrashOutcomes++;
        return;
      }
      record = { signature, kind, frames, minimalInput: new Uint8Array(0), inputOmitted: true, hits: 0 };
      crashes.set(signature, record);
    }
    if (hit) record.hits++;
    offerInput(record, input);
  };

  // 1. Initial corpus triage
  const supplied = admitSeeds(initialCorpus);
  const usedFallbackSeed = supplied.length === 0;
  const seeds = usedFallbackSeed ? [new Uint8Array(1)] : supplied;

  for (const s of seeds) {
    const stepCov = new CoverageBitmap();
    const outcome = target(s, stepCov);
    // Read the status once, so the ledger and the decision below agree.
    const status = outcome.status;
    countOutcome(triage, status);
    if (status === "pass") {
      const [hasNew, newCount] = cumulativeCoverage.admitTrace(edgesOf(stepCov));
      if (hasNew || corpus.length === 0) {
        corpus.push({
          data: new Uint8Array(s),
          newEdges: newCount,
          generation: 0,
        });
      }
    } else if (status === "crash") {
      const { kind, frames } = outcome as Extract<FuzzOutcome, { status: "crash" }>;
      recordCrash(kind, frames, s);
    }
  }

  // 2. Fuzzing loop
  // Timeouts and OOMs are counted in the ledger and otherwise left alone: their
  // coverage is not admitted and they are never mutated.
  while (mutation.calls < maxIterations && corpus.length > 0) {
    const seedIdx = rng.bounded(corpus.length);
    const chosenSeed = corpus[seedIdx];
    const totalCov = cumulativeCoverage.count();
    const energy = calculateEnergy(baseEnergy, chosenSeed.data.length, chosenSeed.newEdges, totalCov);

    for (let e = 0; e < energy; e++) {
      if (mutation.calls >= maxIterations) {
        break;
      }

      const mutationSteps = 1 + rng.bounded(4);
      const subSeedVal = rng.nextU64();
      let candidate: Uint8Array = mutateSequence(chosenSeed.data, subSeedVal, mutationSteps);

      // Splicing with another seed if corpus > 1 and rng chooses
      if (corpus.length > 1 && rng.bounded(4) === 0) {
        const donorIdx = rng.bounded(corpus.length);
        const donor = corpus[donorIdx].data;
        const tSplit = rng.bounded(candidate.length + 1);
        const dSplit = rng.bounded(donor.length + 1);
        candidate = splice(candidate, donor, tSplit, dSplit);
      }

      if (candidate.length > maxInputLen) {
        candidate = candidate.subarray(0, maxInputLen);
      }

      const stepCov = new CoverageBitmap();
      const outcome = target(candidate, stepCov);
      const status = outcome.status;
      countOutcome(mutation, status);

      if (status === "pass") {
        const [hasNew, newCount] = cumulativeCoverage.admitTrace(edgesOf(stepCov));
        if (hasNew) {
          corpus.push({
            data: candidate,
            newEdges: newCount,
            generation: chosenSeed.generation + 1,
          });
        }
      } else if (status === "crash") {
        const { kind, frames } = outcome as Extract<FuzzOutcome, { status: "crash" }>;
        recordCrash(kind, frames, candidate);
      }
    }
  }

  // 3. Minimisation (VER06 §5.3, VER06b §9.4)
  // Last, so that it draws nothing from the campaign's random stream.  A Map
  // also visits entries added while it is being walked, so a new signature
  // found here gets its turn if budget remains.
  const minimization: FuzzPhaseStats = { calls: 0, pass: 0, crash: 0, timeout: 0, oom: 0 };

  /** One call on a private copy of a candidate, counted and recorded. */
  const probe = (candidate: Uint8Array): FuzzOutcome => {
    const outcome = target(new Uint8Array(candidate), new CoverageBitmap());
    // Read everything once, so the ledger, the record and the minimiser agree.
    const status = outcome.status;
    countOutcome(minimization, status);
    if (status !== "crash") return { status };
    const { kind, frames } = outcome as Extract<FuzzOutcome, { status: "crash" }>;
    const bounded = boundCrash(kind, frames);
    recordCrash(bounded.kind, bounded.frames, candidate, false);
    return { status, ...bounded };
  };

  for (const record of crashes.values()) {
    const budget = maxMinimizeCalls - minimization.calls;
    if (budget === 0) break;
    // A record with an omitted input holds an empty one, which the reducer
    // returns without a call.  Every shorter candidate that keeps the signature
    // was already offered by `probe`, so the result has the stored length and
    // differs only in zeroed bytes: the byte accounting does not change.
    record.minimalInput = minimizeCrashingInput(record.minimalInput, record.signature, probe, budget);
  }

  return {
    iterations: mutation.calls,
    admittedSeeds: corpus.length,
    totalEdges: cumulativeCoverage.count(),
    crashes: [...crashes.values()],
    triage,
    mutation,
    minimization,
    usedFallbackSeed,
    clean:
      !usedFallbackSeed &&
      mutation.calls > 0 &&
      triage.pass === triage.calls &&
      mutation.pass === mutation.calls,
    unrecordedCrashOutcomes,
  };
}
