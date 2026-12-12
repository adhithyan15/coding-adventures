/**
 * Module-internal helpers, CWE-1321 own-property readers, genuine `Float64Array`
 * verification, overflow-safe DSP math, and `WeakMap` cross-module bridges.
 *
 * Not listed in `package.json` `"exports"` and not re-exported by `src/index.ts`.
 */

import {
  InvalidInputError,
  MIN_OSC_FREQ_HZ,
  NonFiniteInputError,
  OSC_NYQUIST_RATIO,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  flushDenormal,
  safeFormatValue,
  safeText,
  validateBlockFrames,
  validateFinite,
} from "./error.js";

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
export function validateConfigObject(name: string, cfg: unknown): void {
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
}

/**
 * Validate a boolean configuration flag (**CWE-20**).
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
 * Validate a non-negative safe integer index (**CWE-20 / CWE-681**).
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
    throw new OutOfRangeError(safeField, `must be a non-negative safe integer, got ${value}`);
  }
  return value === 0 ? 0 : value;
}

/**
 * Validate a `u64` deterministic seed (`bigint` in `[0, 2^64 - 1]` or safe non-negative integer).
 */
export function validateSeedU64(field: string, value: unknown): bigint {
  const safeField = safeText(field);
  if (typeof value === "bigint") {
    if (value < 0n || value > 0xffff_ffff_ffff_ffffn) {
      throw new OutOfRangeError(safeField, "bigint seed must be in [0, 2^64 - 1]");
    }
    return value;
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value)) {
      throw new NonFiniteInputError(safeField);
    }
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new OutOfRangeError(
        safeField,
        `numeric seed must be a non-negative safe integer, got ${value}`,
      );
    }
    return BigInt(value);
  }
  throw new InvalidInputError(
    `parameter '${safeField}' must be a bigint or non-negative safe integer; got ${safeFormatValue(value)}`,
  );
}

/**
 * Validate a closed enum string against an allowed `Set<string>`.
 */
export function validateEnumValue<T extends string>(
  field: string,
  value: unknown,
  allowed: ReadonlySet<string>,
): T {
  const safeField = safeText(field);
  if (typeof value !== "string" || !allowed.has(value)) {
    throw new InvalidInputError(
      `invalid ${safeField}: ${safeFormatValue(value)}`,
    );
  }
  return value as T;
}

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Float64Array.prototype);
const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  Symbol.toStringTag,
)?.get;
const TYPED_ARRAY_LENGTH_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "length",
)!.get!;
const TYPED_ARRAY_BYTE_LENGTH_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteLength",
)!.get!;
const TYPED_ARRAY_BYTE_OFFSET_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteOffset",
)!.get!;
const TYPED_ARRAY_BUFFER_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "buffer",
)!.get!;

function hasOwnShadowingTypedArrayProp(x: object): boolean {
  return (
    Object.prototype.hasOwnProperty.call(x, "length") ||
    Object.prototype.hasOwnProperty.call(x, "byteLength") ||
    Object.prototype.hasOwnProperty.call(x, "byteOffset") ||
    Object.prototype.hasOwnProperty.call(x, "buffer")
  );
}

/**
 * Verify that `x` is a genuine `Float64Array` view (rejecting prototype-spoofed
 * objects and views with own shadowing `.length`/`.byteLength`/`.byteOffset`/`.buffer`).
 */
export function isFloat64Array(x: unknown): x is Float64Array {
  if (!ArrayBuffer.isView(x) || !(x instanceof Float64Array)) {
    return false;
  }
  if (hasOwnShadowingTypedArrayProp(x)) {
    return false;
  }
  if (TYPED_ARRAY_TAG_GETTER !== undefined) {
    return TYPED_ARRAY_TAG_GETTER.call(x) === "Float64Array";
  }
  return true;
}

/**
 * Return true if two `Float64Array` views overlap in the same backing `ArrayBuffer`.
 */
