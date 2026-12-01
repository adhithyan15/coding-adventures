/**
 * Security bounds, fail-closed error hierarchy, and VER15 runtime boundary
 * validators for `@coding-adventures/midi-core` (DAW03).
 *
 * Every public entry point in this package treats external inputs as hostile:
 * - Numeric inputs must pass `typeof === "number"` and `Number.isSafeInteger` /
 *   `Number.isFinite` BEFORE any subnormal flush-to-zero (FTZ) canonicalization
 *   or division, preventing `NaN` comparison bypasses, `±Infinity`, negative
 *   subnormal sign flips (`-5e-324`), and CWE-369 division by zero.
 * - Byte buffers must be genuine `Uint8Array` instances verified via cached
 *   `%TypedArray%.prototype` internal-slot getters (rejecting `DataView`,
 *   `Float64Array`, `null`, `undefined`, and prototype-spoofed objects) and
 *   bounds-checked against package resource ceilings BEFORE slicing/copying
 *   (CWE-400 / CWE-125).
 * - Error formatting uses `safeFormatValue` so `Symbol`, `Object.create(null)`,
 *   and objects with throwing `toString()` methods can never crash error paths.
 */

// ---------------------------------------------------------------------------
// DAW03 Hardening Constants
// ---------------------------------------------------------------------------

/** Maximum Standard MIDI File byte size accepted or emitted (16 MiB, CWE-400). */
export const MAX_MIDI_BYTES = 16 * 1024 * 1024;

/** Maximum number of `MTrk` tracks in an SMF container (CWE-400). */
export const MAX_TRACKS = 128;

/** Maximum total MIDI/SysEx/Meta events parsed or encoded across all tracks (CWE-400 / CWE-835). */
export const MAX_EVENTS = 500_000;

/** Maximum payload byte length of a single SysEx event (64 KiB, CWE-400). */
export const MAX_SYSEX_BYTES = 65_536;

/** Maximum payload byte length of a single Meta event (64 KiB, CWE-400). */
export const MAX_META_BYTES = 65_536;

/** Maximum `SetTempo` changes tracked in a `TempoMap` (CWE-400). */
export const MAX_TEMPO_CHANGES = 65_536;

/** Maximum byte length of a MIDI Variable-Length Quantity (4 bytes, CWE-835). */
export const MAX_VLQ_BYTES = 4;

/** Maximum 28-bit unsigned value representable as a 4-byte MIDI VLQ (`0x0FFF_FFFF`). */
export const MAX_VLQ_VALUE = 0x0fff_ffff;

/** Minimum positive PPQN (ticks per quarter note) timing resolution (CWE-369). */
export const MIN_PPQN = 1;

/** Maximum positive PPQN timing resolution (15-bit SMF division field). */
export const MAX_PPQN = 32_767;

/** Minimum positive tempo in microseconds per quarter note (CWE-369). */
export const MIN_TEMPO_US_PER_QUARTER = 1;

/** Maximum 24-bit `SetTempo` value in microseconds per quarter note. */
export const MAX_TEMPO_US_PER_QUARTER = 16_777_215;

/** Default SMF tempo: 500,000 us/quarter note (120 BPM). */
export const DEFAULT_TEMPO_US_PER_QUARTER = 500_000;

/** Minimum positive audio sample rate in Hertz (CWE-369). */
export const MIN_SAMPLE_RATE_HZ = 1;

/** Maximum supported audio sample rate in Hertz (384 kHz, CWE-400). */
export const MAX_SAMPLE_RATE_HZ = 384_000;

/** 14-bit MIDI pitch bend center value (`0x2000 = 8192`). */
export const PITCH_BEND_CENTER = 8_192;

/** Maximum 14-bit MIDI pitch bend value (`0x3FFF = 16383`). */
export const PITCH_BEND_MAX = 16_383;

/** Default MPE member channel pitch bend range in semitones (`±48`). */
export const DEFAULT_MPE_BEND_RANGE_SEMITONES = 48;

/** Maximum supported MPE pitch bend range in semitones (`±96`). */
export const MAX_MPE_BEND_RANGE_SEMITONES = 96;

/** Maximum unsigned 64-bit integer (`2^64 - 1`) for BigInt timing parity with Rust `u64`. */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Maximum unsigned 128-bit integer (`2^128 - 1`) for BigInt intermediate parity with Rust `u128`. */
export const U128_MAX = 0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffffn;

/** Subnormal flush-to-zero (FTZ) threshold applied only after raw finite & domain checks. */
export const FTZ_THRESHOLD = 1.0e-30;

// ---------------------------------------------------------------------------
// Warrant-Bound Error Hierarchy
// ---------------------------------------------------------------------------

