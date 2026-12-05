/**
 * Security bounds, numeric hygiene validators, and fail-closed errors for
 * `daw-timeline` (`DAW04`).
 *
 * Every public constructor, configuration setter, and scheduler entry point
 * validates all inputs into locals before mutating `this` (transactional
 * fail-closed atomicity) and enforces:
 *
 * - **CWE-20 (Improper Input Validation)**: Non-finite floats (`NaN`, `±Inf`),
 *   subnormal positive inputs (`< 1.0e-30`), negative-zero `-0.0`, invalid
 *   MIDI/MPE ranges, malformed time signatures, and raw bounds violations
 *   (checked *before* Flush-to-Zero canonicalization so `-5e-324` is rejected on
 *   non-negative `[0.0, ...]` domains) fail closed.
 * - **CWE-190 / CWE-369 (Integer Overflow / Divide-by-Zero)**: Arbitrary-precision
 *   `BigInt` checked `u64` (`0n..=0xFFFF_FFFF_FFFF_FFFFn`) and safe-integer
 *   (`Number.isSafeInteger`) arithmetic on all ticks, samples, beats, bars,
 *   and offsets; zero-divisor guards everywhere.
 * - **CWE-400 (Resource Exhaustion)**: Upfront caps (`MAX_TRACKS = 128`,
 *   `MAX_CLIPS = 8192`, `MAX_EVENTS_PER_CLIP = 65536`,
 *   `MAX_BLOCK_FRAMES = 65536`, `MAX_SCHEDULED_EVENTS = 65536`,
 *   `MAX_TEMPO_POINTS = 65536`, `MAX_AUDIO_SAMPLES = 16_777_216`).
 */

/** Maximum number of tracks in a `Timeline` (CWE-400). */
export const MAX_TRACKS = 128;

/** Maximum number of source clips or clip placements in a `Timeline` (CWE-400). */
export const MAX_CLIPS = 8_192;

/** Maximum number of note or automation events in a single clip (CWE-400). */
export const MAX_EVENTS_PER_CLIP = 65_536;

/** Maximum audio frame count in a single `Timeline.scheduleBlock` call (CWE-400). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum number of scheduled events emitted by a single `scheduleBlock` call (CWE-400). */
export const MAX_SCHEDULED_EVENTS = 65_536;

/** Maximum number of tempo points in a `TempoMap` (CWE-400). */
export const MAX_TEMPO_POINTS = 65_536;

/**
 * Maximum number of `Float64` samples in an `AudioClip` buffer (2^24 = 16,777,216,
 * ~128 MiB, matching `dsp-complex` CWE-400 resource cap).
 */
export const MAX_AUDIO_SAMPLES = 1 << 24;

/** Minimum supported audio sample rate in Hertz (CWE-20 / CWE-369). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported audio sample rate in Hertz (CWE-400). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Minimum supported integer audio sample rate in Hertz (CWE-20 / CWE-369). */
export const MIN_SAMPLE_RATE_U32 = 8_000;

/** Maximum supported integer audio sample rate in Hertz (CWE-400). */
export const MAX_SAMPLE_RATE_U32 = 384_000;

/** Minimum supported tempo in BPM (CWE-20 / CWE-369). */
export const MIN_TEMPO_BPM = 20.0;

/** Maximum supported tempo in BPM (CWE-20). */
export const MAX_TEMPO_BPM = 400.0;

/** Minimum supported tempo in hundredths of BPM (`20.00 BPM`) (CWE-20 / CWE-369). */
export const MIN_TEMPO_BPM_X100 = 2_000;

/** Maximum supported tempo in hundredths of BPM (`400.00 BPM`) (CWE-20). */
export const MAX_TEMPO_BPM_X100 = 40_000;

/** Minimum positive PPQN (ticks per quarter note) timing resolution (CWE-369). */
export const MIN_PPQN = 1;

/** Maximum PPQN timing resolution (CWE-20). */
export const MAX_PPQN = 32_767;

/** Maximum time-signature numerator (CWE-20). */
export const MAX_TIME_SIG_NUM = 64;

