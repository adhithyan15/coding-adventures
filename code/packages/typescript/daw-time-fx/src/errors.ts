/**
 * Error taxonomy, CWE-20/190/369/400/674/681/1321/1333 guards, FTZ denormal
 * flushing, overflow-safe interpolation and mixing, and staged transactional
 * ring-delay lines for `daw-time-fx` (DAW06).
 *
 * Literate Design Notes:
 * 1. Every configuration scalar and audio sample passes explicit `Number.isFinite`
 *    and raw domain bounds checks *before* any Flush-to-Zero (FTZ) canonicalization.
 *    Otherwise a negative subnormal such as `-5e-324` would be flushed to `+0.0`
 *    and silently pass `[0.0, max]` or positive-domain checks.
 * 2. Planar channel buffers must be arrays of distinct `Float64Array` views.
 *    Aliasing between channels (or between separate input and output buffers) is
 *    rejected upfront when `frames > 0` so in-place and out-of-place processing
 *    match Rust's `&mut [f64]` exclusivity guarantee.
 * 3. Every `processBlock` call stages delay-line writes in `StagedDelayView` and
 *    output samples in scratch `Float64Array`s before committing atomically,
 *    preserving byte-for-byte state and buffer integrity on any mid-block error.
 */

// ─────────────────────────── Security & DSP Bounds ───────────────────────────

/** Minimum supported sample rate in Hertz (CWE-369). */
export const MIN_SAMPLE_RATE_HZ = 1.0;

/** Maximum supported sample rate in Hertz (CWE-400). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Maximum supported audio channels per processor (CWE-400). */
export const MAX_CHANNELS = 16;

/** Maximum frames processed in a single `processBlock` call (CWE-400). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum tape delay duration in seconds (CWE-400). */
export const MAX_DELAY_SECONDS = 10.0;

/** Maximum feedback magnitude (`|g| <= 0.995`) ensuring BIBO stability & decay (CWE-20). */
export const MAX_FEEDBACK = 0.995;

/** Maximum number of chorus voices (CWE-400). */
export const MAX_VOICES = 8;

/** Maximum number of cascaded 1st-order all-pass stages in `Phaser` (CWE-400). */
export const MAX_STAGES = 16;

/** Fixed number of channels in the unitary FDN reverb tank (CWE-400). */
export const FDN_CHANNELS = 8;

/** Nyquist safety ratio (`freqHz < 0.495 * sampleRateHz`) (CWE-20). */
export const NYQUIST_GUARD_RATIO = 0.495;

/** Maximum LFO modulation rate in Hertz (CWE-20). */
export const MAX_LFO_RATE_HZ = 20.0;

/** Maximum delay modulation depth in milliseconds (CWE-400). */
export const MAX_MOD_DEPTH_MS = 50.0;

/** Maximum base delay in milliseconds for `Chorus` (CWE-400). */
export const MAX_CHORUS_BASE_DELAY_MS = 50.0;

/** Maximum center delay in milliseconds for `ThroughZeroFlanger` (CWE-400). */
export const MAX_FLANGER_DELAY_MS = 50.0;

/** Minimum FDN RT60 decay time in seconds (CWE-20 / CWE-369). */
export const MIN_RT60_SECONDS = 0.05;

/** Maximum FDN RT60 decay time in seconds (CWE-20 / CWE-400). */
export const MAX_RT60_SECONDS = 30.0;

/** Minimum FDN room size multiplier (CWE-20). */
export const MIN_ROOM_SIZE = 0.1;

/** Maximum FDN room size multiplier (CWE-400). */
export const MAX_ROOM_SIZE = 2.0;

/** Maximum FDN pre-delay in milliseconds (CWE-400). */
export const MAX_PRE_DELAY_MS = 250.0;

/** Maximum tape saturation drive parameter (CWE-20). */
export const MAX_DRIVE = 10.0;

/** Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`. */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Full circle in radians (`2 * pi`). */
export const TAU = 2.0 * Math.PI;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

