/**
 * Error taxonomy, CWE-20/190/369/400/674/681/1321/1333 validation guards,
 * FTZ denormal flushing, and deterministic `SplitMix64` PRNG for
 * `synth-subtractive` (`SYN01`).
 */

/** Minimum supported sample rate in Hertz (**CWE-369**). */
export const MIN_SAMPLE_RATE_HZ = 1.0;

/** Maximum supported sample rate in Hertz (**CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000.0;

/** Maximum frames processed in a single `processBlock` / `renderBlock` call (**CWE-400**). */
export const MAX_BLOCK_FRAMES = 65_536;

/** Maximum unison oscillator voices in `PolyBlepOscillator` (**CWE-400**). */
export const MAX_UNISON = 8;

/** Maximum polyphonic voices in `VoiceAllocator` and `SubtractiveSynth` (**CWE-400**). */
export const MAX_VOICES = 64;

/** Minimum oscillator frequency in Hertz preventing subnormal phase increments (**CWE-20 / CWE-369**). */
export const MIN_OSC_FREQ_HZ = 0.01;

/** Upper oscillator frequency guard relative to sample rate (`freqHz <= 0.495 * sr`) (**CWE-20**). */
export const OSC_NYQUIST_RATIO = 0.495;

/** Minimum square-wave PWM duty cycle (**CWE-20**). */
export const MIN_DUTY_CYCLE = 0.05;

/** Maximum square-wave PWM duty cycle (**CWE-20**). */
export const MAX_DUTY_CYCLE = 0.95;

/** Maximum unison detune spread in cents (**CWE-20**). */
export const MAX_DETUNE_CENTS = 1200.0;

/** Minimum filter cutoff frequency in Hertz (**CWE-20 / CWE-369**). */
export const MIN_CUTOFF_HZ = 20.0;

/** Upper filter cutoff ratio relative to sample rate (`cutoffHz <= 0.45 * sr`) (**CWE-20**). */
export const FILTER_NYQUIST_RATIO = 0.45;

/** Maximum resonance for `ZdfSvfFilter` (`k = 2 * (1 - r) >= 0.01`) (**CWE-20**). */
export const MAX_SVF_RESONANCE = 0.995;

/** Maximum resonance for `LadderFilter` (`k = 4 * r <= 3.96 < 4.0`) (**CWE-20**). */
export const MAX_LADDER_RESONANCE = 0.99;

/** Minimum filter saturation drive (**CWE-20 / CWE-369**). */
export const MIN_FILTER_DRIVE = 0.1;

/** Maximum filter saturation drive (**CWE-20**). */
export const MAX_FILTER_DRIVE = 10.0;

/** Maximum per-stage ADSR duration in seconds (**CWE-400**). */
export const MAX_ADSR_SECONDS = 60.0;

/** Maximum LFO rate in Hertz (**CWE-20**). */
export const MAX_LFO_RATE_HZ = 100.0;

/** Maximum MPE pitch-bend magnitude in semitones (`±96`) (**CWE-20**). */
export const MAX_PITCH_BEND_SEMITONES = 96.0;

/** Maximum oscillator-2 detune offset in semitones (`±24`) (**CWE-20**). */
export const MAX_OSC_DETUNE_SEMITONES = 24.0;

/** Maximum modulation depth in octaves (`±8`) (**CWE-20**). */
export const MAX_ENV_DEPTH_OCTAVES = 8.0;

/** Maximum master output gain (**CWE-20**). */
export const MAX_MASTER_GAIN = 2.0;

/** Maximum MIDI channel index (`0..=15`) (**CWE-20**). */
export const MAX_MIDI_CHANNEL = 15;

/** Maximum MIDI note number (`0..=127`) (**CWE-20**). */
export const MAX_MIDI_NOTE = 127;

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

/**
 * Base closed error class thrown by all `synth-subtractive` APIs.
 */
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

/** A divisor parameter (`sample_rate_hz`, `freq_hz`, `cutoff_hz`, `drive`, etc.) was zero (**CWE-369**). */
export class ZeroDivisionError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIVISION", `division by zero: '${f}' must be non-zero`);
    this.name = "ZeroDivisionError";
    this.field = f;
  }
}

/** A dimension (`unison`, `max_voices`) was zero (**CWE-20 / CWE-369**). */
export class ZeroDimensionError extends SynthError {
  readonly field: string;