/** Maximum MPC-style swing amount (`[0.0, 0.75]`) (CWE-20). */
export const MAX_SWING = 0.75;

/** Maximum MPC-style swing in thousandths (`[0, 750]`) (CWE-20). */
export const MAX_SWING_MILLI = 750;

/** Maximum quantize strength in thousandths (`[0, 1000]`) (CWE-20). */
export const MAX_STRENGTH_MILLI = 1_000;

/** Maximum quantize grid step in ticks (CWE-400). */
export const MAX_GRID_TICKS = 1_000_000_000n;

/** Maximum matras in a *Tala* cycle (CWE-400). */
export const MAX_TALA_MATRAS = 128;

/** Maximum vibhags in a custom *Tala* grid (CWE-400). */
export const MAX_TALA_VIBHAGS = 32;

/** Maximum track name length in UTF-8 bytes (CWE-400). */
export const MAX_TRACK_NAME_LEN = 128;

/** Maximum MPE pitch-bend range in cents (`±9600.0`, i.e., `±96` semitones) (CWE-20). */
export const MAX_PITCH_BEND_CENTS = 9_600.0;

/** Maximum clip linear gain (`[0.0, 4.0]`) (CWE-20). */
export const MAX_CLIP_GAIN = 4.0;

/**
 * Subnormal rejection and Flush-to-Zero (FTZ) threshold (CWE-20).
 *
 * Positive validators reject finite values below `SUBNORMAL_THRESHOLD`
 * (`< 1.0e-30`). Stored config/event floats first validate raw numeric bounds
 * and then canonicalize `-0.0` and `|x| < SUBNORMAL_THRESHOLD` to `+0.0`.
 */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Maximum unsigned 64-bit integer (`2^64 - 1`). */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Minimum signed 64-bit integer (`-2^63`). */
export const I64_MIN = -0x8000_0000_0000_0000n;

/** Maximum signed 64-bit integer (`2^63 - 1`). */
export const I64_MAX = 0x7fff_ffff_ffff_ffffn;

/** Maximum 32-bit unsigned integer (`2^32 - 1`). */
export const U32_MAX = 0xffff_ffff;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;

/** Machine-readable error code matching `daw-timeline.warrant`. */
export type TimelineErrorCode =
  | "INVALID_PARAMETER"
  | "ARITHMETIC_OVERFLOW"
  | "LIMIT_EXCEEDED"
  | "OVERLAP"
  | "NOT_FOUND"
  | "BUFFER_TOO_SMALL";

/**
 * Format arbitrary untrusted values safely for diagnostic messages without
 * throwing on `Symbol`, `Object.create(null)`, or throwing `toString()` hooks.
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
 * Sanitize untrusted string/non-string diagnostic fragments safely.
 */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Base fail-closed error class for `daw-timeline` (`DAW04`).
 */
export class TimelineError extends Error {
  readonly code: TimelineErrorCode;

  constructor(code: TimelineErrorCode, message: string) {
    super(safeText(message));
    this.name = "TimelineError";
    this.code = (typeof code === "string" ? code : safeFormatValue(code)) as TimelineErrorCode;
  }
}

/** Invalid or out-of-range scalar/structural parameter (CWE-20 / CWE-369). */
export class InvalidParameterError extends TimelineError {
  readonly field: string;
  readonly reason: string;

  constructor(field: string, reason: string) {
    const safeField = safeText(field);
    const safeReason = safeText(reason);
    super("INVALID_PARAMETER", `invalid parameter '${safeField}': ${safeReason}`);
    this.name = "InvalidParameterError";
    this.field = safeField;
    this.reason = safeReason;
  }
}

/** Checked integer or timing arithmetic overflowed (CWE-190). */
export class ArithmeticOverflowError extends TimelineError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("ARITHMETIC_OVERFLOW", `arithmetic overflow during ${safeContext}`);
    this.name = "ArithmeticOverflowError";
    this.context = safeContext;
  }
}