export function float64BuffersAlias(a: Float64Array, b: Float64Array): boolean {
  if (a === b) {
    return true;
  }
  if (TYPED_ARRAY_BUFFER_GETTER.call(a) === TYPED_ARRAY_BUFFER_GETTER.call(b)) {
    const aOffset = TYPED_ARRAY_BYTE_OFFSET_GETTER.call(a);
    const bOffset = TYPED_ARRAY_BYTE_OFFSET_GETTER.call(b);
    const aEnd = aOffset + TYPED_ARRAY_BYTE_LENGTH_GETTER.call(a);
    const bEnd = bOffset + TYPED_ARRAY_BYTE_LENGTH_GETTER.call(b);
    if (aOffset < bEnd && bOffset < aEnd) {
      return true;
    }
  }
  return false;
}

/**
 * Validate a single mutable `Float64Array` output buffer and return frame count.
 */
export function validateMutableFloat64Buffer(name: string, buf: unknown): number {
  const safeName = safeText(name);
  if (!isFloat64Array(buf)) {
    throw new InvalidInputError(
      `${safeName} must be a Float64Array; got ${safeFormatValue(buf)}`,
    );
  }
  return validateBlockFrames(TYPED_ARRAY_LENGTH_GETTER.call(buf));
}

/**
 * Validate two stereo `Float64Array` output buffers: genuine `Float64Array`,
 * equal lengths `<= MAX_BLOCK_FRAMES`, and non-aliasing when `frames > 0`.
 */
export function validateStereoOutputBuffers(left: unknown, right: unknown): number {
  if (!isFloat64Array(left)) {
    throw new InvalidInputError(
      `left must be a Float64Array; got ${safeFormatValue(left)}`,
    );
  }
  if (!isFloat64Array(right)) {
    throw new InvalidInputError(
      `right must be a Float64Array; got ${safeFormatValue(right)}`,
    );
  }
  const leftLen = TYPED_ARRAY_LENGTH_GETTER.call(left);
  const rightLen = TYPED_ARRAY_LENGTH_GETTER.call(right);
  if (leftLen !== rightLen) {
    throw new ShapeMismatchError(
      `left len ${leftLen} != right len ${rightLen}`,
    );
  }
  const frames = validateBlockFrames(leftLen);
  if (frames > 0 && float64BuffersAlias(left, right)) {
    throw new ShapeMismatchError("left and right buffers must not alias or overlap");
  }
  return frames;
}

/**
 * Validate `input` and `output` `Float64Array` buffers for filter block processing:
 * genuine `Float64Array`, matching length `<= MAX_BLOCK_FRAMES`, non-aliasing when
 * `frames > 0`, and all input samples finite (**CWE-20**).
 */
export function validateFilterInputOutput(input: unknown, output: unknown): number {
  if (!isFloat64Array(input)) {
    throw new InvalidInputError(
      `input must be a Float64Array; got ${safeFormatValue(input)}`,
    );
  }
  if (!isFloat64Array(output)) {
    throw new InvalidInputError(
      `output must be a Float64Array; got ${safeFormatValue(output)}`,
    );
  }
  const inputLen = TYPED_ARRAY_LENGTH_GETTER.call(input);
  const outputLen = TYPED_ARRAY_LENGTH_GETTER.call(output);
  if (inputLen !== outputLen) {
    throw new ShapeMismatchError(
      `input len ${inputLen} != output len ${outputLen}`,
    );
  }
  const frames = validateBlockFrames(inputLen);
  if (frames > 0 && float64BuffersAlias(input, output)) {
    throw new ShapeMismatchError("input and output buffers must not alias or overlap");
  }
  for (let i = 0; i < frames; i++) {
    if (!Number.isFinite(input[i])) {
      throw new NonFiniteInputError("sample");
    }
  }
  return frames;
}

/**
 * Validate an in-place `Float64Array` buffer: genuine `Float64Array`, length
 * `<= MAX_BLOCK_FRAMES`, and all input samples finite (**CWE-20**).
 */
