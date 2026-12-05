/**
 * Validation bounds, error taxonomy, and real-time audio numeric hygiene (`IND04`).
 *
 * Every constructor, setter, parser, and synthesis entry point routes through
 * these validators so hostile inputs (`NaN`, `±Inf`, subnormals, `-0.0`, oversized
 * blocks or *Bol* scripts, unstable poles `|p| >= 1`, prototype-spoofed buffers,
 * and over-budget mode counts) fail closed before mutating state or buffers.
 */

import {
  float64BuffersAlias,
  flushDenormalUnchecked,
  isFloat64Array,
  isPlainObject,
} from "./_internal.js";

/** Minimum supported sample rate in Hertz (**CWE-369 / CWE-20**). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Minimum playable or derived modal frequency in Hertz. */
export const MIN_FREQ_HZ = 20.0;

/** Absolute upper fundamental/modal frequency cap in Hertz. */
export const MAX_FREQ_HZ = 20_000.0;

/** Maximum number of coupled modal resonators in a modal bank (**CWE-400**). */
export const MAX_MODES = 32;

/** Maximum number of samples processed per `renderBlock` call (**CWE-400**). */
export const MAX_BLOCK_SAMPLES = 4_096;

/** Maximum input byte length accepted by the *Bol* parser (**CWE-400**). */
export const MAX_BOL_BYTES = 16_384;

/** Maximum parsed *Bol* tokens in a single sequence (**CWE-400**). */
export const MAX_BOL_TOKENS = 2_048;

/** Maximum subdivision count inside a beat or `[...]` tuplet group (**CWE-400 / CWE-369**). */
export const MAX_SUBDIV = 16;

/** Maximum iterative bracket nesting depth in the *Bol* parser (**CWE-674 / CWE-400**). */
export const MAX_GROUP_DEPTH = 4;

/** Minimum *Tala* tempo in beats per minute (**CWE-369**). */
export const MIN_TEMPO_BPM = 20.0;

/** Maximum *Tala* tempo in beats per minute (**CWE-400**). */
export const MAX_TEMPO_BPM = 400.0;

/** Maximum modal decay time constant in seconds. */
export const MAX_DECAY_SECONDS = 30.0;

/** Maximum continuous heel-pressure / *gumki* pitch bend in cents (+/- 2 octaves). */
export const MAX_BEND_CENTS = 2_400.0;

/**
 * Flush-to-zero (FTZ) magnitude threshold (**CWE-20**).
 *
 * Positive validators reject values strictly below `SUBNORMAL_THRESHOLD`
 * (except `0.0` where handled by `ZeroDivisionError`), and stored fields /
 * resonator states canonicalize `|x| < SUBNORMAL_THRESHOLD` and `-0.0` to `+0.0`.
 */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Strict passive modal pole-radius ceiling (`|p| <= MAX_POLE_RADIUS < 1.0`). */
export const MAX_POLE_RADIUS = 0.9999;

/** Strict passive Helmholtz / head coupling ceiling (`|k| <= MAX_COUPLING < 1.0`). */
export const MAX_COUPLING = 0.98;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const MAX_U64 = 0xffff_ffff_ffff_ffffn;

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
 * Safely coerce a diagnostic text argument (`field`, `detail`, `limit`, `message`)
 * to a string, routing non-string hostile values through `safeFormatValue`.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Base closed error class thrown by all `indian-percussion` APIs.
 */
export class PercussionError extends Error {
  readonly variant: string;

  constructor(variant: string, message: string) {
    const safeVariant = safeText(variant);
    const safeMessage = safeText(message);
    super(safeMessage);
    this.name = "PercussionError";
    this.variant = safeVariant;
  }
}

/** A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**). */
export class NonFiniteInputError extends PercussionError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("NON_FINITE", `non-finite floating-point input for '${f}'`);
    this.name = "NonFiniteInputError";
    this.field = f;
  }
}

/** A strictly positive parameter was subnormal (`0 < x < SUBNORMAL_THRESHOLD`) (**CWE-20**). */
export class SubnormalInputError extends PercussionError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super(
      "SUBNORMAL_INPUT",
      `subnormal positive input for '${f}' below ${SUBNORMAL_THRESHOLD}`,
    );
    this.name = "SubnormalInputError";
    this.field = f;
  }
}

/** A divisor (`sampleRateHz`, `tempoBpm`, `decaySeconds`, etc.) was zero (**CWE-369**). */
export class ZeroDivisionError extends PercussionError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIVISION", `divisor '${f}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = f;
  }
}

