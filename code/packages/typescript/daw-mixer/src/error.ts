/**
 * Validation bounds, error taxonomy, FTZ denormal flushing, and safe numeric
 * narrowing helpers (`DAW02`).
 *
 * Every public constructor, setter, and audio processing entry point in
 * `daw-mixer` routes through these validators so hostile inputs (`NaN`, `±Inf`,
 * subnormals, non-numbers, non-safe integers, zero sample rates/dimensions,
 * oversized capacities, and integer overflows) fail closed before any
 * allocation or buffer mutation occurs.
 *
 * Raw numeric bounds (for example `>= 0.0` or `> 0.0`) are ALWAYS checked
 * BEFORE FTZ (`SUBNORMAL_THRESHOLD = 1.0e-30`) canonicalization so tiny negative
 * subnormals such as `-5e-324` are rejected on non-negative / positive domains
 * instead of silently flushing to `+0.0`.
 */

/** Maximum channels permitted in a single `AudioBlock` (CWE-400). */
export const MAX_CHANNELS = 16;

/** Maximum frames permitted in a single `AudioBlock` or render call (CWE-400). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum supported sample rate in Hertz (CWE-400). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Minimum supported sample rate in Hertz (CWE-369). */
export const MIN_SAMPLE_RATE_HZ = 1.0;

/** Maximum number of buses in a `StudioMixer` (CWE-400). */
export const MAX_BUSES = 32;

/** Maximum number of channel strips in a `StudioMixer` (CWE-400). */
export const MAX_STRIPS = 128;

/** Maximum total aux sends across all strips and buses (CWE-400). */
export const MAX_SENDS = 256;

/** Maximum breakpoints in an `AutomationLane` (CWE-400). */
export const MAX_AUTOMATION_POINTS = 65_536;

/** Maximum automation timestamp in seconds (24 hours, CWE-190 / CWE-400). */
export const MAX_AUTOMATION_SECONDS = 86_400.0;

/** Minimum gain in dBFS accepted by dB setters (CWE-20). */
export const MIN_GAIN_DB = -144.0;

/** Maximum gain in dBFS accepted by dB setters (CWE-20). */
export const MAX_GAIN_DB = 24.0;

/** Minimum linear gain (`0.0` = digital silence, CWE-20). */
export const MIN_GAIN_LINEAR = 0.0;

/** Maximum linear gain (`16.0` ≈ `+24.08 dB`, CWE-20). */
export const MAX_GAIN_LINEAR = 16.0;

/** Maximum lookahead window in seconds for `SafetyLimiter` (CWE-400). */
export const MAX_LOOKAHEAD_SECONDS = 0.02;

/** Minimum release time in seconds for `SafetyLimiter` (CWE-369). */
export const MIN_RELEASE_SECONDS = 0.001;

/** Maximum release time in seconds for `SafetyLimiter` (CWE-400). */
export const MAX_RELEASE_SECONDS = 5.0;

/**
 * Flush-to-zero (FTZ) threshold for `f64` samples (CWE-20).
 *
 * Any finite value with `|x| < SUBNORMAL_THRESHOLD` (including IEEE 754
 * subnormals and `-0.0`) is canonicalized to `+0.0`.
 */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Flush-to-zero (FTZ) threshold for narrowed `f32` samples (CWE-20 / CWE-681). */
export const SUBNORMAL_THRESHOLD_F32 = 1.0e-20;

/** Exact maximum finite IEEE 754 `binary32` (`f32`) magnitude. */
export const F32_MAX = 3.4028234663852886e+38;

/** Signed 16-bit PCM minimum (`-32768`). */
export const I16_MIN = -32_768;

/** Signed 16-bit PCM maximum (`32767`). */
export const I16_MAX = 32_767;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

/** Discriminator tags for `MixerError` variants. */
export type MixerErrorKind =
  | "NonFiniteInput"
  | "OutOfRange"
  | "ZeroDivision"
  | "ZeroDimension"
  | "LimitExceeded"
  | "CheckedOverflow"
  | "DimensionMismatch"
  | "NonMonotonicTime"
  | "CycleDetected"
  | "InvalidRouting"
  | "NonFiniteOutput"
  | "InvalidInput";

/**
 * Safely format an untrusted runtime value for inclusion in error messages.
 *
 * Handles `Symbol`, `Object.create(null)`, and objects with throwing `toString`
 * or `valueOf` implementations without throwing secondary exceptions.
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
 * Safely convert an untrusted value to a display string without throwing on
 * `Symbol`, `null`, `Object.create(null)`, or hostile `toString` objects.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Read an own property from a plain object or record without consulting
 * `Object.prototype` (CWE-1321).
 */
