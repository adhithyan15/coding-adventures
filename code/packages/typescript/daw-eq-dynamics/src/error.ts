/**
 * Error taxonomy, CWE-20/190/369/400/674/681/1321/1333 guards, FTZ denormal
 * flushing, overflow-safe scaled power accumulators, and shared true-peak /
 * Float64Array block-validation helpers for `daw-eq-dynamics` (`DAW05`).
 */

/** Minimum supported sample rate in Hertz for EQ and dynamics (**CWE-369**). */
export const MIN_SAMPLE_RATE_HZ = 1.0;

/**
 * Minimum supported sample rate in Hertz for ITU-R BS.1770 K-weighting bilinear
 * pre-warping (`1681.97 Hz` shelf must stay strictly below Nyquist) (**CWE-20 / CWE-369**).
 */
export const MIN_LOUDNESS_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Maximum supported channels per processor (**CWE-400**). */
export const MAX_CHANNELS = 16;

/** Maximum frames processed in a single `processBlock` call (**CWE-400**). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum bands supported by `ParametricEq` (**CWE-400**). */
export const MAX_EQ_BANDS = 8;

/** Nyquist safety ratio (`freqHz < 0.495 * sampleRateHz`) (**CWE-20**). */
export const NYQUIST_GUARD_RATIO = 0.495;

/** Minimum positive Q / resonance factor (**CWE-369**). */
export const MIN_Q = 1.0e-4;

/** Maximum Q / resonance factor (**CWE-20 / CWE-400**). */
export const MAX_Q = 1_000.0;

/** Minimum EQ peaking/shelf gain in decibels (**CWE-20**). */
export const MIN_EQ_GAIN_DB = -36.0;

/** Maximum EQ peaking/shelf gain in decibels (**CWE-20**). */
export const MAX_EQ_GAIN_DB = 36.0;

/** Minimum compressor / gate ratio (`1.0:1` = unity) (**CWE-369**). */
export const MIN_RATIO = 1.0;

/** Maximum compressor / gate ratio (`100.0:1`) (**CWE-20**). */
export const MAX_RATIO = 100.0;

/** Minimum soft-knee width in decibels (**CWE-20**). */
export const MIN_KNEE_DB = 0.0;

/** Maximum soft-knee width in decibels (**CWE-20**). */
export const MAX_KNEE_DB = 48.0;

/** Maximum lookahead time in milliseconds for compressor and brickwall limiter (**CWE-400**). */
export const MAX_LOOKAHEAD_MS = 50.0;

/** Minimum dynamics threshold in dBFS (**CWE-20**). */
export const MIN_THRESHOLD_DB = -120.0;

/** Maximum compressor threshold in dBFS (**CWE-20**). */
export const MAX_THRESHOLD_DB = 24.0;

/** Minimum limiter brickwall ceiling in dBFS (**CWE-20**). */
export const MIN_CEILING_DB = -60.0;

/** Maximum limiter brickwall ceiling in dBFS (**CWE-20**). */
export const MAX_CEILING_DB = 0.0;

/** Minimum noise-gate attenuation floor in dB (**CWE-20**). */
export const MIN_GATE_FLOOR_DB = -120.0;

/** Maximum noise-gate attenuation floor in dB (**CWE-20**). */
export const MAX_GATE_FLOOR_DB = 0.0;

/** Minimum noise-gate hysteresis in dB (**CWE-20**). */
export const MIN_HYSTERESIS_DB = 0.0;

/** Maximum noise-gate hysteresis in dB (**CWE-20**). */
export const MAX_HYSTERESIS_DB = 24.0;

/** Maximum attack time in milliseconds (**CWE-400**). */
export const MAX_ATTACK_MS = 5_000.0;

/** Maximum hold time in milliseconds (**CWE-400**). */
export const MAX_HOLD_MS = 10_000.0;

/** Maximum release time in milliseconds (**CWE-400**). */
export const MAX_RELEASE_MS = 10_000.0;

/** Minimum compressor makeup gain in dB (**CWE-20**). */
export const MIN_MAKEUP_DB = -36.0;

