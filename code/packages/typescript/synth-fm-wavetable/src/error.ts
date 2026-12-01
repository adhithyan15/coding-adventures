/**
 * Error taxonomy, resource bounds, CWE-20/190/369/400/674/681/1321/1333 guards,
 * IEEE-754 FTZ denormal helpers, deterministic SplitMix64 PRNG, and Warrant
 * contract operations for `@coding-adventures/synth-fm-wavetable` (`SYN02`).
 */

import {
  clampFloat,
  flushCoeffUnchecked,
  flushDenormalUnchecked,
} from "./_internal.js";

/** Minimum supported sample rate in Hz (SYN02 §2). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;
/** Maximum supported sample rate in Hz (SYN02 §2). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;
/** Maximum polyphonic voices (CWE-400). */
export const MAX_VOICES = 64;
/** Fixed number of FM operators per voice (`OP1..OP6`). */
export const NUM_OPERATORS = 6;
/** Number of classic DX7 routing algorithms (`1..=32`). */
export const MAX_DX7_ALGORITHMS = 32;
/** Maximum FM modulation index / custom matrix entry in radians. */
export const MAX_MOD_INDEX = 16.0;
/** Maximum operator self-feedback coefficient magnitude (`|fb| <= 1.0`). */
export const MAX_FEEDBACK = 1.0;
/** Maximum FM operator frequency ratio. */
export const MAX_OP_RATIO = 64.0;
/** Maximum FM operator fixed frequency in Hz. */
export const MAX_OP_FIXED_HZ = 190_000.0;
/** Maximum operator detune magnitude in cents. */
export const MAX_DETUNE_CENTS = 1_200.0;
/** Maximum number of frames in a wavetable bank (CWE-400). */
export const MAX_FRAMES = 64;
/** Minimum power-of-two wavetable frame length. */
export const MIN_FRAME_LEN = 64;
/** Default power-of-two wavetable frame length. */
export const DEFAULT_FRAME_LEN = 2048;
/** Maximum power-of-two wavetable frame length (CWE-400). */
export const MAX_FRAME_LEN = 4096;
/** Maximum allowed magnitude for finite wavetable input samples (`|s| <= 16.0`). */
export const MAX_WAVETABLE_SAMPLE = 16.0;
/** Maximum audio block frames per `renderBlock` call (CWE-400). */
export const MAX_BLOCK_SAMPLES = 4096;
/** Maximum unison voices in the wavetable engine (CWE-400). */
export const MAX_UNISON = 8;
/** Maximum unison detune spread in cents. */
export const MAX_UNISON_DETUNE_CENTS = 100.0;
/** Maximum wavefolder drive. */
export const MAX_WAVEFOLD_DRIVE = 16.0;
/** Maximum pitch bend magnitude in semitones. */
export const MAX_PITCH_BEND_SEMITONES = 96.0;
/** Maximum envelope stage duration in seconds. */
export const MAX_ENV_SECONDS = 120.0;
/** Maximum LFO frequency in Hz. */
export const MAX_LFO_HZ = 200.0;
/** Maximum master output gain. */
export const MAX_MASTER_GAIN = 2.0;
/** Flush-to-zero threshold eliminating IEEE-754 subnormals (`1.0e-30`). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;
/** Tau (`2 * PI`) constant. */
export const TAU = 2.0 * Math.PI;
/** `PI / 2` constant. */
export const FRAC_PI_2 = 0.5 * Math.PI;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

/**
 * Safely format an arbitrary hostile value (including `Symbol`, `Object.create(null)`,
 * and objects with throwing `toString`) into a bounded diagnostic string.
 */
