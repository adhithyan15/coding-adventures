/**
 * Validation bounds, error taxonomy, and real-time audio numeric hygiene (`IND03`).
 *
 * Every constructor, setter, and audio processing entry point routes through
 * these helpers so hostile inputs (`NaN`, `±Inf`, subnormals, `-0.0`, oversized
 * blocks, unstable poles `|p| >= 1`, prototype-spoofed buffers/objects, and
 * over-budget voice/string counts) fail closed before mutating state or buffers.
 */

import {
  float64BuffersAlias,
  flushDenormalUnchecked,
  isGenuineFloat64Array,
  readOwn,
  safeFormatValue,
  safeText,
} from "./_internal.js";

/** Minimum supported sample rate in Hertz (**CWE-369 / CWE-20**). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Minimum playable or derived fundamental frequency in Hertz. */
export const MIN_FREQ_HZ = 20.0;

/** Absolute upper fundamental/modal frequency cap in Hertz. */
export const MAX_FREQ_HZ = 20_000.0;

/** Maximum number of sympathetic *taraf* strings on a Sarangi (**CWE-400**). */
export const MAX_TARAF_STRINGS = 36;

/** Maximum number of simultaneous polyphonic voices on a Harmonium (**CWE-400**). */
export const MAX_VOICES = 32;

/** Maximum number of samples processed per `renderBlock` call (**CWE-400**). */
export const MAX_BLOCK_SAMPLES = 4_096;

/** Maximum number of bandpass resonators in a `FormantBank` (**CWE-400**). */
export const MAX_FORMANTS = 16;

/** Fixed count of main bowed gut strings on a Sarangi (`Baaj`, `Madhyam`, `Kharaj`). */
export const MAX_MAIN_STRINGS = 3;

/** Fixed count of drone coupler stops on a Harmonium. */
export const MAX_DRONE_STOPS = 4;

/** Hard upper bound on any pre-allocated waveguide delay line (**CWE-400**). */
export const MAX_DELAY_SAMPLES = 24_576;

/**
 * Flush-to-zero (FTZ) magnitude threshold (**CWE-20**).
 *
 * Positive validators reject values strictly below `SUBNORMAL_THRESHOLD`, and stored
 * fields / filter states canonicalize `|x| < SUBNORMAL_THRESHOLD` and `-0.0` to `+0.0`.
 */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Strict passive pole-radius upper bound (`|p| < 1`). */
export const MAX_POLE_RADIUS = 0.9999;

/** Strict passive bridge admittance coupling upper bound (`|k| < 1`). */
export const MAX_BRIDGE_COUPLING = 0.98;

/** Maximum continuous *meend* pitch excursion in cents (+/- 2 octaves). */
export const MAX_MEEND_CENTS = 2_400.0;

/** Maximum *gamaka* / *murki* pitch ornament depth in cents. */
export const MAX_ORNAMENT_CENTS = 600.0;

/** Maximum *meend* portamento glide duration in seconds. */
export const MAX_GLIDE_SECONDS = 10.0;

/** Maximum reed-beat detune in cents for Harmonium dual/triple reed banks. */
export const MAX_DETUNE_CENTS = 50.0;

export { safeFormatValue, safeText };

/**
 * Verify that `x` is a genuine `Float64Array` view (rejecting prototype-spoofed
 * objects such as `Object.setPrototypeOf([], Float64Array.prototype)`).
 */
export function isFloat64Array(x: unknown): x is Float64Array {
  return isGenuineFloat64Array(x);
}

/**
 * Base closed error class thrown by `indian-wind-bowed-reed` APIs.
 */
export class InstrumentError extends Error {
  readonly variant: string;

  constructor(variant: string, message: string) {
    const safeVariant = safeText(variant);
    const safeMessage = safeText(message);
    super(safeMessage);
    this.name = "InstrumentError";
    this.variant = safeVariant;
  }
}

/** A floating-point input was `NaN`, `+Inf`, or `-Inf` (**CWE-20**). */
export class NonFiniteInputError extends InstrumentError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("NON_FINITE", `non-finite floating-point input for '${f}'`);
    this.name = "NonFiniteInputError";
    this.field = f;
  }
}

/** A strictly positive parameter was subnormal (`0 < x < SUBNORMAL_THRESHOLD`) (**CWE-20**). */
export class SubnormalInputError extends InstrumentError {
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

/** A divisor (such as `sampleRateHz`) was zero (**CWE-369**). */
export class ZeroDivisionError extends InstrumentError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIVISION", `divisor '${f}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = f;
  }
}

