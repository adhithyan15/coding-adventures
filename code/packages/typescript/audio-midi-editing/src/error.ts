/**
 * Security bounds, numeric hygiene, prototype-pollution guards, and fail-closed
 * error taxonomy for `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * ## Literate Security Model
 *
 * Every constructor, codec, and signal-processing routine validates untrusted
 * inputs upfront before allocating or scanning:
 *
 * - **CWE-20 (Improper Input Validation)**: Rejects booleans where numbers or
 *   bigints are expected, rejects `NaN` / `+/-Infinity`, flushes `-0.0` and
 *   subnormals (`|x| < SUBNORMAL_THRESHOLD = 1e-30`) to `+0.0`, and verifies
 *   all typed-array buffers (`isRealUint8Array`, `isRealFloat64Array`) and
 *   plain option records (`assertPlainRecord`, `readOwnProp`).
 * - **CWE-190 / CWE-369 (Overflow & Divide-by-Zero)**: Enforces safe integer
 *   bounds (`MAX_TICK`, `MAX_GRID_TICKS`) and explicit `ZeroDivision` errors
 *   on `ppqn == 0`, `gridTicks == 0`, `tupletActual == 0`, `bendRange == 0`,
 *   `stepTicks == 0`, `hopLength == 0`, `nFft == 0`, `fMin == 0`, `fMax == 0`.
 * - **CWE-400 / CWE-407 / CWE-789 (Resource & Complexity Caps)**: Bounds
 *   events (`MAX_EVENTS`), tracks (`MAX_TRACKS`), curve points
 *   (`MAX_CURVE_POINTS`), audio samples (`MAX_AUDIO_SAMPLES`), dense arrays
 *   (`copyDenseArray` checks `.length` before iteration/allocation), and
 *   cumulative memory (`MAX_ALLOC_BYTES = 64 MiB`).
 * - **CWE-1321 (Prototype Pollution / TOCTOU)**: Rejects `__proto__`,
 *   `constructor`, and `prototype` keys, reads option properties and array
 *   elements in a single snapshot, and freezes exported value objects.
 * - **CWE-1333 (ReDoS)**: Zero `RegExp` literals or constructors anywhere.
 */

/** Maximum MIDI or PianoRoll note events per operation (`500,000`, **CWE-400**). */
export const MAX_EVENTS = 500_000;

/** Maximum SMF tracks per file (`128`, **CWE-400**). */
export const MAX_TRACKS = 128;

/** Maximum Standard MIDI File byte length (`16 MiB = 16,777,216`, **CWE-400**). */
export const MAX_MIDI_BYTES = 16 * 1024 * 1024;

/** Maximum single SysEx payload length in bytes (`65,536`, **CWE-400**). */
export const MAX_SYSEX_BYTES = 65_536;

/** Maximum single SMF Meta event payload length in bytes (`65,536`, **CWE-400**). */
export const MAX_META_BYTES = 65_536;

/** Maximum tempo map entries (`65,536`, **CWE-400**). */
export const MAX_TEMPO_CHANGES = 65_536;

/** Maximum SMF variable-length quantity byte count (`4`). */
export const MAX_VLQ_BYTES = 4;

/** Maximum 28-bit SMF variable-length quantity value (`0x0FFF_FFFF`). */
export const MAX_VLQ_VALUE = 0x0fff_ffff;

/** Maximum harmonic chord voices (`16`, **CWE-400**). */
export const MAX_CHORD_VOICES = 16;

/** Maximum repeating groove template steps (`1,024`, **CWE-400**). */
export const MAX_GROOVE_STEPS = 1_024;

/** Maximum input control/MPE curve points (`500,000`, **CWE-400**). */
export const MAX_CURVE_POINTS = 500_000;

/** Maximum interpolated curve query points (`500,000`, **CWE-400**). */
export const MAX_INTERP_POINTS = 500_000;

/** Maximum mono audio sample count (`2^24 = 16,777,216`, **CWE-400**). */
export const MAX_AUDIO_SAMPLES = 16_777_216;

/** Minimum metrical pulses per quarter note (`1`). */
export const MIN_PPQN = 1;