/** Canonical error discriminant codes matching `midi-core.warrant`. */
export type MidiErrorCode =
  | "INVALID_HEADER"
  | "INVALID_TRACK_HEADER"
  | "UNEXPECTED_EOF"
  | "VLQ_TOO_LONG"
  | "VLQ_OVERFLOW"
  | "MISSING_STATUS_BYTE"
  | "INVALID_STATUS_BYTE"
  | "INVALID_DATA_BYTE"
  | "LIMIT_EXCEEDED"
  | "INVALID_PARAMETER"
  | "ARITHMETIC_OVERFLOW"
  | "TRACK_LENGTH_MISMATCH";

/** Base fail-closed error class for all VLQ, MIDI/MPE, SMF, and tempo-map operations. */
export class MidiError extends Error {
  readonly code: MidiErrorCode;

  constructor(code: MidiErrorCode, message: string) {
    super(safeText(message));
    this.name = "MidiError";
    this.code = safeText(code) as MidiErrorCode;
    if (new.target === MidiError) {
      Object.freeze(this);
    }
  }
}

/** Malformed or unsupported `MThd` header chunk (CWE-20). */
export class InvalidHeaderError extends MidiError {
  readonly reason: string;

  constructor(reason: string) {
    const safeReason = safeText(reason);
    super("INVALID_HEADER", `invalid SMF header: ${safeReason}`);
    this.name = "InvalidHeaderError";
    this.reason = safeReason;
    Object.freeze(this);
  }
}

/** Malformed or unexpected `MTrk` chunk header or trailing container data (CWE-20). */
export class InvalidTrackHeaderError extends MidiError {
  readonly trackIndex: number;
  readonly reason: string;

  constructor(trackIndex: number, reason: string) {
    const safeReason = safeText(reason);
    super(
      "INVALID_TRACK_HEADER",
      `invalid SMF track ${safeFormatValue(trackIndex)} header: ${safeReason}`
    );
    this.name = "InvalidTrackHeaderError";
    this.trackIndex = trackIndex;
    this.reason = safeReason;
    Object.freeze(this);
  }
}

/** Truncated byte stream encountered before completing a structure (CWE-125). */
export class UnexpectedEofError extends MidiError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("UNEXPECTED_EOF", `unexpected end of MIDI input while reading ${safeContext}`);
    this.name = "UnexpectedEofError";
    this.context = safeContext;
    Object.freeze(this);
  }
}

/** MIDI VLQ exceeded `MAX_VLQ_BYTES` (4 bytes) (CWE-835). */
export class VlqTooLongError extends MidiError {
  constructor() {
    super("VLQ_TOO_LONG", `VLQ exceeded maximum of ${MAX_VLQ_BYTES} bytes`);
    this.name = "VlqTooLongError";
    Object.freeze(this);
  }
}

/** Value exceeded `MAX_VLQ_VALUE` (`0x0FFF_FFFF`) during VLQ encoding (CWE-190). */
export class VlqOverflowError extends MidiError {
  readonly value: number | bigint;

  constructor(value: number | bigint) {
    super(
      "VLQ_OVERFLOW",
      `VLQ value ${safeFormatValue(value)} exceeds 28-bit maximum ${MAX_VLQ_VALUE}`
    );
    this.name = "VlqOverflowError";
    this.value = value;
    Object.freeze(this);
  }
}

/** Data byte (`< 0x80`) encountered with no active running status (CWE-20). */
export class MissingStatusByteError extends MidiError {
  readonly trackIndex: number;
  readonly offset: number;

  constructor(trackIndex: number, offset: number) {
    super(
      "MISSING_STATUS_BYTE",
      `track ${safeFormatValue(trackIndex)} offset ${safeFormatValue(offset)}: data byte without active running status`
    );
    this.name = "MissingStatusByteError";
    this.trackIndex = trackIndex;
    this.offset = offset;
    Object.freeze(this);
  }
}

/** Invalid or disallowed status byte in SMF track stream (CWE-20). */
export class InvalidStatusByteError extends MidiError {
  readonly status: number;
  readonly offset: number;

  constructor(status: number, offset: number) {
    const hex =
      typeof status === "number" && Number.isInteger(status) && status >= 0
        ? `0x${status.toString(16).toUpperCase().padStart(2, "0")}`
        : safeFormatValue(status);
    super(
      "INVALID_STATUS_BYTE",
      `offset ${safeFormatValue(offset)}: invalid SMF status byte ${hex}`
    );
    this.name = "InvalidStatusByteError";
    this.status = status;
    this.offset = offset;
    Object.freeze(this);
  }
}

/** Expected a 7-bit data byte (`0x00..=0x7F`), but found a status byte (`>= 0x80`) (CWE-20). */
export class InvalidDataByteError extends MidiError {
  readonly byte: number;
  readonly offset: number;