// ─────────────────────────── Error Taxonomy ───────────────────────────

/** Closed error code union matching `daw-time-fx.warrant`. */
export type TimeFxErrorCode =
  | "NON_FINITE"
  | "OUT_OF_RANGE"
  | "ZERO_DIVISION"
  | "ZERO_DIMENSION"
  | "LIMIT_EXCEEDED"
  | "CHECKED_OVERFLOW"
  | "SHAPE_MISMATCH"
  | "NON_FINITE_OUTPUT";

/** Base error class for all `daw-time-fx` validation and DSP failures. */
export class TimeFxError extends Error {
  readonly code: TimeFxErrorCode;

  constructor(code: TimeFxErrorCode, message: string) {
    super(safeText(message));
    this.name = "TimeFxError";
    this.code = code;
  }
}

/** A floating-point input (`NaN`, `±Inf`, or non-numeric value) was non-finite (CWE-20). */
export class NonFiniteInputError extends TimeFxError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("NON_FINITE", `non-finite input (NaN/Inf) for '${safeField}'`);
    this.name = "NonFiniteInputError";
    this.field = safeField;
  }
}

/** A scalar parameter fell outside its valid domain (CWE-20). */
export class OutOfRangeError extends TimeFxError {
  readonly field: string;
  readonly detail: string;

  constructor(field: string, detail: string) {
    const safeField = safeText(field);
    const safeDetail = safeText(detail);
    super("OUT_OF_RANGE", `parameter '${safeField}' out of range: ${safeDetail}`);
    this.name = "OutOfRangeError";
    this.field = safeField;
    this.detail = safeDetail;
  }
}

/** A divisor parameter (`sampleRateHz`, `rt60Seconds`, `freqHz`) was zero (CWE-369). */
export class ZeroDivisionError extends TimeFxError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("ZERO_DIVISION", `division by zero: '${safeField}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = safeField;
  }
}

/** A dimension (`channels`, `voices`, `stages`) was zero (CWE-20 / CWE-369). */
export class ZeroDimensionError extends TimeFxError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("ZERO_DIMENSION", `dimension '${safeField}' must be >= 1`);
    this.name = "ZeroDimensionError";
    this.field = safeField;
  }
}

/** A structural cap (`MAX_CHANNELS`, `MAX_VOICES`, `MAX_STAGES`, `MAX_BLOCK_FRAMES`) was exceeded (CWE-400). */
export class LimitExceededError extends TimeFxError {
  readonly limit: string;
  readonly actual: number;
  readonly max: number;

  constructor(limit: string, actual: number, max: number) {
    const safeLimit = safeText(limit);
    super(
      "LIMIT_EXCEEDED",
      `limit '${safeLimit}' exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(max)}`
    );
    this.name = "LimitExceededError";
    this.limit = safeLimit;
    this.actual = actual;
    this.max = max;
  }
}

/** Checked integer arithmetic overflowed safe integer bounds (CWE-190 / CWE-681). */
export class CheckedOverflowError extends TimeFxError {
  readonly field: string;

  constructor(field: string) {
    const safeField = safeText(field);
    super("CHECKED_OVERFLOW", `checked integer overflow while sizing '${safeField}'`);
    this.name = "CheckedOverflowError";
    this.field = safeField;
  }
}

/** Audio buffer types, channel counts, frame lengths, aliasing, or config shapes did not match. */
export class ShapeMismatchError extends TimeFxError {
  readonly detail: string;

  constructor(detail: string) {
    const safeDetail = safeText(detail);
    super("SHAPE_MISMATCH", `buffer or config shape mismatch: ${safeDetail}`);
    this.name = "ShapeMismatchError";
    this.detail = safeDetail;
  }
}

/** Internal DSP computation produced a non-finite sample. */
export class NonFiniteOutputError extends TimeFxError {
  constructor() {
    super("NON_FINITE_OUTPUT", "internal DSP stage produced a non-finite sample");
    this.name = "NonFiniteOutputError";
  }
}

// ─────────────────────────── Safe Formatting & Validation ───────────────────────────

/**
 * Safely coerces an arbitrary value to a string without throwing on `Symbol`,
 * `null`, `Object.create(null)`, or hostile `toString()` objects.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Safely formats arbitrary hostile values (`Symbol`, `Object.create(null)`,
 * throwing `toString`, oversized strings) for error messages without throwing.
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
 * Flushes IEEE-754 subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` to `+0.0`,
 * rejecting `NaN` and `±Inf` with `NonFiniteOutputError`.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  if (Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Validates that `value` is a finite `number` (CWE-20).
 * Hostile types (`Symbol`, `null`, `undefined`, objects) fail closed cleanly.
 */
export function validateFinite(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new NonFiniteInputError(field);
  }
  return value;
}