/** A numeric parameter fell outside its permitted domain (**CWE-20**). */
export class OutOfRangeError extends InstrumentError {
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

/** A bounded resource cap (`MAX_TARAF_STRINGS`, `MAX_VOICES`, `MAX_BLOCK_SAMPLES`, `MAX_FORMANTS`, etc.) was exceeded (**CWE-400**). */
export class LimitExceededError extends InstrumentError {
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

/** An indexed slot (e.g. main string or drone stop) was out of bounds (**CWE-20**). */
export class InvalidVoiceIndexError extends InstrumentError {
  readonly index: number;
  readonly max: number;

  constructor(index: number, max: number) {
    super(
      "INVALID_VOICE_INDEX",
      `voice/slot index ${safeFormatValue(index)} out of bounds (max ${safeFormatValue(max)})`,
    );
    this.name = "InvalidVoiceIndexError";
    this.index = index;
    this.max = max;
  }
}

/** Structural configuration invariant failed (**CWE-20**). */
export class InvalidConfigurationError extends InstrumentError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("INVALID_CONFIGURATION", `invalid instrument configuration: ${d}`);
    this.name = "InvalidConfigurationError";
    this.detail = d;
  }
}

/** An internal DSP stage produced `NaN` or `±Inf` prior to saturation (**CWE-20**). */
export class NonFiniteOutputError extends InstrumentError {
  constructor() {
    super("NON_FINITE_OUTPUT", "internal DSP stage produced non-finite output");
    this.name = "NonFiniteOutputError";
  }
}

/** An input argument had an invalid runtime type or structure (**CWE-20**). */
export class InvalidInputError extends InstrumentError {
  constructor(message: string) {
    super("INVALID_INPUT", safeText(message));
    this.name = "InvalidInputError";
  }
}

/** Audio buffer lengths or memory views violated aliasing/shape invariants. */
export class ShapeMismatchError extends InstrumentError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("SHAPE_MISMATCH", `audio buffer shape mismatch: ${d}`);
    this.name = "ShapeMismatchError";
    this.detail = d;
  }
}

/**
 * Flush `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`, failing
 * closed with `NonFiniteOutputError` if `x` is non-finite or not a number.
 */
export function flushDenormal(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(x);
}

/** Reject non-number, `NaN`, and `±Inf` inputs (**CWE-20**). */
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

/** Reject non-finite, `<= 0.0`, and `< SUBNORMAL_THRESHOLD` values in positive validators. */
export function validatePositiveFinite(field: string, value: unknown): number {
  const safeField = safeText(field);
  const v = validateFinite(safeField, value);
  if (v < 0.0) {
    throw new OutOfRangeError(safeField, `must be positive, got ${v}`);
  }
  if (v === 0.0) {
    throw new OutOfRangeError(safeField, "must be strictly positive (got 0.0)");
  }
  if (v < SUBNORMAL_THRESHOLD) {
    throw new SubnormalInputError(safeField);
  }
  return v;
}

/** Validate a strictly positive float within `[min, max]` (checking bounds before FTZ). */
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
  const v = validatePositiveFinite(safeField, value);
  if (v < lo || v > hi) {
    throw new OutOfRangeError(safeField, `must be in [${lo}, ${hi}], got ${v}`);
  }
  return v;
}

/**
 * Validate a finite float within `[min, max]`, checking raw bounds BEFORE FTZ
 * canonicalization of `-0.0` and subnormals (`|x| < 1e-30`) to `+0.0`.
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
 * Validate `sampleRateHz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`, rejecting
 * `0.0` with `ZeroDivisionError` and positive subnormals with `SubnormalInputError`.
 */
export function validateSampleRate(sampleRateHz: unknown): number {
  const rate = validateFinite("sample_rate_hz", sampleRateHz);
  if (rate === 0.0) {
    throw new ZeroDivisionError("sample_rate_hz");
  }
  if (rate > 0.0 && rate < SUBNORMAL_THRESHOLD) {
    throw new SubnormalInputError("sample_rate_hz");
  }
  if (rate < MIN_SAMPLE_RATE_HZ || rate > MAX_SAMPLE_RATE_HZ) {
    throw new OutOfRangeError(
      "sample_rate_hz",
      `must be in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}], got ${rate}`,
    );
  }
  return flushDenormalUnchecked(rate);
}

/** Compute the upper frequency ceiling `(sampleRateHz * 0.45).min(MAX_FREQ_HZ)`. */
export function maxDerivedFreqHz(sampleRateHz: unknown): number {
  const sr = validateSampleRate(sampleRateHz);
  return Math.min(sr * 0.45, MAX_FREQ_HZ);
}

/** Validate an explicit input frequency in `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`. */
export function validateFrequencyHz(
  field: string,
  freqHz: unknown,
  sampleRateHz: unknown,
): number {
  const sr = validateSampleRate(sampleRateHz);
  const upper = Math.min(sr * 0.45, MAX_FREQ_HZ);
  return validatePositiveRangeFinite(safeText(field), freqHz, MIN_FREQ_HZ, upper);
}