/** Maximum compressor makeup gain in dB (**CWE-20**). */
export const MAX_MAKEUP_DB = 36.0;

/** Minimum RMS integration window in milliseconds (**CWE-20 / CWE-369**). */
export const MIN_RMS_WINDOW_MS = 0.1;

/** Maximum RMS integration window in milliseconds (**CWE-400**). */
export const MAX_RMS_WINDOW_MS = 500.0;

/** Floor for dBFS / LUFS silent readings (`-144.0`). */
export const MIN_GAIN_DB = -144.0;

/** Flush-to-Zero (FTZ) threshold: subnormals and magnitudes below `1.0e-30` flush to `+0.0`. */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/**
 * Fractional 4x polyphase FIR interpolation taps (phases `0.25`, `0.50`, `0.75`)
 * per ITU-R BS.1770-4; phase `0.00` is the exact sample `[0.0, 1.0, 0.0, 0.0]`.
 */
export const TRUE_PEAK_PHASES: readonly (readonly [number, number, number, number])[] = [
  [-0.0703125, 0.8671875, 0.2265625, -0.0234375],
  [-0.0625, 0.5625, 0.5625, -0.0625],
  [-0.0234375, 0.2265625, 0.8671875, -0.0703125],
];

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

/**
 * Read an own property from a plain object or array without consulting
 * `Object.prototype` (**CWE-1321**).
 */
export function readOwn(obj: object, key: string): unknown {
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
 * objects such as `Object.setPrototypeOf([], Float64Array.prototype)`).
 */
export function isFloat64Array(x: unknown): x is Float64Array {
  if (!ArrayBuffer.isView(x) || !(x instanceof Float64Array)) {
    return false;
  }
  if (TYPED_ARRAY_TAG_GETTER !== undefined) {
    return TYPED_ARRAY_TAG_GETTER.call(x) === "Float64Array";
  }
  return true;
}

/**
 * Base closed error class thrown by all `daw-eq-dynamics` APIs.
 */
export class EqDynamicsError extends Error {
  readonly variant: string;

  constructor(variant: string, message: string) {
    const safeVariant = safeText(variant);
    const safeMessage = safeText(message);
    super(safeMessage);
    this.name = "EqDynamicsError";
    this.variant = safeVariant;
  }
}

/** A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**). */
export class NonFiniteInputError extends EqDynamicsError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("NON_FINITE", `non-finite input (NaN/Inf) for '${f}'`);
    this.name = "NonFiniteInputError";
    this.field = f;
  }
}

/** A scalar parameter fell outside its valid domain (**CWE-20**). */
export class OutOfRangeError extends EqDynamicsError {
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

/** A divisor parameter (`sampleRateHz`, `q`, `ratio`, etc.) was zero (**CWE-369**). */
export class ZeroDivisionError extends EqDynamicsError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIVISION", `zero divisor rejected for '${f}'`);
    this.name = "ZeroDivisionError";
    this.field = f;
  }
}

/** A dimension (`channels`, etc.) was zero (**CWE-20 / CWE-369**). */
export class ZeroDimensionError extends EqDynamicsError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIMENSION", `zero dimension rejected for '${f}'`);
    this.name = "ZeroDimensionError";
    this.field = f;
  }
}

/** A structural cap (`MAX_CHANNELS`, `MAX_EQ_BANDS`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**). */
export class LimitExceededError extends EqDynamicsError {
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

/** Checked integer arithmetic overflowed (**CWE-190**). */
export class CheckedOverflowError extends EqDynamicsError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("CHECKED_OVERFLOW", `checked integer overflow computing '${f}'`);
    this.name = "CheckedOverflowError";
    this.field = f;
  }
}

/** Filter pole-radius or Jury stability check failed (`|p| >= 1`) (**CWE-20**). */
export class UnstableFilterError extends EqDynamicsError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("UNSTABLE_FILTER", `filter failed pole stability check: ${d}`);
    this.name = "UnstableFilterError";
    this.detail = d;
  }
}

