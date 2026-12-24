/**
 * Security bounds, scalar validators, prototype-pollution/TOCTOU guards,
 * numeric hygiene, and fail-closed error taxonomy for
 * `@coding-adventures/audio-project-bundle` (`AUD10`).
 *
 * ## Literate Security Architecture
 *
 * Every parser, serializer, path validator, checksum routine, and recovery
 * engine enforces explicit upfront resource bounds and checked integer
 * arithmetic before allocating buffers or indexing bytes:
 *
 * - **CWE-20 (Improper Input Validation)**: Non-finite floats, subnormals,
 *   unpaired UTF-16 surrogates, NUL/control/BIDI characters, malformed
 *   timecodes, non-integer counts, and invalid identifiers fail closed.
 * - **CWE-22 (Path Traversal)**: Strict relative path containment rejects
 *   `..`, `.`, leading/trailing `/`, backslashes, UNC paths, Windows drive
 *   prefixes, NTFS Alternate Data Streams, reserved Windows device names,
 *   and symlink/junction bundle metadata.
 * - **CWE-190 / CWE-191 (Integer Overflow / Underflow)**: Exact `bigint`
 *   (`U64`) bounds and safe-integer checks guard every offset, count, length,
 *   and budget calculation.
 * - **CWE-400 / CWE-674 / CWE-835 / CWE-1333**: Upfront caps on manifest
 *   bytes (`16 MiB`), assets (`16,384`), JSON depth (`32`, iterative), journal
 *   entries (`65,536`), EDL/label bounds, cumulative `WorkBudget` /
 *   `MAX_ALLOC_BYTES`, bounded loops, and zero regular expressions.
 * - **CWE-1321 (Prototype Pollution / TOCTOU)**: `assertPlainRecord`,
 *   `readOwnProp` (rejecting `__proto__`, `constructor`, `prototype`),
 *   `copyDenseArray` (blocking sparse-array allocation bombs), and
 *   `isRealUint8Array` / `isRealFloat64Array` (exact prototype +
 *   `Symbol.toStringTag` + non-detached + no own property overrides).
 */

/** Canonical manifest schema version tag (`AUD10`). */
export const SCHEMA_VERSION = "aud10-project-bundle-v1";

/** Maximum serialized JSON manifest size (`16 MiB = 16,777,216`, **CWE-400**). */
export const MAX_MANIFEST_BYTES = 16_777_216;

/** Maximum content-addressed clip/asset references (`16,384`, **CWE-400**). */
export const MAX_ASSETS = 16_384;

/** Maximum JSON container nesting depth (`32`, **CWE-674**). */
export const MAX_JSON_DEPTH = 32;

/** Maximum decoded JSON string UTF-8 byte length (`65,536`, **CWE-400**). */
export const MAX_JSON_STRING_BYTES = 65_536;

/** Maximum elements in one JSON array (`65,536`, **CWE-400**). */
export const MAX_JSON_ARRAY_LEN = 65_536;

/** Maximum keys in one JSON object (`65,536`, **CWE-400**). */
export const MAX_JSON_OBJECT_KEYS = 65_536;

/** Maximum JSON structural/value tokens per parse (`2,097,152`, **CWE-400**). */
export const MAX_JSON_TOKENS = 2_097_152;

/** Maximum raw byte length of a single JSON number token (`512`, **CWE-400**). */
export const MAX_JSON_NUMBER_BYTES = 512;

/** Maximum canonical relative path UTF-8 byte length (`512`, **CWE-22 / CWE-400**). */
export const MAX_PATH_BYTES = 512;

/** Maximum `/` path segments (`32`, **CWE-22 / CWE-400**). */
export const MAX_PATH_SEGMENTS = 32;

/** Maximum UTF-8 byte length per path segment (`128`, **CWE-22 / CWE-400**). */
export const MAX_SEGMENT_BYTES = 128;

