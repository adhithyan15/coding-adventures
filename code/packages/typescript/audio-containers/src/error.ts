/**
 * Security bounds, numeric hygiene, shared `WorkBudget`, and fail-closed
 * error taxonomy for `@coding-adventures/audio-containers` (`AUD06`).
 *
 * ## Literate Security Model
 *
 * Every parser and encoder validates untrusted container lengths, chunk counts,
 * sample rates, channel counts, text lengths, and work budgets upfront using
 * checked integer bounds before any allocation (**CWE-190 / CWE-400 / CWE-789**)
 * or indexing (**CWE-125**), with bounded iterations (**CWE-835**), zero
 * recursion (**CWE-674**), zero regular expressions (**CWE-1333**), and
 * prototype-pollution / TOCTOU defenses (**CWE-1321**).
 */

/** Maximum container byte size (`64 MiB = 67,108,864`, **CWE-400 / CWE-789**). */
export const MAX_CONTAINER_BYTES = 67_108_864;

/** Maximum chunks, metadata blocks, or `LIST/INFO` tags (`4,096`, **CWE-400 / CWE-835**). */
export const MAX_CHUNKS = 4_096;

/** Maximum cue points, AIFF markers, or Audacity labels (`16,384`, **CWE-400**). */
export const MAX_LABELS = 16_384;

/** Minimum supported audio channel count (`1`). */
export const MIN_CHANNELS = 1;

/** Maximum supported audio channel count (`16`, **CWE-400**). */
export const MAX_CHANNELS = 16;

/** Minimum supported integer sample rate in Hertz (`8,000` Hz, **CWE-20**). */
export const MIN_SAMPLE_RATE_HZ = 8_000;

/** Maximum supported integer sample rate in Hertz (`384,000` Hz, **CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000;

/** Maximum decoded audio frames per container (`2^24 = 16,777,216`, **CWE-400**). */
export const MAX_FRAMES = 16_777_216;

/** Maximum FLAC subset block size (`65,535`, **CWE-400**). */
export const MAX_FLAC_BLOCK_SIZE = 65_535;

/** Maximum FLAC subset LPC predictor order (`32`, **CWE-400 / CWE-125**). */
export const MAX_FLAC_LPC_ORDER = 32;

/** Maximum single text, label, or annotation byte length (`4,096`, **CWE-400**). */
export const MAX_TEXT_BYTES = 4_096;

/** Shared per-call computational work budget (`2^28 = 268,435,456`, **CWE-400 / CWE-835**). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Maximum unsigned 64-bit integer (`2^64 - 1`) for Warrant v1 `U64` ops. */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Maximum unsigned 32-bit integer (`2^32 - 1`). */
export const U32_MAX = 0xffff_ffff;

const MAX_SAFE_ERROR_VALUE_LENGTH = 128;
const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const SUPPORTED_INT_BITS = new Set([8, 12, 16, 20, 24, 32]);

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

const utf8Encoder = new TextEncoder();
const utf8Decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/** Machine-readable Warrant v1 error codes matching `audio-containers.warrant`. */
export type ContainerErrorCode =
  | "INVALID_PARAMETER"
  | "INVALID_MAGIC"
  | "UNSUPPORTED_FORMAT"
  | "TRUNCATED_INPUT"
  | "MALFORMED_CHUNK"
  | "DUPLICATE_CHUNK"
  | "ARITHMETIC_OVERFLOW"
  | "LIMIT_EXCEEDED"
  | "OUT_OF_BOUNDS"
  | "CRC_MISMATCH"
  | "INVALID_TEXT"
  | "PCM_ERROR";

/** Structured error discriminator matching the Rust/Python `ContainerError` taxonomy. */
export type ContainerErrorKind =
  | "InvalidParameter"
  | "InvalidMagic"
  | "UnsupportedFormat"
  | "TruncatedInput"
  | "MalformedChunk"
  | "DuplicateChunk"
  | "ArithmeticOverflow"
  | "LimitExceeded"
  | "OutOfBounds"
  | "CrcMismatch"
  | "InvalidText"
  | "PcmExportError";

/** Optional structured metadata attached to a `ContainerError`. */
export interface ContainerErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly expected?: string;
  readonly actual?: unknown;
  readonly detail?: string;
  readonly context?: string;
  readonly needed?: number;
  readonly available?: number;
  readonly chunkId?: string;
  readonly limit?: string;
  readonly max?: number | bigint;
  readonly crcKind?: string;
}

