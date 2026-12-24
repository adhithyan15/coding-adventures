/**
 * @module error
 *
 * Security bounds, checked arithmetic, Flush-to-Zero (FTZ) canonicalization,
 * circular ring buffer (`RingFloat64`), shared per-call work budget (`WorkBudget`),
 * Warrant integer-domain validators, and fail-closed error taxonomy for
 * `@coding-adventures/audio-time-pitch` (`AUD02`).
 *
 * Hardened against:
 * - **CWE-20**: Non-finite floats (`NaN`, `+/-Inf`), IEEE subnormals, `-0.0`,
 *   out-of-range ratios/semitones/rates, excessive amplitudes, and raw bounds
 *   checked strictly before FTZ canonicalization.
 * - **CWE-190 / CWE-789**: Checked `BigInt`/`u64` and safe-integer output-frame
 *   and interleaved-length arithmetic before any buffer allocation.
 * - **CWE-369**: Zero `sampleRateHz`, `timeRatio`, `frameSize`, or `channels`
 *   fail closed with `ZeroDivision` / `ZeroDimension`.
 * - **CWE-400 / CWE-407**: Bounded `MAX_INPUT_FRAMES`, `MAX_OUTPUT_FRAMES`,
 *   `MAX_FRAME_SIZE`, `MAX_SEARCH_WINDOW`, `MAX_CHANNELS`, `MAX_BEAT_ANCHORS`,
 *   `MAX_BUFFERED_INPUT_FRAMES`, `RingFloat64` avoiding `O(N^2)` `Array.shift()`,
 *   and single shared per-call `WorkBudget` (`MAX_WORK_BUDGET`).
 * - **CWE-674**: Strictly iterative algorithms across all modules.
 */

export const MIN_CHANNELS = 1;
export const MAX_CHANNELS = 16;
export const MIN_SAMPLE_RATE_HZ = 8_000.0;
export const MAX_SAMPLE_RATE_HZ = 384_000.0;
export const MIN_TIME_RATIO = 0.25;
export const MAX_TIME_RATIO = 4.0;
export const MIN_PITCH_SEMITONES = -24.0;
export const MAX_PITCH_SEMITONES = 24.0;
export const MIN_FRAME_SIZE = 64;
export const MAX_FRAME_SIZE = 8_192;
export const MAX_SEARCH_WINDOW = 1_024;
export const MAX_BEAT_ANCHORS = 4_096;
export const MAX_INPUT_FRAMES = 1_048_576;
export const MAX_OUTPUT_FRAMES = 4_194_304;
export const MAX_BUFFERED_INPUT_FRAMES =
  MAX_INPUT_FRAMES + MAX_FRAME_SIZE + MAX_SEARCH_WINDOW;
export const MAX_WORK_BUDGET = 268_435_456;
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;
export const SUBNORMAL_THRESHOLD = 1.0e-30;
export const COLA_NORM_FLOOR = 1.0e-3;
export const MIN_TRANSIENT_THRESHOLD = 1.0;
export const MAX_TRANSIENT_THRESHOLD = 20.0;
export const MAX_PV_STRETCH = 16.0;
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Smallest positive normal IEEE 754 binary64 float (`2^-1022`). */
const IEEE_SUBNORMAL_MIN = 2.2250738585072014e-308;

const MAX_SAFE_ERROR_VALUE_LEN = 128;

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const validBudgets = new WeakSet<WorkBudget>();

/**
 * Validate that `value` is a plain object (prototype is `Object.prototype`,
 * `null`, or `allowedProto`) with no own prototype-pollution keys
 * (`__proto__`, `constructor`, `prototype`) (**CWE-1321**).
 */
