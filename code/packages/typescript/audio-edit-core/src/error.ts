/**
 * Security bounds, numeric hygiene validators, and fail-closed errors for
 * `@coding-adventures/audio-edit-core` (`AUD01`).
 *
 * Every public constructor, edit operation, render call, and WAV export routine
 * routes through these validators so hostile inputs (`NaN`, `+/-Infinity`,
 * `-0.0`, subnormals, prototype-spoofed typed arrays, huge integers,
 * zero-length ranges, and oversized capacities) fail closed before any
 * allocation or timeline mutation:
 *
 * - **CWE-20 (Improper Input Validation)**: Non-finite floats, negative zero
 *   `-0.0`, subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`), out-of-range
 *   sample rates, raw-bounds-before-FTZ violations, and zero-length operations
 *   fail closed.
 * - **CWE-190 / CWE-191 (Integer Overflow / Underflow)**: Checked `bigint`
 *   `u64` and safe-integer bounds on every frame offset, length, and slice.
 * - **CWE-400 (Resource Exhaustion)**: Strict upfront caps on channels (`16`),
 *   buffers (`4096`), pieces (`65536`), total frames (`2^28`), undo depth
 *   (`256`), crossfade length (`1,048,576`), snap search window (`16,384`),
 *   render frame count (`1,048,576`), and per-call render work (`16,777,216`).
 * - **CWE-674 (Uncontrolled Recursion)**: Crossfade/fade nesting is capped at
 *   `MAX_XFADE_DEPTH` (`32`) and all piece-table operations run iteratively.
 */

/** Minimum supported audio channel count (`1`). */
export const MIN_CHANNELS = 1;

/** Maximum supported audio channel count (**CWE-400**: `16`). */
export const MAX_CHANNELS = 16;

/** Maximum immutable backing audio buffers in a document (**CWE-400**: `4096`). */
export const MAX_BUFFERS = 4_096;

/** Maximum piece nodes in an `AudioDocument` piece table (**CWE-400**: `65536`). */
export const MAX_PIECES = 65_536;

/** Maximum total timeline frames in a document (**CWE-400**: `2^28 = 268,435,456`). */
export const MAX_TOTAL_FRAMES = 268_435_456;

/** Maximum undo history depth before oldest-entry eviction (**CWE-400**: `256`). */
export const MAX_UNDO_DEPTH = 256;

/** Maximum crossfade or fade length in frames (**CWE-400**: `1,048,576`). */
export const MAX_XFADE_FRAMES = 1_048_576;

/** Maximum half-window radius for zero-crossing search (**CWE-400**: `16,384`). */
export const MAX_SNAP_WINDOW = 16_384;

/** Maximum frames returned by a single `renderRange` or export call (**CWE-400**: `1,048,576`). */
export const MAX_RENDER_FRAMES = 1_048_576;

/** Maximum nesting depth of `CrossfadePiece` nodes (**CWE-674**: `32`). */
export const MAX_XFADE_DEPTH = 32;

/**
 * Maximum total frame evaluations in one render call (**CWE-400 / CWE-407**).
 *
 * Each piece evaluation (leaf or crossfade node) is charged the frames it
 * produces so deep crossfade trees cannot amplify one call into unbounded CPU work.
 */
export const MAX_RENDER_WORK_FRAMES = MAX_RENDER_FRAMES * 16;

/** Maximum absolute sample amplitude accepted by `AudioSource` (**CWE-20**: `1.0e6`). */
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;

/** Minimum supported integer audio sample rate in Hertz (**CWE-20**: `8,000` Hz). */
export const MIN_SAMPLE_RATE_HZ = 8_000;

/** Maximum supported integer audio sample rate in Hertz (**CWE-400**: `384,000` Hz). */
export const MAX_SAMPLE_RATE_HZ = 384_000;

/** Maximum magnitude allowed for linear piece gain (`[0.0, 16.0]`, **CWE-20**). */
export const MAX_GAIN = 16.0;