const KIND_TO_CODE = new Map<ContainerErrorKind, ContainerErrorCode>([
  ["InvalidParameter", "INVALID_PARAMETER"],
  ["InvalidMagic", "INVALID_MAGIC"],
  ["UnsupportedFormat", "UNSUPPORTED_FORMAT"],
  ["TruncatedInput", "TRUNCATED_INPUT"],
  ["MalformedChunk", "MALFORMED_CHUNK"],
  ["DuplicateChunk", "DUPLICATE_CHUNK"],
  ["ArithmeticOverflow", "ARITHMETIC_OVERFLOW"],
  ["LimitExceeded", "LIMIT_EXCEEDED"],
  ["OutOfBounds", "OUT_OF_BOUNDS"],
  ["CrcMismatch", "CRC_MISMATCH"],
  ["InvalidText", "INVALID_TEXT"],
  ["PcmExportError", "PCM_ERROR"],
]);

/**
 * Safely format untrusted values in O(1) without invoking user-controlled
 * `.toString()` / `.valueOf()` traps or throwing on `Symbol` / `Object.create(null)`.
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
  if (Array.isArray(value)) return `[Array(${value.length})]`;
  if (ArrayBuffer.isView(value)) {
    let tag: string | undefined;
    try {
      tag = typedArrayTagGetter?.call(value);
    } catch {
      tag = undefined;
    }
    return typeof tag === "string"
      ? `[${tag}(${value.byteLength})]`
      : "[ArrayBufferView]";
  }
  return "[object Object]";
}

/** Sanitize untrusted diagnostic fragments to bounded strings. */
export function safeText(value: unknown, fallback = "value"): string {
  if (typeof value === "string") {
    if (value.length === 0) return fallback;
    return value.length > MAX_SAFE_ERROR_VALUE_LENGTH
      ? value.slice(0, MAX_SAFE_ERROR_VALUE_LENGTH)
      : value;
  }
  return safeFormatValue(value);
}

/**
 * Fail-closed error class for `@coding-adventures/audio-containers` (`AUD06`).
 */
export class ContainerError extends Error {
  readonly kind: ContainerErrorKind;
  readonly code: ContainerErrorCode;
  readonly field?: string;
  readonly reason?: string;
  readonly expected?: string;
  readonly actual?: unknown;
  readonly detail?: string;
  readonly context?: string;
  readonly needed?: number;
  readonly available?: number;
  readonly chunkId?: string;
  readonly limit?: string;
  readonly max?: number | bigint;
  readonly crcKind?: string;

  constructor(
    kind: ContainerErrorKind,
    message: string,
    details: ContainerErrorDetails = {},
  ) {
    super(safeText(message, kind));
    this.name = "ContainerError";
    this.kind = kind;
    this.code = KIND_TO_CODE.get(kind) ?? "INVALID_PARAMETER";
    this.field = details.field;
    this.reason = details.reason;
    this.expected = details.expected;
    this.actual = details.actual;
    this.detail = details.detail;
    this.context = details.context;
    this.needed = details.needed;
    this.available = details.available;
    this.chunkId = details.chunkId;
    this.limit = details.limit;
    this.max = details.max;
    this.crcKind = details.crcKind;
  }

  /** Construct an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, reason: string): ContainerError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new ContainerError(
      "InvalidParameter",
      `invalid parameter '${sf}': ${sr}`,
      { field: sf, reason: sr },
    );
  }

  /** Construct an `InvalidMagic` error (**CWE-20**). */
  static invalidMagic(expected: string, actual: Uint8Array | string): ContainerError {
    const se = safeText(expected);
    const actText =
      typeof actual === "string"
        ? safeText(actual)
        : isRealUint8Array(actual)
          ? formatHexBytes(actual)
          : safeFormatValue(actual);
    return new ContainerError(
      "InvalidMagic",
      `invalid magic: expected ${se}, got ${actText}`,
      { expected: se, actual: actText },
    );
  }

  /** Construct an `UnsupportedFormat` error. */
  static unsupportedFormat(detail: string): ContainerError {
    const sd = safeText(detail, "unsupported");
    return new ContainerError("UnsupportedFormat", `unsupported format: ${sd}`, {
      detail: sd,
    });
  }

  /** Construct a `TruncatedInput` error (**CWE-125**). */
  static truncatedInput(
    context: string,
    needed: number,
    available: number,
  ): ContainerError {
    const sc = safeText(context, "input");
    return new ContainerError(
      "TruncatedInput",
      `truncated input in ${sc}: needed ${needed} bytes, available ${available}`,
      { context: sc, needed, available },
    );
  }

  /** Construct a `MalformedChunk` error (**CWE-20**). */
  static malformedChunk(chunkId: string, reason: string): ContainerError {
    const sci = safeText(chunkId, "chunk");
    const sr = safeText(reason, "malformed");
    return new ContainerError(
      "MalformedChunk",
      `malformed chunk '${sci}': ${sr}`,
      { chunkId: sci, reason: sr },
    );
  }