export function validateFilterInPlace(buf: unknown): number {
  if (!isFloat64Array(buf)) {
    throw new InvalidInputError(
      `buf must be a Float64Array; got ${safeFormatValue(buf)}`,
    );
  }
  const frames = validateBlockFrames(TYPED_ARRAY_LENGTH_GETTER.call(buf));
  for (let i = 0; i < frames; i++) {
    if (!Number.isFinite(buf[i])) {
      throw new NonFiniteInputError("sample");
    }
  }
  return frames;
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
 * Flushes stored coefficients and state scalars so no IEEE-754 subnormals
 * (`0 < |c| < SUBNORMAL_THRESHOLD`) or `-0.0` are retained (**CWE-20**).
 */
export function flushCoeff(c: number): number {
  if (!Number.isFinite(c) || Math.abs(c) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return c;
}

/**
 * Overflow-safe `tanh(x)` returning a value strictly in `[-1.0, 1.0]` for any finite `x`.
 */
export function safeTanh(x: number): number {
  if (!Number.isFinite(x)) {
    return 0.0;
  }
  if (Math.abs(x) >= 40.0) {
    return Math.sign(x);
  }
  const t = Math.tanh(x);
  return Math.abs(t) < SUBNORMAL_THRESHOLD ? 0.0 : t;
}

/**
 * Overflow-safe `tanh(x * gain)` for arbitrary finite `x` and bounded positive `gain`.
 */
export function safeTanhScaled(x: unknown, gain: number): number {
  const sample = validateFinite("sample", x);
  if (!Number.isFinite(gain) || gain < 0.0) {
    throw new OutOfRangeError("drive", `invalid gain ${gain}`);
  }
  if (gain === 0.0 || sample === 0.0) {
    return 0.0;
  }
  const threshold = 40.0 / gain;
  const out = Math.abs(sample) >= threshold ? Math.sign(sample) : Math.tanh(sample * gain);
  return flushDenormal(out);
}

/**
 * Sanitizes non-negative energy accumulators: `+Inf -> Number.MAX_VALUE` and `< SUBNORMAL_THRESHOLD -> +0.0`.
 */
export function finalizeEnergySq(sum: number): number {
  if (Number.isNaN(sum)) {
    return 0.0;
  }
  if (!Number.isFinite(sum)) {
    return Number.MAX_VALUE;
  }
  if (sum < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return sum;
}

/**
 * Converts a MIDI note and semitone offset to Hertz, clamped safely within
 * `[MIN_OSC_FREQ_HZ, OSC_NYQUIST_RATIO * sampleRateHz]`.
 */
export function midiNoteToHz(
  note: number,
  semitoneOffset: number,
  sampleRateHz: number,
): number {
  const semi = (note - 69.0) + semitoneOffset;
  const rawHz = 440.0 * Math.pow(2.0, semi / 12.0);
  const maxHz = OSC_NYQUIST_RATIO * sampleRateHz;
  if (!Number.isFinite(rawHz)) {
    return maxHz;
  }
  return Math.max(MIN_OSC_FREQ_HZ, Math.min(maxHz, rawHz));
}

/** Internal bridge allowing `SubtractiveSynth` to modulate oscillator frames without exposing an unchecked prototype method. */
export const oscInternals = new WeakMap<
  object,
  (freqHz: number, dutyCycle: number) => [number, number]
>();

/** Internal bridge allowing `SubtractiveSynth` to clamp-modulate `ZdfSvfFilter` cutoff without exposing an unchecked prototype method. */
export const svfInternals = new WeakMap<object, (cutoffHz: number) => void>();

/** Internal bridge allowing `SubtractiveSynth` to clamp-modulate `LadderFilter` cutoff without exposing an unchecked prototype method. */
export const ladderInternals = new WeakMap<object, (cutoffHz: number) => void>();

/** Internal bridge allowing `SubtractiveSynth` to read `VoiceAllocator` slots without defensive-copy overhead in the inner audio loop. */
export const allocatorInternals = new WeakMap<
  object,
  () => readonly {
    readonly active: boolean;
    readonly held: boolean;
    readonly channel: number;
    readonly note: number;
    readonly velocity: number;
    readonly aftertouch: number;
    readonly cc74: number;
    readonly pitchBendSemitones: number;
    readonly ampLevel: number;
    readonly age: bigint;
  }[]
>();