/**
 * Flush-to-Zero (FTZ) canonicalization threshold (**CWE-20**).
 *
 * Finite samples and gains with `|x| < SUBNORMAL_THRESHOLD` (including `-0.0`)
 * are flushed to `+0.0` *after* raw numeric bounds have been checked.
 */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Maximum unsigned 64-bit integer (`2^64 - 1`) for Warrant v1 `U64` ops. */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Maximum unsigned 32-bit integer (`2^32 - 1`) for `BufferId`. */
export const U32_MAX = 0xffff_ffff;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const hasOwn = Object.prototype.hasOwnProperty;

/** Machine-readable error codes matching `code/specs/audio-edit-core.warrant`. */
export type EditErrorCode =
  | "INVALID_PARAMETER"
  | "ARITHMETIC_OVERFLOW"
  | "LIMIT_EXCEEDED"
  | "OUT_OF_BOUNDS"
  | "NOT_FOUND"
  | "EMPTY_UNDO_STACK"
  | "EMPTY_REDO_STACK"
  | "PCM_EXPORT_ERROR";

/**
 * Format untrusted values safely in O(1) without throwing on `Symbol`,
 * `Object.create(null)`, or hostile `toString()` / `valueOf()` hooks.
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

/** Sanitize untrusted diagnostic fragments safely. */
export function safeText(value: unknown): string {
  return typeof value === "string" ? value : safeFormatValue(value);
}

/**
 * Base fail-closed error class for `audio-edit-core` (`AUD01`).
 */
export class EditError extends Error {
  readonly code: EditErrorCode;

  constructor(code: EditErrorCode, message: string) {
    super(safeText(message));
    this.name = "EditError";
    this.code = (typeof code === "string" ? code : safeFormatValue(code)) as EditErrorCode;
  }

  /** Construct an `InvalidParameterError` (`INVALID_PARAMETER`, **CWE-20**). */
  static invalidParameter(field: string, reason: string): InvalidParameterError {
    return new InvalidParameterError(field, reason);
  }

  /** Construct an `ArithmeticOverflowError` (`ARITHMETIC_OVERFLOW`, **CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): ArithmeticOverflowError {
    return new ArithmeticOverflowError(context);
  }

  /** Construct a `LimitExceededError` (`LIMIT_EXCEEDED`, **CWE-400 / CWE-674**). */
  static limitExceeded(limit: string, actual: number | bigint, max: number | bigint): LimitExceededError {
    return new LimitExceededError(limit, actual, max);
  }

  /** Construct an `OutOfBoundsError` (`OUT_OF_BOUNDS`, **CWE-20**). */
  static outOfBounds(context: string): OutOfBoundsError {
    return new OutOfBoundsError(context);
  }

  /** Construct a `NotFoundError` (`NOT_FOUND`). */
  static notFound(entity: string, id: number): NotFoundError {
    return new NotFoundError(entity, id);
  }

  /** Construct an `EmptyUndoStackError` (`EMPTY_UNDO_STACK`). */
  static emptyUndoStack(): EmptyUndoStackError {
    return new EmptyUndoStackError();
  }

  /** Construct an `EmptyRedoStackError` (`EMPTY_REDO_STACK`). */
  static emptyRedoStack(): EmptyRedoStackError {
    return new EmptyRedoStackError();
  }

  /** Construct a `PcmExportError` (`PCM_EXPORT_ERROR`). */
  static pcmExportError(reason: string): PcmExportError {
    return new PcmExportError(reason);
  }
}

/** Invalid scalar, zero-length, non-finite, or mismatched-format parameter (**CWE-20**). */
export class InvalidParameterError extends EditError {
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

/** Checked frame offset, length, or size calculation overflowed or underflowed (**CWE-190 / CWE-191**). */
export class ArithmeticOverflowError extends EditError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("ARITHMETIC_OVERFLOW", `arithmetic overflow during ${safeContext}`);
    this.name = "ArithmeticOverflowError";
    this.context = safeContext;
  }
}

/** Structural or memory-budget cap exceeded (**CWE-400 / CWE-674**). */
export class LimitExceededError extends EditError {
  readonly limit: string;
  readonly actual: number | bigint;
  readonly max: number | bigint;