  /** Construct a `DuplicateChunk` error. */
  static duplicateChunk(chunkId: string): ContainerError {
    const sci = safeText(chunkId, "chunk");
    return new ContainerError(
      "DuplicateChunk",
      `duplicate singleton chunk '${sci}'`,
      { chunkId: sci },
    );
  }

  /** Construct an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): ContainerError {
    const sc = safeText(context, "arithmetic");
    return new ContainerError(
      "ArithmeticOverflow",
      `arithmetic overflow during ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `LimitExceeded` error (**CWE-400 / CWE-789**). */
  static limitExceeded(
    limit: string,
    actual: number | bigint,
    maxValue: number | bigint,
  ): ContainerError {
    const sl = safeText(limit, "LIMIT");
    return new ContainerError(
      "LimitExceeded",
      `${sl} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(maxValue)}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Construct an `OutOfBounds` error (**CWE-125**). */
  static outOfBounds(context: string): ContainerError {
    const sc = safeText(context, "bounds");
    return new ContainerError(
      "OutOfBounds",
      `out-of-bounds offset in ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `CrcMismatch` error (**CWE-20**). */
  static crcMismatch(
    crcKind: string,
    expected: number,
    actual: number,
  ): ContainerError {
    const sk = safeText(crcKind, "CRC");
    return new ContainerError(
      "CrcMismatch",
      `${sk} mismatch: expected 0x${expected.toString(16)}, got 0x${actual.toString(16)}`,
      { crcKind: sk, expected: String(expected), actual },
    );
  }

  /** Construct an `InvalidText` error (**CWE-20**). */
  static invalidText(context: string, reason: string): ContainerError {
    const sc = safeText(context, "text");
    const sr = safeText(reason, "invalid text");
    return new ContainerError("InvalidText", `invalid text in ${sc}: ${sr}`, {
      context: sc,
      reason: sr,
    });
  }

  /** Construct a `PcmExportError` error. */
  static pcmExportError(reason: string): ContainerError {
    const sr = safeText(reason, "pcm error");
    return new ContainerError("PcmExportError", `pcm-audio error: ${sr}`, {
      detail: sr,
    });
  }
}

function formatHexBytes(bytes: Uint8Array): string {
  const len = Math.min(bytes.byteLength, 16);
  const parts: string[] = [];
  for (let i = 0; i < len; i++) {
    parts.push(bytes[i].toString(16).padStart(2, "0"));
  }
  return `[${parts.join(" ")}${bytes.byteLength > 16 ? "..." : ""}]`;
}

const validWorkBudgets = new WeakSet<WorkBudget>();

/**
 * Hardened shared per-call computational work budget (**CWE-400 / CWE-835**).
 *
 * - Enforces `0 <= limit <= MAX_WORK_BUDGET` in the constructor.
 * - Exhaustion zeroes `_remaining = 0` before throwing `LimitExceeded` so spent
 *   work is never rolled back or refunded across calls.
 * - Validated via `assertWorkBudget(budget)` (`instanceof WorkBudget` + `WeakSet`
 *   membership) to reject prototype-spoofed objects.
 */
export class WorkBudget {
  #remaining: number;
  readonly #limit: number;

  constructor(limit: number = MAX_WORK_BUDGET) {
    const validLimit = validateNonNegSafeInt("limit", limit);
    if (validLimit > MAX_WORK_BUDGET) {
      throw ContainerError.limitExceeded(
        "MAX_WORK_BUDGET",
        validLimit,
        MAX_WORK_BUDGET,
      );
    }
    this.#remaining = validLimit;
    this.#limit = validLimit;
    validWorkBudgets.add(this);
  }

  /** Remaining work units before exhaustion. */
  remaining(): number {
    return this.#remaining;
  }

  /** Configured maximum work budget cap. */
  limit(): number {
    return this.#limit;
  }

  /**
   * Charge `units` work units directly without rollback.
   * Zeroes remaining budget before throwing `LimitExceeded`.
   */
  charge(units: number): void {
    const u = validateNonNegSafeInt("units", units);
    if (u > this.#remaining) {
      const used = Math.max(0, this.#limit - this.#remaining);
      this.#remaining = 0;
      const actual =
        used <= Number.MAX_SAFE_INTEGER - u ? used + u : Number.MAX_SAFE_INTEGER;
      throw ContainerError.limitExceeded("MAX_WORK_BUDGET", actual, this.#limit);
    }
    this.#remaining -= u;
  }
}

/** Validate that `budget` is a genuine `WorkBudget` via `instanceof` + `WeakSet`. */
export function assertWorkBudget(budget: unknown): WorkBudget {
  if (!(budget instanceof WorkBudget) || !validWorkBudgets.has(budget)) {
    throw ContainerError.invalidParameter(
      "budget",
      `expected WorkBudget, got ${safeFormatValue(budget)}`,
    );
  }
  return budget;
}

/** Resolve an optional `WorkBudget`, defaulting to a fresh `MAX_WORK_BUDGET`. */
export function resolveWorkBudget(budget?: WorkBudget): WorkBudget {
  if (budget === undefined) {
    return new WorkBudget(MAX_WORK_BUDGET);
  }
  return assertWorkBudget(budget);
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
 * `Uint8Array.prototype`, brand checked via `Symbol.toStringTag`, and no own
 * property/method overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealUint8Array(data: unknown): data is Uint8Array {
  return isRealTypedArray(data, Uint8Array.prototype, "Uint8Array");
}

/**
 * Return `true` when `data` is a genuine, non-detached `Float64Array` with exact
 * `Float64Array.prototype`, brand checked via `Symbol.toStringTag`, and no own
 * property/method overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealFloat64Array(data: unknown): data is Float64Array {
  return isRealTypedArray(data, Float64Array.prototype, "Float64Array");
}

function isRealInt32Array(data: unknown): data is Int32Array {
  return isRealTypedArray(data, Int32Array.prototype, "Int32Array");
}

/** Validate a non-negative JavaScript safe integer (`0 <= x <= Number.MAX_SAFE_INTEGER`). */
export function validateNonNegSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw ContainerError.invalidParameter(
      sf,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a signed JavaScript safe integer (`Number.isSafeInteger(value)`). */
export function validateSignedSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw ContainerError.invalidParameter(
      sf,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate an unsigned 64-bit `bigint` (`0n <= x <= U64_MAX`). */
export function validateU64(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw ContainerError.invalidParameter(
      sf,
      `must be a bigint u64, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n || value > U64_MAX) {
    throw ContainerError.arithmeticOverflow(sf);
  }
  return value;
}

/**
 * Validate a real `Uint8Array` container buffer with `byteLength <= MAX_CONTAINER_BYTES`
 * and return a clean zero-copy `Uint8Array` view (**CWE-1321 / CWE-345**).
 */
export function validateBytesInput(
  data: unknown,
  context = "container",
): Uint8Array {
  const sc = safeText(context, "container");
  if (!isRealUint8Array(data)) {
    throw ContainerError.invalidParameter(
      sc,
      `expected Uint8Array, got ${safeFormatValue(data)}`,
    );
  }
  const clean = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  if (clean.byteLength > MAX_CONTAINER_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      clean.byteLength,
      MAX_CONTAINER_BYTES,
    );
  }
  return clean;
}

/** Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]` (`[8000, 384000]`). */
export function validateSampleRate(sampleRateHz: unknown): number {
  if (typeof sampleRateHz !== "number" || !Number.isSafeInteger(sampleRateHz)) {
    throw ContainerError.invalidParameter(
      "sample_rate_hz",
      `must be an integer in [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}], got ${safeFormatValue(sampleRateHz)}`,
    );
  }
  if (sampleRateHz < MIN_SAMPLE_RATE_HZ || sampleRateHz > MAX_SAMPLE_RATE_HZ) {
    throw ContainerError.invalidParameter(
      "sample_rate_hz",
      `${sampleRateHz} Hz out of range [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return sampleRateHz;
}

/** Validate channel count in `[MIN_CHANNELS, MAX_CHANNELS]` (`[1, 16]`). */
export function validateChannelCount(channels: unknown): number {
  if (typeof channels !== "number" || !Number.isSafeInteger(channels)) {
    throw ContainerError.invalidParameter(
      "channels",
      `must be an integer, got ${safeFormatValue(channels)}`,
    );
  }
  if (channels < MIN_CHANNELS) {
    throw ContainerError.invalidParameter("channels", "must be at least 1");
  }
  if (channels > MAX_CHANNELS) {
    throw ContainerError.limitExceeded("MAX_CHANNELS", channels, MAX_CHANNELS);
  }
  return channels;
}

/** Validate a finite IEEE 754 binary32 sample and canonicalize `-0.0` to `+0.0`. */
export function validateFiniteF32(sample: unknown): number {
  if (typeof sample !== "number" || !Number.isFinite(sample)) {
    throw ContainerError.invalidParameter(
      "sample",
      `f32 sample must be finite, got ${safeFormatValue(sample)}`,
    );
  }
  const f32 = Math.fround(sample);
  if (!Number.isFinite(f32)) {
    throw ContainerError.invalidParameter(
      "sample",
      `f32 sample overflows binary32: ${sample}`,
    );
  }
  return f32 === 0.0 ? 0.0 : f32;
}

/** Validate a finite IEEE 754 binary64 sample and canonicalize `-0.0` to `+0.0`. */
export function validateFiniteF64(sample: unknown): number {
  if (typeof sample !== "number" || !Number.isFinite(sample)) {
    throw ContainerError.invalidParameter(
      "sample",
      `f64 sample must be finite, got ${safeFormatValue(sample)}`,
    );
  }
  return sample === 0.0 ? 0.0 : sample;
}

/**
 * Scan `text` character-by-character without regexes (**CWE-1333**) to reject
 * NUL/ASCII/C1 control characters and lone UTF-16 surrogates.
 */
function checkCleanUnicodeScalars(context: string, text: string): void {
  const len = text.length;
  for (let i = 0; i < len; i++) {
    const code = text.charCodeAt(i);
    if (code < 0x20 || code === 0x7f || (code >= 0x80 && code <= 0x9f)) {
      throw ContainerError.invalidText(
        context,
        "contains NUL or control character",
      );
    }
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= len) {
        throw ContainerError.invalidText(context, "unpaired high UTF-16 surrogate");
      }
      const lo = text.charCodeAt(i + 1);
      if (lo < 0xdc00 || lo > 0xdfff) {
        throw ContainerError.invalidText(context, "unpaired high UTF-16 surrogate");
      }
      i++;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      throw ContainerError.invalidText(context, "unpaired low UTF-16 surrogate");
    }
  }
}

/**
 * Validate UTF-8 clean text `<= MAX_TEXT_BYTES` free of NUL, control chars,
 * and lone UTF-16 surrogates with zero regular expressions (**CWE-20 / CWE-1333**).
 */
export function validateCleanText(context: string, text: unknown): string {
  const sc = safeText(context, "text");
  if (typeof text !== "string") {
    throw ContainerError.invalidText(
      sc,
      `expected string, got ${safeFormatValue(text)}`,
    );
  }
  if (text.length > MAX_TEXT_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_TEXT_BYTES",
      text.length,
      MAX_TEXT_BYTES,
    );
  }
  checkCleanUnicodeScalars(sc, text);
  const encoded = utf8Encoder.encode(text);
  if (encoded.byteLength > MAX_TEXT_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_TEXT_BYTES",
      encoded.byteLength,
      MAX_TEXT_BYTES,
    );
  }
  return text;
}

/** Encode validated clean text to UTF-8 bytes (`<= MAX_TEXT_BYTES`). */
export function utf8EncodeClean(context: string, text: unknown): Uint8Array {
  const clean = validateCleanText(context, text);
  return utf8Encoder.encode(clean);
}

/** Decode arbitrary validated UTF-8 bytes strictly (rejecting invalid sequences). */
export function utf8DecodeStrict(context: string, bytes: Uint8Array): string {
  const sc = safeText(context, "text");
  if (!isRealUint8Array(bytes)) {
    throw ContainerError.invalidParameter(sc, "expected Uint8Array");
  }
  const clean = new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  try {
    return utf8Decoder.decode(clean);
  } catch {
    throw ContainerError.invalidText(sc, "invalid UTF-8 byte sequence");
  }
}

/**
 * Decode NUL-padded or NUL-terminated UTF-8 text bounded by `MAX_TEXT_BYTES`,
 * rejecting non-zero bytes after the first NUL terminator, invalid UTF-8, and
 * control characters (**CWE-20 / CWE-1333**).
 */
export function decodeNulTrimmedText(
  context: string,
  raw: Uint8Array,
): string {
  const sc = safeText(context, "text");
  if (!isRealUint8Array(raw)) {
    throw ContainerError.invalidParameter(sc, "expected Uint8Array");
  }
  const clean = new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);
  if (clean.byteLength > MAX_TEXT_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_TEXT_BYTES",
      clean.byteLength,
      MAX_TEXT_BYTES,
    );
  }
  const nulIdx = clean.indexOf(0);
  let slice = clean;
  if (nulIdx >= 0) {
    for (let i = nulIdx; i < clean.byteLength; i++) {
      if (clean[i] !== 0) {
        throw ContainerError.invalidText(
          sc,
          "non-zero bytes after NUL terminator",
        );
      }
    }
    slice = clean.subarray(0, nulIdx);
  }
  const decoded = utf8DecodeStrict(sc, slice);
  checkCleanUnicodeScalars(sc, decoded);
  return decoded;
}

/** Validate `0 <= byteCount <= MAX_CONTAINER_BYTES` before allocating. */
export function checkedAllocLen(byteCount: number, context: string): number {
  const sc = safeText(context, "allocation");
  if (typeof byteCount !== "number" || !Number.isSafeInteger(byteCount)) {
    throw ContainerError.invalidParameter(
      sc,
      `byte count must be safe integer, got ${safeFormatValue(byteCount)}`,
    );
  }
  if (byteCount < 0) {
    throw ContainerError.arithmeticOverflow(sc);
  }
  if (byteCount > MAX_CONTAINER_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      byteCount,
      MAX_CONTAINER_BYTES,
    );
  }
  return byteCount;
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
    throw ContainerError.invalidParameter(
      sf,
      `must be a plain object, got ${safeFormatValue(value)}`,
    );
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) {
    throw ContainerError.invalidParameter(
      sf,
      "must have Object.prototype or null prototype",
    );
  }
  for (const key of FORBIDDEN_KEYS) {
    if (hasOwn.call(value, key)) {
      throw ContainerError.invalidParameter(
        sf,
        `forbidden prototype-pollution key '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/** Read an own property from `obj`, rejecting prototype-chain & forbidden keys (**CWE-1321**). */
export function readOwnProp(obj: object, key: string): unknown {
  if (FORBIDDEN_KEYS.has(key)) {
    return undefined;
  }
  return hasOwn.call(obj, key) ? (obj as Record<string, unknown>)[key] : undefined;
}

/**
 * Validate a dense plain `Array` within `maxLen` upfront (avoiding sparse-array
 * allocation bombs) and return a shallow single-snapshot copy (**CWE-400 / CWE-1321**).
 */
export function copyDenseArray(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] {
  const sf = safeText(field);
  if (!Array.isArray(value) || Object.getPrototypeOf(value) !== Array.prototype) {
    throw ContainerError.invalidParameter(
      sf,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  const len = value.length;
  if (!Number.isSafeInteger(len) || len < 0) {
    throw ContainerError.invalidParameter(sf, "invalid array length");
  }
  if (len > maxLen) {
    throw ContainerError.limitExceeded(limitName, len, maxLen);
  }
  const out: unknown[] = new Array(len);
  for (let i = 0; i < len; i++) {
    if (!hasOwn.call(value, i)) {
      throw ContainerError.invalidParameter(sf, `sparse array hole at index ${i}`);
    }
    out[i] = value[i];
  }
  return out;
}

/** Audio sample representation kind shared across codecs. */
export type AudioSamplesKind = "int" | "float32" | "float64";

const validAudioSamples = new WeakSet<AudioSamples>();
const audioSamplesInternal = new WeakMap<
  AudioSamples,
  readonly (Int32Array | Float64Array)[]
>();

/**
 * Immutable planar multi-channel audio buffer (`[channel][frame]`) shared
 * across WAV/RF64, AIFF/AIFC, AU/SND, and FLAC codecs.
 */
export class AudioSamples {
  readonly kind: AudioSamplesKind;
  readonly bitsPerSample: number;
  readonly channelCount: number;
  readonly frameCount: number;

  constructor(
    kind: AudioSamplesKind,
    bitsPerSample: number,
    channels: readonly (readonly number[] | Int32Array | Float64Array)[],
  ) {
    if (kind !== "int" && kind !== "float32" && kind !== "float64") {
      throw ContainerError.invalidParameter(
        "kind",
        `unsupported AudioSamples kind ${safeFormatValue(kind)}`,
      );
    }
    const chList = copyDenseArray(channels, "MAX_CHANNELS", MAX_CHANNELS, "MAX_CHANNELS");
    const chCount = validateChannelCount(chList.length);
    const bps = validateSignedSafeInt("bits_per_sample", bitsPerSample);

    let frameCount = -1;
    const internal: (Int32Array | Float64Array)[] = new Array(chCount);

    if (kind === "int") {
      if (!SUPPORTED_INT_BITS.has(bps)) {
        throw ContainerError.unsupportedFormat(
          `unsupported integer bit depth ${bps}`,
        );
      }
      const minVal = -(2 ** (bps - 1));
      const maxVal = 2 ** (bps - 1) - 1;
      for (let c = 0; c < chCount; c++) {
        const chRaw = chList[c];
        let buf: Int32Array;
        if (isRealInt32Array(chRaw)) {
          const cleanCh = new Int32Array(chRaw.buffer, chRaw.byteOffset, chRaw.length);
          if (cleanCh.length > MAX_FRAMES) {
            throw ContainerError.limitExceeded("MAX_FRAMES", cleanCh.length, MAX_FRAMES);
          }
          if (frameCount < 0) frameCount = cleanCh.length;
          else if (cleanCh.length !== frameCount) {
            throw ContainerError.invalidParameter(
              "channels",
              "all channels must have identical frame count",
            );
          }
          buf = new Int32Array(frameCount);
          for (let f = 0; f < frameCount; f++) {
            const sv = cleanCh[f];
            if (sv < minVal || sv > maxVal) {
              throw ContainerError.invalidParameter(
                "sample",
                `integer sample ${sv} out of ${bps}-bit range [${minVal}, ${maxVal}]`,
              );
            }
            buf[f] = sv;
          }
        } else {
          const dense = copyDenseArray(chRaw, "MAX_FRAMES", MAX_FRAMES, "MAX_FRAMES");
          if (frameCount < 0) frameCount = dense.length;
          else if (dense.length !== frameCount) {
            throw ContainerError.invalidParameter(
              "channels",
              "all channels must have identical frame count",
            );
          }
          buf = new Int32Array(frameCount);
          for (let f = 0; f < frameCount; f++) {
            const sv = validateSignedSafeInt("sample", dense[f]);
            if (sv < minVal || sv > maxVal) {
              throw ContainerError.invalidParameter(
                "sample",
                `integer sample ${sv} out of ${bps}-bit range [${minVal}, ${maxVal}]`,
              );
            }
            buf[f] = sv;
          }
        }
        internal[c] = buf;
      }
    } else {
      const expectedBps = kind === "float32" ? 32 : 64;
      if (bps !== expectedBps) {
        throw ContainerError.invalidParameter(
          "bits_per_sample",
          `${kind} requires bits_per_sample=${expectedBps}`,
        );
      }
      const validator = kind === "float32" ? validateFiniteF32 : validateFiniteF64;
      for (let c = 0; c < chCount; c++) {
        const chRaw = chList[c];
        let buf: Float64Array;
        if (isRealFloat64Array(chRaw)) {
          const cleanCh = new Float64Array(chRaw.buffer, chRaw.byteOffset, chRaw.length);
          if (cleanCh.length > MAX_FRAMES) {
            throw ContainerError.limitExceeded("MAX_FRAMES", cleanCh.length, MAX_FRAMES);
          }
          if (frameCount < 0) frameCount = cleanCh.length;
          else if (cleanCh.length !== frameCount) {
            throw ContainerError.invalidParameter(
              "channels",
              "all channels must have identical frame count",
            );
          }
          buf = new Float64Array(frameCount);
          for (let f = 0; f < frameCount; f++) {
            buf[f] = validator(cleanCh[f]);
          }
        } else {
          const dense = copyDenseArray(chRaw, "MAX_FRAMES", MAX_FRAMES, "MAX_FRAMES");
          if (frameCount < 0) frameCount = dense.length;
          else if (dense.length !== frameCount) {
            throw ContainerError.invalidParameter(
              "channels",
              "all channels must have identical frame count",
            );
          }
          buf = new Float64Array(frameCount);
          for (let f = 0; f < frameCount; f++) {
            buf[f] = validator(dense[f]);
          }
        }
        internal[c] = buf;
      }
    }

    this.kind = kind;
    this.bitsPerSample = bps;
    this.channelCount = chCount;
    this.frameCount = frameCount;
    audioSamplesInternal.set(this, Object.freeze(internal));
    validAudioSamples.add(this);
    Object.freeze(this);
  }

  /** Construct signed integer PCM `AudioSamples`. */
  static intPcm(
    bitsPerSample: number,
    channels: readonly (readonly number[] | Int32Array)[],
  ): AudioSamples {
    return new AudioSamples("int", bitsPerSample, channels);
  }

  /** Construct 32-bit float `AudioSamples`. */
  static float32(
    channels: readonly (readonly number[] | Float64Array)[],
  ): AudioSamples {
    return new AudioSamples("float32", 32, channels);
  }

  /** Construct 64-bit float `AudioSamples`. */
  static float64(
    channels: readonly (readonly number[] | Float64Array)[],
  ): AudioSamples {
    return new AudioSamples("float64", 64, channels);
  }

  /** Construct 16-bit `AudioSamples` from interleaved PCM16 samples. */
  static fromPcm16Interleaved(
    channels: number,
    interleaved: readonly number[] | Int32Array,
  ): AudioSamples {
    const chCount = validateChannelCount(channels);
    let len: number;
    let getVal: (idx: number) => number;
    if (isRealInt32Array(interleaved)) {
      const cleanInterleaved = new Int32Array(
        interleaved.buffer,
        interleaved.byteOffset,
        interleaved.length,
      );
      len = cleanInterleaved.length;
      if (len > MAX_CONTAINER_BYTES) {
        throw ContainerError.limitExceeded(
          "MAX_CONTAINER_BYTES",
          len,
          MAX_CONTAINER_BYTES,
        );
      }
      getVal = (idx) => cleanInterleaved[idx];
    } else {
      const dense = copyDenseArray(
        interleaved,
        "MAX_CONTAINER_BYTES",
        MAX_CONTAINER_BYTES,
        "MAX_CONTAINER_BYTES",
      );
      len = dense.length;
      getVal = (idx) => validateSignedSafeInt("sample", dense[idx]);
    }
    if (len % chCount !== 0) {
      throw ContainerError.pcmExportError(
        "interleaved PCM16 length not divisible by channel count",
      );
    }
    const frameCount = len / chCount;
    if (frameCount > MAX_FRAMES) {
      throw ContainerError.limitExceeded("MAX_FRAMES", frameCount, MAX_FRAMES);
    }
    const chs: Int32Array[] = [];
    for (let c = 0; c < chCount; c++) {
      chs.push(new Int32Array(frameCount));
    }
    let idx = 0;
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < chCount; c++) {
        chs[c][f] = getVal(idx++);
      }
    }
    return AudioSamples.intPcm(16, chs);
  }

  /** Return validated `[channels, frames]`. */
  dimensions(): readonly [number, number] {
    return Object.freeze([this.channelCount, this.frameCount] as const);
  }

  /** Return a defensive copy of all planar channels (`number[][]`). */
  get channels(): number[][] {
    const internal = getAudioSamplesInternal(this);
    const out: number[][] = new Array(internal.length);
    for (let c = 0; c < internal.length; c++) {
      out[c] = Array.from(internal[c]);
    }
    return out;
  }

  /** Return a defensive `number[]` copy of channel `index`. */
  channel(index: number): number[] {
    const idx = validateNonNegSafeInt("channel_index", index);
    const internal = getAudioSamplesInternal(this);
    if (idx >= internal.length) {
      throw ContainerError.outOfBounds("channel index");
    }
    return Array.from(internal[idx]);
  }

  /** Convert planar samples into normalized `Float64Array[]` in `[-1.0, 1.0]`. */
  toNormalizedF64(): Float64Array[] {
    const internal = getAudioSamplesInternal(this);
    const chCount = this.channelCount;
    const frameCount = this.frameCount;
    const out: Float64Array[] = new Array(chCount);
    if (this.kind === "int") {
      const negScale = 2 ** (this.bitsPerSample - 1);
      const posScale = negScale - 1;
      for (let c = 0; c < chCount; c++) {
        const src = internal[c];
        const dst = new Float64Array(frameCount);
        for (let f = 0; f < frameCount; f++) {
          const iv = src[f];
          dst[f] = iv >= 0 ? iv / posScale : iv / negScale;
        }
        out[c] = dst;
      }
      return out;
    }
    for (let c = 0; c < chCount; c++) {
      const src = internal[c];
      const dst = new Float64Array(frameCount);
      for (let f = 0; f < frameCount; f++) {
        dst[f] = src[f];
      }
      out[c] = dst;
    }
    return out;
  }

  /** Export interleaved signed 16-bit PCM frames with symmetric clipping. */
  toPcm16Interleaved(): Int32Array {
    const total = this.frameCount * this.channelCount;
    if (total > MAX_CONTAINER_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_CONTAINER_BYTES",
        total,
        MAX_CONTAINER_BYTES,
      );
    }
    const norm = this.toNormalizedF64();
    const out = new Int32Array(total);
    let idx = 0;
    for (let f = 0; f < this.frameCount; f++) {
      for (let c = 0; c < this.channelCount; c++) {
        const raw = norm[c][f];
        const clamped = raw < -1.0 ? -1.0 : raw > 1.0 ? 1.0 : raw;
        const scaled = clamped >= 0.0 ? clamped * 32_767.0 : clamped * 32_768.0;
        const rounded = Math.round(scaled);
        out[idx++] = rounded === 0 ? 0 : rounded;
      }
    }
    return out;
  }
}

/** Validate `AudioSamples` brand & WeakSet membership (**CWE-20 / CWE-843**). */
export function assertAudioSamples(value: unknown): AudioSamples {
  if (!(value instanceof AudioSamples) || !validAudioSamples.has(value)) {
    throw ContainerError.invalidParameter(
      "samples",
      `expected AudioSamples, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Internal read-only accessor for validated `AudioSamples` backing arrays. */
export function getAudioSamplesInternal(
  samples: AudioSamples,
): readonly (Int32Array | Float64Array)[] {
  assertAudioSamples(samples);
  const internal = audioSamplesInternal.get(samples);
  if (!internal) {
    throw ContainerError.invalidParameter("samples", "missing internal backing buffers");
  }
  return internal;
}