/** Structural resource cap (`MAX_TRACKS`, `MAX_CLIPS`, etc.) exceeded (CWE-400). */
export class LimitExceededError extends TimelineError {
  readonly limit: string;
  readonly actual: number;
  readonly max: number;

  constructor(limit: string, actual: number, max: number) {
    const safeLimit = safeText(limit);
    super(
      "LIMIT_EXCEEDED",
      `${safeLimit} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(max)}`,
    );
    this.name = "LimitExceededError";
    this.limit = safeLimit;
    this.actual = actual;
    this.max = max;
  }
}

/** Overlapping notes on the same `(channel, note)` or clips on a `NonOverlapping` track (CWE-20). */
export class OverlapError extends TimelineError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("OVERLAP", `overlap violation in ${safeContext}`);
    this.name = "OverlapError";
    this.context = safeContext;
  }
}

/** Requested track, source clip, or clip placement ID does not exist. */
export class NotFoundError extends TimelineError {
  readonly entity: string;
  readonly id: bigint;

  constructor(entity: string, id: bigint) {
    const safeEntity = safeText(entity);
    super("NOT_FOUND", `${safeEntity} with id ${safeFormatValue(id)} not found`);
    this.name = "NotFoundError";
    this.entity = safeEntity;
    this.id = id;
  }
}

/** Caller-supplied output buffer cannot hold all events for the block (CWE-400). */
export class BufferTooSmallError extends TimelineError {
  readonly required: number;
  readonly capacity: number;

  constructor(required: number, capacity: number) {
    super(
      "BUFFER_TOO_SMALL",
      `output event buffer too small: need at least ${safeFormatValue(required)}, capacity ${safeFormatValue(capacity)}`,
    );
    this.name = "BufferTooSmallError";
    this.required = required;
    this.capacity = capacity;
  }
}

/**
 * Canonicalize a finite float by flushing `-0.0` and subnormal magnitudes
 * (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`. Rejects `NaN`, `±Inf`, and non-numbers.
 */
export function canonicalizeFloat(field: string, x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new InvalidParameterError(field, `must be finite, got ${safeFormatValue(x)}`);
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Validate a strictly positive finite float, rejecting `NaN`, `±Inf`,
 * non-positive values, and `< 1.0e-30` subnormals (CWE-20 / CWE-369).
 */
export function validatePositiveFinite(field: string, x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x) || x < SUBNORMAL_THRESHOLD) {
    throw new InvalidParameterError(
      field,
      `must be finite and >= ${SUBNORMAL_THRESHOLD} (non-subnormal positive), got ${safeFormatValue(x)}`,
    );
  }
  return x;
}

/**
 * Validate a finite float inside `[min, max]`, checking raw numeric bounds
 * **before** FTZ (`1.0e-30`) canonicalization so `-5e-324` is rejected on
 * `[0.0, ...]` domains instead of being silently flushed to `+0.0`.
 */