/** Maximum metrical pulses per quarter note (`32,767`, 15-bit SMF cap). */
export const MAX_PPQN = 32_767;

/** Minimum musical tempo in BPM (`1.0`). */
export const MIN_BPM = 1.0;

/** Maximum musical tempo in BPM (`1,000.0`). */
export const MAX_BPM = 1_000.0;

/** Minimum supported audio transcription sample rate in Hz (`1,000.0`). */
export const MIN_SAMPLE_RATE_HZ = 1_000.0;

/** Maximum supported audio transcription sample rate in Hz (`192,000.0`). */
export const MAX_SAMPLE_RATE_HZ = 192_000.0;

/** Maximum absolute MIDI tick or duration (`1,000,000,000,000`). */
export const MAX_TICK = 1_000_000_000_000;

/** Maximum quantized rhythmic grid size in ticks (`1,000,000,000`). */
export const MAX_GRID_TICKS = 1_000_000_000;

/** Maximum MPC swing ratio (`0.75`, i.e. 75%). */
export const MAX_SWING_RATIO = 0.75;

/** Maximum integer swing in thousandths (`750`). */
export const MAX_SWING_MILLI = 750;

/** Maximum humanize timing jitter in ticks (`MAX_PPQN * 4 = 131,068`). */
export const MAX_HUMANIZE_TIMING_TICKS = MAX_PPQN * 4;

/** Maximum humanize velocity jitter (`127`). */
export const MAX_HUMANIZE_VELOCITY = 127;

/** Maximum humanize duration jitter in ticks (`MAX_PPQN * 4 = 131,068`). */
export const MAX_HUMANIZE_DURATION_TICKS = MAX_PPQN * 4;

/** Maximum groove step timing offset in ticks (`MAX_PPQN * 4 = 131,068`). */
export const MAX_GROOVE_OFFSET_TICKS = MAX_PPQN * 4;

/** Maximum MPE pitch-bend range in semitones (`96`). */
export const MAX_MPE_BEND_RANGE_SEMITONES = 96;

/** Default MPE member pitch-bend range in semitones (`48`). */
export const DEFAULT_MPE_BEND_RANGE_SEMITONES = 48;

/** Maximum per-note pitch bend in cents (`+/-9,600.0`). */
export const MAX_PITCH_BEND_CENTS = 9_600.0;

/** Maximum automation curve value magnitude (`+/-1.0e6`). */
export const MAX_CURVE_VALUE = 1.0e6;

/** Shared per-session computational work cap (`2^28 = 268,435,456`, **CWE-400 / CWE-407**). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Shared cumulative allocation cap in bytes (`64 MiB = 67,108,864`, **CWE-400 / CWE-789**). */
export const MAX_ALLOC_BYTES = 67_108_864;

/** Flush-to-zero threshold (`1.0e-30`) for subnormal float canonicalization (**CWE-20**). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** 14-bit MIDI pitch-bend center (`8,192`). */
export const PITCH_BEND_CENTER = 8_192;

/** Maximum 14-bit MIDI pitch-bend value (`16,383`). */
export const PITCH_BEND_MAX = 16_383;

/** Minimum 24-bit SMF tempo in microseconds per quarter note (`1`). */
export const MIN_TEMPO_US_PER_QUARTER = 1;

/** Maximum 24-bit SMF tempo in microseconds per quarter note (`16,777,215`). */
export const MAX_TEMPO_US_PER_QUARTER = 16_777_215;

/** Default 120 BPM tempo in microseconds per quarter note (`500,000`). */
export const DEFAULT_TEMPO_US_PER_QUARTER = 500_000;

/** Maximum unsigned 64-bit integer (`2^64 - 1`). */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Maximum unsigned 128-bit integer (`2^128 - 1`). */
export const U128_MAX = (1n << 128n) - 1n;

/** Minimum signed 64-bit integer (`-2^63`). */
export const I64_MIN = -(1n << 63n);

/** Maximum signed 64-bit integer (`2^63 - 1`). */
export const I64_MAX = (1n << 63n) - 1n;