/** Audio or sidechain buffer shapes/aliasing did not match expected invariants. */
export class ShapeMismatchError extends EqDynamicsError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("SHAPE_MISMATCH", `audio buffer shape mismatch: ${d}`);
    this.name = "ShapeMismatchError";
    this.detail = d;
  }
}

/** Internal DSP computation produced a non-finite value. */
export class NonFiniteOutputError extends EqDynamicsError {
  constructor() {
    super("NON_FINITE_OUTPUT", "DSP output became non-finite");
    this.name = "NonFiniteOutputError";
  }
}

/** An input argument had an invalid runtime type or structure (**CWE-20**). */
export class InvalidInputError extends EqDynamicsError {
  constructor(message: string) {
    super("INVALID_INPUT", safeText(message));
    this.name = "InvalidInputError";
  }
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
 * Validate a finite scalar within `[lo, hi]`.
 *
 * Validates `lo`/`hi` finiteness and `lo <= hi` before comparison, and checks raw bounds
 * BEFORE FTZ canonicalization so negative subnormals such as `-5e-324` are rejected
 * on `[0.0, hi]` instead of silently flushing to `+0.0`.
 */
export function validateRange(field: string, value: unknown, lo: number, hi: number): number {
  const safeField = safeText(field);
  const min = validateFinite("min", lo);
  const max = validateFinite("max", hi);
  if (min > max) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${min}, ${max}]`);
  }
  const v = validateFinite(safeField, value);
  if (v < min || v > max) {
    throw new OutOfRangeError(safeField, `must be in [${min}, ${max}], got ${v}`);
  }
  return flushDenormalUnchecked(v);
}

/**
 * Validate a positive divisor parameter (`0.0` / `-0.0` -> `ZeroDivisionError`,
 * outside `[lo, hi]` -> `OutOfRangeError`). Validates `lo`/`hi` finiteness and `lo <= hi`
 * before comparison, and checks value BEFORE any FTZ canonicalization.
 */
export function validatePositiveNonzero(field: string, value: unknown, lo: number, hi: number): number {
  const safeField = safeText(field);
  const min = validateFinite("min", lo);
  const max = validateFinite("max", hi);
  if (min > max) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${min}, ${max}]`);
  }
  const v = validateFinite(safeField, value);
  if (v === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  if (v < min || v > max) {
    throw new OutOfRangeError(safeField, `must be in [${min}, ${max}], got ${v}`);
  }
  return v;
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
  return value;
}

/** Validate general DSP sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`. */
export function validateSampleRate(sampleRateHz: unknown): number {
  const rate = validatePositiveNonzero(
    "sample_rate_hz",
    sampleRateHz,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
  );
  if (!Number.isFinite(1.0 / rate)) {
    throw new OutOfRangeError("sample_rate_hz", "reciprocal sample rate is non-finite");
  }
  return rate;
}

/** Validate loudness meter sample rate in `[MIN_LOUDNESS_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`. */
export function validateLoudnessSampleRate(sampleRateHz: unknown): number {
  return validatePositiveNonzero(
    "sample_rate_hz",
    sampleRateHz,
    MIN_LOUDNESS_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
  );
}

/** Validate channel count as a safe integer in `1..=MAX_CHANNELS`. */
export function validateChannels(channels: unknown): number {
  if (typeof channels !== "number") {
    throw new InvalidInputError(`channels must be a safe integer; got ${safeFormatValue(channels)}`);
  }
  if (!Number.isFinite(channels)) {
    throw new NonFiniteInputError("channels");
  }
  if (!Number.isSafeInteger(channels)) {
    throw new OutOfRangeError("channels", `must be a safe integer, got ${channels}`);
  }
  if (channels === 0) {
    throw new ZeroDimensionError("channels");
  }
  if (channels < 0) {
    throw new OutOfRangeError("channels", `must be >= 1, got ${channels}`);
  }
  if (channels > MAX_CHANNELS) {
    throw new LimitExceededError("MAX_CHANNELS", channels, MAX_CHANNELS);
  }
  return channels;
}