/**
 * Validates a closed finite range `[min, max]` on the raw value *before* FTZ (CWE-20).
 * Ensures values like `-5e-324` are rejected on `[0.0, max]` rather than flushed to `+0.0`.
 */
export function validateRange(field: string, value: unknown, min: number, max: number): number {
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi) {
    throw new OutOfRangeError(field, `invalid range [${lo}, ${hi}]`);
  }
  const num = validateFinite(field, value);
  if (num < lo || num > hi) {
    throw new OutOfRangeError(field, `${num} not in [${lo}, ${hi}]`);
  }
  return num;
}

/** Validates `sampleRateHz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (CWE-20 / CWE-369 / CWE-400). */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validateFinite("sampleRateHz", sampleRateHz);
  if (sr === 0.0) {
    throw new ZeroDivisionError("sampleRateHz");
  }
  if (sr < MIN_SAMPLE_RATE_HZ || sr > MAX_SAMPLE_RATE_HZ) {
    throw new OutOfRangeError(
      "sampleRateHz",
      `${sr} not in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`
    );
  }
  return sr;
}

/**
 * Validates a positive integer dimension (`channels`, `voices`, `stages`) in `1..=max`
 * using `Number.isSafeInteger` before bounds checks (CWE-20 / CWE-369 / CWE-400 / CWE-681).
 */
export function validateBoundedIntDimension(
  field: string,
  value: unknown,
  limitName: string,
  max: number
): number {
  const maxDim = validateFinite("max", max);
  if (!Number.isSafeInteger(maxDim) || maxDim < 1) {
    throw new OutOfRangeError(field, `invalid max bound ${safeFormatValue(maxDim)}`);
  }
  const num = validateFinite(field, value);
  if (!Number.isSafeInteger(num) || num < 0) {
    throw new OutOfRangeError(field, `${safeFormatValue(num)} must be a non-negative safe integer`);
  }
  if (num === 0) {
    throw new ZeroDimensionError(field);
  }
  if (num > maxDim) {
    throw new LimitExceededError(limitName, num, maxDim);
  }
  return num;
}

/** Validates channel count in `1..=MAX_CHANNELS` (CWE-20 / CWE-400). */
export function validateChannels(channels: unknown): number {
  return validateBoundedIntDimension("channels", channels, "MAX_CHANNELS", MAX_CHANNELS);
}

/** Validates feedback `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`) (CWE-20). */
export function validateFeedback(field: string, feedback: unknown): number {
  return validateRange(field, feedback, -MAX_FEEDBACK, MAX_FEEDBACK);
}

/**
 * Validates a cutoff/filter frequency strictly inside
 * `[max(1e-4, 1e-6 * sampleRateHz), NYQUIST_GUARD_RATIO * sampleRateHz)` (CWE-20 / CWE-369).
 */
export function validateNyquistFreq(
  field: string,
  freqHz: unknown,
  sampleRateHz: number
): number {
  const sr = validateSampleRate(sampleRateHz);
  const hz = validateFinite(field, freqHz);
  if (hz === 0.0) {
    throw new ZeroDivisionError(field);
  }
  const minHz = Math.max(1.0e-4, 1.0e-6 * sr);
  const maxHz = NYQUIST_GUARD_RATIO * sr;
  if (hz < minHz || hz >= maxHz) {
    throw new OutOfRangeError(field, `${hz} must be in [${minHz}, ${maxHz})`);
  }
  return hz;
}