  constructor(byte: number, offset: number) {
    const hex =
      typeof byte === "number" && Number.isInteger(byte) && byte >= 0
        ? `0x${byte.toString(16).toUpperCase().padStart(2, "0")}`
        : safeFormatValue(byte);
    super(
      "INVALID_DATA_BYTE",
      `offset ${safeFormatValue(offset)}: expected 7-bit MIDI data byte (< 0x80), got ${hex}`
    );
    this.name = "InvalidDataByteError";
    this.byte = byte;
    this.offset = offset;
    Object.freeze(this);
  }
}

/** Resource or structural cap exceeded (CWE-400). */
export class LimitExceededError extends MidiError {
  readonly limit: string;
  readonly actual: number;
  readonly max: number;

  constructor(limit: string, actual: number, max: number) {
    const safeLimit = safeText(limit);
    super(
      "LIMIT_EXCEEDED",
      `${safeLimit} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(max)}`
    );
    this.name = "LimitExceededError";
    this.limit = safeLimit;
    this.actual = actual;
    this.max = max;
    Object.freeze(this);
  }
}

/** Invalid parameter or out-of-range domain value (CWE-20 / CWE-369). */
export class InvalidParameterError extends MidiError {
  readonly field: string;
  readonly reason: string;

  constructor(field: string, reason: string) {
    const safeField = safeText(field);
    const safeReason = safeText(reason);
    super("INVALID_PARAMETER", `invalid parameter '${safeField}': ${safeReason}`);
    this.name = "InvalidParameterError";
    this.field = safeField;
    this.reason = safeReason;
    Object.freeze(this);
  }
}

/** Checked integer arithmetic overflowed (CWE-190). */
export class ArithmeticOverflowError extends MidiError {
  readonly context: string;

  constructor(context: string) {
    const safeContext = safeText(context);
    super("ARITHMETIC_OVERFLOW", `integer overflow during ${safeContext}`);
    this.name = "ArithmeticOverflowError";
    this.context = safeContext;
    Object.freeze(this);
  }
}

/** `MTrk` chunk length, event boundary, or `EndOfTrack` invariant violated (CWE-20 / CWE-125). */
export class TrackLengthMismatchError extends MidiError {
  readonly trackIndex: number;
  readonly reason: string;

  constructor(trackIndex: number, reason: string) {
    const safeReason = safeText(reason);
    super(
      "TRACK_LENGTH_MISMATCH",
      `track ${safeFormatValue(trackIndex)} length mismatch: ${safeReason}`
    );
    this.name = "TrackLengthMismatchError";
    this.trackIndex = trackIndex;
    this.reason = safeReason;
    Object.freeze(this);
  }
}

// ---------------------------------------------------------------------------
// VER15 Safe Error Formatting & Runtime Validation Primitives
// ---------------------------------------------------------------------------

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const HAS_OWN = Object.prototype.hasOwnProperty;

/**
 * Safely format any unknown runtime value for diagnostic error messages.
 *
 * Handles `Symbol`, `Object.create(null)`, `BigInt`, and hostile objects whose
 * `toString()` or `valueOf()` throws without ever propagating an uncaught exception.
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

/** Return `v` directly when it is already a string, or safely format it via `safeFormatValue`. */
export function safeText(v: unknown): string {
  return typeof v === "string" ? v : safeFormatValue(v);
}

/**
 * Read an own property from `obj` without inheriting properties from `Object.prototype`
 * (CWE-1321). Internal helper not re-exported from `index.ts`.
 */
export function readOwn(obj: unknown, key: string): unknown {
  if (obj === null || obj === undefined || typeof obj !== "object") {
    return undefined;
  }
  return HAS_OWN.call(obj, key) ? (obj as Record<string, unknown>)[key] : undefined;
}

/**
 * Validate that `value` is a safe integer within `[min, max]` inclusive.
 */
export function requireSafeIntInRange(
  field: string,
  value: unknown,
  min: number,
  max: number
): number {
  const safeField = safeText(field);
  if (
    typeof min !== "number" ||
    typeof max !== "number" ||
    !Number.isSafeInteger(min) ||
    !Number.isSafeInteger(max) ||
    min > max
  ) {
    throw new InvalidParameterError(
      safeField,
      `invalid integer range bounds ${safeFormatValue(min)}..=${safeFormatValue(max)}`
    );
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new InvalidParameterError(
      safeField,
      `expected safe integer in ${min}..=${max}, got ${safeFormatValue(value)}`
    );
  }
  if (value < min || value > max) {
    throw new InvalidParameterError(
      safeField,
      `${safeField} ${value} out of range ${min}..=${max}`
    );
  }
  return value;
}