export function assertPlainRecord(
  value: unknown,
  field: string,
  detail: string,
  isValidInstance?: (v: unknown) => boolean,
): Record<string, unknown> {
  if (
    typeof value !== "object" ||
    value === null ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    throw TimePitchError.invalidParameter(field, detail);
  }
  const proto = Object.getPrototypeOf(value);
  if (
    proto !== Object.prototype &&
    proto !== null &&
    (isValidInstance === undefined || !isValidInstance(value))
  ) {
    throw TimePitchError.invalidParameter(field, detail);
  }
  for (const key of FORBIDDEN_PROTO_KEYS) {
    if (hasOwn.call(value, key)) {
      throw TimePitchError.invalidParameter(
        field,
        `forbidden own property '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/** Read an own property from `obj`, ignoring prototype chain (**CWE-1321**). */
export function readOwnProp(
  obj: Record<string, unknown>,
  key: string,
): unknown {
  if (FORBIDDEN_PROTO_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key) ? obj[key] : undefined;
}

/** Validate that `budget` is a genuine `WorkBudget` instance. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validBudgets.has(budget)) {
    throw TimePitchError.invalidParameter("budget", "must be a WorkBudget");
  }
  return budget;
}

/**
 * Closed set of fail-closed error discriminators matching `audio-time-pitch.warrant`.
 */
export type TimePitchErrorKind =
  | "NonFiniteInput"
  | "SubnormalInput"
  | "OutOfRange"
  | "ZeroDivision"
  | "ZeroDimension"
  | "InvalidParameter"
  | "LimitExceeded"
  | "CheckedOverflow"
  | "ShapeMismatch"
  | "NonFiniteOutput"
  | "DspBackendError"
  | "PcmExportError";

/**
 * Format arbitrary untrusted values safely for diagnostic messages without
 * throwing on `Symbol`, null-prototype objects, or hostile `toString()` hooks.
 */
export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  if (typeof value === "symbol") {
    try {
      return value.toString().slice(0, MAX_SAFE_ERROR_VALUE_LEN);
    } catch {
      return "[symbol]";
    }
  }
  if (
    typeof value === "number" ||
    typeof value === "boolean" ||
    typeof value === "bigint"
  ) {
    return String(value).slice(0, MAX_SAFE_ERROR_VALUE_LEN);
  }
  if (typeof value === "string") {
    return value.length > MAX_SAFE_ERROR_VALUE_LEN
      ? `${value.slice(0, MAX_SAFE_ERROR_VALUE_LEN)}...`
      : value;
  }
  try {
    const text = String(value);
    return text.length > MAX_SAFE_ERROR_VALUE_LEN
      ? `${text.slice(0, MAX_SAFE_ERROR_VALUE_LEN)}...`
      : text;
  } catch {
    try {
      return Object.prototype.toString.call(value);
    } catch {
      return "[object unknown]";
    }
  }
}

function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Fail-closed error taxonomy for `audio-time-pitch` (`AUD02`).
 */
export class TimePitchError extends Error {
  readonly kind: TimePitchErrorKind;
  readonly field: string | undefined;
  readonly detail: string | undefined;
  readonly limit: string | undefined;
  readonly actual: number | undefined;
  readonly max: number | undefined;

  constructor(
    kind: TimePitchErrorKind,
    message: string,
    opts?: {
      field?: string;
      detail?: string;
      limit?: string;
      actual?: number;
      max?: number;
    },
  ) {
    super(safeText(message));
    this.name = "TimePitchError";
    Object.setPrototypeOf(this, new.target.prototype);
    this.kind = kind;
    this.field = opts?.field;
    this.detail = opts?.detail;
    this.limit = opts?.limit;
    this.actual = opts?.actual;
    this.max = opts?.max;
  }

  /** Create a `NonFiniteInput` error (**CWE-20**). */
  static nonFiniteInput(field: string): TimePitchError {
    const f = safeText(field);
    return new TimePitchError(
      "NonFiniteInput",
      `non-finite input (NaN/Inf) for '${f}'`,
      { field: f },
    );
  }

  /** Create a `SubnormalInput` error (**CWE-20**). */
  static subnormalInput(field: string): TimePitchError {
    const f = safeText(field);
    return new TimePitchError(
      "SubnormalInput",
      `subnormal input rejected for '${f}'`,
      { field: f },
    );
  }

  /** Create an `OutOfRange` error (**CWE-20**). */
  static outOfRange(field: string, detail: string): TimePitchError {
    const f = safeText(field);
    const d = safeText(detail);
    return new TimePitchError(
      "OutOfRange",
      `parameter '${f}' out of range: ${d}`,
      { field: f, detail: d },
    );
  }

  /** Create a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(field: string): TimePitchError {
    const f = safeText(field);
    return new TimePitchError(
      "ZeroDivision",
      `zero divisor rejected for '${f}'`,
      { field: f },
    );
  }

  /** Create a `ZeroDimension` error (**CWE-20 / CWE-369**). */
  static zeroDimension(field: string): TimePitchError {
    const f = safeText(field);
    return new TimePitchError(
      "ZeroDimension",
      `zero dimension rejected for '${f}'`,
      { field: f },
    );
  }

  /** Create an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, detail: string): TimePitchError {
    const f = safeText(field);
    const d = safeText(detail);
    return new TimePitchError(
      "InvalidParameter",
      `invalid parameter '${f}': ${d}`,
      { field: f, detail: d },
    );
  }

  /** Create a `LimitExceeded` error (**CWE-400 / CWE-407**). */
  static limitExceeded(
    limit: string,
    actual: number,
    maxValue: number,
  ): TimePitchError {
    const l = safeText(limit);
    return new TimePitchError(
      "LimitExceeded",
      `limit '${l}' exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(maxValue)}`,
      { limit: l, actual, max: maxValue },
    );
  }

  /** Create a `CheckedOverflow` error (**CWE-190 / CWE-681**). */
  static checkedOverflow(field: string): TimePitchError {
    const f = safeText(field);
    return new TimePitchError(
      "CheckedOverflow",
      `checked arithmetic overflow computing '${f}'`,
      { field: f },
    );
  }

  /** Create a `ShapeMismatch` error. */
  static shapeMismatch(detail: string): TimePitchError {
    const d = safeText(detail);
    return new TimePitchError(
      "ShapeMismatch",
      `audio buffer shape mismatch: ${d}`,
      { detail: d },
    );
  }

  /** Create a `NonFiniteOutput` error. */
  static nonFiniteOutput(): TimePitchError {
    return new TimePitchError(
      "NonFiniteOutput",
      "DSP output became non-finite",
    );
  }

  /** Create a `DspBackendError` error. */
  static dspBackendError(msg: string): TimePitchError {
    const d = safeText(msg);
    return new TimePitchError("DspBackendError", `DSP backend error: ${d}`, {
      detail: d,
    });
  }

  /** Create a `PcmExportError` error. */
  static pcmExportError(msg: string): TimePitchError {
    const d = safeText(msg);
    return new TimePitchError("PcmExportError", `PCM WAV export failed: ${d}`, {
      detail: d,
    });
  }
}

/**
 * Hardened single shared per-call work budget charged at every loop level
 * (**CWE-400 / CWE-407**).
 *
 * Rejects `NaN`, `+/-Inf`, non-integers, negative numbers, and integers above
 * `Number.MAX_SAFE_INTEGER` for both `limit` and `cost`. On exhaustion, zeroes
 * `_remaining` before throwing `LimitExceeded` so an exhausted budget can
 * never be partially re-used.
 */
export class WorkBudget {
  private _remaining: number;
  private readonly _limit: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    if (
      typeof limit !== "number" ||
      !Number.isSafeInteger(limit) ||
      limit < 0
    ) {
      throw TimePitchError.invalidParameter(
        "limit",
        "work budget limit must be a non-negative safe integer",
      );
    }
    const clean = limit === 0 ? 0 : limit;
    if (clean > MAX_WORK_BUDGET) {
      throw TimePitchError.limitExceeded(
        "MAX_WORK_BUDGET",
        clean,
        MAX_WORK_BUDGET,
      );
    }
    this._remaining = clean;
    this._limit = clean;
    validBudgets.add(this);
  }

  /** Remaining work units before exhaustion. */
  remaining(): number {
    return this._remaining;
  }

  /** Configured maximum work units. */
  limit(): number {
    return this._limit;
  }

  /** Charge `cost` work units directly; never rolls back on exhaustion. */
  charge(cost: number): void {
    if (typeof cost !== "number" || !Number.isSafeInteger(cost)) {
      throw TimePitchError.invalidParameter(
        "cost",
        "work budget cost must be a safe integer",
      );
    }
    if (cost < 0) {
      throw TimePitchError.outOfRange("cost", "work budget cost must be >= 0");
    }
    if (cost > this._remaining) {
      const used = Math.max(0, this._limit - this._remaining);
      this._remaining = 0;
      throw TimePitchError.limitExceeded(
        "MAX_WORK_BUDGET",
        used + cost,
        this._limit,
      );
    }
    this._remaining -= cost;
  }
}

/**
 * Power-of-two circular `Float64Array` queue (`RingFloat64`) providing `O(1)`
 * amortized push, `O(1)` head-pointer pop/drop, and `O(k)` contiguous slice
 * copying, eliminating `O(N^2)` `Array.shift()` overhead.
 */
export class RingFloat64 {
  private _buf: Float64Array;
  private _cap: number;
  private _mask: number;
  private _head: number;
  private _len: number;

  constructor(initialCapacity: number = 1024) {
    const requested = validateIntNoBool("initial_capacity", initialCapacity);
    if (requested <= 0) {
      throw TimePitchError.outOfRange(
        "initial_capacity",
        "initialCapacity must be >= 1",
      );
    }
    if (requested > MAX_OUTPUT_FRAMES) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        requested,
        MAX_OUTPUT_FRAMES,
      );
    }
    let cap = 16;
    while (cap < requested) {
      cap <<= 1;
    }
    this._buf = new Float64Array(cap);
    this._cap = cap;
    this._mask = cap - 1;
    this._head = 0;
    this._len = 0;
  }

  get length(): number {
    return this._len;
  }

  isEmpty(): boolean {
    return this._len === 0;
  }

  private ensureCapacity(needed: number): void {
    if (needed <= this._cap) {
      return;
    }
    if (needed > MAX_OUTPUT_FRAMES * 2) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        needed,
        MAX_OUTPUT_FRAMES,
      );
    }
    let nextCap = this._cap;
    while (nextCap < needed) {
      nextCap *= 2;
    }
    const nextBuf = new Float64Array(nextCap);
    this.copySlice(0, this._len, nextBuf, 0);
    this._buf = nextBuf;
    this._cap = nextCap;
    this._mask = nextCap - 1;
    this._head = 0;
  }

  at(index: number): number {
    const idx = validateIntNoBool("index", index);
    if (idx < 0 || idx >= this._len) {
      throw TimePitchError.outOfRange(
        "index",
        `ring index ${idx} out of [0, ${this._len})`,
      );
    }
    return this._buf[(this._head + idx) & this._mask];
  }

  push(value: number): void {
    const clean = canonicalizeInputSample(value);
    this.ensureCapacity(this._len + 1);
    this._buf[(this._head + this._len) & this._mask] = clean;
    this._len += 1;
  }

  extendFrom(src: Float64Array | readonly number[]): void {
    const seq = assertAudioSequence(src, 1);
    const count = seq.length;
    if (count === 0) {
      return;
    }
    if (count > MAX_OUTPUT_FRAMES || this._len + count > MAX_OUTPUT_FRAMES * 2) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        this._len + count,
        MAX_OUTPUT_FRAMES,
      );
    }
    const isArr = Array.isArray(seq);
    const clean = new Float64Array(count);
    for (let i = 0; i < count; i++) {
      if (isArr && !hasOwn.call(seq, i)) {
        throw TimePitchError.nonFiniteInput("sample");
      }
      clean[i] = canonicalizeInputSample(seq[i]);
    }
    this.ensureCapacity(this._len + count);
    const tail = (this._head + this._len) & this._mask;
    const firstPart = Math.min(count, this._cap - tail);
    this._buf.set(clean.subarray(0, firstPart), tail);
    if (count > firstPart) {
      this._buf.set(clean.subarray(firstPart, count), 0);
    }
    this._len += count;
  }

  extendZeros(count: number): void {
    const c = validateIntNoBool("count", count);
    if (c < 0) {
      throw TimePitchError.outOfRange("count", "count must be >= 0");
    }
    if (c > MAX_OUTPUT_FRAMES || this._len + c > MAX_OUTPUT_FRAMES * 2) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        Math.max(c, this._len + c),
        MAX_OUTPUT_FRAMES,
      );
    }
    if (c === 0) {
      return;
    }
    this.ensureCapacity(this._len + c);
    const tail = (this._head + this._len) & this._mask;
    const firstPart = Math.min(c, this._cap - tail);
    this._buf.fill(0.0, tail, tail + firstPart);
    if (c > firstPart) {
      this._buf.fill(0.0, 0, c - firstPart);
    }
    this._len += c;
  }

  popLeft(): number {
    if (this._len === 0) {
      throw TimePitchError.outOfRange("ring", "cannot pop from empty RingFloat64");
    }
    const val = this._buf[this._head];
    this._head = (this._head + 1) & this._mask;
    this._len -= 1;
    if (this._len === 0) {
      this._head = 0;
    }
    return val;
  }

  dropLeft(count: number): void {
    const c = validateIntNoBool("count", count);
    if (c < 0) {
      throw TimePitchError.outOfRange("count", "count must be >= 0");
    }
    if (c > MAX_OUTPUT_FRAMES * 2) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        c,
        MAX_OUTPUT_FRAMES,
      );
    }
    const actual = Math.min(c, this._len);
    if (actual === 0) {
      return;
    }
    this._head = (this._head + actual) & this._mask;
    this._len -= actual;
    if (this._len === 0) {
      this._head = 0;
    }
  }

  copySlice(
    start: number,
    count: number,
    dst: Float64Array,
    dstOffset: number = 0,
  ): void {
    const s = validateIntNoBool("start", start);
    const c = validateIntNoBool("count", count);
    const dOff = validateIntNoBool("dst_offset", dstOffset);
    if (!isRealFloat64Array(dst)) {
      throw TimePitchError.invalidParameter(
        "dst",
        "must be a genuine Float64Array",
      );
    }
    if (s < 0 || c < 0 || dOff < 0) {
      throw TimePitchError.outOfRange(
        "slice",
        "start, count, and dstOffset must be >= 0",
      );
    }
    if (s + c > this._len) {
      throw TimePitchError.outOfRange(
        "slice",
        `ring slice [${s}, ${s + c}) out of [0, ${this._len})`,
      );
    }
    if (dOff + c > dst.length) {
      throw TimePitchError.outOfRange(
        "slice",
        `dst slice [${dOff}, ${dOff + c}) out of [0, ${dst.length})`,
      );
    }
    if (c === 0) {
      return;
    }
    const physStart = (this._head + s) & this._mask;
    const firstPart = Math.min(c, this._cap - physStart);
    dst.set(this._buf.subarray(physStart, physStart + firstPart), dOff);
    if (c > firstPart) {
      dst.set(this._buf.subarray(0, c - firstPart), dOff + firstPart);
    }
  }

  clone(): RingFloat64 {
    const copy = new RingFloat64(Math.max(16, this._len));
    if (this._len > 0) {
      this.copySlice(0, this._len, copy._buf, 0);
      copy._len = this._len;
    }
    return copy;
  }

  clear(): void {
    this._head = 0;
    this._len = 0;
    this._buf.fill(0.0);
  }
}

/** Validate an exact safe integer, rejecting booleans, floats, NaN, Inf, and non-numbers. */
export function validateIntNoBool(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw TimePitchError.invalidParameter(
      field,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a strict boolean parameter. */
export function validateBoolean(field: string, value: unknown): boolean {
  if (typeof value !== "boolean") {
    throw TimePitchError.invalidParameter(
      field,
      `must be a boolean, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Reject non-numbers, `NaN`, `+/-Inf`, and IEEE 754 binary64 subnormals
 * (`0 < |x| < 2^-1022`), canonicalizing `-0.0` to `+0.0`.
 */
export function validateFiniteNonSubnormal(
  field: string,
  value: unknown,
): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw TimePitchError.nonFiniteInput(field);
  }
  if (value !== 0.0 && Math.abs(value) < IEEE_SUBNORMAL_MIN) {
    throw TimePitchError.subnormalInput(field);
  }
  return value === 0.0 ? 0.0 : value;
}

/**
 * Flush `-0.0`, non-finite values, and magnitudes `< SUBNORMAL_THRESHOLD`
 * (`1e-30`) to `+0.0`.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number") {
    throw TimePitchError.nonFiniteInput("x");
  }
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Validate raw input sample bounds (`Number.isFinite` and `|x| <= MAX_SAMPLE_AMPLITUDE`)
 * strictly BEFORE FTZ canonicalization to `+0.0`.
 */
export function canonicalizeInputSample(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw TimePitchError.nonFiniteInput("sample");
  }
  if (Math.abs(x) > MAX_SAMPLE_AMPLITUDE) {
    throw TimePitchError.outOfRange(
      "sample",
      `|${x}| exceeds MAX_SAMPLE_AMPLITUDE (${MAX_SAMPLE_AMPLITUDE})`,
    );
  }
  return flushDenormal(x);
}