/** Validates a positive non-zero value inside `[min, max]` (`min > 0`) before FTZ (CWE-369). */
export function validatePositiveBounded(
  field: string,
  value: unknown,
  min: number,
  max: number
): number {
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo <= 0.0 || lo > hi) {
    throw new OutOfRangeError(field, `invalid positive bounds [${lo}, ${hi}]`);
  }
  const num = validateFinite(field, value);
  if (num === 0.0) {
    throw new ZeroDivisionError(field);
  }
  if (num < lo || num > hi) {
    throw new OutOfRangeError(field, `${num} not in [${lo}, ${hi}]`);
  }
  return num;
}

/**
 * Converts a bounded duration in seconds to an integer sample count using checked
 * floating-point and safe-integer bounds (CWE-190 / CWE-681).
 */
export function secondsToSamplesChecked(
  field: string,
  seconds: unknown,
  sampleRateHz: unknown
): number {
  const sec = validateFinite(field, seconds);
  const sr = validateSampleRate(sampleRateHz);
  if (sec < 0.0) {
    throw new OutOfRangeError(field, `${sec} must be >= 0.0`);
  }
  const raw = Math.ceil(sec * sr);
  if (!Number.isFinite(raw) || !Number.isSafeInteger(raw)) {
    throw new CheckedOverflowError(field);
  }
  const maxAllowed = Math.ceil(MAX_DELAY_SECONDS * MAX_SAMPLE_RATE_HZ);
  if (raw > maxAllowed) {
    throw new LimitExceededError("MAX_DELAY_SAMPLES", raw, maxAllowed);
  }
  return raw;
}

/**
 * Validates that an optional configuration object is either `undefined` or a plain
 * non-null, non-array, non-typed-array object.
 */
export function assertOptionalConfigObject(config: unknown, name: string): void {
  if (config === undefined) {
    return;
  }
  if (
    config === null ||
    typeof config !== "object" ||
    Array.isArray(config) ||
    ArrayBuffer.isView(config)
  ) {
    throw new ShapeMismatchError(`${safeText(name)} must be a configuration object`);
  }
}

/**
 * Reads an own property from an optional plain object without consulting prototype
 * chains (`CWE-1321`), falling back to `fallback` if absent or `undefined`.
 */
export function readOwnProp<T>(
  obj: object | undefined,
  key: string,
  fallback: T
): unknown {
  if (obj === undefined || !Object.prototype.hasOwnProperty.call(obj, key)) {
    return fallback;
  }
  const val = (obj as Record<string, unknown>)[key];
  return val === undefined ? fallback : val;
}

/** Checks whether two `Float64Array` views overlap in memory when `byteLength > 0`. */
function buffersOverlap(a: Float64Array, b: Float64Array): boolean {
  if (a.byteLength === 0 || b.byteLength === 0) {
    return false;
  }
  if (a === b) {
    return true;
  }
  if (a.buffer !== b.buffer) {
    return false;
  }
  const aEnd = a.byteOffset + a.byteLength;
  const bEnd = b.byteOffset + b.byteLength;
  return a.byteOffset < bEnd && b.byteOffset < aEnd;
}