/**
 * Clamp a derived instantaneous frequency (after *meend*, *gamaka*, *murki*, or detune)
 * into `[MIN_FREQ_HZ, (sampleRateHz * 0.45).min(MAX_FREQ_HZ)]`.
 */
export function clampDerivedFreqHz(freqHz: unknown, sampleRateHz: unknown): number {
  const sr = validateSampleRate(sampleRateHz);
  const f = validateFinite("freq_hz", freqHz);
  const upper = Math.max(Math.min(sr * 0.45, MAX_FREQ_HZ), MIN_FREQ_HZ);
  return Math.min(upper, Math.max(MIN_FREQ_HZ, f));
}

/** Validate a block output buffer length against `MAX_BLOCK_SAMPLES` (**CWE-400**). */
export function validateBlockLen(len: unknown): number {
  if (typeof len !== "number") {
    throw new InvalidInputError(`block length must be a safe integer; got ${safeFormatValue(len)}`);
  }
  if (!Number.isFinite(len)) {
    throw new NonFiniteInputError("block_len");
  }
  if (!Number.isSafeInteger(len) || len < 0) {
    throw new OutOfRangeError("block_len", `must be a non-negative safe integer, got ${len}`);
  }
  if (len > MAX_BLOCK_SAMPLES) {
    throw new LimitExceededError("MAX_BLOCK_SAMPLES", len, MAX_BLOCK_SAMPLES);
  }
  return len === 0 ? 0 : len;
}

/**
 * Validate a mono `Float64Array` render target buffer (`<= MAX_BLOCK_SAMPLES`).
 */
export function validateOutputBuffer(output: unknown): Float64Array {
  if (!isGenuineFloat64Array(output)) {
    throw new InvalidInputError(
      `output must be a genuine Float64Array; got ${safeFormatValue(output)}`,
    );
  }
  validateBlockLen(output.length);
  return output;
}

/**
 * Validate a slice of genuine `Float64Array` buffers, rejecting prototype-spoofed
 * arrays, oversized blocks (`> MAX_BLOCK_SAMPLES`), and aliased/overlapping
 * `ArrayBuffer` views when `frames > 0`.
 */
export function validateAudioBlockNoAlias(buffers: unknown): readonly Float64Array[] {
  if (!Array.isArray(buffers)) {
    throw new InvalidInputError(
      `buffers must be an array of Float64Array; got ${safeFormatValue(buffers)}`,
    );
  }
  for (let i = 0; i < buffers.length; i++) {
    const ch = readOwn(buffers, String(i));
    if (!isGenuineFloat64Array(ch)) {
      throw new InvalidInputError(
        `buffer ${i} must be a genuine Float64Array; got ${safeFormatValue(ch)}`,
      );
    }
    validateBlockLen(ch.length);
  }
  const typed = buffers as readonly Float64Array[];
  for (let i = 0; i < typed.length; i++) {
    const a = typed[i];
    if (a.length === 0) {
      continue;
    }
    for (let j = i + 1; j < typed.length; j++) {
      const b = typed[j];
      if (b.length > 0 && float64BuffersAlias(a, b)) {
        throw new ShapeMismatchError(`buffer ${i} and buffer ${j} must not alias or overlap`);
      }
    }
  }
  return typed;
}

/** Validate a passive filter pole magnitude `|p| <= MAX_POLE_RADIUS < 1.0`. */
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

/** Validate a passive bridge admittance coupling `|k| <= MAX_BRIDGE_COUPLING < 1.0`. */
export function validateBridgeCoupling(field: string, k: unknown): number {
  const safeField = safeText(field);
  const v = validateFinite(safeField, k);
  if (Math.abs(v) >= 1.0 || Math.abs(v) > MAX_BRIDGE_COUPLING) {
    throw new OutOfRangeError(
      safeField,
      `bridge coupling magnitude must be <= ${MAX_BRIDGE_COUPLING} (< 1.0), got ${v}`,
    );
  }
  return flushDenormalUnchecked(v);
}

/** Convert cents offset into a frequency multiplier `2^(cents / 1200)`, failing closed on non-finite input. */
export function centsToRatio(cents: unknown): number {
  const c = validateRangeFinite("cents", cents, -12_000.0, 12_000.0);
  const ratio = Math.pow(2.0, c / 1_200.0);
  if (!Number.isFinite(ratio)) {
    throw new NonFiniteOutputError();
  }
  return ratio;
}

/**
 * Check finiteness BEFORE applying `Math.tanh` soft saturation so `NaN`/`±Inf` is
 * never silently masked to `±1.0` or `0.0`.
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