/**
 * Validate finite output sample, clamp to `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`,
 * and FTZ-flush to `+0.0`.
 */
export function canonicalizeOutputSample(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw TimePitchError.nonFiniteOutput();
  }
  const clamped = Math.max(
    -MAX_SAMPLE_AMPLITUDE,
    Math.min(MAX_SAMPLE_AMPLITUDE, x),
  );
  return flushDenormal(clamped);
}

/**
 * Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`, checking
 * raw bounds before any canonicalization.
 */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validateFiniteNonSubnormal("sample_rate_hz", sampleRateHz);
  if (sr === 0.0) {
    throw TimePitchError.zeroDivision("sample_rate_hz");
  }
  if (sr < MIN_SAMPLE_RATE_HZ || sr > MAX_SAMPLE_RATE_HZ) {
    throw TimePitchError.outOfRange(
      "sample_rate_hz",
      `${sr} Hz out of [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return sr;
}

/** Warrant exact-domain integer sample rate validator (`[8000, 384000]`). */
export function validateSampleRateInt(rateHz: unknown): number {
  const r = validateIntNoBool("rate_hz", rateHz);
  if (r === 0) {
    throw TimePitchError.zeroDivision("sample_rate_hz");
  }
  if (r < 8_000 || r > 384_000) {
    throw TimePitchError.outOfRange(
      "sample_rate_hz",
      `${r} out of [8000, 384000]`,
    );
  }
  return r;
}

/** Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]`. */
export function validateChannels(channels: unknown): number {
  const ch = validateIntNoBool("channels", channels);
  if (ch < 0) {
    throw TimePitchError.outOfRange("channels", `${ch} must be >= 1`);
  }
  if (ch === 0) {
    throw TimePitchError.zeroDimension("channels");
  }
  if (ch > MAX_CHANNELS) {
    throw TimePitchError.limitExceeded("MAX_CHANNELS", ch, MAX_CHANNELS);
  }
  return ch;
}

/** Validate time-stretch ratio in `[MIN_TIME_RATIO, MAX_TIME_RATIO]`. */
export function validateTimeRatio(timeRatio: unknown): number {
  const r = validateFiniteNonSubnormal("time_ratio", timeRatio);
  if (r === 0.0) {
    throw TimePitchError.zeroDivision("time_ratio");
  }
  if (r < MIN_TIME_RATIO || r > MAX_TIME_RATIO) {
    throw TimePitchError.outOfRange(
      "time_ratio",
      `${r} out of [${MIN_TIME_RATIO}, ${MAX_TIME_RATIO}]`,
    );
  }
  return r;
}

/** Warrant exact-domain milli-ratio validator (`[250, 4000]`). */
export function validateTimeRatioMilli(ratioMilli: unknown): number {
  const rm = validateIntNoBool("ratio_milli", ratioMilli);
  if (rm === 0) {
    throw TimePitchError.zeroDivision("time_ratio");
  }
  if (rm < 250 || rm > 4_000) {
    throw TimePitchError.outOfRange(
      "time_ratio",
      `${rm} out of [250, 4000]`,
    );
  }
  return rm;
}

/** Validate pitch shift in `[MIN_PITCH_SEMITONES, MAX_PITCH_SEMITONES]` before FTZ. */
export function validatePitchSemitones(semitones: unknown): number {
  const p = validateFiniteNonSubnormal("pitch_semitones", semitones);
  if (p < MIN_PITCH_SEMITONES || p > MAX_PITCH_SEMITONES) {
    throw TimePitchError.outOfRange(
      "pitch_semitones",
      `${p} out of [${MIN_PITCH_SEMITONES}, ${MAX_PITCH_SEMITONES}]`,
    );
  }
  return flushDenormal(p);
}

/** Warrant exact-domain milli-semitone validator (`[-24000, 24000]`). */
export function validatePitchMilli(semitonesMilli: unknown): number {
  const pm = validateIntNoBool("semitones_milli", semitonesMilli);
  if (pm < -24_000 || pm > 24_000) {
    throw TimePitchError.outOfRange(
      "pitch_semitones",
      `${pm} out of [-24000, 24000]`,
    );
  }
  return pm;
}

/** Validate power-of-two frame size in `[MIN_FRAME_SIZE, MAX_FRAME_SIZE]`. */
export function validateFrameSize(frameSize: unknown): number {
  const fs = validateIntNoBool("frame_size", frameSize);
  if (fs < 0) {
    throw TimePitchError.outOfRange("frame_size", `${fs} must be >= 64`);
  }
  if (fs === 0) {
    throw TimePitchError.zeroDimension("frame_size");
  }
  if (fs > MAX_FRAME_SIZE) {
    throw TimePitchError.limitExceeded("MAX_FRAME_SIZE", fs, MAX_FRAME_SIZE);
  }
  if (fs < MIN_FRAME_SIZE) {
    throw TimePitchError.outOfRange(
      "frame_size",
      `${fs} must be >= ${MIN_FRAME_SIZE}`,
    );
  }
  if ((fs & (fs - 1)) !== 0) {
    throw TimePitchError.invalidParameter(
      "frame_size",
      `${fs} must be a power of two in [${MIN_FRAME_SIZE}, ${MAX_FRAME_SIZE}]`,
    );
  }
  return fs;
}

/** Validate WSOLA half-search radius in `0..=MAX_SEARCH_WINDOW`. */
export function validateSearchWindow(searchWindow: unknown): number {
  const sw = validateIntNoBool("search_window", searchWindow);
  if (sw < 0) {
    throw TimePitchError.outOfRange("search_window", `${sw} must be >= 0`);
  }
  if (sw > MAX_SEARCH_WINDOW) {
    throw TimePitchError.limitExceeded(
      "MAX_SEARCH_WINDOW",
      sw,
      MAX_SEARCH_WINDOW,
    );
  }
  return sw;
}

/** Validate spectral-flux threshold multiplier in `[1.0, 20.0]`. */
export function validateTransientThreshold(threshold: unknown): number {
  const t = validateFiniteNonSubnormal("transient_threshold", threshold);
  if (t < MIN_TRANSIENT_THRESHOLD || t > MAX_TRANSIENT_THRESHOLD) {
    throw TimePitchError.outOfRange(
      "transient_threshold",
      `${t} out of [${MIN_TRANSIENT_THRESHOLD}, ${MAX_TRANSIENT_THRESHOLD}]`,
    );
  }
  return t;
}

/** Validate input frame count in `[0, MAX_INPUT_FRAMES]`. */
export function validateInputFrames(frames: unknown): number {
  const f = validateIntNoBool("input_frames", frames);
  if (f < 0) {
    throw TimePitchError.outOfRange("input_frames", `${f} must be >= 0`);
  }
  if (f > MAX_INPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_INPUT_FRAMES",
      f,
      MAX_INPUT_FRAMES,
    );
  }
  return f;
}

/** Warrant exact-domain `checked_output_frames(input_frames, ratio_milli)`. */
export function checkedOutputFramesU64(
  inputFrames: unknown,
  ratioMilli: unknown,
): number {
  const f = validateIntNoBool("input_frames", inputFrames);
  const rm = validateIntNoBool("time_ratio", ratioMilli);
  if (rm === 0) {
    throw TimePitchError.zeroDivision("time_ratio");
  }
  if (rm < 250 || rm > 4_000) {
    throw TimePitchError.outOfRange(
      "time_ratio",
      "ratio_milli out of [250, 4000]",
    );
  }
  if (f < 0) {
    throw TimePitchError.outOfRange("input_frames", "must be >= 0");
  }
  if (f > MAX_INPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_INPUT_FRAMES",
      f,
      MAX_INPUT_FRAMES,
    );
  }
  const outBig = (BigInt(f) * BigInt(rm) + 500n) / 1_000n;
  if (outBig > BigInt(MAX_OUTPUT_FRAMES)) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      Number(outBig),
      MAX_OUTPUT_FRAMES,
    );
  }
  return Number(outBig);
}