export function readOwnProperty(obj: object, key: string): unknown {
  return Object.prototype.hasOwnProperty.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

/** Base error class for all `daw-mixer` failures (`DAW02`). */
export class MixerError extends Error {
  readonly kind: MixerErrorKind;

  constructor(kind: MixerErrorKind, message: string) {
    const safeKind = safeText(kind) as MixerErrorKind;
    const safeMsg = safeText(message);
    super(safeMsg);
    this.kind = safeKind;
    this.name = "MixerError";
  }
}

/** A floating-point input was non-numeric, `NaN`, `+Infinity`, or `-Infinity` (CWE-20). */
export class NonFiniteInputError extends MixerError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("NonFiniteInput", `non-finite floating-point input for '${safeField}'`);
    this.name = "NonFiniteInputError";
    this.field = safeField;
  }
}

/** A numeric parameter violated its valid domain (CWE-20). */
export class OutOfRangeError extends MixerError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail: string) {
    const safeField = safeText(field);
    const safeDetail = safeText(detail);
    super("OutOfRange", `parameter '${safeField}' out of range: ${safeDetail}`);
    this.name = "OutOfRangeError";
    this.field = safeField;
    this.detail = safeDetail;
  }
}

/** A divisor (sample rate, zero gain in `linearToDb`, etc.) was zero (CWE-369). */
export class ZeroDivisionError extends MixerError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("ZeroDivision", `divisor '${safeField}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = safeField;
  }
}

/** A required non-zero dimension (`channels` or `frames`) was zero (CWE-369 / CWE-20). */
export class ZeroDimensionError extends MixerError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("ZeroDimension", `dimension '${safeField}' must be greater than zero`);
    this.name = "ZeroDimensionError";
    this.field = safeField;
  }
}

/** A bounded resource limit was exceeded (CWE-400). */
export class LimitExceededError extends MixerError {
  readonly limit: string;
  readonly actual: number;
  readonly max: number;

  constructor(limit: string, actual: number, max: number) {
    const safeLimit = safeText(limit);
    super(
      "LimitExceeded",
      `limit '${safeLimit}' exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(max)}`
    );
    this.name = "LimitExceededError";
    this.limit = safeLimit;
    this.actual = actual;
    this.max = max;
  }
}

/** Checked safe-integer arithmetic overflowed (CWE-190). */
export class CheckedOverflowError extends MixerError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("CheckedOverflow", `integer arithmetic overflow in '${safeContext}'`);
    this.name = "CheckedOverflowError";
    this.context = safeContext;
  }
}

/** Buffer dimensions (`channels`, `frames`, `sampleRateHz`, or slice length) did not match. */
export class DimensionMismatchError extends MixerError {
  readonly expected: string;
  readonly actual: string;

  constructor(expected: string, actual: string) {
    const safeExpected = safeText(expected);
    const safeActual = safeText(actual);
    super("DimensionMismatch", `dimension mismatch: expected ${safeExpected}, got ${safeActual}`);
    this.name = "DimensionMismatchError";
    this.expected = safeExpected;
    this.actual = safeActual;
  }
}

/** An automation breakpoint timestamp decreased relative to the previous point (CWE-20). */
export class NonMonotonicTimeError extends MixerError {
  readonly index: number;

  constructor(index: number) {
    super(
      "NonMonotonicTime",
      `automation breakpoint timestamp at index ${safeFormatValue(index)} is non-monotonic`
    );
    this.name = "NonMonotonicTimeError";
    this.index = index;
  }
}

/** Adding a bus parent or aux send would introduce a routing feedback cycle (CWE-674 / CWE-835). */
export class CycleDetectedError extends MixerError {
  readonly source: number;
  readonly target: number;

  constructor(source: number, target: number) {
    super(
      "CycleDetected",
      `bus routing edge ${safeFormatValue(source)} -> ${safeFormatValue(target)} introduces a feedback cycle`
    );
    this.name = "CycleDetectedError";
    this.source = source;
    this.target = target;
  }
}

/** A bus or strip routing target was invalid (for example bus index out of bounds). */
export class InvalidRoutingError extends MixerError {
  readonly detail: string;

  constructor(detail: string) {
    const safeDetail = safeText(detail);
    super("InvalidRouting", `invalid mixer routing: ${safeDetail}`);
    this.name = "InvalidRoutingError";
    this.detail = safeDetail;
  }
}

/** An internal computation produced a non-finite floating-point value (CWE-20). */
export class NonFiniteOutputError extends MixerError {
  constructor() {
    super("NonFiniteOutput", "mixer computation produced non-finite output");
    this.name = "NonFiniteOutputError";
  }
}

/** Structural or type validation failure (non-Float64Array, aliased buffer, invalid enum, etc.). */
export class InvalidInputError extends MixerError {
  constructor(message: string) {
    super("InvalidInput", safeText(message));
    this.name = "InvalidInputError";
  }
}

/**
 * Flush IEEE 754 subnormals, `-0.0`, and tiny denormal tails (`|x| < SUBNORMAL_THRESHOLD`)
 * to canonical `+0.0`. Throws `NonFiniteOutputError` if `x` is non-finite.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(x);
}

/** Canonicalize a finite float by flushing subnormals and `-0.0` to `+0.0`. */
export function flushDenormalUnchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/** Canonicalize a finite `f32` value by flushing subnormals and `-0.0` to `+0.0`. */
export function flushDenormalF32Unchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD_F32) {
    return 0.0;
  }
  return Math.fround(x);
}

/**
 * Validate that `x` is a finite number (`!NaN`, `!±Inf`) WITHOUT FTZ flushing.
 *
 * Callers that enforce domain bounds MUST check raw bounds on the returned
 * number before calling `flushDenormalUnchecked` so `-5e-324` is not silently
 * promoted to `+0.0` before bounds validation.
 */
export function validateRawFinite(field: string, x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteInputError(field);
  }
  return x;
}

/** Validate that `x` is a finite number and flush subnormals / `-0.0` to `+0.0`. */
export function validateFinite(field: string, x: unknown): number {
  return flushDenormalUnchecked(validateRawFinite(field, x));
}

/** Validate that `value` is a boolean (`typeof value === "boolean"`). */
export function validateBoolean(field: string, value: unknown): boolean {
  if (typeof value !== "boolean") {
    throw new InvalidInputError(`${safeText(field)} must be a boolean; got ${safeFormatValue(value)}`);
  }
  return value;
}

/**
 * Validate that `value` is a non-negative safe integer (`Number.isSafeInteger` and `>= 0`).
 *
 * Rejects `NaN`, `±Infinity`, fractional numbers, negative numbers, `> MAX_SAFE_INTEGER`
 * (such as `1e100`), `Symbol`, `bigint`, and objects cleanly.
 */
export function validateSafeNonNegInt(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new NonFiniteInputError(field);
  }
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new OutOfRangeError(
      field,
      `${safeFormatValue(value)} must be a non-negative safe integer`
    );
  }
  return value;
}

/** Validate a sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (CWE-20 / CWE-369 / CWE-400). */
export function validateSampleRate(rateHz: number): number {
  const r = validateRawFinite("sample_rate_hz", rateHz);
  if (r === 0.0) {
    throw new ZeroDivisionError("sample_rate_hz");
  }
  if (r < MIN_SAMPLE_RATE_HZ || r > MAX_SAMPLE_RATE_HZ) {
    throw new OutOfRangeError(
      "sample_rate_hz",
      `${r} not in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`
    );
  }
  return r;
}

/** Validate channel count in `1..=MAX_CHANNELS` (CWE-20 / CWE-369 / CWE-400). */
export function validateChannels(channels: number): number {
  const ch = validateSafeNonNegInt("channels", channels);
  if (ch === 0) {
    throw new ZeroDimensionError("channels");
  }
  if (ch > MAX_CHANNELS) {
    throw new LimitExceededError("MAX_CHANNELS", ch, MAX_CHANNELS);
  }
  return ch;
}

/** Validate frame count in `1..=MAX_BLOCK_FRAMES` (CWE-20 / CWE-369 / CWE-400). */
export function validateFrames(frames: number): number {
  const fr = validateSafeNonNegInt("frames", frames);
  if (fr === 0) {
    throw new ZeroDimensionError("frames");
  }
  if (fr > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", fr, MAX_BLOCK_FRAMES);
  }
  return fr;
}

/** Checked `channels * frames` sample count calculation (CWE-190 / CWE-400). */
export function checkedSampleCount(channels: number, frames: number): number {
  const ch = validateChannels(channels);
  const fr = validateFrames(frames);
  const total = ch * fr;
  if (!Number.isSafeInteger(total)) {
    throw new CheckedOverflowError("channels * frames");
  }
  return total;
}

/**
 * Validate linear gain in `[MIN_GAIN_LINEAR, MAX_GAIN_LINEAR]` (CWE-20).
 *
 * Raw range `[0.0, 16.0]` is checked BEFORE FTZ flushing so `-5e-324` is rejected.
 */
export function validateGainLinear(gain: number): number {
  const raw = validateRawFinite("gain_linear", gain);
  if (raw < MIN_GAIN_LINEAR || raw > MAX_GAIN_LINEAR) {
    throw new OutOfRangeError(
      "gain_linear",
      `${raw} not in [${MIN_GAIN_LINEAR}, ${MAX_GAIN_LINEAR}]`
    );
  }
  return flushDenormalUnchecked(raw);
}

/** Validate gain in dBFS within `[MIN_GAIN_DB, MAX_GAIN_DB]` (CWE-20). */
export function validateGainDb(db: number): number {
  const raw = validateRawFinite("gain_db", db);
  if (raw < MIN_GAIN_DB || raw > MAX_GAIN_DB) {
    throw new OutOfRangeError("gain_db", `${raw} not in [${MIN_GAIN_DB}, ${MAX_GAIN_DB}]`);
  }
  return flushDenormalUnchecked(raw);
}

/** Convert dBFS in `[MIN_GAIN_DB, MAX_GAIN_DB]` to linear amplitude (CWE-20). */
export function dbToLinear(db: number): number {
  const d = validateGainDb(db);
  const lin = Math.pow(10.0, d / 20.0);
  if (!Number.isFinite(lin)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(lin);
}

/** Convert linear amplitude in `(0.0, MAX_GAIN_LINEAR]` to dBFS (CWE-20 / CWE-369). */
export function linearToDb(gain: number): number {
  const g = validateGainLinear(gain);
  if (g === 0.0) {
    throw new ZeroDivisionError("gain_linear");
  }
  const db = 20.0 * Math.log10(g);
  if (!Number.isFinite(db)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(db);
}

/** Validate stereo/multichannel pan in `[-1.0, 1.0]` (CWE-20). */
export function validatePan(pan: number): number {
  const raw = validateRawFinite("pan", pan);
  if (raw < -1.0 || raw > 1.0) {
    throw new OutOfRangeError("pan", `${raw} not in [-1.0, 1.0]`);
  }
  return flushDenormalUnchecked(raw);
}

/** Clamp a finite number into `[lo, hi]`. */
export function clampNumber(x: number, lo: number, hi: number): number {
  const vx = validateRawFinite("value", x);
  const vlo = validateRawFinite("min", lo);
  const vhi = validateRawFinite("max", hi);
  if (vlo > vhi) {
    throw new OutOfRangeError("min", `${vlo} > ${vhi}`);
  }
  if (vx < vlo) return vlo;
  if (vx > vhi) return vhi;
  return vx;
}

/**
 * Safely narrow an `f64` normalized audio sample to `f32` clamped in `[-1.0, 1.0]` (CWE-681).
 *
 * Rejects `NaN` / `±Inf` fail-closed and flushes subnormals / `-0.0` to `+0.0`.
 */
export function f64ToF32Audio(sample: number): number {
  const raw = validateRawFinite("sample", sample);
  const clamped = clampNumber(flushDenormalUnchecked(raw), -1.0, 1.0);
  return flushDenormalF32Unchecked(Math.fround(clamped));
}

/**
 * Safely narrow any finite `f64` to finite `f32` clamped to `[-F32_MAX, F32_MAX]` (CWE-681).
 *
 * Rejects `NaN` / `±Inf` fail-closed, prevents overflow to `Infinity`, and
 * flushes subnormals / `-0.0` to `+0.0`.
 */
export function f64ToF32Finite(sample: number): number {
  const raw = validateRawFinite("sample", sample);
  const clamped = clampNumber(flushDenormalUnchecked(raw), -F32_MAX, F32_MAX);
  return flushDenormalF32Unchecked(Math.fround(clamped));
}

/**
 * Safely narrow a normalized `f64` sample in `[-1.0, 1.0]` to `i16` PCM (CWE-681).
 *
 * Rejects `NaN` / `±Inf` fail-closed, clamps outside `[-1.0, 1.0]` symmetrically,
 * rounds half away from zero within `[I16_MIN, I16_MAX]`, and canonicalizes `-0` to `0`.
 */
export function f64ToI16Pcm(sample: number): number {
  const raw = validateRawFinite("sample", sample);
  const clamped = clampNumber(flushDenormalUnchecked(raw), -1.0, 1.0);
  let scaled: number;
  if (clamped >= 0.0) {
    scaled = clampNumber(Math.round(clamped * 32_767.0), 0, I16_MAX);
  } else {
    // Symmetric half-away-from-zero matching Rust `f64::round()`.
    scaled = clampNumber(-Math.round(-clamped * 32_768.0), I16_MIN, 0);
  }
  return scaled === 0 ? 0 : scaled;
}