/** A numeric parameter fell outside its permitted domain (**CWE-20**). */
export class OutOfRangeError extends PercussionError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail: string) {
    const f = safeText(field);
    const d = safeText(detail);
    super("OUT_OF_RANGE", `parameter '${f}' out of range: ${d}`);
    this.name = "OutOfRangeError";
    this.field = f;
    this.detail = d;
  }
}

/** A bounded resource cap (`MAX_MODES`, `MAX_BLOCK_SAMPLES`, `MAX_BOL_BYTES`, etc.) was exceeded (**CWE-400**). */
export class LimitExceededError extends PercussionError {
  readonly limit: string;
  readonly actual: number;
  readonly max: number;

  constructor(limit: string, actual: number, max: number) {
    const l = safeText(limit);
    super(
      "LIMIT_EXCEEDED",
      `limit '${l}' exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(max)}`,
    );
    this.name = "LimitExceededError";
    this.limit = l;
    this.actual = actual;
    this.max = max;
  }
}

/** Deterministic *Bol* notation parser syntax error (**CWE-20**). */
export class BolSyntaxError extends PercussionError {
  readonly position: number;
  readonly detail: string;

  constructor(position: number, detail: string) {
    const d = safeText(detail);
    const isSafePos =
      typeof position === "number" && Number.isSafeInteger(position) && position >= 0;
    const pos = isSafePos ? (position === 0 ? 0 : position) : 0;
    const posText = isSafePos ? String(pos) : safeFormatValue(position);
    super("SYNTAX_ERROR", `bol syntax error at byte ${posText}: ${d}`);
    this.name = "BolSyntaxError";
    this.position = pos;
    this.detail = d;
  }
}

/** Structural configuration invariant failed (**CWE-20**). */
export class InvalidConfigurationError extends PercussionError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("INVALID_CONFIGURATION", `invalid configuration: ${d}`);
    this.name = "InvalidConfigurationError";
    this.detail = d;
  }
}

/** An internal DSP stage produced `NaN` or `±Inf` prior to saturation (**CWE-20**). */
export class NonFiniteOutputError extends PercussionError {
  constructor() {
    super("NON_FINITE_OUTPUT", "percussion DSP stage produced non-finite output");
    this.name = "NonFiniteOutputError";
  }
}

/** An input argument had an invalid runtime type, prototype, or buffer shape (**CWE-20 / CWE-1321**). */
export class InvalidInputError extends PercussionError {
  constructor(message: string) {
    super("INVALID_INPUT", safeText(message));
    this.name = "InvalidInputError";
  }
}

/** Audio buffer views aliased or overlapped in memory (**CWE-119 / CWE-20**). */
export class ShapeMismatchError extends PercussionError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("SHAPE_MISMATCH", `audio buffer shape mismatch: ${d}`);
    this.name = "ShapeMismatchError";
    this.detail = d;
  }
}

/**
 * Flush IEEE 754 subnormals (`|x| < 1.0e-30`) and `-0.0` to `+0.0`.
 * Fails closed with `NonFiniteOutputError` on `NaN`, `±Inf`, or non-numbers.
 */
export function flushDenormal(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(x);
}

/**
 * Reject non-number, `NaN`, and `±Inf` inputs (**CWE-20**).
 */
export function validateFinite(field: string, value: unknown): number {
  const safeField = safeText(field);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `parameter '${safeField}' must be a finite number; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new NonFiniteInputError(safeField);
  }
  return value;
}

/**
 * Validate a strictly positive float in `[min, max]`, rejecting `0.0` / `-0.0` (`ZeroDivisionError`),
 * negative values (`OutOfRangeError`), and positive subnormals `< SUBNORMAL_THRESHOLD` (`SubnormalInputError`).
 *
 * Validates `min`/`max` finiteness and `min <= max`, and checks raw bounds BEFORE FTZ.
 */
export function validatePositiveRangeFinite(
  field: string,
  value: unknown,
  min: number,
  max: number,
): number {
  const safeField = safeText(field);
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${lo}, ${hi}]`);
  }
  const v = validateFinite(safeField, value);
  if (v === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  if (v < 0.0) {
    throw new OutOfRangeError(safeField, `must be positive in [${lo}, ${hi}], got ${v}`);
  }
  if (v < SUBNORMAL_THRESHOLD) {
    throw new SubnormalInputError(safeField);
  }
  if (v < lo || v > hi) {
    throw new OutOfRangeError(safeField, `must be in [${lo}, ${hi}], got ${v}`);
  }
  return flushDenormalUnchecked(v);
}