/** Checked scaled output frame bound before allocation. */
export function checkedScaledFrames(
  inputFrames: number,
  ratio: number,
  maxRatio: number,
): number {
  const f = validateInputFrames(inputFrames);
  if (typeof maxRatio !== "number" || !Number.isFinite(maxRatio)) {
    throw TimePitchError.nonFiniteInput("max_ratio");
  }
  if (maxRatio <= 0.0) {
    throw TimePitchError.outOfRange("max_ratio", "maxRatio must be > 0");
  }
  if (typeof ratio !== "number" || !Number.isFinite(ratio)) {
    throw TimePitchError.nonFiniteInput("time_ratio");
  }
  if (ratio <= 0.0 || ratio > maxRatio) {
    throw TimePitchError.outOfRange(
      "time_ratio",
      `ratio ${safeFormatValue(ratio)} out of (0, ${maxRatio}]`,
    );
  }
  const est = Math.ceil(f * ratio) + 4;
  if (est > MAX_OUTPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      est,
      MAX_OUTPUT_FRAMES,
    );
  }
  return est;
}

/** Validate `inputFrames` and projected output frames against limits. */
export function checkedOutputFrames(
  inputFrames: unknown,
  timeRatio: unknown,
): number {
  const f = validateInputFrames(inputFrames);
  const r = validateTimeRatio(timeRatio);
  return checkedScaledFrames(f, r, MAX_TIME_RATIO);
}

