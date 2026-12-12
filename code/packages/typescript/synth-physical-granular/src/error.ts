/**
 * Error taxonomy, CWE-20/190/369/400/674/681/1321/1333 validation guards,
 * and FTZ denormal flushing for `synth-physical-granular` (`SYN03`).
 */

/** Minimum supported sample rate in Hertz (**CWE-369**). */
export const MIN_SAMPLE_RATE_HZ = 1.0;

/** Maximum supported sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Maximum frames processed in a single `processBlock` / `renderBlock` call (**CWE-400**). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum delay-line allocation for string waveguides (**CWE-400**). */
export const MAX_STRING_DELAY_SAMPLES = 384_000;

/** Strict bridge damping magnitude bound `|g| <= 0.999_999 < 1.0` (**CWE-20**). */
export const MAX_BRIDGE_GAIN = 0.999_999;

/** Nyquist safety ratio (`freqHz < 0.495 * sampleRateHz`) (**CWE-20**). */
export const NYQUIST_GUARD_RATIO = 0.495;

/** Maximum portamento / *meend* frequency glide duration in milliseconds (**CWE-20 / CWE-400**). */
export const MAX_GLIDE_MS = 10_000.0;

/** Maximum resonant modes in `ModalResonator` (**CWE-400**). */
export const MAX_MODES = 64;

/** Minimum modal decay time in seconds (**CWE-20 / CWE-369**). */
export const MIN_DECAY_SECONDS = 1.0e-4;

/** Maximum modal decay time in seconds (**CWE-20 / CWE-400**). */
export const MAX_DECAY_SECONDS = 60.0;

/** Maximum modal excitation amplitude magnitude (**CWE-20**). */
export const MAX_MODE_AMPLITUDE = 16.0;

/** Maximum simultaneous active grains in `GranularSynth` (**CWE-400**). */
export const MAX_GRAINS = 128;

/** Maximum mono source buffer length in `GranularSynth` (**CWE-400**). */
export const MAX_SOURCE_SAMPLES = 16_777_216;

/** Minimum grain duration in milliseconds (**CWE-20 / CWE-369**). */
export const MIN_GRAIN_DURATION_MS = 0.1;

/** Maximum grain duration in milliseconds (**CWE-20 / CWE-400**). */
export const MAX_GRAIN_DURATION_MS = 10_000.0;

/** Maximum grain trigger density in grains per second (**CWE-400**). */
export const MAX_GRAIN_DENSITY_HZ = 2_000.0;

/** Minimum grain playback pitch ratio (**CWE-20 / CWE-369**). */
export const MIN_PITCH_RATIO = 0.0625;

/** Maximum grain playback pitch ratio (**CWE-20**). */
export const MAX_PITCH_RATIO = 16.0;

/** Maximum grain pitch spray in semitones (**CWE-20**). */
export const MAX_PITCH_SPRAY_SEMITONES = 24.0;

/** Maximum granular output gain (**CWE-20**). */
export const MAX_GRAIN_GAIN = 4.0;

/** Maximum string pluck excitation amplitude (**CWE-20**). */
export const MAX_PLUCK_AMPLITUDE = 16.0;

/** Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`. */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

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
 * Safely coerce a diagnostic text argument (`field`, `detail`, `limit`, `message`)
 * to a string, routing non-string hostile values through `safeFormatValue`.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/** Base closed error class thrown by all `synth-physical-granular` APIs. */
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

/** A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**). */
export class NonFiniteInputError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("NON_FINITE", `non-finite input (NaN/Inf) for '${f}'`);
    this.name = "NonFiniteInputError";
    this.field = f;
  }
}

/** A scalar parameter fell outside its valid domain (**CWE-20**). */
export class OutOfRangeError extends SynthError {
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

/** A divisor parameter (`sampleRateHz`, `freqHz`, `decaySeconds`, etc.) was zero (**CWE-369**). */
export class ZeroDivisionError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIVISION", `division by zero: '${f}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = f;
  }
}

/** A dimension (`modes`, `source`, `maxGrains`) was zero (**CWE-20 / CWE-369**). */
export class ZeroDimensionError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIMENSION", `dimension '${f}' must be >= 1`);
    this.name = "ZeroDimensionError";
    this.field = f;
  }
}

/** A structural cap (`MAX_MODES`, `MAX_GRAINS`, `MAX_SOURCE_SAMPLES`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**). */
export class LimitExceededError extends SynthError {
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

/** Checked integer arithmetic overflowed (**CWE-190 / CWE-681**). */
export class CheckedOverflowError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("CHECKED_OVERFLOW", `checked integer overflow while sizing '${f}'`);
    this.name = "CheckedOverflowError";
    this.field = f;
  }
}

/** Buffer lengths, types, or aliasing did not match expected invariants. */
export class ShapeMismatchError extends SynthError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("SHAPE_MISMATCH", `buffer or config shape mismatch: ${d}`);
    this.name = "ShapeMismatchError";
    this.detail = d;
  }
}

/** Internal DSP computation produced a non-finite value. */
export class NonFiniteOutputError extends SynthError {
  constructor() {
    super("NON_FINITE_OUTPUT", "internal DSP stage produced a non-finite sample");
    this.name = "NonFiniteOutputError";
  }
}