/**
 * Validate that `value` is a finite IEEE-754 number (rejecting `NaN`, `±Infinity`,
 * and non-number types such as `Symbol`, `BigInt`, `null`, `undefined`).
 */
export function requireFiniteFloat(field: string, value: unknown): number {
  const safeField = safeText(field);
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new InvalidParameterError(
      safeField,
      `${safeField} must be finite, got ${safeFormatValue(value)}`
    );
  }
  return value;
}

/**
 * Flush subnormal magnitudes (`|x| < 1e-30`) and `-0.0` to `+0.0`.
 *
 * Rejects non-number, `NaN`, and `±Infinity` upfront so standalone calls fail closed.
 * Callers enforcing positive/non-negative domains should also check raw bounds before
 * calling `flushSubnormal` so `-5e-324` is rejected rather than becoming `+0.0`.
 */
export function flushSubnormal(value: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new InvalidParameterError(
      "value",
      `value must be finite, got ${safeFormatValue(value)}`
    );
  }
  return Math.abs(value) < FTZ_THRESHOLD ? 0 : value;
}

/**
 * Validate a `u64` integer input supplied as either a `bigint` in `[0n, U64_MAX]`
 * or a non-negative `number` satisfying `Number.isSafeInteger`.
 */
export function requireU64BigInt(field: string, value: unknown): bigint {
  const safeField = safeText(field);
  if (typeof value === "bigint") {
    if (value < 0n || value > U64_MAX) {
      throw new InvalidParameterError(
        safeField,
        `${safeField} ${value} out of u64 range 0..=${U64_MAX}`
      );
    }
    return value;
  }
  if (typeof value === "number" && Number.isSafeInteger(value) && value >= 0) {
    return BigInt(value);
  }
  throw new InvalidParameterError(
    safeField,
    `${safeField} must be a u64 BigInt or non-negative safe integer, got ${safeFormatValue(value)}`
  );
}

// ---------------------------------------------------------------------------
// Trusted `%TypedArray%` Intrinsics for Hostile Byte-Container Validation
// ---------------------------------------------------------------------------

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype) as object;
const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  Symbol.toStringTag
)?.get;
const TYPED_ARRAY_BYTE_LENGTH_GETTER = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteLength"
)?.get;
const UINT8_SLICE = Uint8Array.prototype.slice;

/**
 * Verify that `input` is a genuine `Uint8Array` (rejecting `null`, `undefined`,
 * `DataView`, `Float64Array`, plain arrays, and prototype-spoofed objects) and
 * return its trusted internal `[[ByteLength]]` captured once at entry.
 */
export function inspectUint8Array(
  field: string,
  input: unknown
): { readonly bytes: Uint8Array; readonly length: number } {
  const safeField = safeText(field);
  if (
    input === null ||
    input === undefined ||
    typeof input !== "object" ||
    !ArrayBuffer.isView(input) ||
    !(input instanceof Uint8Array) ||
    TYPED_ARRAY_TAG_GETTER === undefined ||
    TYPED_ARRAY_BYTE_LENGTH_GETTER === undefined
  ) {
    throw new InvalidParameterError(safeField, `${safeField} must be a Uint8Array`);
  }
  let tag: unknown;
  let length: unknown;
  try {
    tag = TYPED_ARRAY_TAG_GETTER.call(input);
    length = TYPED_ARRAY_BYTE_LENGTH_GETTER.call(input);
  } catch {
    throw new InvalidParameterError(safeField, `${safeField} is not a valid Uint8Array`);
  }
  if (
    tag !== "Uint8Array" ||
    typeof length !== "number" ||
    !Number.isSafeInteger(length) ||
    length < 0
  ) {
    throw new InvalidParameterError(safeField, `${safeField} must be a genuine Uint8Array`);
  }
  return { bytes: input, length };
}

/**
 * Validate a `Uint8Array` against `maxBytes` BEFORE allocating a defensive copy.
 *
 * Uses `Uint8Array.prototype.slice.call(bytes, 0, length)` so the returned buffer
 * is immune to caller post-construction mutation, `ResizableArrayBuffer` resizing,
 * and shadowed `.slice` / `.length` properties (CWE-20 / CWE-400).
 */
export function copyBoundedUint8Array(
  field: string,
  input: unknown,
  limitName: string,
  maxBytes: number
): Uint8Array {
  const safeField = safeText(field);
  const safeLimit = safeText(limitName);
  const maxAllowed = requireSafeIntInRange("maxBytes", maxBytes, 0, Number.MAX_SAFE_INTEGER);
  const { bytes, length } = inspectUint8Array(safeField, input);
  if (length > maxAllowed) {
    throw new LimitExceededError(safeLimit, length, maxAllowed);
  }
  return UINT8_SLICE.call(bytes, 0, length);
}