/** Validate projected buffered frames against `MAX_BUFFERED_INPUT_FRAMES`. */
export function checkedProjectedOutputFrames(
  projectedFrames: number,
  ratio: number,
  maxRatio: number,
): number {
  const pf = validateIntNoBool("projected_frames", projectedFrames);
  if (pf < 0) {
    throw TimePitchError.outOfRange(
      "projected_frames",
      `${pf} must be >= 0`,
    );
  }
  if (pf > MAX_BUFFERED_INPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_BUFFERED_INPUT_FRAMES",
      pf,
      MAX_BUFFERED_INPUT_FRAMES,
    );
  }
  if (typeof maxRatio !== "number" || !Number.isFinite(maxRatio)) {
    throw TimePitchError.nonFiniteInput("max_ratio");
  }
  if (maxRatio <= 0.0) {
    throw TimePitchError.outOfRange("max_ratio", "maxRatio must be > 0");
  }
  if (typeof ratio !== "number" || !Number.isFinite(ratio)) {
    throw TimePitchError.nonFiniteInput("time_ratio");
  }
  if (ratio <= 0.0 || ratio > maxRatio) {
    throw TimePitchError.outOfRange(
      "time_ratio",
      `ratio ${safeFormatValue(ratio)} out of (0, ${maxRatio}]`,
    );
  }
  const est = Math.ceil(pf * ratio) + 4;
  if (est > MAX_OUTPUT_FRAMES + MAX_FRAME_SIZE * 4) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      est,
      MAX_OUTPUT_FRAMES,
    );
  }
  return est;
}