  constructor(field: string) {
    const f = safeText(field);
    super("ZERO_DIMENSION", `dimension '${f}' must be >= 1`);
    this.name = "ZeroDimensionError";
    this.field = f;
  }
}

/** A structural cap (`MAX_VOICES`, `MAX_UNISON`, `MAX_BLOCK_FRAMES`) was exceeded (**CWE-400**). */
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

/** Buffer lengths, stereo shapes, or aliasing invariants did not match expectations. */
export class ShapeMismatchError extends SynthError {
  readonly detail: string;

  constructor(detail: string) {
    const d = safeText(detail);
    super("SHAPE_MISMATCH", `buffer or config shape mismatch: ${d}`);
    this.name = "ShapeMismatchError";
    this.detail = d;
  }
}

/** Internal DSP computation produced a non-finite sample. */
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
 * Flushes IEEE-754 subnormals (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` to `+0.0`,
 * rejecting `NaN`, `±Inf`, and non-numbers with `NonFiniteOutputError`.
 */
export function flushDenormal(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new NonFiniteOutputError();
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Validates a finite floating-point scalar (**CWE-20**).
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
  return value === 0 ? 0 : value;
}

/**
 * Validates a finite floating-point scalar within closed bounds `[min, max]` (**CWE-20**).
 *
 * Checks `min`/`max` finiteness and `min <= max`, and checks raw value bounds BEFORE
 * FTZ canonicalization so negative subnormals such as `-5e-324` fail on `[0.0, max]`.
 */
export function validateRange(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
  const safeField = safeText(field);
  const min = validateFinite("min", lo);
  const max = validateFinite("max", hi);
  if (min > max) {
    throw new OutOfRangeError(safeField, `invalid range bounds [${min}, ${max}]`);
  }
  const v = validateFinite(safeField, value);
  if (v < min || v > max) {
    throw new OutOfRangeError(safeField, `${v} not in [${min}, ${max}]`);
  }
  if (v === 0.0 || Math.abs(v) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return v;
}

/**
 * Validates a positive non-zero scalar within `[lo, hi]` (**CWE-20 / CWE-369**).
 */
export function validatePositiveNonzero(
  field: string,
  value: unknown,
  lo: number,
  hi: number,
): number {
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
    throw new OutOfRangeError(safeField, `${v} not in [${min}, ${max}]`);
  }
  if (v < 0.0) {
    throw new OutOfRangeError(safeField, `${v} must be positive`);
  }
  if (Math.abs(v) < SUBNORMAL_THRESHOLD) {
    throw new ZeroDivisionError(safeField);
  }
  return v;
}

/**
 * Validates sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (**CWE-369 / CWE-400**).
 */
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

function validateSafeInt(field: string, value: unknown): number {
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

/**
 * Validates block frame count `0 <= frames <= MAX_BLOCK_FRAMES` (**CWE-400**).
 */
export function validateBlockFrames(frames: unknown): number {
  const n = validateSafeInt("frames", frames);
  if (n < 0) {
    throw new OutOfRangeError("frames", `must be >= 0, got ${n}`);
  }
  if (n > MAX_BLOCK_FRAMES) {
    throw new LimitExceededError("MAX_BLOCK_FRAMES", n, MAX_BLOCK_FRAMES);
  }
  return n;
}

/**
 * Validates unison voice count in `1..=MAX_UNISON` (**CWE-369 / CWE-400**).
 */
export function validateUnison(unison: unknown): number {
  const n = validateSafeInt("unison", unison);
  if (n === 0) {
    throw new ZeroDimensionError("unison");
  }
  if (n < 0) {
    throw new OutOfRangeError("unison", `must be >= 1, got ${n}`);
  }
  if (n > MAX_UNISON) {
    throw new LimitExceededError("MAX_UNISON", n, MAX_UNISON);
  }
  return n;
}

/**
 * Validates polyphonic voice count in `1..=MAX_VOICES` (**CWE-369 / CWE-400**).
 */
export function validateVoices(voices: unknown): number {
  const n = validateSafeInt("max_voices", voices);
  if (n === 0) {
    throw new ZeroDimensionError("max_voices");
  }
  if (n < 0) {
    throw new OutOfRangeError("max_voices", `must be >= 1, got ${n}`);
  }
  if (n > MAX_VOICES) {
    throw new LimitExceededError("MAX_VOICES", n, MAX_VOICES);
  }
  return n;
}

/**
 * Validates oscillator frequency in `[MIN_OSC_FREQ_HZ, OSC_NYQUIST_RATIO * sr]` (**CWE-20 / CWE-369**).
 */
export function validateOscFrequency(freqHz: unknown, sampleRateHz: unknown): number {
  const sr = validateSampleRate(sampleRateHz);
  const hz = validateFinite("freq_hz", freqHz);
  if (hz === 0.0) {
    throw new ZeroDivisionError("freq_hz");
  }
  const maxHz = OSC_NYQUIST_RATIO * sr;
  if (hz < MIN_OSC_FREQ_HZ || hz > maxHz) {
    throw new OutOfRangeError("freq_hz", `${hz} not in [${MIN_OSC_FREQ_HZ}, ${maxHz}]`);
  }
  return hz;
}

/**
 * Validates filter cutoff in `[MIN_CUTOFF_HZ, FILTER_NYQUIST_RATIO * sr]` (**CWE-20 / CWE-369**).
 */
export function validateFilterCutoff(cutoffHz: unknown, sampleRateHz: unknown): number {
  const sr = validateSampleRate(sampleRateHz);
  const hz = validateFinite("cutoff_hz", cutoffHz);
  if (hz === 0.0) {
    throw new ZeroDivisionError("cutoff_hz");
  }
  const maxHz = FILTER_NYQUIST_RATIO * sr;
  if (maxHz < MIN_CUTOFF_HZ || hz < MIN_CUTOFF_HZ || hz > maxHz) {
    throw new OutOfRangeError("cutoff_hz", `${hz} not in [${MIN_CUTOFF_HZ}, ${maxHz}]`);
  }
  return hz;
}

/**
 * Validates a unit interval `[0.0, 1.0]` parameter (**CWE-20**).
 */
export function validateUnit(field: string, value: unknown): number {
  return validateRange(field, value, 0.0, 1.0);
}

/**
 * Validates MIDI channel index `0..=15` (**CWE-20**).
 */
export function validateMidiChannel(channel: unknown): number {
  const ch = validateSafeInt("channel", channel);
  if (ch < 0 || ch > MAX_MIDI_CHANNEL) {
    throw new OutOfRangeError("channel", `${ch} not in 0..=${MAX_MIDI_CHANNEL}`);
  }
  return ch;
}

/**
 * Validates MIDI note number `0..=127` (**CWE-20**).
 */
export function validateMidiNote(note: unknown): number {
  const n = validateSafeInt("note", note);
  if (n < 0 || n > MAX_MIDI_NOTE) {
    throw new OutOfRangeError("note", `${n} not in 0..=${MAX_MIDI_NOTE}`);
  }
  return n;
}

const U64_MASK = 0xffff_ffff_ffff_ffffn;
const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SCRAMBLE_1 = 0xbf58_476d_1ce4_e5b9n;
const SCRAMBLE_2 = 0x94d0_49bb_1331_11ebn;
const UNIT_SCALE = 1.0 / 9007199254740992.0; // 1.0 / (2^53)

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

/**
 * Deterministic `SplitMix64` PRNG with zero external dependencies.
 */
export class SplitMix64 {
  #state: bigint;

  constructor(seed: bigint | number) {
    this.#state = normalizeSeedU64(seed);
  }

  /** Returns the next pseudo-random 64-bit unsigned integer. */
  nextU64(): bigint {
    this.#state = BigInt.asUintN(64, this.#state + GOLDEN_GAMMA);
    let z = this.#state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SCRAMBLE_1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SCRAMBLE_2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  /** Returns a uniform sample in `[0.0, 1.0)`. */
  nextUnitF64(): number {
    const bits = Number(this.nextU64() >> 11n);
    const v = bits * UNIT_SCALE;
    if (!Number.isFinite(v) || Math.abs(v) < SUBNORMAL_THRESHOLD) {
      return 0.0;
    }
    return v;
  }

  /** Returns a uniform bipolar sample in `[-1.0, 1.0)`. */
  nextBipolarF64(): number {
    const v = 2.0 * this.nextUnitF64() - 1.0;
    if (!Number.isFinite(v) || Math.abs(v) < SUBNORMAL_THRESHOLD) {
      return 0.0;
    }
    return v;
  }

  /** Returns an independent copy of this generator at its current state. */
  clone(): SplitMix64 {
    return new SplitMix64(this.#state);
  }
}