/** Validates a planar array of `Float64Array` channel buffers and returns the frame count. */
function validatePlanarFloat64List(
  channels: unknown,
  expectedChannels: number,
  label: string
): number {
  const safeLabel = safeText(label);
  if (!Array.isArray(channels)) {
    throw new ShapeMismatchError(`${safeLabel} must be an array of Float64Array channels`);
  }
  if (channels.length !== expectedChannels) {
    throw new ShapeMismatchError(
      `${safeLabel}: expected ${expectedChannels} channels, got ${channels.length}`
    );
  }

  let frames = -1;
  for (let i = 0; i < expectedChannels; i++) {
    const ch: unknown = channels[i];
    if (!ArrayBuffer.isView(ch) || !(ch instanceof Float64Array)) {
      throw new ShapeMismatchError(
        `${safeLabel}[${i}] must be a Float64Array; got ${safeFormatValue(ch)}`
      );
    }
    const len = ch.length;
    if (!Number.isSafeInteger(len) || len < 0) {
      throw new ShapeMismatchError(`${safeLabel}[${i}] has invalid length ${safeFormatValue(len)}`);
    }
    if (i === 0) {
      frames = len;
      if (frames > MAX_BLOCK_FRAMES) {
        throw new LimitExceededError("MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES);
      }
    } else if (len !== frames) {
      throw new ShapeMismatchError(
        `${safeLabel} channel ${i} has ${len} frames, expected ${frames}`
      );
    }
  }

  if (frames > 0) {
    for (let i = 0; i < expectedChannels; i++) {
      const a = channels[i] as Float64Array;
      for (let j = i + 1; j < expectedChannels; j++) {
        const b = channels[j] as Float64Array;
        if (buffersOverlap(a, b)) {
          throw new ShapeMismatchError(
            `${safeLabel} channels ${i} and ${j} alias overlapping Float64Array memory`
          );
        }
      }
    }
  }

  return frames;
}

/**
 * Validates planar `Float64Array[]` buffers upfront so `processBlock` fails
 * atomically without mutating processor state or caller buffers (CWE-20 / CWE-400).
 *
 * When `output` is provided, verifies out-of-place `output` shapes and rejects any
 * channel-to-channel or input-to-output aliasing when `frames > 0`.
 */
export function validateChannelBuffers(
  channels: unknown,
  expectedChannels: number,
  output?: unknown
): number {
  const chCount = validateChannels(expectedChannels);
  const frames = validatePlanarFloat64List(channels, chCount, "channels");
  const inputArr = channels as readonly Float64Array[];

  if (output !== undefined) {
    const outFrames = validatePlanarFloat64List(output, chCount, "output");
    if (outFrames !== frames) {
      throw new ShapeMismatchError(
        `output frame count ${outFrames} does not match input frame count ${frames}`
      );
    }
    if (frames > 0) {
      const outputArr = output as readonly Float64Array[];
      for (let i = 0; i < chCount; i++) {
        for (let j = 0; j < chCount; j++) {
          if (buffersOverlap(inputArr[i], outputArr[j])) {
            throw new ShapeMismatchError(
              `input channel ${i} and output channel ${j} alias overlapping Float64Array memory`
            );
          }
        }
      }
    }
  }

  for (let c = 0; c < chCount; c++) {
    const ch = inputArr[c];
    for (let f = 0; f < frames; f++) {
      if (!Number.isFinite(ch[f])) {
        throw new NonFiniteInputError("sample");
      }
    }
  }

  return frames;
}

// ─────────────────────────── Overflow-Safe Math & DSP Helpers ───────────────────────────

/**
 * Overflow-safe convex combination `(1.0 - t) * a + t * b` for `t in [0.0, 1.0]` (CWE-681).
 *
 * Guarantees finite FTZ-clean output for all finite `a, b` (including `±Number.MAX_VALUE`).
 */
export function convexMix(a: number, b: number, t: number): number {
  if (
    typeof a !== "number" ||
    !Number.isFinite(a) ||
    typeof b !== "number" ||
    !Number.isFinite(b) ||
    typeof t !== "number" ||
    !Number.isFinite(t)
  ) {
    throw new NonFiniteOutputError();
  }
  if (t <= 0.0) {
    return flushDenormal(a);
  }
  if (t >= 1.0) {
    return flushDenormal(b);
  }
  const maxAbs = Math.max(Math.abs(a), Math.abs(b));
  let mixed: number;
  if (maxAbs > 1.0e300) {
    const half = (1.0 - t) * (a * 0.5) + t * (b * 0.5);
    const limit = Number.MAX_VALUE * 0.5;
    if (half >= limit) {
      mixed = Number.MAX_VALUE;
    } else if (half <= -limit) {
      mixed = -Number.MAX_VALUE;
    } else {
      mixed = half * 2.0;
    }
  } else {
    mixed = (1.0 - t) * a + t * b;
  }
  return flushDenormal(mixed);
}

/**
 * 4-point cubic Hermite interpolation over `[ym1, y0, y1, y2]` at fractional `t in [0.0, 1.0]`.
 *
 * Pre-scales by `0.25` when `max(|ym1|, |y0|, |y1|, |y2|) > 1.0e290` and clamps upon
 * rescaling so extreme finite inputs never overflow to `NaN` or `±Inf` (CWE-681).
 */
export function hermiteInterp(
  ym1: number,
  y0: number,
  y1: number,
  y2: number,
  t: number
): number {
  if (
    typeof ym1 !== "number" ||
    !Number.isFinite(ym1) ||
    typeof y0 !== "number" ||
    !Number.isFinite(y0) ||
    typeof y1 !== "number" ||
    !Number.isFinite(y1) ||
    typeof y2 !== "number" ||
    !Number.isFinite(y2) ||
    typeof t !== "number" ||
    !Number.isFinite(t)
  ) {
    throw new NonFiniteOutputError();
  }
  if (t < 0.0 || t > 1.0) {
    throw new OutOfRangeError("t", `${t} not in [0, 1]`);
  }
  const oneMinusT = 1.0 - t;
  const t2 = t * t;
  const t3 = t2 * t;
  const wM1 = -0.5 * t * oneMinusT * oneMinusT;
  const w0 = 1.0 - 2.5 * t2 + 1.5 * t3;
  const w1 = 0.5 * t + 2.0 * t2 - 1.5 * t3;
  const w2 = -0.5 * t2 * oneMinusT;

  const maxAbs = Math.max(Math.abs(ym1), Math.abs(y0), Math.abs(y1), Math.abs(y2));
  let val: number;
  if (maxAbs > 1.0e290) {
    const scaled =
      wM1 * (ym1 * 0.25) + w0 * (y0 * 0.25) + w1 * (y1 * 0.25) + w2 * (y2 * 0.25);
    const maxScaled = Number.MAX_VALUE * 0.25;
    if (scaled >= maxScaled) {
      val = Number.MAX_VALUE;
    } else if (scaled <= -maxScaled) {
      val = -Number.MAX_VALUE;
    } else {
      val = scaled * 4.0;
    }
  } else {
    val = wM1 * ym1 + w0 * y0 + w1 * y1 + w2 * y2;
  }
  return flushDenormal(val);
}

/** Computes 1-pole lowpass feedback pole `alpha = exp(-2 * pi * cutoffHz / sampleRateHz)`. */
export function lowpassPole(cutoffHz: number, sampleRateHz: number): number {
  const sr = validateSampleRate(sampleRateHz);
  const fc = validateFinite("cutoffHz", cutoffHz);
  if (fc < 0.0 || fc > NYQUIST_GUARD_RATIO * sr) {
    throw new OutOfRangeError("cutoffHz", `${fc} not in [0, ${NYQUIST_GUARD_RATIO * sr}]`);
  }
  return Math.exp((-TAU * fc) / sr);
}

/** Advances LFO phase in `[0, TAU)` without unbounded growth. */
export function advancePhase(phase: number, rateHz: number, sampleRateHz: number): number {
  const p = validateFinite("phase", phase);
  const rate = validateRange("rateHz", rateHz, 0.0, MAX_LFO_RATE_HZ);
  const sr = validateSampleRate(sampleRateHz);
  if (rate === 0.0) {
    if (p >= 0.0 && p < TAU) {
      return p;
    }
    let wrapped = p % TAU;
    if (wrapped < 0.0) {
      wrapped += TAU;
    }
    if (wrapped >= TAU || Object.is(wrapped, -0.0)) {
      wrapped = 0.0;
    }
    return wrapped;
  }
  const inc = (TAU * rate) / sr;
  let next = p + inc;
  if (next >= TAU || next < 0.0) {
    next = next % TAU;
    if (next < 0.0) {
      next += TAU;
    }
    if (next >= TAU || Object.is(next, -0.0)) {
      next = 0.0;
    }
  }
  return next;
}

/** Clamps a finite number into `[min, max]`. */
export function clampScalar(x: number, min: number, max: number): number {
  const val = validateFinite("x", x);
  const lo = validateFinite("min", min);
  const hi = validateFinite("max", max);
  if (lo > hi) {
    throw new OutOfRangeError("min", `invalid clamp bounds [${lo}, ${hi}]`);
  }
  if (val < lo) return lo;
  if (val > hi) return hi;
  return val;
}

/**
 * Clamps `+Infinity` energy overflow to `Number.MAX_VALUE` and flushes sub-FTZ totals
 * (`< SUBNORMAL_THRESHOLD` or `-0.0`) to `+0.0`, rejecting `NaN`, `-Infinity`, `< 0`,
 * and non-numeric inputs.
 */
export function finalizeEnergySq(total: number): number {
  if (
    typeof total !== "number" ||
    Number.isNaN(total) ||
    total === Number.NEGATIVE_INFINITY
  ) {
    throw new NonFiniteInputError("total");
  }
  if (total === Number.POSITIVE_INFINITY) {
    return Number.MAX_VALUE;
  }
  if (total < 0.0) {
    throw new OutOfRangeError("total", `${total} must be >= 0.0`);
  }
  if (total < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return total;
}

// ─────────────────────────── Staged Ring-Buffer Delay Line ───────────────────────────

const ringReaderMap = new WeakMap<RingDelayLine, (back: number) => number>();
const stagedBufMap = new WeakMap<StagedDelayView, Float64Array>();

/** Fixed-capacity ring-buffer delay line supporting non-mutating staged block reads. */
export class RingDelayLine {
  readonly #buf: Float64Array;
  #writeIdx: number;
  readonly #maxDelaySamples: number;

  constructor(maxDelaySamples: number) {
    if (!Number.isSafeInteger(maxDelaySamples) || maxDelaySamples < 0) {
      throw new CheckedOverflowError("delay_buffer_capacity");
    }
    const cap = maxDelaySamples + 8;
    if (!Number.isSafeInteger(cap)) {
      throw new CheckedOverflowError("delay_buffer_capacity");
    }
    this.#buf = new Float64Array(cap);
    this.#writeIdx = 0;
    this.#maxDelaySamples = maxDelaySamples;
    ringReaderMap.set(this, (back: number): number => {
      const len = this.#buf.length;
      const idx = (this.#writeIdx + len - (back % len)) % len;
      return this.#buf[idx];
    });
  }

  /** Maximum configured delay capacity in samples. */
  get maxDelaySamples(): number {
    return this.#maxDelaySamples;
  }

  /** Deep-clones the ring buffer and write cursor. */
  clone(): RingDelayLine {
    const copy = new RingDelayLine(this.#maxDelaySamples);
    copy.#buf.set(this.#buf);
    copy.#writeIdx = this.#writeIdx;
    return copy;
  }

  /** Creates a new `RingDelayLine` of size `newMaxDelaySamples` preserving recent history. */
  grow(newMaxDelaySamples: number): RingDelayLine {
    const grown = new RingDelayLine(newMaxDelaySamples);
    const keep = Math.min(this.#buf.length, grown.#buf.length);
    for (let back = 1; back <= keep; back++) {
      const srcIdx = (this.#writeIdx + this.#buf.length - back) % this.#buf.length;
      const dstIdx = (grown.#buf.length - back) % grown.#buf.length;
      grown.#buf[dstIdx] = this.#buf[srcIdx];
    }
    return grown;
  }

  /** Resets the delay line state to zero. */
  reset(): void {
    this.#buf.fill(0.0);
    this.#writeIdx = 0;
  }

  /** Creates a non-mutating staged view for transactional block execution. */
  stagedView(frames: number): StagedDelayView {
    return new StagedDelayView(this, frames);
  }

  /** Commits `count` staged writes into the underlying ring buffer after full block validation. */
  commitStaged(view: StagedDelayView, count: number): void {
    const staged = stagedBufMap.get(view);
    if (staged === undefined || !Number.isSafeInteger(count) || count < 0 || count > staged.length) {
      throw new ShapeMismatchError("invalid staged delay view commit");
    }
    const cap = this.#buf.length;
    if (count >= cap) {
      this.#buf.set(staged.subarray(count - cap, count));
      this.#writeIdx = 0;
    } else {
      for (let i = 0; i < count; i++) {
        this.#buf[(this.#writeIdx + i) % cap] = staged[i];
      }
      this.#writeIdx = (this.#writeIdx + count) % cap;
    }
  }

  /** Computes total squared energy across the most recent `activeLen` delay slots. */
  activeEnergySq(activeLen: number): number {
    const cap = this.#buf.length;
    const len = Math.min(activeLen, cap);
    let sum = 0.0;
    for (let back = 1; back <= len; back++) {
      const idx = (this.#writeIdx + cap - back) % cap;
      const s = this.#buf[idx];
      sum += s * s;
    }
    return sum;
  }
}

/**
 * Read-only view over a `RingDelayLine` plus a pre-allocated staged per-block write log.
 * Guarantees that `RingDelayLine` is never modified until the entire block succeeds.
 */
export class StagedDelayView {
  readonly #readBaseAt: (back: number) => number;
  readonly #maxDelaySamples: number;
  readonly #staged: Float64Array;
  #stagedLen: number;

  constructor(base: RingDelayLine, frames: number) {
    const reader = ringReaderMap.get(base);
    if (reader === undefined) {
      throw new ShapeMismatchError("invalid RingDelayLine");
    }
    if (!Number.isSafeInteger(frames) || frames < 0 || frames > MAX_BLOCK_FRAMES) {
      throw new ShapeMismatchError(`invalid staged frame count ${safeFormatValue(frames)}`);
    }
    this.#readBaseAt = reader;
    this.#maxDelaySamples = base.maxDelaySamples;
    this.#staged = new Float64Array(frames);
    this.#stagedLen = 0;
    stagedBufMap.set(this, this.#staged);
  }

  /** Reads the sample written `k` steps ago (`k >= 1`). */
  readInt(k: number): number {
    const step = this.#stagedLen;
    if (k <= step) {
      return this.#staged[step - k];
    }
    return this.#readBaseAt(k - step);
  }

  /**
   * Reads fractional delay `delaySamples >= 0.0` with cubic Hermite interpolation for
   * `delay >= 2.0`, linear interpolation for `[1.0, 2.0)`, and optional zero-delay
   * feedforward interpolation against `currentInput` for `[0.0, 1.0)`.
   */
  readFractional(delaySamples: number, currentInput: number | null): number {
    const maxD = this.#maxDelaySamples;
    const d = clampScalar(delaySamples, 0.0, maxD);
    if (d < 1.0) {
      const y1 = this.readInt(1);
      if (currentInput !== null) {
        return convexMix(currentInput, y1, d);
      }
      return flushDenormal(y1);
    }
    if (d < 2.0) {
      const y0 = this.readInt(1);
      const y1 = this.readInt(2);
      return convexMix(y0, y1, d - 1.0);
    }
    const intD = Math.floor(d);
    const frac = d - intD;
    if (frac === 0.0) {
      return flushDenormal(this.readInt(intD));
    }
    const ym1 = this.readInt(intD - 1);
    const y0 = this.readInt(intD);
    const y1 = this.readInt(intD + 1);
    const y2 = this.readInt(intD + 2);
    return hermiteInterp(ym1, y0, y1, y2, frac);
  }

  /** Pushes a newly computed finite sample into the staged write log. */
  push(sample: number): void {
    const clean = flushDenormal(sample);
    this.#staged[this.#stagedLen % this.#staged.length] = clean;
    this.#stagedLen += 1;
  }
}
