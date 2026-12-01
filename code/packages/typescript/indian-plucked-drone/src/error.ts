/**
 * Validation bounds, error taxonomy, deterministic SplitMix64 PRNG, and FTZ
 * numeric hygiene helpers for `@coding-adventures/indian-plucked-drone` (`IND02`).
 *
 * Every public constructor, setter, and audio-rendering entry point routes through
 * these fail-closed validators so hostile inputs (`NaN`, `±Inf`, zero divisors,
 * oversized string/mode/block counts, or non-passive bridge coefficients) are
 * rejected before any allocation or DSP state mutation occurs.
 */

/** Minimum supported audio sample rate in Hertz (**CWE-369**). */
export const MIN_SAMPLE_RATE_HZ = 8_000.0;

/** Maximum supported audio sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Minimum supported string fundamental frequency in Hertz (**CWE-400**). */
export const MIN_STRING_FREQ_HZ = 20.0;

/** Maximum supported string fundamental frequency in Hertz (**CWE-20**). */
export const MAX_STRING_FREQ_HZ = 12_000.0;

/** Maximum number of sympathetic *taraf* strings per bank (**CWE-400**). */
export const MAX_TARAF_STRINGS = 16;

/** Maximum total strings in any single instrument (**CWE-400**). */
export const MAX_STRINGS = 32;

/** Maximum samples permitted in a single `renderBlock` call (**CWE-400**). */
export const MAX_BLOCK_SAMPLES = 4_096;

/** Maximum modal resonances in a `ModalBodyResonator` (**CWE-400**). */
export const MAX_MODES = 32;

/** Hard upper bound on any waveguide circular delay buffer (**CWE-400**). */
export const MAX_DELAY_SAMPLES = 20_000;

/** Maximum upward *meend* string-pull pitch bend in cents (**CWE-20**). */
export const MAX_MEEND_CENTS = 700.0;

/** Maximum duration in seconds for pluck intervals or glide ramps (**CWE-400**). */
export const MAX_CONTROL_SECONDS = 60.0;

/** Flush-to-Zero (FTZ) threshold canonicalizing denormals and `-0.0` to `+0.0` (**CWE-20**). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const MAX_U64 = 0xffff_ffff_ffff_ffffn;
const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SCRAMBLE_1 = 0xbf58_476d_1ce4_e5b9n;
const SCRAMBLE_2 = 0x94d0_49bb_1331_11ebn;
const UNIT_DIVISOR = Number(1n << 53n);

function ftz(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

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
 * Base closed error class thrown by all `indian-plucked-drone` APIs.
 */
export class IndianInstrumentError extends Error {
  readonly variant: string;

  constructor(variant: string, message: string) {
    const safeVariant = safeText(variant);
    const safeMessage = safeText(message);
    super(safeMessage);
    this.name = "IndianInstrumentError";
    this.variant = safeVariant;
  }
}

/** A floating-point input (`NaN` or `±Inf`) was non-finite (**CWE-20**). */
export class NonFiniteInputError extends IndianInstrumentError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("NON_FINITE", `non-finite floating-point input for '${f}'`);
    this.name = "NonFiniteInputError";
    this.field = f;
  }
}

/** A numeric parameter violated its valid physical or security domain (**CWE-20**). */
export class OutOfRangeError extends IndianInstrumentError {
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

/** A divisor (such as sample rate, frequency, or threshold) was zero (**CWE-369**). */
export class ZeroDivisionError extends IndianInstrumentError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIVISION", `divisor '${f}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = f;
  }
}

/** A bounded resource limit (`MAX_TARAF_STRINGS`, `MAX_STRINGS`, `MAX_BLOCK_SAMPLES`, `MAX_MODES`) was exceeded (**CWE-400**). */
export class LimitExceededError extends IndianInstrumentError {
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

/** A required array or configuration list was empty (**CWE-20**). */
export class EmptyInputError extends IndianInstrumentError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("EMPTY_INPUT", `input '${f}' must not be empty`);
    this.name = "EmptyInputError";
    this.field = f;
  }
}

/** A buffer length or shape did not match the expected invariant (**CWE-20**). */
export class LengthMismatchError extends IndianInstrumentError {
  readonly field: string;
  readonly expected: number;
  readonly actual: number;

  constructor(field: string, expected: number, actual: number) {
    const f = safeText(field);
    super(
      "LENGTH_MISMATCH",
      `length mismatch for '${f}': expected ${safeFormatValue(expected)}, got ${safeFormatValue(actual)}`,
    );
    this.name = "LengthMismatchError";
    this.field = f;
    this.expected = expected;
    this.actual = actual;
  }
}