/** Checked `frames * channels` bounded by `U64_MAX` and `Number.MAX_SAFE_INTEGER`. */
export function checkedInterleavedLen(
  frames: unknown,
  channels: unknown,
): number {
  const f = validateIntNoBool("frames", frames);
  const c = validateIntNoBool("channels", channels);
  if (f < 0 || c < 0) {
    throw TimePitchError.outOfRange(
      "interleaved_len",
      "frames and channels must be >= 0",
    );
  }
  const prod = BigInt(f) * BigInt(c);
  if (prod > U64_MAX || prod > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw TimePitchError.checkedOverflow("interleaved_len");
  }
  return Number(prod);
}

/** Genuine `Float64Array` check immune to `Object.setPrototypeOf` spoofing. */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  return (
    ArrayBuffer.isView(data) &&
    data instanceof Float64Array &&
    (typedArrayTagGetter === undefined ||
      typedArrayTagGetter.call(data) === "Float64Array") &&
    !Object.prototype.hasOwnProperty.call(data, "length")
  );
}

/**
 * Validate a strict `Float64Array` audio buffer and return a canonicalized
 * defensive copy (`Float64Array`) after checking raw bounds before FTZ.
 */
export function validateFloat64Array(
  data: unknown,
  field: string = "samples",
  maxLen: number = MAX_INPUT_FRAMES * MAX_CHANNELS,
): Float64Array {
  if (!isRealFloat64Array(data)) {
    throw TimePitchError.invalidParameter(
      field,
      "must be a genuine Float64Array",
    );
  }
  if (data.length > maxLen) {
    throw TimePitchError.limitExceeded(field, data.length, maxLen);
  }
  const out = new Float64Array(data.length);
  for (let i = 0; i < data.length; i++) {
    out[i] = canonicalizeInputSample(data[i]);
  }
  return out;
}