/**
 * Validate a finite float in `[min, max]`, canonicalizing `-0.0` and subnormals to `+0.0`.
 *
 * Validates `min`/`max` finiteness and `min <= max`, and checks raw `value < min || value > max`
 * BEFORE FTZ canonicalization so `-5e-324` is rejected on `[0.0, hi]`.
 */
export function validateRangeFinite(
  field: string,
  value: unknown,
  min: number,
  max: number,
): number {
  const safeField = safeText(field);
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${lo}, ${hi}]`);
  }
  const v = validateFinite(safeField, value);
  if (v < lo || v > hi) {
    throw new OutOfRangeError(safeField, `must be in [${lo}, ${hi}], got ${v}`);
  }
  const canon = flushDenormalUnchecked(v);
  if (canon < lo || canon > hi) {
    throw new SubnormalInputError(safeField);
  }
  return canon;
}

/**
 * Validate a normalized `[0.0, 1.0]` parameter with FTZ canonicalization.
 */
export function validateUnit(field: string, value: unknown): number {
  return validateRangeFinite(field, value, 0.0, 1.0);
}

/**
 * Validate a non-null plain object configuration container (**CWE-20 / CWE-1321**).
 */
export function validateConfigObject(name: string, cfg: unknown): void {
  const safeName = safeText(name);
  if (!isPlainObject(cfg)) {
    throw new InvalidInputError(
      `${safeName} must be a plain configuration object; got ${safeFormatValue(cfg)}`,
    );
  }
}

/**
 * Validate a boolean flag (**CWE-20**).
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
 * Validate a non-negative safe integer (**CWE-20 / CWE-681**).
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
 * Validate a 64-bit unsigned PRNG seed (`bigint` in `[0n, 2^64-1]` or non-negative safe integer `number`).
 */
export function validateSeed(field: string, value: unknown): bigint {
  const safeField = safeText(field);
  if (typeof value === "bigint") {
    if (value < 0n || value > MAX_U64) {
      throw new OutOfRangeError(
        safeField,
        `seed must be in [0, 2^64 - 1], got ${safeFormatValue(value)}`,
      );
    }
    return value;
  }
  if (typeof value === "number") {
    const n = validateSafeNonNegInt(safeField, value);
    return BigInt(n);
  }
  throw new InvalidInputError(
    `parameter '${safeField}' must be a 64-bit unsigned bigint or safe integer; got ${safeFormatValue(value)}`,
  );
}

/**
 * Validate `sampleRateHz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`.
 */
export function validateSampleRate(sampleRateHz: unknown): number {
  return validatePositiveRangeFinite(
    "sample_rate_hz",
    sampleRateHz,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
  );
}

/**
 * Validate `tempoBpm` in `[MIN_TEMPO_BPM, MAX_TEMPO_BPM]`.
 */
export function validateTempoBpm(tempoBpm: unknown): number {
  return validatePositiveRangeFinite(
    "tempo_bpm",
    tempoBpm,
    MIN_TEMPO_BPM,
    MAX_TEMPO_BPM,
  );
}

/**
 * Compute the upper derived modal frequency ceiling `min(sampleRateHz * 0.45, MAX_FREQ_HZ)`.
 */
export function maxDerivedFreqHz(sampleRateHz: unknown): number {
  const sr = validateSampleRate(sampleRateHz);
  return Math.min(sr * 0.45, MAX_FREQ_HZ);
}

/**
 * Validate an explicit input frequency in `[MIN_FREQ_HZ, min(sr * 0.45, MAX_FREQ_HZ)]`.
 */
export function validateFrequencyHz(
  field: string,
  freqHz: unknown,
  sampleRateHz: unknown,
): number {
  const sr = validateSampleRate(sampleRateHz);
  const upper = Math.min(sr * 0.45, MAX_FREQ_HZ);
  return validatePositiveRangeFinite(field, freqHz, MIN_FREQ_HZ, upper);
}

/**
 * Clamp any derived modal/pitch-bent frequency into `[MIN_FREQ_HZ, min(sr * 0.45, MAX_FREQ_HZ)]`.
 */
export function clampDerivedFreqHz(freqHz: unknown, sampleRateHz: unknown): number {
  const sr = validateSampleRate(sampleRateHz);
  const f = validateFinite("freq_hz", freqHz);
  const upper = Math.max(Math.min(sr * 0.45, MAX_FREQ_HZ), MIN_FREQ_HZ);
  if (f < MIN_FREQ_HZ) return MIN_FREQ_HZ;
  if (f > upper) return upper;
  return f;
}

/**
 * Validate a block buffer length against `MAX_BLOCK_SAMPLES` (**CWE-400**).
 */
export function validateBlockLen(len: unknown): number {
  const n = validateSafeNonNegInt("block_samples", len);
  if (n > MAX_BLOCK_SAMPLES) {
    throw new LimitExceededError("MAX_BLOCK_SAMPLES", n, MAX_BLOCK_SAMPLES);
  }
  return n === 0 ? 0 : n;
}

/**
 * Validate a modal resonator count in `1..=MAX_MODES`.
 */
export function validateModeCount(count: unknown): number {
  const n = validateSafeNonNegInt("mode_count", count);
  if (n === 0) {
    throw new OutOfRangeError("mode_count", "must be >= 1");
  }
  if (n > MAX_MODES) {
    throw new LimitExceededError("MAX_MODES", n, MAX_MODES);
  }
  return n;
}

/**
 * Validate a passive modal pole radius `|p| <= MAX_POLE_RADIUS < 1.0`.
 */
export function validatePoleRadius(field: string, pole: unknown): number {
  const safeField = safeText(field);
  const p = validateFinite(safeField, pole);
  if (Math.abs(p) >= 1.0 || Math.abs(p) > MAX_POLE_RADIUS) {
    throw new OutOfRangeError(
      safeField,
      `pole magnitude must be <= ${MAX_POLE_RADIUS} (< 1.0), got ${p}`,
    );
  }
  return flushDenormalUnchecked(p);
}

/**
 * Validate a passive Helmholtz/head coupling coefficient `|k| <= MAX_COUPLING < 1.0`.
 */
export function validateCoupling(field: string, k: unknown): number {
  const safeField = safeText(field);
  const v = validateFinite(safeField, k);
  if (Math.abs(v) >= 1.0 || Math.abs(v) > MAX_COUPLING) {
    throw new OutOfRangeError(
      safeField,
      `coupling magnitude must be <= ${MAX_COUPLING} (< 1.0), got ${v}`,
    );
  }
  return flushDenormalUnchecked(v);
}

/**
 * Convert cents offset into a frequency multiplier `2^(cents / 1200)`, failing closed on non-finite input.
 */
export function centsToRatio(cents: unknown): number {
  const c = validateRangeFinite("cents", cents, -12_000.0, 12_000.0);
  const ratio = Math.pow(2.0, c / 1_200.0);
  if (!Number.isFinite(ratio)) {
    throw new NonFiniteOutputError();
  }
  return ratio;
}

/**
 * Check finiteness BEFORE applying `Math.tanh` soft saturation so `NaN`/`±Inf` is never
 * silently masked to `±1.0` or `0.0`.
 */
export function safeSoftClip(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  const y = Math.tanh(x);
  if (!Number.isFinite(y)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(y);
}

/**
 * Validate a genuine `Float64Array` output buffer with length `<= maxLen` (default `MAX_BLOCK_SAMPLES`).
 */
export function validateFloat64Buffer(
  buf: unknown,
  maxLen: number = MAX_BLOCK_SAMPLES,
): Float64Array {
  const cap = validateSafeNonNegInt("max_len", maxLen);
  if (!isFloat64Array(buf)) {
    throw new InvalidInputError(
      `output must be a Float64Array; got ${safeFormatValue(buf)}`,
    );
  }
  if (buf.length > cap) {
    throw new LimitExceededError("MAX_BLOCK_SAMPLES", buf.length, cap);
  }
  return buf;
}

/**
 * Validate a pair of genuine `Float64Array` buffers, rejecting aliased or overlapping
 * `ArrayBuffer` views when `a.length > 0 && b.length > 0` (**CWE-119 / CWE-20**).
 */
export function validateFloat64BufferPair(
  a: unknown,
  b: unknown,
  maxLen: number = MAX_BLOCK_SAMPLES,
): readonly [Float64Array, Float64Array] {
  const bufA = validateFloat64Buffer(a, maxLen);
  const bufB = validateFloat64Buffer(b, maxLen);
  if (bufA.length > 0 && bufB.length > 0 && float64BuffersAlias(bufA, bufB)) {
    throw new ShapeMismatchError("Float64Array buffer views must not alias or overlap");
  }
  return Object.freeze([bufA, bufB] as const);
}