export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  if (typeof value === "symbol") {
    try {
      return value.toString().slice(0, MAX_SAFE_ERROR_VALUE_LENGTH);
    } catch {
      return "[symbol]";
    }
  }
  if (typeof value === "number" || typeof value === "boolean" || typeof value === "bigint") {
    return String(value).slice(0, MAX_SAFE_ERROR_VALUE_LENGTH);
  }
  if (typeof value === "string") {
    return value.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${value.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : value;
  }
  try {
    const text = String(value);
    return text.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${text.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : text;
  } catch {
    try {
      return Object.prototype.toString.call(value);
    } catch {
      return "[object unknown]";
    }
  }
}

/**
 * Safely coerce a diagnostic text argument (`field`, `detail`, `reason`, `message`)
 * to a string, routing non-string hostile values through `safeFormatValue`.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Read an own property from a plain object or array without consulting
 * `Object.prototype` (**CWE-1321**).
 */
export function readOwn(obj: object, key: string): unknown {
  if (obj === null || obj === undefined || typeof obj !== "object") {
    return undefined;
  }
  return Object.prototype.hasOwnProperty.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/**
 * Verify that `x` is a genuine `Float64Array` view (rejecting prototype-spoofed
 * objects such as `Object.setPrototypeOf([], Float64Array.prototype)` and views
 * with own shadowing `.length`/`.byteLength`/`.byteOffset`/`.buffer` properties).
 */
export function isFloat64Array(x: unknown): x is Float64Array {
  if (!ArrayBuffer.isView(x) || !(x instanceof Float64Array)) {
    return false;
  }
  if (
    Object.prototype.hasOwnProperty.call(x, "length") ||
    Object.prototype.hasOwnProperty.call(x, "byteLength") ||
    Object.prototype.hasOwnProperty.call(x, "byteOffset") ||
    Object.prototype.hasOwnProperty.call(x, "buffer")
  ) {
    return false;
  }
  if (TYPED_ARRAY_TAG_GETTER !== undefined) {
    return TYPED_ARRAY_TAG_GETTER.call(x) === "Float64Array";
  }
  return true;
}

/** Return true if two non-empty `Float64Array` views overlap in memory. */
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

/** Base closed error class for `synth-fm-wavetable` (`SYN02` & Warrant contract). */
export class SynthError extends Error {
  readonly variant: string;

  constructor(variant: string, message: string) {
    const safeVariant = safeText(variant);
    const safeMessage = safeText(message);
    super(safeMessage);
    this.name = "SynthError";
    this.variant = safeVariant;
  }
}

/** Sample rate is non-finite or outside `[8000.0, 384000.0]` Hz. */
export class InvalidSampleRateError extends SynthError {
  constructor(detail?: string) {
    const msg =
      detail !== undefined
        ? `sample rate must be finite within [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}] Hz: ${safeText(detail)}`
        : `sample rate must be finite within [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}] Hz`;
    super("INVALID_SAMPLE_RATE", msg);
    this.name = "InvalidSampleRateError";
  }
}

/** DX7 algorithm ID is outside `1..=32` or routing topology is invalid. */
export class InvalidAlgorithmError extends SynthError {
  constructor(detail?: string) {
    const msg =
      detail !== undefined
        ? `DX7 algorithm ID must be in 1..=${MAX_DX7_ALGORITHMS}: ${safeText(detail)}`
        : `DX7 algorithm ID must be in 1..=${MAX_DX7_ALGORITHMS}`;
    super("INVALID_ALGORITHM", msg);
    this.name = "InvalidAlgorithmError";
  }
}

/** A configuration or modulation parameter is invalid or out of bounds. */
export class InvalidParameterError extends SynthError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail?: string) {
    const f = safeText(field);
    const d = detail !== undefined ? safeText(detail) : "";
    super(
      "INVALID_PARAMETER",
      d.length > 0 ? `invalid parameter '${f}': ${d}` : `invalid parameter: ${f}`,
    );
    this.name = "InvalidParameterError";
    this.field = f;
    this.detail = d;
  }
}

/** Wavetable dimensions or sample contents violate bank invariants. */
export class InvalidWavetableError extends SynthError {
  readonly reason: string;