/** An internal DSP computation produced a non-finite floating-point value (**CWE-20**). */
export class NonFiniteOutputError extends IndianInstrumentError {
  constructor() {
    super("NON_FINITE_OUTPUT", "synthesis computation produced non-finite output");
    this.name = "NonFiniteOutputError";
  }
}

/** An input argument had an invalid runtime type, prototype, or structure (**CWE-20**). */
export class InvalidInputError extends IndianInstrumentError {
  constructor(message: string) {
    super("INVALID_INPUT", safeText(message));
    this.name = "InvalidInputError";
  }
}

/**
 * Validate a deterministic 64-bit unsigned seed (`bigint` in `[0, 2^64 - 1]` or
 * non-negative safe integer `number`), rejecting out-of-range values with `OutOfRangeError`.
 */
export function validateSeed(seed: unknown): bigint {
  if (typeof seed === "bigint") {
    if (seed < 0n || seed > MAX_U64) {
      throw new OutOfRangeError(
        "seed",
        `must be in [0, 0xffffffffffffffff], got ${safeFormatValue(seed)}`,
      );
    }
    return seed;
  }
  if (typeof seed === "number") {
    if (!Number.isFinite(seed)) {
      throw new NonFiniteInputError("seed");
    }
    if (!Number.isSafeInteger(seed) || seed < 0) {
      throw new OutOfRangeError(
        "seed",
        `must be a non-negative safe integer or bigint, got ${safeFormatValue(seed)}`,
      );
    }
    return BigInt(seed);
  }
  throw new InvalidInputError(
    `parameter 'seed' must be a bigint or non-negative safe integer; got ${safeFormatValue(seed)}`,
  );
}

/**
 * Deterministic 64-bit SplitMix64 PRNG (zero external dependencies).
 */
export class SplitMix64 {
  #state: bigint;

  /** Construct a new deterministic generator from `seed` (`bigint` in `[0, 2^64 - 1]` or non-negative safe integer). */
  constructor(seed: bigint | number) {
    this.#state = validateSeed(seed);
  }