export function validateFiniteRange(
  field: string,
  x: unknown,
  min: number,
  max: number,
): number {
  if (
    typeof min !== "number" ||
    !Number.isFinite(min) ||
    typeof max !== "number" ||
    !Number.isFinite(max) ||
    min > max
  ) {
    throw new InvalidParameterError(
      field,
      `invalid finite range [${safeFormatValue(min)}, ${safeFormatValue(max)}]`,
    );
  }
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new InvalidParameterError(field, `must be finite, got ${safeFormatValue(x)}`);
  }
  if (x < min || x > max) {
    throw new InvalidParameterError(field, `${x} out of range [${min}, ${max}]`);
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/** Validate audio sample rate in `[8000.0, 384000.0]` Hz. */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validatePositiveFinite("sample_rate_hz", sampleRateHz);
  if (sr < MIN_SAMPLE_RATE_HZ || sr > MAX_SAMPLE_RATE_HZ) {
    throw new InvalidParameterError(
      "sample_rate_hz",
      `${sr} Hz out of range [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return sr;
}

/** Validate integer audio sample rate in `[8000, 384000]` Hz. */
export function validateSampleRateU32(sampleRateHz: unknown): number {
  return validateSafeIntRange(
    "sample_rate_hz",
    sampleRateHz,
    MIN_SAMPLE_RATE_U32,
    MAX_SAMPLE_RATE_U32,
  );
}

/** Validate tempo in `[20.0, 400.0]` BPM. */
export function validateTempoBpm(tempoBpm: unknown): number {
  const bpm = validatePositiveFinite("tempo_bpm", tempoBpm);
  if (bpm < MIN_TEMPO_BPM || bpm > MAX_TEMPO_BPM) {
    throw new InvalidParameterError(
      "tempo_bpm",
      `${bpm} BPM out of range [${MIN_TEMPO_BPM}, ${MAX_TEMPO_BPM}]`,
    );
  }
  return bpm;
}

/** Validate integer tempo in hundredths of BPM (`[2000, 40000]`). */
export function validateTempoBpmX100(tempoBpmX100: unknown): number {
  return validateSafeIntRange(
    "tempo_bpm_x100",
    tempoBpmX100,
    MIN_TEMPO_BPM_X100,
    MAX_TEMPO_BPM_X100,
  );
}

/** Validate PPQN (`1..=32_767`). */
export function validatePpqn(ppqn: unknown): number {
  return validateSafeIntRange("ppqn", ppqn, MIN_PPQN, MAX_PPQN);
}

/** Validate block frame count (`1..=MAX_BLOCK_FRAMES`). */
export function validateBlockFrames(blockFrames: unknown): number {
  if (typeof blockFrames !== "number" || !Number.isSafeInteger(blockFrames)) {
    throw new InvalidParameterError(
      "block_frames",
      `must be a safe integer, got ${safeFormatValue(blockFrames)}`,
    );
  }
  if (blockFrames <= 0) {
    throw new InvalidParameterError("block_frames", "block_frames must be >= 1");
  }
  if (blockFrames > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", blockFrames, MAX_BLOCK_FRAMES);
  }
  return blockFrames;
}

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/** Validate a JavaScript `number` as a safe integer in `[min, max]`. */
export function validateSafeIntRange(
  field: string,
  x: unknown,
  min: number,
  max: number,
): number {
  if (
    typeof min !== "number" ||
    !Number.isSafeInteger(min) ||
    typeof max !== "number" ||
    !Number.isSafeInteger(max) ||
    min > max
  ) {
    throw new InvalidParameterError(
      field,
      `invalid safe-integer range [${safeFormatValue(min)}, ${safeFormatValue(max)}]`,
    );
  }
  if (typeof x !== "number" || !Number.isSafeInteger(x)) {
    throw new InvalidParameterError(
      field,
      `must be a safe integer, got ${safeFormatValue(x)}`,
    );
  }
  if (x < min || x > max) {
    throw new InvalidParameterError(field, `${x} out of range [${min}, ${max}]`);
  }
  return x === 0 ? 0 : x;
}

/** Validate an unsigned 64-bit `bigint` in `[0n, U64_MAX]`. */
export function validateU64(field: string, x: unknown): bigint {
  if (typeof x !== "bigint") {
    throw new InvalidParameterError(
      field,
      `must be a bigint u64, got ${safeFormatValue(x)}`,
    );
  }
  if (x < 0n || x > U64_MAX) {
    throw new InvalidParameterError(
      field,
      `${x.toString()} out of u64 range [0, ${U64_MAX.toString()}]`,
    );
  }
  return x;
}

/** Validate a strictly positive unsigned 64-bit `bigint` in `[1n, U64_MAX]`. */
export function validatePositiveU64(field: string, x: unknown): bigint {
  const v = validateU64(field, x);
  if (v === 0n) {
    const safeField = safeText(field);
    throw new InvalidParameterError(safeField, `${safeField} must be >= 1`);
  }
  return v;
}

/** Validate a signed 64-bit `bigint` in `[I64_MIN, I64_MAX]`. */
export function validateI64(field: string, x: unknown): bigint {
  if (typeof x !== "bigint") {
    throw new InvalidParameterError(
      field,
      `must be a bigint i64, got ${safeFormatValue(x)}`,
    );
  }
  if (x < I64_MIN || x > I64_MAX) {
    throw new InvalidParameterError(
      field,
      `${x.toString()} out of i64 range [${I64_MIN.toString()}, ${I64_MAX.toString()}]`,
    );
  }
  return x;
}

/** Validate a strict boolean parameter. */
export function validateBoolean(field: string, x: unknown): boolean {
  if (typeof x !== "boolean") {
    throw new InvalidParameterError(
      field,
      `must be a boolean, got ${safeFormatValue(x)}`,
    );
  }
  return x;
}

/** Checked `u64` addition (`a + b <= U64_MAX`). */
export function checkedAddU64(a: bigint, b: bigint, context: string): bigint {
  const ctx = safeText(context);
  const va = validateU64(ctx, a);
  const vb = validateU64(ctx, b);
  const sum = va + vb;
  if (sum > U64_MAX) {
    throw new ArithmeticOverflowError(ctx);
  }
  return sum;
}

/** Checked `u64` subtraction (`a >= b`). */
export function checkedSubU64(a: bigint, b: bigint, context: string): bigint {
  const ctx = safeText(context);
  const va = validateU64(ctx, a);
  const vb = validateU64(ctx, b);
  if (va < vb) {
    throw new ArithmeticOverflowError(ctx);
  }
  return va - vb;
}

/** Checked `u64` multiplication (`a * b <= U64_MAX`). */
export function checkedMulU64(a: bigint, b: bigint, context: string): bigint {
  const ctx = safeText(context);
  const va = validateU64(ctx, a);
  const vb = validateU64(ctx, b);
  const prod = va * vb;
  if (prod > U64_MAX) {
    throw new ArithmeticOverflowError(ctx);
  }
  return prod;
}

/**
 * Validate that `data` is a non-empty `Float64Array` within `maxLen` elements
 * and return a defensive copy with all finite floats canonicalized.
 *
 * Explicitly rejects `null`, `undefined`, plain arrays, `DataView`,
 * prototype-spoofed arrays (`Object.setPrototypeOf([], Float64Array.prototype)`),
 * and any other typed-array view (CWE-20 / CWE-400).
 */
export function validateFloat64Array(
  data: unknown,
  field: string,
  maxLen: number = MAX_AUDIO_SAMPLES,
): Float64Array {
  const safeField = safeText(field);
  const validMax = validateSafeIntRange("max_len", maxLen, 1, MAX_AUDIO_SAMPLES);
  const isRealF64 =
    ArrayBuffer.isView(data) &&
    data instanceof Float64Array &&
    (typedArrayTagGetter === undefined || typedArrayTagGetter.call(data) === "Float64Array") &&
    !Object.prototype.hasOwnProperty.call(data, "length");
  if (!isRealF64) {
    throw new InvalidParameterError(
      safeField,
      `must be a Float64Array, got ${safeFormatValue(data)}`,
    );
  }
  const len = data.length;
  if (len === 0) {
    throw new InvalidParameterError(safeField, `${safeField} must be non-empty`);
  }
  if (len > validMax) {
    throw new LimitExceededError("MAX_AUDIO_SAMPLES", len, validMax);
  }
  const copy = new Float64Array(len);
  for (let i = 0; i < len; i++) {
    copy[i] = canonicalizeFloat(safeField, data[i]);
  }
  return copy;
}

/**
 * Compute UTF-8 byte length of a string iteratively without Node APIs
 * or `TextEncoder`, matching Rust `str::len()`.
 */
export function utf8ByteLength(text: string): number {
  if (typeof text !== "string") {
    throw new InvalidParameterError(
      "text",
      `must be a string, got ${safeFormatValue(text)}`,
    );
  }
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code <= 0x7f) {
      bytes += 1;
    } else if (code <= 0x7ff) {
      bytes += 2;
    } else if (code >= 0xd800 && code <= 0xdbff) {
      const next = i + 1 < text.length ? text.charCodeAt(i + 1) : 0;
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i += 1;
      } else {
        bytes += 3;
      }
    } else {
      bytes += 3;
    }
  }
  return bytes;
}