/** Check whether `input` is a genuine `Float64Array` or unspoofed `number[]`. */
export function assertAudioSequence(
  input: unknown,
  channels: number,
): Float64Array | readonly number[] {
  const ch = validateIntNoBool("channels", channels);
  if (ch < 0) {
    throw TimePitchError.outOfRange("channels", `${ch} must be >= 1`);
  }
  if (ch === 0) {
    throw TimePitchError.zeroDimension("channels");
  }
  const validF64 = isRealFloat64Array(input);
  const validArr =
    !validF64 &&
    Array.isArray(input) &&
    Object.getPrototypeOf(input) === Array.prototype;
  if (!validF64 && !validArr) {
    throw TimePitchError.shapeMismatch(
      "input must be a Float64Array or number[]",
    );
  }
  const len = (input as Float64Array | readonly number[]).length;
  if (len % ch !== 0) {
    throw TimePitchError.shapeMismatch(
      `input length ${len} is not divisible by channels (${ch})`,
    );
  }
  return input as Float64Array | readonly number[];
}

/**
 * Snapshot an already shape-checked interleaved audio sequence ONCE into a
 * fresh canonical `Float64Array` while enforcing `MAX_INPUT_FRAMES` and
 * charging `budget` upfront (**CWE-367** TOCTOU defense).
 */
export function snapshotValidatedSequence(
  seq: Float64Array | readonly number[],
  totalLen: number,
  channels: number,
  budget: WorkBudget,
): Float64Array {
  assertWorkBudget(budget);
  const frames = totalLen / channels;
  if (frames > MAX_INPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_INPUT_FRAMES",
      frames,
      MAX_INPUT_FRAMES,
    );
  }
  budget.charge(totalLen);
  const out = new Float64Array(totalLen);
  const isArr = Array.isArray(seq);
  for (let i = 0; i < totalLen; i++) {
    if (isArr && !hasOwn.call(seq, i)) {
      throw TimePitchError.nonFiniteInput("sample");
    }
    out[i] = canonicalizeInputSample(seq[i]);
  }
  return out;
}

/**
 * Snapshot untrusted interleaved audio input ONCE into a fresh canonical
 * `Float64Array`, charging `budget` upfront (**CWE-367** TOCTOU defense).
 */