/** Maximum ASCII byte length of an `asset_id` (`128`, **CWE-20 / CWE-400**). */
export const MAX_ASSET_ID_BYTES = 128;

/** Maximum UTF-8 byte length of `project_name` (`256`, **CWE-20 / CWE-400**). */
export const MAX_PROJECT_NAME_BYTES = 256;

/** Maximum logical asset byte length (`1 GiB = 1,073,741,824`, **CWE-400**). */
export const MAX_ASSET_BYTES = 1_073_741_824;

/** Maximum declared track count in manifest (`4,096`, **CWE-400**). */
export const MAX_TRACKS = 4_096;

/** Minimum supported integer sample rate in Hertz (`8,000` Hz, **CWE-20**). */
export const MIN_SAMPLE_RATE_HZ = 8_000;

/** Maximum supported integer sample rate in Hertz (`384,000` Hz, **CWE-400**). */
export const MAX_SAMPLE_RATE_HZ = 384_000;

/** Maximum autosave/recovery journal entries (`65,536`, **CWE-400**). */
export const MAX_JOURNAL_ENTRIES = 65_536;

/** Maximum serialized recovery journal byte length (`32 MiB = 33,554,432`, **CWE-400**). */
export const MAX_JOURNAL_BYTES = 33_554_432;

/** Maximum payload bytes per journal entry (`65,536`, **CWE-400**). */
export const MAX_JOURNAL_PAYLOAD_BYTES = 65_536;

/** Maximum CMX 3600 EDL text byte length (`4 MiB = 4,194,304`, **CWE-400**). */
export const MAX_EDL_BYTES = 4_194_304;

/** Maximum CMX 3600 EDL edit events (`16,384`, **CWE-400**). */
export const MAX_EDL_EVENTS = 16_384;

/** Maximum single EDL line UTF-8 byte length (`1,024`, **CWE-400**). */
export const MAX_EDL_LINE_BYTES = 1_024;

/** Maximum Audacity label track UTF-8 byte length (`4 MiB = 4,194,304`, **CWE-400**). */
export const MAX_LABEL_BYTES = 4_194_304;

/** Maximum Audacity label entries (`65,536`, **CWE-400**). */
export const MAX_LABELS = 65_536;

/** Maximum UTF-8 byte length of a single label text (`1,024`, **CWE-400**). */
export const MAX_LABEL_TEXT_BYTES = 1_024;

/** Maximum Audacity label timestamp in seconds (`1.0e9`, **CWE-20**). */
export const MAX_LABEL_TIME_SEC = 1.0e9;

/** Subnormal flush-to-zero threshold (`1.0e-30`). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Maximum cumulative CPU work units (`2^28 = 268,435,456`, **CWE-400 / CWE-407**). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Maximum cumulative heap allocation budget (`64 MiB = 67,108,864`, **CWE-400 / CWE-789**). */
export const MAX_ALLOC_BYTES = 67_108_864;

/** Maximum unsigned 32-bit integer (`2^32 - 1`). */
export const U32_MAX = 0xffff_ffff;

/** Maximum unsigned 64-bit integer (`2^64 - 1`) for Warrant v1 `U64` ops. */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

/** Minimum signed 64-bit integer (`-2^63`). */
export const I64_MIN = -0x8000_0000_0000_0000n;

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

const utf8Encoder = new TextEncoder();
const utf8Decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/** Machine-readable Warrant v1 error codes matching `audio-project-bundle.warrant`. */
export type BundleErrorCode =
  | "INVALID_INPUT"
  | "ARITHMETIC_OVERFLOW"
  | "LIMIT_EXCEEDED"
  | "PATH_VIOLATION"
  | "DUPLICATE_KEY"
  | "MALFORMED_JSON"
  | "CHECKSUM_MISMATCH"
  | "SEQUENCE_ERROR"
  | "MALFORMED_EXCHANGE"
  | "WORK_BUDGET_EXHAUSTED";