// Deterministic per-element byte weights for cumulative `WorkBudget` tracking.
export const ELEMENT_BYTES_NOTE = 32;
export const ELEMENT_BYTES_CURVE_POINT = 16;
export const ELEMENT_BYTES_U64 = 8;
export const ELEMENT_BYTES_F64 = 8;
export const ELEMENT_BYTES_BOOL = 1;
export const ELEMENT_BYTES_INDEX_PAIR = 16;
export const ELEMENT_BYTES_MIDI_EVENT = 24;
export const ELEMENT_BYTES_TIMED_MSG = 24;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_KEYS = new Set<string>(["__proto__", "constructor", "prototype"]);

const typedArrayProto = Object.getPrototypeOf(Float64Array.prototype);

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  typedArrayProto,
  Symbol.toStringTag,
)?.get;

const typedArrayByteLengthGetter = Object.getOwnPropertyDescriptor(
  typedArrayProto,
  "byteLength",
)?.get;

const dataViewByteLengthGetter = Object.getOwnPropertyDescriptor(
  DataView.prototype,
  "byteLength",
)?.get;

/** Machine-readable Warrant v1 error codes matching `audio-midi-editing.warrant`. */
export type MidiEditErrorCode =
  | "NON_FINITE"
  | "INVALID_PARAMETER"
  | "ZERO_DIVISION"
  | "LIMIT_EXCEEDED"
  | "ARITHMETIC_OVERFLOW"
  | "OUT_OF_BOUNDS"
  | "WORK_BUDGET_EXHAUSTED";

/** Structured error discriminator matching the Rust/Python `MidiEditError` taxonomy. */
export type MidiEditErrorKind =
  | "NonFiniteInput"
  | "InvalidParameter"
  | "ZeroDivision"
  | "LimitExceeded"
  | "ArithmeticOverflow"
  | "OutOfBounds"
  | "WorkBudgetExhausted";

/** Optional structured diagnostic metadata attached to a `MidiEditError`. */
export interface MidiEditErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly limit?: string;
  readonly actual?: number | bigint;
  readonly max?: number | bigint;
  readonly context?: string;
  readonly requested?: number | bigint;
  readonly remaining?: number | bigint;
}

const KIND_TO_CODE = new Map<MidiEditErrorKind, MidiEditErrorCode>([
  ["NonFiniteInput", "NON_FINITE"],
  ["InvalidParameter", "INVALID_PARAMETER"],
  ["ZeroDivision", "ZERO_DIVISION"],
  ["LimitExceeded", "LIMIT_EXCEEDED"],
  ["ArithmeticOverflow", "ARITHMETIC_OVERFLOW"],
  ["OutOfBounds", "OUT_OF_BOUNDS"],
  ["WorkBudgetExhausted", "WORK_BUDGET_EXHAUSTED"],
]);

/**
 * Format an untrusted diagnostic value in O(1) without invoking user-defined
 * `.toString()` / `.valueOf()` traps or throwing on `Symbol` / null-proto objects.
 */