  constructor(limit: string, actual: number | bigint, max: number | bigint) {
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

/** Requested frame index or range lies outside valid document or buffer bounds (**CWE-20**). */
export class OutOfBoundsError extends EditError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("OUT_OF_BOUNDS", `out-of-bounds frame range in ${safeContext}`);
    this.name = "OutOfBoundsError";
    this.context = safeContext;
  }
}

/** Referenced `BufferId` does not exist in the document. */
export class NotFoundError extends EditError {
  readonly entity: string;
  readonly id: number;

  constructor(entity: string, id: number) {
    const safeEntity = safeText(entity);
    super("NOT_FOUND", `${safeEntity} with id ${safeFormatValue(id)} not found`);
    this.name = "NotFoundError";
    this.entity = safeEntity;
    this.id = id;
  }
}

/** `undo()` called when the undo history is empty. */
export class EmptyUndoStackError extends EditError {
  constructor() {
    super("EMPTY_UNDO_STACK", "cannot undo: undo stack is empty");
    this.name = "EmptyUndoStackError";
  }
}

/** `redo()` called when the redo history is empty. */
export class EmptyRedoStackError extends EditError {
  constructor() {
    super("EMPTY_REDO_STACK", "cannot redo: redo stack is empty");
    this.name = "EmptyRedoStackError";
  }
}

/** PCM WAV export failed format, duration, or size validation. */
export class PcmExportError extends EditError {
  readonly reason: string;

  constructor(reason: string) {
    const safeReason = safeText(reason);
    super("PCM_EXPORT_ERROR", `PCM WAV export failed: ${safeReason}`);
    this.name = "PcmExportError";
    this.reason = safeReason;
  }
}

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

/**
 * Canonicalize a finite float by flushing `-0.0` and subnormal magnitudes
 * (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`. Rejects `NaN`, `+/-Infinity`,
 * booleans, bigints, and non-numbers (**CWE-20**).
 */