export function snapshotValidatedInterleaved(
  interleaved: unknown,
  channels: number,
  budget: WorkBudget,
): Float64Array {
  assertWorkBudget(budget);
  const chCount = validateChannels(channels);
  const seq = assertAudioSequence(interleaved, chCount);
  return snapshotValidatedSequence(seq, seq.length, chCount, budget);
}

/**
 * Validate interleaved shape and samples, returning planar `Float64Array[]`
 * (`[channel][frame]`) while charging `budget` upfront before allocation.
 */
export function deinterleaveAndValidate(
  interleaved: unknown,
  channels: number,
  budget: WorkBudget,
): Float64Array[] {
  assertWorkBudget(budget);
  const chCount = validateChannels(channels);
  const seq = assertAudioSequence(interleaved, chCount);
  const total = seq.length;
  const frames = total / chCount;
  if (frames > MAX_INPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_INPUT_FRAMES",
      frames,
      MAX_INPUT_FRAMES,
    );
  }
  budget.charge(total);
  const planar: Float64Array[] = Array.from(
    { length: chCount },
    () => new Float64Array(frames),
  );
  const isArr = Array.isArray(seq);
  let idx = 0;
  for (let f = 0; f < frames; f++) {
    for (let ch = 0; ch < chCount; ch++) {
      if (isArr && !hasOwn.call(seq, idx)) {
        throw TimePitchError.nonFiniteInput("sample");
      }
      planar[ch][f] = canonicalizeInputSample(seq[idx]);
      idx += 1;
    }
  }
  return planar;
}

/**
 * Interleave planar `Float64Array[]` (`[channel][frame]`) into a canonical
 * `Float64Array`, enforcing `MAX_OUTPUT_FRAMES`, finite/bounded samples, and
 * charging `budget` upfront before allocation.
 */
export function interleaveCanonicalOutput(
  planar: readonly Float64Array[],
  frames: number,
  channels: number,
  budget: WorkBudget,
): Float64Array {
  assertWorkBudget(budget);
  const f = validateIntNoBool("frames", frames);
  const ch = validateIntNoBool("channels", channels);
  if (f < 0 || ch < 0) {
    throw TimePitchError.outOfRange(
      "interleaved_len",
      "frames and channels must be >= 0",
    );
  }
  if (
    !Array.isArray(planar) ||
    Object.getPrototypeOf(planar) !== Array.prototype
  ) {
    throw TimePitchError.shapeMismatch(
      "planar must be an Array of Float64Array",
    );
  }
  if (planar.length !== ch) {
    throw TimePitchError.shapeMismatch(
      `planar channel count ${planar.length} != ${ch}`,
    );
  }
  if (f > MAX_OUTPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      f,
      MAX_OUTPUT_FRAMES,
    );
  }
  const channelsCopy: Float64Array[] = new Array(ch);
  for (let c = 0; c < ch; c++) {
    if (!hasOwn.call(planar, c)) {
      throw TimePitchError.shapeMismatch(`planar channel ${c} is missing`);
    }
    const chBuf = planar[c];
    if (!isRealFloat64Array(chBuf)) {
      throw TimePitchError.shapeMismatch(
        `planar[${c}] must be a genuine Float64Array`,
      );
    }
    if (chBuf.length < f) {
      throw TimePitchError.shapeMismatch(
        `planar[${c}] length ${chBuf.length} < frames (${f})`,
      );
    }
    channelsCopy[c] = chBuf;
  }
  const total = checkedInterleavedLen(f, ch);
  budget.charge(total);
  const out = new Float64Array(total);
  let idx = 0;
  for (let frameIdx = 0; frameIdx < f; frameIdx++) {
    for (let c = 0; c < ch; c++) {
      out[idx] = canonicalizeOutputSample(channelsCopy[c][frameIdx]);
      idx += 1;
    }
  }
  return out;
}

/** Warrant pure `charge_work_budget(remaining, cost)` helper. */
export function chargeWorkBudget(remaining: unknown, cost: unknown): number {
  const rem = validateIntNoBool("remaining", remaining);
  const c = validateIntNoBool("cost", cost);
  if (rem < 0 || c < 0) {
    throw TimePitchError.outOfRange("work_budget", "must be non-negative");
  }
  if (c > rem) {
    throw TimePitchError.limitExceeded("MAX_WORK_BUDGET", c, rem);
  }
  return rem - c;
}

/** Warrant pure `clamp_sample_micro` in `[-1_000_000, 1_000_000]`. */
export function clampSampleMicro(sampleMicro: unknown): number {
  const s = validateIntNoBool("sample_micro", sampleMicro);
  if (s > 1_000_000) {
    return 1_000_000;
  }
  if (s < -1_000_000) {
    return -1_000_000;
  }
  return s === 0 ? 0 : s;
}

/** Warrant pure `flush_subnormal_abs(abs_scaled, threshold)` helper. */
export function flushSubnormalAbs(
  absScaled: unknown,
  threshold: unknown,
): number {
  const a = validateIntNoBool("abs_scaled", absScaled);
  const t = validateIntNoBool("threshold", threshold);
  if (a < 0 || t < 0) {
    throw TimePitchError.outOfRange("abs_scaled", "must be non-negative");
  }
  return a < t ? 0 : a;
}