export function safeFormatValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  const t = typeof value;
  if (t === "number" || t === "boolean" || t === "bigint") {
    const s = String(value);
    return s.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${s.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : s;
  }
  if (t === "symbol") {
    try {
      const s = Symbol.prototype.toString.call(value);
      return s.length > MAX_SAFE_ERROR_VALUE_LENGTH
        ? `${s.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
        : s;
    } catch {
      return "[symbol]";
    }
  }
  if (t === "string") {
    const s = value as string;
    return s.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? `${s.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)}...`
      : s;
  }
  if (t === "function") return "[Function]";
  try {
    if (Array.isArray(value)) {
      if (Object.getPrototypeOf(value) === Array.prototype) {
        const desc = Object.getOwnPropertyDescriptor(value, "length");
        if (
          desc !== undefined &&
          hasOwn.call(desc, "value") &&
          typeof desc.value === "number"
        ) {
          return `[Array(${desc.value})]`;
        }
      }
      return "[Array]";
    }
  } catch {
    return "[Array]";
  }
  if (ArrayBuffer.isView(value)) {
    try {
      if (hasOwnTypedArrayOverride(value) || hasOwn.call(value, "byteLength")) {
        return "[ArrayBufferView]";
      }
      if (Object.getPrototypeOf(value) === DataView.prototype) {
        const len = dataViewByteLengthGetter?.call(value);
        return typeof len === "number"
          ? `[DataView(${len})]`
          : "[ArrayBufferView]";
      }
      const tag = typedArrayTagGetter?.call(value);
      if (typeof tag === "string") {
        const len = typedArrayByteLengthGetter?.call(value);
        return typeof len === "number"
          ? `[${tag}(${len})]`
          : "[ArrayBufferView]";
      }
      return "[ArrayBufferView]";
    } catch {
      return "[ArrayBufferView]";
    }
  }
  return "[object Object]";
}

/** Sanitize untrusted error text fragments to bounded strings. */
export function safeText(value: unknown, fallback = "value"): string {
  if (typeof value === "string") {
    if (value.length === 0) return fallback;
    return value.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? value.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)
      : value;
  }
  return safeFormatValue(value);
}

/** Fail-closed error class for `@coding-adventures/audio-midi-editing` (`AUD09`). */
export class MidiEditError extends Error {
  readonly kind: MidiEditErrorKind;
  readonly code: MidiEditErrorCode;
  readonly field?: string;
  readonly reason?: string;
  readonly limit?: string;
  readonly actual?: number | bigint;
  readonly max?: number | bigint;
  readonly context?: string;
  readonly requested?: number | bigint;
  readonly remaining?: number | bigint;

  constructor(
    kind: MidiEditErrorKind,
    message: string,
    details: MidiEditErrorDetails = {},
  ) {
    super(safeText(message, kind));
    this.name = "MidiEditError";
    this.kind = kind;
    this.code = KIND_TO_CODE.get(kind) ?? "INVALID_PARAMETER";
    this.field = details.field;
    this.reason = details.reason;
    this.limit = details.limit;
    this.actual = details.actual;
    this.max = details.max;
    this.context = details.context;
    this.requested = details.requested;
    this.remaining = details.remaining;
  }

  /** Construct a `NonFiniteInput` error (**CWE-20**). */
  static nonFiniteInput(field: string): MidiEditError {
    const sf = safeText(field);
    return new MidiEditError(
      "NonFiniteInput",
      `non-finite float input in '${sf}'`,
      { field: sf },
    );
  }

  /** Construct an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, reason: string): MidiEditError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new MidiEditError(
      "InvalidParameter",
      `invalid parameter '${sf}': ${sr}`,
      { field: sf, reason: sr },
    );
  }

  /** Construct a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(field: string): MidiEditError {
    const sf = safeText(field);
    return new MidiEditError(
      "ZeroDivision",
      `zero divisor or zero step in '${sf}'`,
      { field: sf },
    );
  }

  /** Construct a `LimitExceeded` error (**CWE-400 / CWE-789**). */
  static limitExceeded(
    limit: string,
    actual: number | bigint,
    maxValue: number | bigint,
  ): MidiEditError {
    const sl = safeText(limit, "LIMIT");
    return new MidiEditError(
      "LimitExceeded",
      `${sl} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(maxValue)}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Construct an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): MidiEditError {
    const sc = safeText(context, "arithmetic");
    return new MidiEditError(
      "ArithmeticOverflow",
      `checked arithmetic overflow in ${sc}`,
      { context: sc },
    );
  }

  /** Construct an `OutOfBounds` error (**CWE-20 / CWE-125**). */
  static outOfBounds(context: string): MidiEditError {
    const sc = safeText(context, "bounds");
    return new MidiEditError(
      "OutOfBounds",
      `value out of bounds in ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `WorkBudgetExhausted` error (**CWE-400 / CWE-407**). */
  static workBudgetExhausted(
    requested: number | bigint,
    remaining: number | bigint,
  ): MidiEditError {
    return new MidiEditError(
      "WorkBudgetExhausted",
      `work budget exhausted: requested ${safeFormatValue(requested)}, remaining ${safeFormatValue(remaining)}`,
      { requested, remaining },
    );
  }
}

const TYPED_ARRAY_OWN_FORBIDDEN = [
  "length",
  "byteLength",
  "byteOffset",
  "buffer",
  "subarray",
  "indexOf",
  "slice",
  "set",
] as const;

function hasOwnTypedArrayOverride(data: ArrayBufferView): boolean {
  for (let i = 0; i < TYPED_ARRAY_OWN_FORBIDDEN.length; i++) {
    if (hasOwn.call(data, TYPED_ARRAY_OWN_FORBIDDEN[i])) {
      return true;
    }
  }
  return false;
}

function isRealTypedArray(
  data: unknown,
  expectedProto: object,
  expectedTag: string,
): boolean {
  if (
    !ArrayBuffer.isView(data) ||
    Object.getPrototypeOf(data) !== expectedProto ||
    hasOwnTypedArrayOverride(data)
  ) {
    return false;
  }
  if (typedArrayTagGetter !== undefined) {
    try {
      if (typedArrayTagGetter.call(data) !== expectedTag) {
        return false;
      }
    } catch {
      return false;
    }
  }
  const buf = data.buffer as ArrayBuffer & { readonly detached?: boolean };
  if (buf.detached === true) {
    return false;
  }
  return true;
}

/**
 * Return `true` when `data` is a genuine, non-detached `Uint8Array` with exact
 * `Uint8Array.prototype`, verified `Symbol.toStringTag`, and no own property
 * overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealUint8Array(data: unknown): data is Uint8Array {
  return isRealTypedArray(data, Uint8Array.prototype, "Uint8Array");
}

/**
 * Return `true` when `data` is a genuine, non-detached `Float64Array` with exact
 * `Float64Array.prototype`, verified `Symbol.toStringTag`, and no own property
 * overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  return isRealTypedArray(data, Float64Array.prototype, "Float64Array");
}

/** Plain-object prototype-pollution guard (**CWE-1321**). */
export function assertPlainRecord(
  value: unknown,
  field: string,
): Record<string, unknown> {
  const sf = safeText(field);
  if (
    value === null ||
    value === undefined ||
    typeof value !== "object" ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a plain object, got ${safeFormatValue(value)}`,
    );
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) {
    throw MidiEditError.invalidParameter(
      sf,
      "must have Object.prototype or null prototype",
    );
  }
  for (const key of FORBIDDEN_KEYS) {
    if (hasOwn.call(value, key)) {
      throw MidiEditError.invalidParameter(
        sf,
        `forbidden prototype-pollution key '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/**
 * Read an own property from `obj`, rejecting prototype-chain traversal and
 * forbidden keys (`__proto__`, `constructor`, `prototype`, **CWE-1321**).
 */
export function readOwnProp(obj: object, key: string): unknown {
  if (FORBIDDEN_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

/**
 * Validate a plain `Array`'s prototype and `0 <= length <= maxLen` in O(1)
 * without allocating or reading element getters (**CWE-400 / CWE-1321**).
 */
export function validatePlainArrayLength(
  value: unknown,
  field: string,
  maxLen: number,
  limitName?: string,
): number {
  const sf = safeText(field);
  const limName = limitName !== undefined ? safeText(limitName) : sf;
  let isPlain = false;
  let len: unknown;
  try {
    isPlain =
      Array.isArray(value) && Object.getPrototypeOf(value) === Array.prototype;
    if (isPlain) {
      const desc = Object.getOwnPropertyDescriptor(value, "length");
      if (desc !== undefined && hasOwn.call(desc, "value")) {
        len = desc.value;
      }
    }
  } catch {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  if (!isPlain) {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  if (typeof len !== "number" || !Number.isSafeInteger(len) || len < 0) {
    throw MidiEditError.invalidParameter(sf, "invalid array length");
  }
  if (len > maxLen) {
    throw MidiEditError.limitExceeded(limName, len, maxLen);
  }
  return len;
}

/**
 * Read a single dense own element from a validated plain `Array`, rejecting
 * sparse holes (**CWE-400 / CWE-1321**).
 */
export function readDenseElement(
  arr: readonly unknown[],
  index: number,
  field: string,
): unknown {
  if (!hasOwn.call(arr, index)) {
    throw MidiEditError.invalidParameter(
      field,
      `sparse array hole at index ${index}`,
    );
  }
  return arr[index];
}

/**
 * Validate a dense plain `Array` within `maxLen` upfront (before any allocation,
 * preventing sparse-array bombs) and return a single-snapshot copy (**CWE-400 / CWE-1321**).
 */
export function copyDenseArray(
  value: unknown,
  field: string,
  maxLen: number,
  limitName?: string,
): unknown[] {
  const sf = safeText(field);
  const len = validatePlainArrayLength(value, sf, maxLen, limitName);
  const arr = value as readonly unknown[];
  const out = new Array<unknown>(len);
  for (let i = 0; i < len; i++) {
    out[i] = readDenseElement(arr, i, sf);
  }
  return out;
}

/** Validate a signed JavaScript safe integer, rejecting booleans/floats (**CWE-20**). */
export function validateSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a non-negative JavaScript safe integer (`0 <= x <= MAX_SAFE_INTEGER`). */
export function validateNonNegSafeInt(field: string, value: unknown): number {
  const v = validateSafeInt(field, value);
  if (v < 0) {
    throw MidiEditError.invalidParameter(field, "must be >= 0");
  }
  return v;
}

/** Validate a strict `boolean` (`typeof value === "boolean"`, **CWE-20**). */
export function validateBoolStrict(field: string, value: unknown): boolean {
  const sf = safeText(field);
  if (typeof value !== "boolean") {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a boolean, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validate an unsigned 64-bit `bigint` in `[0n, U64_MAX]`. */
export function validateU64(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a bigint u64, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n) {
    throw MidiEditError.invalidParameter(sf, "must be >= 0n");
  }
  if (value > U64_MAX) {
    throw MidiEditError.arithmeticOverflow(sf);
  }
  return value;
}

/** Validate an unsigned 128-bit `bigint` in `[0n, U128_MAX]`. */
export function validateU128(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a bigint, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n) {
    throw MidiEditError.invalidParameter(sf, "must be >= 0n");
  }
  if (value > U128_MAX) {
    throw MidiEditError.arithmeticOverflow(sf);
  }
  return value;
}

/** Validate a signed `bigint` within `[-U128_MAX, U128_MAX]`. */
export function validateSignedBigInt(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a bigint, got ${safeFormatValue(value)}`,
    );
  }
  if (value < -U128_MAX || value > U128_MAX) {
    throw MidiEditError.arithmeticOverflow(sf);
  }
  return value;
}