export function canonicalizeSample(field: string, x: unknown): number {
  const safeField = safeText(field);
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new InvalidParameterError(safeField, `must be finite, got ${safeFormatValue(x)}`);
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Validate a finite float inside `[min, max]`, enforcing **raw numeric bounds
 * before FTZ canonicalization** so `-5e-324` fails closed on `[0.0, max]`
 * rather than silently flushing to `+0.0` (**CWE-20**).
 */
export function validateFiniteRange(
  field: string,
  x: unknown,
  min: number,
  max: number,
): number {
  const safeField = safeText(field);
  if (
    typeof min !== "number" ||
    !Number.isFinite(min) ||
    typeof max !== "number" ||
    !Number.isFinite(max) ||
    min > max
  ) {
    throw new InvalidParameterError(
      safeField,
      `invalid finite range [${safeFormatValue(min)}, ${safeFormatValue(max)}]`,
    );
  }
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new InvalidParameterError(safeField, `must be finite, got ${safeFormatValue(x)}`);
  }
  if (x < min || x > max) {
    throw new InvalidParameterError(safeField, `${x} out of range [${min}, ${max}]`);
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/** Validate integer sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`). */
export function validateSampleRate(sampleRateHz: unknown): number {
  if (typeof sampleRateHz !== "number" || !Number.isSafeInteger(sampleRateHz)) {
    throw new InvalidParameterError(
      "sample_rate_hz",
      `must be an integer in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}], got ${safeFormatValue(sampleRateHz)}`,
    );
  }
  if (sampleRateHz < MIN_SAMPLE_RATE_HZ || sampleRateHz > MAX_SAMPLE_RATE_HZ) {
    throw new InvalidParameterError(
      "sample_rate_hz",
      `${sampleRateHz} Hz out of range [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return sampleRateHz;
}

/** Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`[1, 16]`). */
export function validateChannelCount(channelCount: unknown): number {
  if (typeof channelCount !== "number" || !Number.isSafeInteger(channelCount)) {
    throw new InvalidParameterError(
      "channel_count",
      `must be an integer, got ${safeFormatValue(channelCount)}`,
    );
  }
  if (channelCount < MIN_CHANNELS) {
    throw new InvalidParameterError("channel_count", "must be at least 1");
  }
  if (channelCount > MAX_CHANNELS) {
    throw new LimitExceededError("MAX_CHANNELS", channelCount, MAX_CHANNELS);
  }
  return channelCount;
}

/**
 * Validate linear gain in `[0.0, MAX_GAIN]` (`[0.0, 16.0]`), checking raw bounds
 * before FTZ canonicalization so `-5e-324` is rejected (**CWE-20**).
 */
export function validateGain(gain: unknown): number {
  return validateFiniteRange("gain", gain, 0.0, MAX_GAIN);
}

/**
 * Validate an unsigned 64-bit `bigint` (`0n <= x <= U64_MAX`), rejecting
 * `number`, `boolean`, `string`, and out-of-range `bigint`s.
 */
export function validateU64(value: unknown, context: string, field?: string): bigint {
  const safeContext = safeText(context);
  const safeField = safeText(field ?? safeContext);
  if (typeof value !== "bigint") {
    throw new InvalidParameterError(
      safeField,
      `must be a bigint u64, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n || value > U64_MAX) {
    throw new ArithmeticOverflowError(safeContext);
  }
  return value;
}

/** Validate a non-negative JavaScript safe integer (`0 <= x <= Number.MAX_SAFE_INTEGER`). */
export function validateNonNegSafeInt(field: string, value: unknown): number {
  const safeField = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw new InvalidParameterError(
      safeField,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a JavaScript safe integer inside `[min, max]`. */
export function validateSafeIntRange(
  field: string,
  value: unknown,
  min: number,
  max: number,
): number {
  const safeField = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new InvalidParameterError(
      safeField,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  if (value < min || value > max) {
    throw new InvalidParameterError(safeField, `${value} out of range [${min}, ${max}]`);
  }
  return value === 0 ? 0 : value;
}

/** Validate a signed JavaScript safe integer (`Number.isSafeInteger(value)`). */
export function validateSignedInt(value: unknown, field: string): number {
  const safeField = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new InvalidParameterError(
      safeField,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a strict boolean parameter. */
export function validateBoolean(field: string, value: unknown): boolean {
  const safeField = safeText(field);
  if (typeof value !== "boolean") {
    throw new InvalidParameterError(
      safeField,
      `must be a boolean, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Return `true` when `data` is a genuine `Float64Array` (native `TypedArray`
 * `Symbol.toStringTag` internal-slot check + no own `length` override)
 * rather than a prototype-spoofed object, `DataView`, or other typed array
 * (**CWE-20 / CWE-843**).
 */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  if (!ArrayBuffer.isView(data)) {
    return false;
  }
  let tag: string | undefined;
  if (typedArrayTagGetter !== undefined) {
    try {
      tag = typedArrayTagGetter.call(data);
    } catch {
      return false;
    }
  }
  return (
    data instanceof Float64Array &&
    (typedArrayTagGetter === undefined || tag === "Float64Array") &&
    !hasOwn.call(data, "length")
  );
}

/**
 * Validate a real `Float64Array` channel buffer using the native `TypedArray`
 * `Symbol.toStringTag` internal-slot check (preventing prototype-spoofed arrays,
 * `DataView`, or non-float typed arrays) and return a fresh defensive copy with
 * every sample checked against `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`
 * before FTZ canonicalization (**CWE-20 / CWE-400**).
 */
export function validateFloat64Channel(
  data: unknown,
  field: string,
  maxFrames: number = MAX_TOTAL_FRAMES,
): Float64Array {
  const safeField = safeText(field);
  if (!isRealFloat64Array(data)) {
    throw new InvalidParameterError(
      safeField,
      `must be a Float64Array, got ${safeFormatValue(data)}`,
    );
  }
  const len = data.length;
  if (len === 0) {
    throw new InvalidParameterError(safeField, "audio source must contain at least 1 frame");
  }
  if (len > maxFrames) {
    throw new LimitExceededError("MAX_TOTAL_FRAMES", len, maxFrames);
  }
  const copy = new Float64Array(len);
  for (let i = 0; i < len; i++) {
    copy[i] = validateFiniteRange("sample", data[i], -MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE);
  }
  return copy;
}