  constructor(reason: string) {
    const r = safeText(reason);
    super("INVALID_WAVETABLE", `invalid wavetable: ${r}`);
    this.name = "InvalidWavetableError";
    this.reason = r;
  }
}

/** Block size is zero, mismatched, aliased, or exceeds `MAX_BLOCK_SAMPLES`. */
export class InvalidBlockSizeError extends SynthError {
  readonly detail: string;

  constructor(detail?: string) {
    const d = detail !== undefined ? safeText(detail) : "";
    super(
      "INVALID_BLOCK_SIZE",
      d.length > 0
        ? `invalid block buffer: ${d}`
        : `block length must be 1..=${MAX_BLOCK_SAMPLES} and match across stereo channels`,
    );
    this.name = "InvalidBlockSizeError";
    this.detail = d;
  }
}

/** Voice count is zero or exceeds `MAX_VOICES`. */
export class InvalidVoiceCountError extends SynthError {
  constructor(detail?: string) {
    const d = detail !== undefined ? `: ${safeText(detail)}` : "";
    super("INVALID_VOICE_COUNT", `voice count must be in 1..=${MAX_VOICES}${d}`);
    this.name = "InvalidVoiceCountError";
  }
}

/** Caller supplied a `NaN` or `±Inf` numeric input. */
export class NonFiniteInputError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("NON_FINITE_INPUT", `non-finite input: ${f}`);
    this.name = "NonFiniteInputError";
    this.field = f;
  }
}

/** Internal DSP kernel produced a non-finite output sample (triggers rollback). */
export class NonFiniteOutputError extends SynthError {
  constructor() {
    super("NON_FINITE_OUTPUT", "non-finite DSP output detected");
    this.name = "NonFiniteOutputError";
  }
}

/** Discrete index (MIDI channel, note, voice slot, or operator index) is out of bounds. */
export class OutOfRangeError extends SynthError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail?: string) {
    const f = safeText(field);
    const d = detail !== undefined ? safeText(detail) : "";
    super("OUT_OF_RANGE", d.length > 0 ? `index out of range '${f}': ${d}` : `index out of range: ${f}`);
    this.name = "OutOfRangeError";
    this.field = f;
    this.detail = d;
  }
}

/** An input argument had an invalid runtime type or container structure (**CWE-20**). */
export class InvalidInputError extends SynthError {
  constructor(message: string) {
    super("INVALID_INPUT", safeText(message));
    this.name = "InvalidInputError";
  }
}

/**
 * Flush IEEE 754 subnormals, `-0.0`, and magnitudes `< SUBNORMAL_THRESHOLD` (`1e-30`)
 * to canonical `+0.0`. Rejects `NaN` / `±Inf` / non-numbers with `NonFiniteOutputError`.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(x);
}

/**
 * Flush a non-negative DSP coefficient (`<= 0` or `< 1e-30`) to `+0.0`.
 * Rejects non-numbers or non-finite inputs.
 */
export function flushCoeff(x: number): number {
  if (typeof x !== "number") {
    throw new InvalidInputError(`coefficient must be a finite number; got ${safeFormatValue(x)}`);
  }
  if (!Number.isFinite(x)) {
    throw new NonFiniteInputError("coeff");
  }
  return flushCoeffUnchecked(x);
}