/**
 * Validate a genuine `Uint8Array` buffer with `byteLength <= maxLen` and return
 * a clean zero-copy `Uint8Array` view (**CWE-20 / CWE-400 / CWE-1321**).
 */
export function validateBytesInput(
  data: unknown,
  context = "smf",
  maxLen = MAX_MIDI_BYTES,
): Uint8Array {
  const sc = safeText(context, "smf");
  if (!isRealUint8Array(data)) {
    throw MidiEditError.invalidParameter(
      sc,
      `expected Uint8Array, got ${safeFormatValue(data)}`,
    );
  }
  const clean = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  if (clean.byteLength > maxLen) {
    throw MidiEditError.limitExceeded("MAX_MIDI_BYTES", clean.byteLength, maxLen);
  }
  return clean;
}

/**
 * Reject non-numbers and `NaN` / `+/-Infinity` (`NonFiniteInput`, **CWE-20**),
 * and flush `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
 */
export function canonicalizeF64(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number") {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a finite number, got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw MidiEditError.nonFiniteInput(sf);
  }
  if (Math.abs(value) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return value;
}

/** Validate a finite `f64` inside `[minVal, maxVal]` with FTZ `1e-30`. */
export function validateFiniteRange(
  field: string,
  value: unknown,
  minVal: number,
  maxVal: number,
): number {
  const sf = safeText(field);
  if (typeof value !== "number") {
    throw MidiEditError.invalidParameter(
      sf,
      `must be a finite number, got ${safeFormatValue(value)}`,
    );
  }
  if (!Number.isFinite(value)) {
    throw MidiEditError.nonFiniteInput(sf);
  }
  if (value < minVal || value > maxVal) {
    throw MidiEditError.invalidParameter(
      sf,
      `value ${value} out of range [${minVal}, ${maxVal}]`,
    );
  }
  if (Math.abs(value) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return value;
}

/** Validate a finite strictly positive `f64` in `(0, maxVal]`. */
export function validatePositiveFinite(
  field: string,
  value: unknown,
  maxVal: number,
): number {
  const c = canonicalizeF64(field, value);
  if (c <= 0.0) {
    throw MidiEditError.zeroDivision(field);
  }
  if (c > maxVal) {
    throw MidiEditError.invalidParameter(
      field,
      `value ${c} exceeds maximum ${maxVal}`,
    );
  }
  return c;
}

/** Validate a 0-based MIDI channel in `0..=15`. */
export function validateChannel(channel: unknown): number {
  const ch = validateSafeInt("channel", channel);
  if (ch < 0 || ch > 15) {
    throw MidiEditError.invalidParameter(
      "channel",
      `channel ${ch} out of 0..=15`,
    );
  }
  return ch;
}

/** Validate a 7-bit MIDI data byte in `0..=127`. */
export function validateData7(field: string, value: unknown): number {
  const v = validateSafeInt(field, value);
  if (v < 0 || v > 127) {
    throw MidiEditError.invalidParameter(field, `${safeText(field)} ${v} out of 0..=127`);
  }
  return v;
}

/** Validate PPQN in `MIN_PPQN..=MAX_PPQN` (`1..=32,767`). */
export function validatePpqn(ppqn: unknown): number {
  const p = validateSafeInt("ppqn", ppqn);
  if (p < 0) {
    throw MidiEditError.invalidParameter("ppqn", "ppqn must be >= 0");
  }
  if (p === 0) {
    throw MidiEditError.zeroDivision("ppqn");
  }
  if (p > MAX_PPQN) {
    throw MidiEditError.limitExceeded("MAX_PPQN", p, MAX_PPQN);
  }
  return p;
}

/** Validate an absolute tick or duration in `[0, MAX_TICK]`. */
export function validateTick(field: string, tick: unknown): number {
  const t = validateSafeInt(field, tick);
  if (t < 0) {
    throw MidiEditError.invalidParameter(field, "tick must be >= 0");
  }
  if (t > MAX_TICK) {
    throw MidiEditError.limitExceeded("MAX_TICK", t, MAX_TICK);
  }
  return t;
}

/** Validate musical tempo in BPM in `[MIN_BPM, MAX_BPM]`. */
export function validateBpm(bpm: unknown): number {
  const c = canonicalizeF64("bpm", bpm);
  if (c <= 0.0) {
    throw MidiEditError.zeroDivision("bpm");
  }
  if (c < MIN_BPM || c > MAX_BPM) {
    throw MidiEditError.invalidParameter(
      "bpm",
      `bpm ${c} out of [${MIN_BPM}, ${MAX_BPM}]`,
    );
  }
  return c;
}

/** Validate audio sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`. */
export function validateSampleRate(sampleRateHz: unknown): number {
  const c = canonicalizeF64("sample_rate_hz", sampleRateHz);
  if (c <= 0.0) {
    throw MidiEditError.zeroDivision("sample_rate_hz");
  }
  if (c < MIN_SAMPLE_RATE_HZ || c > MAX_SAMPLE_RATE_HZ) {
    throw MidiEditError.invalidParameter(
      "sample_rate_hz",
      `sample_rate_hz ${c} out of [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return c;
}

/** Compute `count * elemBytes` safely without integer overflow (**CWE-190 / CWE-789**). */
export function checkedAllocBytes(count: unknown, elemBytes: unknown): number {
  const c = validateSafeInt("count", count);
  const e = validateSafeInt("elem_bytes", elemBytes);
  if (c < 0 || e <= 0) {
    throw MidiEditError.invalidParameter(
      "alloc",
      "count must be >= 0 and elem_bytes must be >= 1",
    );
  }
  const prod = BigInt(c) * BigInt(e);
  if (prod > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw MidiEditError.arithmeticOverflow("allocation byte count");
  }
  return Number(prod);
}

/** Round half-away-from-zero to nearest integer matching Rust `f64::round`. */
export function rustRound(value: number): number {
  if (value >= 0.0) {
    return Math.floor(value + 0.5);
  }
  return Math.ceil(value - 0.5);
}