  /** Clone the PRNG preserving exact internal 64-bit state. */
  clone(): SplitMix64 {
    return new SplitMix64(this.#state);
  }

  /** Generate the next pseudo-random unsigned 64-bit `bigint`. */
  nextU64(): bigint {
    this.#state = BigInt.asUintN(64, this.#state + GOLDEN_GAMMA);
    let z = this.#state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SCRAMBLE_1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SCRAMBLE_2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  /** Generate a uniform `number` in `[0.0, 1.0)`. */
  nextUnit(): number {
    return Number(this.nextU64() >> 11n) / UNIT_DIVISOR;
  }

  /** Generate a uniform bipolar `number` in `[-1.0, 1.0)`. */
  nextBipolar(): number {
    return this.nextUnit() * 2.0 - 1.0;
  }
}

/**
 * Flush IEEE 754 subnormals, `-0.0`, and tiny denormal tails (`|x| < SUBNORMAL_THRESHOLD`)
 * to canonical `+0.0`. Throws `NonFiniteOutputError` if `x` is not a finite number.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  return ftz(x);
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
 * Validate `sampleRateHz` in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`).
 */
export function validateSampleRate(sampleRateHz: unknown): number {
  const rate = validateFinite("sample_rate_hz", sampleRateHz);
  if (rate === 0.0) {
    throw new ZeroDivisionError("sample_rate_hz");
  }
  if (rate < MIN_SAMPLE_RATE_HZ || rate > MAX_SAMPLE_RATE_HZ) {
    throw new OutOfRangeError(
      "sample_rate_hz",
      `must be in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}], got ${rate}`,
    );
  }
  return rate;
}

/**
 * Validate a string fundamental frequency in `[MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ]` (`[20, 12000]`).
 */
export function validateFreqHz(field: string, freqHz: unknown): number {
  const safeField = safeText(field);
  const f = validateFinite(safeField, freqHz);
  if (f === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  if (f < MIN_STRING_FREQ_HZ || f > MAX_STRING_FREQ_HZ) {
    throw new OutOfRangeError(
      safeField,
      `must be in [${MIN_STRING_FREQ_HZ}, ${MAX_STRING_FREQ_HZ}], got ${f}`,
    );
  }
  return f;
}

/**
 * Validate a string fundamental frequency in `[MIN_STRING_FREQ_HZ, min(MAX_STRING_FREQ_HZ, 0.45 * sampleRateHz)]`.
 */
export function validateFrequency(field: string, freqHz: unknown, sampleRateHz: unknown): number {
  const safeField = safeText(field);
  const sr = validateSampleRate(sampleRateHz);
  const f = validateFinite(safeField, freqHz);
  if (f === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  const nyquistCap = Math.min(sr * 0.45, MAX_STRING_FREQ_HZ);
  if (f < MIN_STRING_FREQ_HZ || f > nyquistCap) {
    throw new OutOfRangeError(
      safeField,
      `must be in [${MIN_STRING_FREQ_HZ}, ${nyquistCap}], got ${f}`,
    );
  }
  return f;
}

/**
 * Validate a value in `[min, max]`.
 *
 * Validates `min`/`max` finiteness and `min <= max` before comparison, and checks raw bounds
 * BEFORE FTZ canonicalization so negative subnormals such as `-5e-324` are rejected
 * on `[0.0, max]` instead of silently flushing to `+0.0`.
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
    throw new OutOfRangeError(safeField, `must be in [${lo}, ${hi}], got ${v}`);
  }
  return ftz(v);
}

/**
 * Validate a normalized value in `[0.0, 1.0]`.
 */
export function validateUnitInterval(field: string, value: unknown): number {
  return validateRange(field, value, 0.0, 1.0);
}

/**
 * Validate a strictly positive value in `[SUBNORMAL_THRESHOLD, max]`, rejecting zero and subnormals.
 */
export function validatePositiveBounded(field: string, value: unknown, max: number): number {
  const safeField = safeText(field);
  const hi = validateFinite("max", max);
  if (hi < SUBNORMAL_THRESHOLD) {
    throw new OutOfRangeError(safeField, `invalid upper bound ${hi} < ${SUBNORMAL_THRESHOLD}`);
  }
  const v = validateFinite(safeField, value);
  if (v === 0.0) {
    throw new ZeroDivisionError(safeField);
  }
  if (v < SUBNORMAL_THRESHOLD || v > hi) {
    throw new OutOfRangeError(
      safeField,
      `must be in [${SUBNORMAL_THRESHOLD}, ${hi}], got ${v}`,
    );
  }
  return v;
}

/**
 * Validate passive bridge admittance `|k| < 1.0`.
 */
export function validateBridgeAdmittance(k: unknown): number {
  const v = validateFinite("bridge_admittance", k);
  if (Math.abs(v) >= 1.0) {
    throw new OutOfRangeError(
      "bridge_admittance",
      `passive coupling requires |k| < 1.0, got ${v}`,
    );
  }
  return ftz(v);
}

/**
 * Validate upward *meend* pitch bend in `[0.0, MAX_MEEND_CENTS]`.
 */
export function validateMeendCents(cents: unknown): number {
  return validateRange("meend_cents", cents, 0.0, MAX_MEEND_CENTS);
}

function validateSafeCount(field: string, value: unknown): number {
  const safeField = safeText(field);
  if (typeof value !== "number") {
    throw new InvalidInputError(
      `parameter '${safeField}' must be a non-negative safe integer; got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw new NonFiniteInputError(safeField);
  }
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new OutOfRangeError(
      safeField,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/**
 * Validate `renderBlock` buffer length `<= MAX_BLOCK_SAMPLES` (**CWE-400**).
 */
export function validateBlockLen(len: unknown): number {
  const n = validateSafeCount("block_len", len);
  if (n > MAX_BLOCK_SAMPLES) {
    throw new LimitExceededError("MAX_BLOCK_SAMPLES", n, MAX_BLOCK_SAMPLES);
  }
  return n;
}

/**
 * Validate a sympathetic string count `<= MAX_TARAF_STRINGS` (**CWE-400**).
 */
export function validateTarafCount(count: unknown): number {
  const n = validateSafeCount("taraf_count", count);
  if (n > MAX_TARAF_STRINGS) {
    throw new LimitExceededError("MAX_TARAF_STRINGS", n, MAX_TARAF_STRINGS);
  }
  return n;
}

/**
 * Validate a non-empty string count in `1..=MAX_STRINGS` (**CWE-400**).
 */
export function validateStringCount(field: string, count: unknown): number {
  const safeField = safeText(field);
  const n = validateSafeCount(safeField, count);
  if (n === 0) {
    throw new EmptyInputError(safeField);
  }
  if (n > MAX_STRINGS) {
    throw new LimitExceededError("MAX_STRINGS", n, MAX_STRINGS);
  }
  return n;
}

/**
 * Validate modal body count `<= MAX_MODES` (**CWE-400**).
 */
export function validateModeCount(count: unknown): number {
  const n = validateSafeCount("mode_count", count);
  if (n > MAX_MODES) {
    throw new LimitExceededError("MAX_MODES", n, MAX_MODES);
  }
  return n;
}