/** Structured error discriminator matching the Rust/Python `BundleError` taxonomy. */
export type BundleErrorKind =
  | "InvalidInput"
  | "ArithmeticOverflow"
  | "LimitExceeded"
  | "PathViolation"
  | "DuplicateKey"
  | "MalformedJson"
  | "ChecksumMismatch"
  | "SequenceError"
  | "MalformedExchange"
  | "WorkBudgetExhausted";

/** Optional structured metadata attached to a `BundleError`. */
export interface BundleErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly context?: string;
  readonly limit?: string;
  readonly actual?: unknown;
  readonly max?: number | bigint;
  readonly key?: string;
  readonly offset?: number;
  readonly seq?: number;
  readonly expected?: number | bigint;
  readonly line?: number;
  readonly requested?: number;
  readonly remaining?: number;
}

const KIND_TO_CODE = new Map<BundleErrorKind, BundleErrorCode>([
  ["InvalidInput", "INVALID_INPUT"],
  ["ArithmeticOverflow", "ARITHMETIC_OVERFLOW"],
  ["LimitExceeded", "LIMIT_EXCEEDED"],
  ["PathViolation", "PATH_VIOLATION"],
  ["DuplicateKey", "DUPLICATE_KEY"],
  ["MalformedJson", "MALFORMED_JSON"],
  ["ChecksumMismatch", "CHECKSUM_MISMATCH"],
  ["SequenceError", "SEQUENCE_ERROR"],
  ["MalformedExchange", "MALFORMED_EXCHANGE"],
  ["WorkBudgetExhausted", "WORK_BUDGET_EXHAUSTED"],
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
  try {
    if (Array.isArray(value)) {
      if (Object.getPrototypeOf(value) !== Array.prototype) {
        return "[Array]";
      }
      const desc = Object.getOwnPropertyDescriptor(value, "length");
      if (desc?.get !== undefined || typeof desc?.value !== "number") {
        return "[Array]";
      }
      return `[Array(${desc.value})]`;
    }
  } catch {
    return "[Array]";
  }
  if (ArrayBuffer.isView(value)) {
    try {
      if (
        hasOwnTypedArrayOverride(value) ||
        hasOwn.call(value, "byteLength")
      ) {
        return "[ArrayBufferView]";
      }
      const tag = typedArrayTagGetter?.call(value);
      if (typeof tag === "string") {
        const byteLen = typedArrayByteLengthGetter?.call(value);
        if (typeof byteLen === "number") {
          return `[${tag}(${byteLen})]`;
        }
      } else if (Object.getPrototypeOf(value) === DataView.prototype) {
        const byteLen = dataViewByteLengthGetter?.call(value);
        if (typeof byteLen === "number") {
          return `[DataView(${byteLen})]`;
        }
      }
      return "[ArrayBufferView]";
    } catch {
      return "[ArrayBufferView]";
    }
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
 * Fail-closed error class for `@coding-adventures/audio-project-bundle` (`AUD10`).
 */
export class BundleError extends Error {
  readonly kind: BundleErrorKind;
  readonly code: BundleErrorCode;
  readonly field?: string;
  readonly reason?: string;
  readonly context?: string;
  readonly limit?: string;
  readonly actual?: unknown;
  readonly max?: number | bigint;
  readonly key?: string;
  readonly offset?: number;
  readonly seq?: number;
  readonly expected?: number | bigint;
  readonly line?: number;
  readonly requested?: number;
  readonly remaining?: number;

  constructor(
    kind: BundleErrorKind,
    message: string,
    details: BundleErrorDetails = {},
  ) {
    super(safeText(message, kind));
    this.name = "BundleError";
    this.kind = kind;
    this.code = KIND_TO_CODE.get(kind) ?? "INVALID_INPUT";
    this.field = details.field;
    this.reason = details.reason;
    this.context = details.context;
    this.limit = details.limit;
    this.actual = details.actual;
    this.max = details.max;
    this.key = details.key;
    this.offset = details.offset;
    this.seq = details.seq;
    this.expected = details.expected;
    this.line = details.line;
    this.requested = details.requested;
    this.remaining = details.remaining;
  }

  /** Construct an `InvalidInput` error (**CWE-20**). */
  static invalidInput(field: string, reason: string): BundleError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new BundleError("InvalidInput", `invalid input '${sf}': ${sr}`, {
      field: sf,
      reason: sr,
    });
  }

  /** Construct an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): BundleError {
    const sc = safeText(context, "arithmetic");
    return new BundleError(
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
  ): BundleError {
    const sl = safeText(limit, "LIMIT");
    return new BundleError(
      "LimitExceeded",
      `${sl} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(maxValue)}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Construct a `PathViolation` error (**CWE-22**). */
  static pathViolation(reason: string): BundleError {
    const sr = safeText(reason, "path violation");
    return new BundleError(
      "PathViolation",
      `path containment violation: ${sr}`,
      { reason: sr },
    );
  }

  /** Construct a `DuplicateKey` error (**CWE-20**). */
  static duplicateKey(key: string): BundleError {
    const sk = safeText(key, "key");
    return new BundleError("DuplicateKey", `duplicate key '${sk}'`, {
      key: sk,
    });
  }

  /** Construct a `MalformedJson` error (**CWE-20**). */
  static malformedJson(offset: number, reason: string): BundleError {
    const sr = safeText(reason, "malformed JSON");
    return new BundleError(
      "MalformedJson",
      `malformed JSON at byte ${offset}: ${sr}`,
      { offset, reason: sr },
    );
  }

  /** Construct a `ChecksumMismatch` error (**CWE-345**). */
  static checksumMismatch(seq = 0): BundleError {
    return new BundleError(
      "ChecksumMismatch",
      `checksum mismatch at sequence ${seq}`,
      { seq },
    );
  }

  /** Construct a `SequenceError` error. */
  static sequenceError(
    expected: number | bigint,
    actual: number | bigint,
  ): BundleError {
    return new BundleError(
      "SequenceError",
      `sequence error: expected ${safeFormatValue(expected)}, got ${safeFormatValue(actual)}`,
      { expected, actual },
    );
  }

  /** Construct a `MalformedExchange` error (**CWE-20 / CWE-116**). */
  static malformedExchange(line: number, reason: string): BundleError {
    const sr = safeText(reason, "malformed interchange");
    return new BundleError(
      "MalformedExchange",
      `malformed interchange at line ${line}: ${sr}`,
      { line, reason: sr },
    );
  }

  /** Construct a `WorkBudgetExhausted` error (**CWE-400 / CWE-407**). */
  static workBudgetExhausted(
    requested: number,
    remaining: number,
  ): BundleError {
    return new BundleError(
      "WorkBudgetExhausted",
      `work budget exhausted: requested ${requested}, remaining ${remaining}`,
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
 * `Uint8Array.prototype`, `Symbol.toStringTag === "Uint8Array"`, and no own
 * property/method overrides (**CWE-20 / CWE-843 / CWE-1321**).
 */
export function isRealUint8Array(data: unknown): data is Uint8Array {
  return isRealTypedArray(data, Uint8Array.prototype, "Uint8Array");
}

/**
 * Return `true` when `data` is a genuine, non-detached `Float64Array` with exact
 * `Float64Array.prototype`, `Symbol.toStringTag === "Float64Array"`, and no own
 * property/method overrides (**CWE-20 / CWE-843 / CWE-1321**).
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
    ArrayBuffer.isView(value) ||
    value instanceof Map ||
    value instanceof Set
  ) {
    throw BundleError.invalidInput(
      sf,
      `must be a plain object, got ${safeFormatValue(value)}`,
    );
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) {
    throw BundleError.invalidInput(
      sf,
      "must have Object.prototype or null prototype",
    );
  }
  for (const key of FORBIDDEN_KEYS) {
    if (hasOwn.call(value, key)) {
      throw BundleError.invalidInput(
        sf,
        `forbidden prototype-pollution key '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/**
 * Read an own property from `obj`, rejecting prototype-chain traversal and
 * `__proto__` / `constructor` / `prototype` (**CWE-1321**).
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
 * Validate in O(1) without reading any element `[i]` that `value` is a plain
 * `Array` with `Object.getPrototypeOf(value) === Array.prototype` and a safe
 * integer non-getter `length <= maxLen`, returning the validated length
 * (**CWE-400 / CWE-1321**).
 */
export function validateArrayHeader(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): number {
  const sf = safeText(field);
  let isArr = false;
  let proto: unknown = null;
  let desc: PropertyDescriptor | undefined;
  try {
    isArr = Array.isArray(value);
    if (isArr) {
      proto = Object.getPrototypeOf(value);
      desc = Object.getOwnPropertyDescriptor(value, "length");
    }
  } catch {
    throw BundleError.invalidInput(
      sf,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  if (!isArr || proto !== Array.prototype) {
    throw BundleError.invalidInput(
      sf,
      `must be a plain Array, got ${safeFormatValue(value)}`,
    );
  }
  if (
    desc?.get !== undefined ||
    typeof desc?.value !== "number" ||
    !Number.isSafeInteger(desc.value) ||
    desc.value < 0
  ) {
    throw BundleError.invalidInput(sf, "invalid array length");
  }
  const len = desc.value;
  if (len > maxLen) {
    throw BundleError.limitExceeded(limitName, len, maxLen);
  }
  return len;
}

/**
 * Validate a dense plain `Array` within `maxLen` upfront (blocking sparse-array
 * allocation bombs) and return a shallow single-snapshot copy (**CWE-400 / CWE-1321**).
 */
export function copyDenseArray(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] {
  const sf = safeText(field);
  const len = validateArrayHeader(value, sf, maxLen, limitName);
  const arr = value as unknown[];
  const out: unknown[] = new Array(len);
  for (let i = 0; i < len; i++) {
    if (!hasOwn.call(arr, i)) {
      throw BundleError.invalidInput(sf, `sparse array hole at index ${i}`);
    }
    out[i] = arr[i];
  }
  return out;
}

/** Validate a non-negative JavaScript safe integer (`0 <= x <= Number.MAX_SAFE_INTEGER`). */
export function validateNonNegSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (
    typeof value !== "number" ||
    !Number.isSafeInteger(value) ||
    value < 0
  ) {
    throw BundleError.invalidInput(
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
    throw BundleError.invalidInput(
      sf,
      `must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate an unsigned 32-bit safe integer (`0 <= x <= 0xFFFF_FFFF`). */
export function validateU32(field: string, value: unknown): number {
  const v = validateNonNegSafeInt(field, value);
  if (v > U32_MAX) {
    throw BundleError.arithmeticOverflow(safeText(field));
  }
  return v;
}

/** Validate an unsigned 64-bit `bigint` (`0n <= x <= U64_MAX`). */
export function validateU64(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw BundleError.invalidInput(
      sf,
      `must be a bigint u64, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n || value > U64_MAX) {
    throw BundleError.arithmeticOverflow(sf);
  }
  return value;
}

/**
 * Validate a finite IEEE 754 `number`, flushing subnormals (`|x| < 1e-30`)
 * and `-0.0` to canonical `+0.0`.
 */
export function validateFiniteF64(value: unknown, field = "value"): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw BundleError.invalidInput(
      safeText(field),
      `must be finite, got ${safeFormatValue(value)}`,
    );
  }
  if (value === 0.0 || Math.abs(value) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return value;
}

/**
 * Validate a real `Uint8Array` buffer with `byteLength <= maxBytes` and return
 * a clean zero-copy `Uint8Array` slice (**CWE-400 / CWE-1321**).
 */
export function validateBytesInput(
  data: unknown,
  context = "bundle",
  maxBytes = MAX_JOURNAL_BYTES,
  limitName = "MAX_JOURNAL_BYTES",
): Uint8Array {
  const sc = safeText(context, "bundle");
  if (!isRealUint8Array(data)) {
    throw BundleError.invalidInput(
      sc,
      `expected Uint8Array, got ${safeFormatValue(data)}`,
    );
  }
  const clean = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  if (clean.byteLength > maxBytes) {
    throw BundleError.limitExceeded(limitName, clean.byteLength, maxBytes);
  }
  return clean;
}

/**
 * Verify a JS string contains no unpaired UTF-16 surrogates (**CWE-20**).
 *
 * JavaScript's `TextEncoder.encode()` silently substitutes `U+FFFD` for lone
 * surrogates instead of failing closed; calling this upfront preserves exact
 * strict-UTF-8 parity with Rust and Python.
 */
export function assertValidUnicodeScalars(field: string, text: string): void {
  const sf = safeText(field);
  const len = text.length;
  for (let i = 0; i < len; i++) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= len) {
        throw BundleError.invalidInput(sf, "unpaired high UTF-16 surrogate");
      }
      const lo = text.charCodeAt(i + 1);
      if (lo < 0xdc00 || lo > 0xdfff) {
        throw BundleError.invalidInput(sf, "unpaired high UTF-16 surrogate");
      }
      i++;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      throw BundleError.invalidInput(sf, "unpaired low UTF-16 surrogate");
    }
  }
}

/**
 * Validate `string` type, surrogate pairing, and UTF-8 byte length `<= maxBytes`
 * upfront without allocating oversized buffers (**CWE-400**).
 *
 * Because every valid Unicode scalar value encodes to at least 1 UTF-8 byte
 * (and a valid surrogate pair of 2 UTF-16 units encodes to 4 UTF-8 bytes),
 * checking `text.length > maxBytes` first rejects oversized strings in `O(1)`.
 */
export function validateStrUtf8Bounded(
  field: string,
  text: unknown,
  maxBytes: number,
  limitName: string,
): Uint8Array {
  const sf = safeText(field);
  if (typeof text !== "string") {
    throw BundleError.invalidInput(
      sf,
      `expected string, got ${safeFormatValue(text)}`,
    );
  }
  if (text.length > maxBytes) {
    throw BundleError.limitExceeded(limitName, text.length, maxBytes);
  }
  assertValidUnicodeScalars(sf, text);
  const encoded = utf8Encoder.encode(text);
  if (encoded.byteLength > maxBytes) {
    throw BundleError.limitExceeded(limitName, encoded.byteLength, maxBytes);
  }
  return encoded;
}

/** Decode validated UTF-8 bytes strictly, rejecting malformed sequences. */
export function utf8DecodeStrict(context: string, bytes: Uint8Array): string {
  const sc = safeText(context, "text");
  if (!isRealUint8Array(bytes)) {
    throw BundleError.invalidInput(sc, "expected Uint8Array");
  }
  const clean = new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  try {
    return utf8Decoder.decode(clean);
  } catch {
    throw BundleError.invalidInput(sc, "invalid UTF-8 byte sequence");
  }
}

/** Validate a dense sequence `<= maxLen`, rejecting strings/typed arrays/sparse holes. */
export function validateSequenceBounds(
  seq: unknown,
  field: string,
  maxLen: number,
): unknown[] {
  return copyDenseArray(seq, field, maxLen, field);
}

/** Validate sample rate in `[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]`. */
export function validateSampleRate(sampleRateHz: unknown): number {
  const sr = validateSignedSafeInt("sample_rate_hz", sampleRateHz);
  if (sr < MIN_SAMPLE_RATE_HZ || sr > MAX_SAMPLE_RATE_HZ) {
    throw BundleError.invalidInput(
      "sample_rate_hz",
      `${sr} Hz out of range [${MIN_SAMPLE_RATE_HZ}, ${MAX_SAMPLE_RATE_HZ}]`,
    );
  }
  return sr;
}

/** Validate canonical `asset_id` (`1..=128`, ASCII `[A-Za-z0-9_.-]`, not `.` or `..`). */
export function validateAssetId(assetId: unknown): string {
  const encoded = validateStrUtf8Bounded(
    "asset_id",
    assetId,
    MAX_ASSET_ID_BYTES,
    "MAX_ASSET_ID_BYTES",
  );
  const s = assetId as string;
  if (encoded.byteLength === 0) {
    throw BundleError.invalidInput("asset_id", "must be non-empty");
  }
  for (let i = 0; i < encoded.byteLength; i++) {
    const b = encoded[i];
    const isAlnum =
      (b >= 0x30 && b <= 0x39) ||
      (b >= 0x41 && b <= 0x5a) ||
      (b >= 0x61 && b <= 0x7a);
    if (!isAlnum && b !== 0x5f && b !== 0x2e && b !== 0x2d) {
      throw BundleError.invalidInput(
        "asset_id",
        "only ASCII [A-Za-z0-9_.-] allowed",
      );
    }
  }
  if (s === "." || s === "..") {
    throw BundleError.invalidInput(
      "asset_id",
      "dot segments are forbidden as asset_id",
    );
  }
  return s;
}

/**
 * Return `true` if Unicode code point `code` is a C0/DEL/C1 control char,
 * UTF-16 surrogate, or Unicode BIDI / invisible format spoofing char (**CWE-451**).
 */
export function isForbiddenCodePoint(code: number): boolean {
  if (code < 0x20 || code === 0x7f || (code >= 0x80 && code <= 0x9f)) {
    return true;
  }
  if (code >= 0xd800 && code <= 0xdfff) {
    return true;
  }
  return (
    code === 0x00ad ||
    code === 0x061c ||
    code === 0x180e ||
    code === 0xfeff ||
    (code >= 0x200b && code <= 0x200f) ||
    (code >= 0x202a && code <= 0x202e) ||
    (code >= 0x2060 && code <= 0x2064) ||
    (code >= 0x2066 && code <= 0x206f) ||
    (code >= 0xfff9 && code <= 0xfffb)
  );
}

/**
 * Return `true` if single-code-unit string `ch` is a forbidden control,
 * surrogate, or Unicode BIDI/format character (**CWE-451**).
 */
export function isForbiddenControlOrBidi(ch: unknown): boolean {
  if (typeof ch !== "string" || ch.length !== 1) {
    throw BundleError.invalidInput("ch", "expected a single-code-unit string");
  }
  return isForbiddenCodePoint(ch.charCodeAt(0));
}

/** Scan `text` for forbidden control, unpaired surrogate, or BIDI code units. */
export function hasForbiddenTextScalar(text: string): boolean {
  const len = text.length;
  for (let i = 0; i < len; i++) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= len) return true;
      const lo = text.charCodeAt(i + 1);
      if (lo < 0xdc00 || lo > 0xdfff) return true;
      i++;
      continue;
    }
    if (isForbiddenCodePoint(code)) {
      return true;
    }
  }
  return false;
}

/** Validate `project_name` (`1..=256` UTF-8 bytes, no control/BIDI/surrogates). */
export function validateProjectName(name: unknown): string {
  const encoded = validateStrUtf8Bounded(
    "project_name",
    name,
    MAX_PROJECT_NAME_BYTES,
    "MAX_PROJECT_NAME_BYTES",
  );
  const s = name as string;
  if (encoded.byteLength === 0) {
    throw BundleError.invalidInput("project_name", "must be non-empty");
  }
  if (hasForbiddenTextScalar(s)) {
    throw BundleError.invalidInput(
      "project_name",
      "control or Unicode BIDI/format characters are forbidden",
    );
  }
  return s;
}