/** Validate a finite number (**CWE-20**). */
export function validateFinite(name: string, value: unknown): number {
  const safeName = safeText(name);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `parameter '${safeName}' must be a finite number; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new NonFiniteInputError(safeName);
  }
  return value;
}

/**
 * Validate a finite scalar within `[min, max]`.
 *
 * Validates `min`/`max` finiteness and `min <= max` before comparison, and checks
 * raw bounds BEFORE FTZ canonicalization so `-5e-324` is rejected on `[0.0, max]`.
 */
export function validateRange(
  name: string,
  value: unknown,
  min: number,
  max: number,
): number {
  const safeName = safeText(name);
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi) {
    throw new InvalidParameterError(safeName, `invalid range bounds [${lo}, ${hi}]`);
  }
  const v = validateFinite(safeName, value);
  if (v < lo || v > hi) {
    throw new InvalidParameterError(safeName, `must be in [${lo}, ${hi}], got ${v}`);
  }
  const flushed = Math.abs(v) < SUBNORMAL_THRESHOLD ? 0.0 : v;
  if (flushed < lo || flushed > hi) {
    throw new InvalidParameterError(safeName, `must be in [${lo}, ${hi}], got ${v}`);
  }
  return flushed;
}

/** Validate a unit parameter in `[0.0, 1.0]`. */
export function validateUnit(name: string, value: unknown): number {
  return validateRange(name, value, 0.0, 1.0);
}

/** Validate a bipolar parameter in `[-1.0, 1.0]`. */
export function validateBipolar(name: string, value: unknown): number {
  return validateRange(name, value, -1.0, 1.0);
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

/** Validate a non-null plain object configuration container (**CWE-20 / CWE-1321**). */
export function validateConfigObject(name: string, cfg: unknown): Record<string, unknown> {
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
  return cfg as Record<string, unknown>;
}

/** Validate a non-negative safe integer index (**CWE-20 / CWE-681**). */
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

/** Validate a signed safe integer (**CWE-20 / CWE-681**). */
export function validateSafeInt(field: string, value: unknown): number {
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
  return value === 0 ? 0 : value;
}

/** Validate MIDI channel `0..=15`. */
export function validateMidiChannel(channel: unknown): number {
  const ch = validateSafeInt("midi_channel", channel);
  if (ch < 0 || ch > 15) {
    throw new OutOfRangeError("midi_channel", `must be in 0..=15, got ${ch}`);
  }
  return ch;
}

/** Validate MIDI note `0..=127`. */
export function validateMidiNote(note: unknown): number {
  const n = validateSafeInt("midi_note", note);
  if (n < 0 || n > 127) {
    throw new OutOfRangeError("midi_note", `must be in 0..=127, got ${n}`);
  }
  return n;
}

/** Validate that `sampleRateHz` is finite and within `[8000.0, 384000.0]`. */
export function validateSampleRate(sampleRateHz: unknown): number {
  if (typeof sampleRateHz !== "number") {
    throw new InvalidInputError(
      `sample_rate_hz must be a finite number; got ${safeFormatValue(sampleRateHz)}`,
    );
  }
  if (
    !Number.isFinite(sampleRateHz) ||
    sampleRateHz < MIN_SAMPLE_RATE_HZ ||
    sampleRateHz > MAX_SAMPLE_RATE_HZ
  ) {
    throw new InvalidSampleRateError(String(sampleRateHz));
  }
  return sampleRateHz;
}

/**
 * Validate stereo block `Float64Array` buffers before rendering:
 * - Both must be genuine `Float64Array` instances (rejecting prototype-spoofed arrays/views)
 * - Length must be in `1..=MAX_BLOCK_SAMPLES` and equal across L/R
 * - Views must not alias or overlap on the same `ArrayBuffer`
 */
export function validateBlockBuffers(left: Float64Array, right: Float64Array): number {
  if (!isFloat64Array(left)) {
    throw new InvalidInputError(`left buffer must be a Float64Array; got ${safeFormatValue(left)}`);
  }
  if (!isFloat64Array(right)) {
    throw new InvalidInputError(`right buffer must be a Float64Array; got ${safeFormatValue(right)}`);
  }
  if (
    left.length === 0 ||
    left.length > MAX_BLOCK_SAMPLES ||
    left.length !== right.length
  ) {
    throw new InvalidBlockSizeError(
      `left.length=${left.length}, right.length=${right.length}, max=${MAX_BLOCK_SAMPLES}`,
    );
  }
  if (float64BuffersAlias(left, right)) {
    throw new InvalidBlockSizeError("left and right buffers must not alias or overlap");
  }
  return left.length;
}

/** Convert MIDI note `0..=127` plus bounded pitch bend in semitones to frequency in Hz. */
export function midiNoteToHz(note: number, bendSemitones: number): number {
  const validNote = validateMidiNote(note);
  const validBend = validateFinite("bend_semitones", bendSemitones);
  const clampedBend = clampFloat(validBend, -MAX_PITCH_BEND_SEMITONES, MAX_PITCH_BEND_SEMITONES);
  const semitoneOffset = (validNote - 69) + clampedBend;
  const hz = 440.0 * Math.pow(2.0, semitoneOffset / 12.0);
  if (!Number.isFinite(hz)) {
    throw new NonFiniteOutputError();
  }
  return hz;
}

/** Overflow-safe convex linear blend `(1.0 - t) * a + t * b` for `t in [0.0, 1.0]`. */
export function convexMix(a: number, b: number, t: number): number {
  const va = validateFinite("a", a);
  const vb = validateFinite("b", b);
  const vt = validateFinite("t", t);
  const tc = clampFloat(vt, 0.0, 1.0);
  const res = (1.0 - tc) * va + tc * vb;
  if (!Number.isFinite(res)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(res);
}

/** Overflow-safe hyperbolic tangent saturator with subnormal flushing. */
export function safeTanh(x: number): number {
  const vx = validateFinite("x", x);
  if (vx > 20.0) {
    return 1.0;
  }
  if (vx < -20.0) {
    return -1.0;
  }
  return flushDenormalUnchecked(Math.tanh(vx));
}

const U64_MASK = 0xffff_ffff_ffff_ffffn;
const SPLITMIX_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SPLITMIX_MUL1 = 0xbf58_476d_1ce4_e5b9n;
const SPLITMIX_MUL2 = 0x94d0_49bb_1331_11ebn;
const INV_2_53 = 1.0 / 9007199254740992.0;

function normalizeSeedU64(seed: unknown): bigint {
  if (typeof seed === "bigint") {
    if (seed < 0n || seed > U64_MASK) {
      throw new OutOfRangeError("seed", `bigint seed must be in [0, 2^64 - 1]`);
    }
    return seed;
  }
  if (typeof seed === "number") {
    if (!Number.isFinite(seed)) {
      throw new NonFiniteInputError("seed");
    }
    if (!Number.isSafeInteger(seed) || seed < 0) {
      throw new OutOfRangeError("seed", `numeric seed must be a non-negative safe integer, got ${seed}`);
    }
    return BigInt(seed);
  }
  throw new InvalidInputError(`seed must be a bigint or non-negative safe integer; got ${safeFormatValue(seed)}`);
}

/** Deterministic 64-bit SplitMix64 PRNG for repeatable synthesis noise and testing. */
export class SplitMix64 {
  #state: bigint;

  constructor(seed: bigint | number) {
    this.#state = normalizeSeedU64(seed);
  }

  /** Generate the next uniform unsigned 64-bit `bigint`. */
  nextU64(): bigint {
    this.#state = (this.#state + SPLITMIX_GAMMA) & U64_MASK;
    let z = this.#state;
    z = ((z ^ (z >> 30n)) * SPLITMIX_MUL1) & U64_MASK;
    z = ((z ^ (z >> 27n)) * SPLITMIX_MUL2) & U64_MASK;
    return (z ^ (z >> 31n)) & U64_MASK;
  }

  /** Generate a deterministic uniform `number` in `[0.0, 1.0)`. */
  nextUnitF64(): number {
    const bits = Number(this.nextU64() >> 11n);
    return bits * INV_2_53;
  }

  /** Generate a deterministic uniform `number` in `[-1.0, 1.0)`. */
  nextBipolarF64(): number {
    return 2.0 * this.nextUnitF64() - 1.0;
  }
}

// ---------------------------------------------------------------------------
// Warrant contract integer operations (SYN02 / synth-fm-wavetable.warrant)
// ---------------------------------------------------------------------------

/** Warrant contract operation `validate_sample_rate(rate_hz: Nat)`. */
export function warrantValidateSampleRate(rateHz: number): boolean {
  const rate = validateSafeNonNegInt("rate_hz", rateHz);
  if (rate >= 8_000 && rate <= 384_000) {
    return true;
  }
  throw new InvalidSampleRateError(String(rate));
}

/** Warrant contract operation `validate_algorithm(alg: Nat)`. */
export function warrantValidateAlgorithm(alg: number): boolean {
  const id = validateSafeNonNegInt("alg", alg);
  if (id >= 1 && id <= MAX_DX7_ALGORITHMS) {
    return true;
  }
  throw new InvalidAlgorithmError(String(id));
}

/** Warrant contract operation `validate_voice_count(voices: Nat)`. */
export function warrantValidateVoiceCount(voices: number): boolean {
  const v = validateSafeNonNegInt("voices", voices);
  if (v >= 1 && v <= MAX_VOICES) {
    return true;
  }
  throw new InvalidVoiceCountError(String(v));
}

/** Warrant contract operation `validate_block_len(frames: Nat)`. */
export function warrantValidateBlockLen(frames: number): boolean {
  const n = validateSafeNonNegInt("frames", frames);
  if (n >= 1 && n <= MAX_BLOCK_SAMPLES) {
    return true;
  }
  throw new InvalidBlockSizeError(String(n));
}

/** Warrant contract operation `validate_wavetable_dims(num_frames: Nat, frame_len: Nat)`. */
export function warrantValidateWavetableDims(numFrames: number, frameLen: number): boolean {
  const nf = validateSafeNonNegInt("num_frames", numFrames);
  const fl = validateSafeNonNegInt("frame_len", frameLen);
  if (nf >= 1 && nf <= MAX_FRAMES && fl >= MIN_FRAME_LEN && fl <= MAX_FRAME_LEN) {
    return true;
  }
  throw new InvalidWavetableError("wavetable dimensions out of bounds");
}

/** Warrant contract operation `validate_midi_event(ch: Nat, note: Nat, vel_bps: Nat)`. */
export function warrantValidateMidiEvent(ch: number, note: number, velBps: number): boolean {
  const c = validateSafeNonNegInt("ch", ch);
  const n = validateSafeNonNegInt("note", note);
  const v = validateSafeNonNegInt("vel_bps", velBps);
  if (c > 15) {
    throw new OutOfRangeError("midi_channel", `got ${c}`);
  }
  if (n > 127) {
    throw new OutOfRangeError("midi_note", `got ${n}`);
  }
  if (v > 10_000) {
    throw new InvalidParameterError("velocity", `vel_bps ${v} > 10000`);
  }
  return true;
}

/** Warrant contract operation `clamp_feedback(fb_bps: Int) -> Int`. */
export function warrantClampFeedbackBps(fbBps: number): number {
  const fb = validateSafeInt("fb_bps", fbBps);
  if (fb > 10_000) return 10_000;
  if (fb < -10_000) return -10_000;
  return fb;
}

/** Warrant contract operation `clamp_mod_index(idx_bps: Nat) -> Nat`. */
export function warrantClampModIndexBps(idxBps: number): number {
  const idx = validateSafeNonNegInt("idx_bps", idxBps);
  return idx > 160_000 ? 160_000 : idx;
}

/** Warrant contract operation `flush_denormal_scaled(scaled_e30: Nat) -> Nat`. */
export function warrantFlushDenormalScaled(scaledE30: number): number {
  const s = validateSafeNonNegInt("scaled_e30", scaledE30);
  return s < 1 ? 0 : s;
}