/** Convert validated milliseconds in `[0.0, maxMs]` to discrete sample frames (**CWE-190**). */
export function msToSamples(
  field: string,
  ms: unknown,
  maxMs: number,
  sampleRateHz: unknown,
): number {
  const safeField = safeText(field);
  const maxBound = validateFinite("max_ms", maxMs);
  if (maxBound < 0.0) {
    throw new OutOfRangeError(safeField, `max_ms must be >= 0, got ${maxBound}`);
  }
  const validatedMs = validateRange(safeField, ms, 0.0, maxBound);
  const rate = validateSampleRate(sampleRateHz);
  if (validatedMs === 0.0) {
    return 0;
  }
  const raw = (validatedMs * 0.001) * rate;
  if (!Number.isFinite(raw) || raw < 0.0) {
    throw new CheckedOverflowError(safeField);
  }
  const rounded = Math.round(raw);
  if (!Number.isSafeInteger(rounded)) {
    throw new CheckedOverflowError(safeField);
  }
  return rounded;
}

/** Compute single-pole exponential smoothing coefficient `exp(-1 / (ms * 0.001 * fs))`. */
export function timeConstantCoeff(ms: number, sampleRateHz: number): number {
  if (ms <= 0.0) {
    return 0.0;
  }
  const samples = (ms * 0.001) * sampleRateHz;
  if (samples <= 0.0 || !Number.isFinite(samples)) {
    return 0.0;
  }
  const c = Math.exp(-1.0 / samples);
  return Math.max(0.0, Math.min(1.0, c));
}

/** Convert finite decibels to linear amplitude `10^(db / 20)`. */
export function dbToLinear(db: unknown): number {
  const d = validateFinite("db", db);
  const lin = Math.pow(10.0, d / 20.0);
  if (!Number.isFinite(lin)) {
    throw new OutOfRangeError("db", `linear conversion overflowed for ${d} dB`);
  }
  return flushDenormalUnchecked(lin);
}