/** An input argument had an invalid runtime type or structure (**CWE-20**). */
export class InvalidInputError extends SynthError {
  constructor(message: string) {
    super("INVALID_INPUT", safeText(message));
    this.name = "InvalidInputError";
  }
}

/**
 * Flush IEEE-754 subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` to `+0.0`,
 * rejecting non-numbers, `NaN`, and `±Inf` with `NonFiniteOutputError`.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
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
  return value === 0.0 ? 0.0 : value;
}

/**
 * Validate a closed finite range `[min, max]` (**CWE-20**).
 *
 * Validates `min`/`max` finiteness and `min <= max` before comparison, and checks
 * raw bounds BEFORE FTZ canonicalization so negative subnormals such as `-5e-324`
 * are rejected on `[0.0, max]` instead of silently flushing to `+0.0`.
 */
export function validateRange(field: string, value: unknown, min: number, max: number): number {
  const safeField = safeText(field);
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${lo}, ${hi}]`);
  }
  const v = validateFinite(safeField, value);
  if (v < lo || v > hi) {
    throw new OutOfRangeError(safeField, `${v} not in [${lo}, ${hi}]`);
  }
  if (v === 0.0 || Math.abs(v) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return v;
}

/** Validate `sampleRateHz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (**CWE-20 / CWE-369 / CWE-400**). */
export function validateSampleRate(sampleRateHz: unknown): number {
  const rate = validateFinite("sample_rate_hz", sampleRateHz);
  if (rate === 0.0) {
    throw new ZeroDivisionError("sample_rate_hz");
  }
  if (rate < MIN_SAMPLE_RATE_HZ || rate > MAX_SAMPLE_RATE_HZ) {
    throw new OutOfRangeError(
      "sample_rate_hz",
      `${rate} not in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return rate;
}

/** Validate a positive non-zero value inside `[min, max]` (**CWE-20 / CWE-369**). */
export function validatePositiveBounded(
  field: string,
  value: unknown,
  min: number,
  max: number,
): number {
  const safeField = safeText(field);
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi || lo < 0.0) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${lo}, ${hi}]`);
  }
  const v = validateFinite(safeField, value);
  if (v === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  if (v < lo || v > hi) {
    throw new OutOfRangeError(safeField, `${v} not in [${lo}, ${hi}]`);
  }
  if (Math.abs(v) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return v;
}

/** Validate a frequency strictly inside `[minHz, NYQUIST_GUARD_RATIO * sampleRateHz)` (**CWE-20 / CWE-369**). */
export function validateNyquistFreq(
  field: string,
  freqHz: unknown,
  sampleRateHz: unknown,
  minHz: unknown,
): number {
  const safeField = safeText(field);
  const sr = validateSampleRate(sampleRateHz);
  const lo = validateFinite("min_hz", minHz);
  const maxHz = NYQUIST_GUARD_RATIO * sr;
  if (lo < 0.0 || lo >= maxHz) {
    throw new OutOfRangeError(safeField, `invalid min_hz ${lo} for max ${maxHz}`);
  }
  const freq = validateFinite(safeField, freqHz);
  if (freq === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  if (freq < lo || freq >= maxHz) {
    throw new OutOfRangeError(safeField, `${freq} must be in [${lo}, ${maxHz})`);
  }
  return freq;
}

/** Validate bridge damping gain strictly inside `|g| < 1.0` (`[-MAX_BRIDGE_GAIN, MAX_BRIDGE_GAIN]`) (**CWE-20**). */
export function validateBridgeGain(field: string, gain: unknown): number {
  return validateRange(field, gain, -MAX_BRIDGE_GAIN, MAX_BRIDGE_GAIN);
}

/**
 * Convert a non-negative bounded duration in milliseconds to an integer sample count
 * using checked arithmetic (**CWE-190 / CWE-681**).
 */
export function msToSamplesChecked(
  field: string,
  ms: unknown,
  sampleRateHz: unknown,
  maxSamples: unknown,
): number {
  const safeField = safeText(field);
  const durMs = validateFinite(safeField, ms);
  const rate = validateSampleRate(sampleRateHz);
  if (typeof maxSamples !== "number") {
    throw new InvalidInputError(
      `parameter 'max_samples' must be a safe integer; got ${safeFormatValue(maxSamples)}`,
    );
  }
  if (!Number.isFinite(maxSamples)) {
    throw new NonFiniteInputError("max_samples");
  }
  if (!Number.isSafeInteger(maxSamples) || maxSamples < 0) {
    throw new OutOfRangeError(
      "max_samples",
      `must be a non-negative safe integer, got ${maxSamples}`,
    );
  }
  if (durMs < 0.0) {
    throw new OutOfRangeError(safeField, `${durMs} must be >= 0.0`);
  }
  if (durMs === 0.0) {
    return 0;
  }
  const raw = Math.round((durMs * 0.001) * rate);
  if (!Number.isFinite(raw) || !Number.isSafeInteger(raw)) {
    throw new CheckedOverflowError(safeField);
  }
  if (raw > maxSamples) {
    throw new LimitExceededError(safeField, raw, maxSamples);
  }
  return raw === 0 ? 0 : raw;
}