/** Convert non-negative finite linear amplitude to dBFS floored at finite `floorDb`. */
export function linearToDbFloored(amp: number, floorDb: number): number {
  const linear = validateFinite("linear", amp);
  const floor = validateFinite("floor_db", floorDb);
  if (linear < 0.0) {
    throw new OutOfRangeError("linear", `must be >= 0, got ${linear}`);
  }
  if (linear === 0.0) {
    return flushDenormalUnchecked(floor);
  }
  const db = 20.0 * Math.log10(linear);
  if (!Number.isFinite(db)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(Math.max(db, floor));
}

/** Return true if two non-empty `Float64Array` views overlap in memory. */
function float64BuffersAlias(a: Float64Array, b: Float64Array): boolean {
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

/**
 * Validate a planar array of `Float64Array` channel buffers:
 * - Rejects `null`, `undefined`, non-arrays, non-`Float64Array` elements (including `DataView`, `number[]`, prototype-spoofed arrays)
 * - Checks channel count against `expectedChannels` (or `1..=MAX_CHANNELS` when `null`)
 * - Checks uniform frame length `<= MAX_BLOCK_FRAMES`
 * - When `forbidAlias` is true and `frames > 0`, rejects any aliased/overlapping channels (`ch[i] === ch[j]` or overlapping views)
 * - Validates every sample is finite (**CWE-20**) before any DSP state mutation
 */
export function validateAudioBlock(
  expectedChannels: number | null,
  channels: unknown,
  forbidAlias: boolean,
): number {
  if (expectedChannels !== null) {
    validateChannels(expectedChannels);
  }
  if (!Array.isArray(channels)) {
    throw new InvalidInputError(
      `channels must be an array of Float64Array buffers; got ${safeFormatValue(channels)}`,
    );
  }
  if (expectedChannels === null) {
    if (channels.length === 0) {
      throw new ZeroDimensionError("channels");
    }
    if (channels.length > MAX_CHANNELS) {
      throw new LimitExceededError("MAX_CHANNELS", channels.length, MAX_CHANNELS);
    }
  } else if (channels.length !== expectedChannels) {
    throw new ShapeMismatchError(
      `expected ${expectedChannels} channels, got ${channels.length}`,
    );
  }

  for (let i = 0; i < channels.length; i++) {
    const ch = readOwn(channels, String(i));
    if (!isFloat64Array(ch)) {
      throw new InvalidInputError(
        `channel ${i} must be a Float64Array; got ${safeFormatValue(ch)}`,
      );
    }
  }

  const typedChannels = channels as readonly Float64Array[];
  const frames = typedChannels.length > 0 ? typedChannels[0].length : 0;
  if (!Number.isSafeInteger(frames) || frames < 0) {
    throw new ShapeMismatchError(`invalid frame length ${safeFormatValue(frames)}`);
  }
  if (frames > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES);
  }

  for (let i = 0; i < typedChannels.length; i++) {
    const ch = typedChannels[i];
    if (ch.length !== frames) {
      throw new ShapeMismatchError(
        `channel ${i} length ${ch.length} does not match channel 0 length ${frames}`,
      );
    }
    if (forbidAlias && frames > 0) {
      for (let j = i + 1; j < typedChannels.length; j++) {
        if (float64BuffersAlias(ch, typedChannels[j])) {
          throw new ShapeMismatchError(
            `channel ${i} and channel ${j} buffers must not alias or overlap`,
          );
        }
      }
    }
    for (let f = 0; f < frames; f++) {
      if (!Number.isFinite(ch[f])) {
        throw new NonFiniteInputError("sample");
      }
    }
  }

  return frames;
}

/** Validate mutable multi-channel `Float64Array[]` block (no channel aliasing or overlap). */
export function validateMutableAudioBlock(expectedChannels: number, channels: unknown): number {
  return validateAudioBlock(expectedChannels, channels, true);
}

/** Validate multi-channel `Float64Array[]` block for read-only processors (no channel aliasing or overlap). */
export function validateReadonlyAudioBlock(expectedChannels: number, channels: unknown): number {
  return validateAudioBlock(expectedChannels, channels, true);
}

/**
 * Validate optional external sidechain `Float64Array[]` buffers:
 * accepts mono (`1` channel) or channel-matched (`mainChannels`), exact `expectedFrames`,
 * rejects aliasing against mutable `mainChannelsBuffers` when `expectedFrames > 0`,
 * and checks every sample is finite.
 */
export function validateSidechainBlock(
  mainChannels: number,
  expectedFrames: number,
  mainChannelBuffers: readonly Float64Array[],
  sidechain: unknown,
): void {
  validateChannels(mainChannels);
  validateSafeNonNegInt("expected_frames", expectedFrames);
  if (!Array.isArray(sidechain)) {
    throw new InvalidInputError(
      `sidechain must be an array of Float64Array buffers; got ${safeFormatValue(sidechain)}`,
    );
  }
  if (sidechain.length === 0 || (sidechain.length !== 1 && sidechain.length !== mainChannels)) {
    throw new ShapeMismatchError(
      `sidechain channel count ${sidechain.length} must be 1 or match ${mainChannels}`,
    );
  }

  for (let i = 0; i < sidechain.length; i++) {
    const ch = readOwn(sidechain, String(i));
    if (!isFloat64Array(ch)) {
      throw new InvalidInputError(
        `sidechain channel ${i} must be a Float64Array; got ${safeFormatValue(ch)}`,
      );
    }
    if (ch.length !== expectedFrames) {
      throw new ShapeMismatchError(
        `sidechain channel ${i} length ${ch.length} does not match expected ${expectedFrames}`,
      );
    }
    if (expectedFrames > 0) {
      for (let m = 0; m < mainChannelBuffers.length; m++) {
        if (float64BuffersAlias(ch, mainChannelBuffers[m])) {
          throw new ShapeMismatchError(
            `sidechain channel ${i} must not alias mutable audio channel ${m}`,
          );
        }
      }
    }
    for (let f = 0; f < expectedFrames; f++) {
      if (!Number.isFinite(ch[f])) {
        throw new NonFiniteInputError("sidechain_sample");
      }
    }
  }
}

/**
 * Overflow-safe scaled power value representing `scale^2 * scaledVal`.
 *
 * By factoring out the running peak scale `scale`, squaring huge finite samples
 * such as `1e250` never overflows IEEE-754 `f64` (`1e308`) during RMS or LUFS
 * energy accumulation.
 */
export class ScaledPower {
  scale: number;
  scaledVal: number;

  constructor(scale = 0.0, scaledVal = 0.0) {
    this.scale = scale;
    this.scaledVal = scaledVal;
  }

  clone(): ScaledPower {
    return new ScaledPower(this.scale, this.scaledVal);
  }

  reset(): void {
    this.scale = 0.0;
    this.scaledVal = 0.0;
  }

  addWeighted(other: ScaledPower, weight: number): void {
    if (weight <= 0.0 || other.scale <= 0.0 || other.scaledVal <= 0.0) {
      return;
    }
    if (this.scale === 0.0) {
      this.scale = other.scale;
      this.scaledVal = weight * other.scaledVal;
    } else if (other.scale > this.scale) {
      const r = this.scale / other.scale;
      this.scaledVal = this.scaledVal * (r * r) + weight * other.scaledVal;
      this.scale = other.scale;
    } else {
      const r = other.scale / this.scale;
      this.scaledVal += weight * other.scaledVal * (r * r);
    }
  }

  divCount(count: number): ScaledPower {
    if (count <= 0 || this.scale <= 0.0 || this.scaledVal <= 0.0) {
      return new ScaledPower();
    }
    return new ScaledPower(this.scale, this.scaledVal / count);
  }

  emaStep(coeff: number, sample: ScaledPower): number {
    const newScale = Math.max(this.scale, sample.scale);
    if (newScale <= 0.0) {
      this.scale = 0.0;
      this.scaledVal = 0.0;
      return 0.0;
    }
    const rPrev = this.scale / newScale;
    const rIn = sample.scale / newScale;
    const nextScaled =
      coeff * this.scaledVal * (rPrev * rPrev) +
      (1.0 - coeff) * sample.scaledVal * (rIn * rIn);
    if (!Number.isFinite(nextScaled)) {
      throw new NonFiniteOutputError();
    }
    const level = newScale * Math.sqrt(Math.max(0.0, nextScaled));
    if (!Number.isFinite(level)) {
      throw new NonFiniteOutputError();
    }
    if (level === 0.0 || level < SUBNORMAL_THRESHOLD) {
      this.scale = 0.0;
      this.scaledVal = 0.0;
      return 0.0;
    }
    this.scale = level;
    this.scaledVal = 1.0;
    return level;
  }

  toLufs(): number | null {
    if (this.scale <= 0.0 || this.scaledVal <= 0.0) {
      return null;
    }
    const log10Power = 2.0 * Math.log10(this.scale) + Math.log10(this.scaledVal);
    const lufs = -0.691 + 10.0 * log10Power;
    if (!Number.isFinite(lufs)) {
      throw new NonFiniteOutputError();
    }
    return lufs;
  }
}

/**
 * Overflow-safe scaled squared-sample accumulator representing `scale^2 * scaledSumSq`.
 */
export class ScaledSqAccum {
  scale: number;
  scaledSumSq: number;

  constructor(scale = 0.0, scaledSumSq = 0.0) {
    this.scale = scale;
    this.scaledSumSq = scaledSumSq;
  }

  clone(): ScaledSqAccum {
    return new ScaledSqAccum(this.scale, this.scaledSumSq);
  }

  reset(): void {
    this.scale = 0.0;
    this.scaledSumSq = 0.0;
  }

  addSample(x: number): void {
    const a = Math.abs(x);
    if (a === 0.0) {
      return;
    }
    if (this.scale === 0.0) {
      this.scale = a;
      this.scaledSumSq = 1.0;
    } else if (a > this.scale) {
      const ratio = this.scale / a;
      this.scaledSumSq = this.scaledSumSq * (ratio * ratio) + 1.0;
      this.scale = a;
    } else {
      const ratio = a / this.scale;
      this.scaledSumSq += ratio * ratio;
    }
  }

  meanRms(count: number): number {
    if (count <= 0 || this.scale <= 0.0 || this.scaledSumSq <= 0.0) {
      return 0.0;
    }
    const val = this.scale * Math.sqrt(this.scaledSumSq / count);
    if (!Number.isFinite(val)) {
      throw new NonFiniteOutputError();
    }
    return flushDenormalUnchecked(val);
  }

  meanPower(count: number): ScaledPower {
    if (count <= 0 || this.scale <= 0.0 || this.scaledSumSq <= 0.0) {
      return new ScaledPower();
    }
    return new ScaledPower(this.scale, this.scaledSumSq / count);
  }
}

/**
 * Evaluate the maximum magnitude of the 3 fractional 4x polyphase FIR phases
 * over a 4-sample window `[x0, x1, x2, x3]`, with overflow scaling for huge inputs.
 */
export function evalPolyphaseWindow(x0: number, x1: number, x2: number, x3: number): number {
  const scale = Math.max(Math.abs(x0), Math.abs(x1), Math.abs(x2), Math.abs(x3));
  if (scale === 0.0) {
    return 0.0;
  }
  const denom = scale > 1.0e150 ? scale : 1.0;
  const sx0 = x0 / denom;
  const sx1 = x1 / denom;
  const sx2 = x2 / denom;
  const sx3 = x3 / denom;
  let peak = 0.0;
  for (let p = 0; p < 3; p++) {
    const coeffs = TRUE_PEAK_PHASES[p];
    const interp = (coeffs[0] * sx0 + coeffs[1] * sx1 + coeffs[2] * sx2 + coeffs[3] * sx3) * denom;
    if (!Number.isFinite(interp)) {
      throw new NonFiniteOutputError();
    }
    const ia = Math.abs(interp);
    if (ia > peak) {
      peak = ia;
    }
  }
  return peak;
}

/**
 * Evaluate the 4x polyphase FIR magnitude, saturating to `Number.MAX_VALUE` when
 * finite extreme inputs (`~Number.MAX_VALUE`) overshoot past `Number.MAX_VALUE`.
 */
export function evalPolyphaseWindowSaturating(x0: number, x1: number, x2: number, x3: number): number {
  const scale = Math.max(Math.abs(x0), Math.abs(x1), Math.abs(x2), Math.abs(x3));
  if (scale === 0.0) {
    return 0.0;
  }
  const denom = scale > 1.0e150 ? scale : 1.0;
  const sx0 = x0 / denom;
  const sx1 = x1 / denom;
  const sx2 = x2 / denom;
  const sx3 = x3 / denom;
  let peak = 0.0;
  for (let p = 0; p < 3; p++) {
    const coeffs = TRUE_PEAK_PHASES[p];
    const interp = (coeffs[0] * sx0 + coeffs[1] * sx1 + coeffs[2] * sx2 + coeffs[3] * sx3) * denom;
    const ia = Number.isFinite(interp) ? Math.abs(interp) : Number.MAX_VALUE;
    if (ia > peak) {
      peak = ia;
    }
  }
  return peak;
}

/**
 * Measure the exact 4x polyphase true-peak across a multi-channel `Float64Array` block.
 */
export function measureTruePeak(channels: readonly Float64Array[]): number {
  const frames = validateAudioBlock(null, channels, false);
  let peak = 0.0;
  for (let c = 0; c < channels.length; c++) {
    const ch = channels[c];
    for (let i = 0; i < frames; i++) {
      const a = Math.abs(ch[i]);
      if (a > peak) {
        peak = a;
      }
    }
    if (frames >= 2) {
      for (let i = 0; i < frames; i++) {
        const s0 = i === 0 ? 0.0 : ch[i - 1];
        const s1 = ch[i];
        const s2 = i + 1 < frames ? ch[i + 1] : 0.0;
        const s3 = i + 2 < frames ? ch[i + 2] : 0.0;
        const tp = evalPolyphaseWindow(s0, s1, s2, s3);
        if (tp > peak) {
          peak = tp;
        }
      }
    }
  }
  return flushDenormalUnchecked(peak);
}
