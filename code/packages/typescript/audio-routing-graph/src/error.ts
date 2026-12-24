/**
 * §1. Domain Caps, Numeric Hygiene, Allocation Tracking & Fail-Closed Errors
 *
 * Literate security boundary for `@coding-adventures/audio-routing-graph` (`AUD08`).
 *
 * Every public graph mutation, PDC solver call, delay-line buffer, and
 * automation lane validates untrusted inputs upfront before any index
 * arithmetic or heap allocation:
 *
 * - **CWE-20 (Improper Input Validation)**: Rejects `NaN`, `±Infinity`,
 *   `boolean`, strings, objects, and out-of-range magnitudes; canonicalizes
 *   `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`
 *   (Flush-to-Zero / FTZ).
 * - **CWE-190 / CWE-191 / CWE-789 (Overflow / Uncontrolled Allocation)**:
 *   Checked safe-integer and `bigint` (`U64`) arithmetic before every buffer
 *   size calculation, tracked against cumulative `MAX_ALLOC_BYTES`.
 * - **CWE-369 (Divide By Zero)**: Explicit `ZeroDivision` error on zero-span
 *   automation intervals.
 * - **CWE-400 / CWE-407 (Resource Exhaustion)**: Strict upfront caps on nodes
 *   (`512`), edges (`4096`), ports per node (`64`), channels (`16`), latency
 *   samples (`1_048_576`), automation points (`65_536`), block frames
 *   (`65_536`), and Bezier iterations (`64`).
 * - **CWE-674 / CWE-835 / CWE-1333 / CWE-1321**: Zero recursion, bounded
 *   loops, zero regular expressions, `WeakSet`-branded classes, `Map`-only
 *   keyed tables, and prototype-pollution / sparse-array / TypedArray guards.
 */

/** Maximum nodes permitted in a `RoutingGraph` (**CWE-400**: `512`). */
export const MAX_NODES = 512;

/** Maximum directed edges permitted in a `RoutingGraph` (**CWE-400**: `4096`). */
export const MAX_EDGES = 4_096;

/** Maximum ports permitted on a single node (**CWE-400**: `64`). */
export const MAX_PORTS_PER_NODE = 64;

/** Minimum supported audio channel count (`1`). */
export const MIN_CHANNELS = 1;

/** Maximum supported audio channel count (**CWE-400**: `16`). */
export const MAX_CHANNELS = 16;

/** Maximum per-node latency and total graph PDC latency in samples (**CWE-400**: `2^20 = 1,048,576`). */
export const MAX_LATENCY_SAMPLES = 1_048_576;

/** Maximum breakpoints permitted per `AutomationLane` (**CWE-400**: `65,536`). */
export const MAX_AUTOMATION_POINTS = 65_536;

/** Maximum frames permitted in a single delay-line or automation block call (**CWE-400**: `65,536`). */
export const MAX_RENDER_BLOCK_FRAMES = 65_536;

/** Maximum Newton-Raphson / bisection iterations for `CubicBezier` (**CWE-835**: `64`). */
export const MAX_BEZIER_ITERATIONS = 64;

/** Maximum work units permitted in a `WorkBudget` (**CWE-400**: `2^28`). */
export const MAX_WORK_BUDGET = 268_435_456;

/** Cumulative tracked allocation limit in bytes (**CWE-789**: `128 MiB`). */
export const MAX_ALLOC_BYTES = 134_217_728;

/** Maximum absolute audio sample amplitude accepted on input (**CWE-20**: `1.0e6`). */
export const MAX_SAMPLE_AMPLITUDE = 1.0e6;

/** Maximum absolute automation value accepted on input (**CWE-20**: `1.0e6`). */
export const MAX_AUTOMATION_VALUE = 1.0e6;

/** Maximum linear gain accepted on routing/alignment helpers (**CWE-20**: `16.0`). */
export const MAX_GAIN = 16.0;

/** Flush-to-zero threshold below which magnitudes canonicalize to `+0.0` (**CWE-20**: `1.0e-30`). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Maximum UTF-8 byte length accepted for port and node labels (**CWE-400**: `64`). */
export const MAX_LABEL_BYTES = 64;

/** Maximum unsigned 32-bit integer (`2^32 - 1`). */
export const U32_MAX = 0xffff_ffff;

/** Maximum unsigned 64-bit integer (`2^64 - 1`) for Warrant v1 `U64` ops. */
export const U64_MAX = 0xffff_ffff_ffff_ffffn;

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

/** Machine-readable Warrant v1 error codes matching `audio-routing-graph.warrant`. */
export type RoutingErrorCode =
  | "INVALID_PARAMETER"
  | "ZERO_DIVISION"
  | "ARITHMETIC_OVERFLOW"
  | "LIMIT_EXCEEDED"
  | "OUT_OF_BOUNDS"
  | "CYCLE_DETECTED"
  | "DUPLICATE_EDGE"
  | "PORT_MISMATCH"
  | "NOT_FOUND"
  | "WORK_BUDGET_EXHAUSTED";

/** Structured error discriminator matching the Rust/Python `RoutingError` taxonomy. */
export type RoutingErrorKind =
  | "InvalidParameter"
  | "ZeroDivision"
  | "ArithmeticOverflow"
  | "LimitExceeded"
  | "OutOfBounds"
  | "CycleDetected"
  | "DuplicateEdge"
  | "PortMismatch"
  | "NotFound"
  | "WorkBudgetExhausted";

/** Optional structured metadata attached to a `RoutingError`. */
export interface RoutingErrorDetails {
  readonly field?: string;
  readonly reason?: string;
  readonly context?: string;
  readonly limit?: string;
  readonly actual?: number | bigint;
  readonly max?: number | bigint;
  readonly source?: number | bigint;
  readonly sourcePort?: number;
  readonly target?: number | bigint;
  readonly targetPort?: number;
  readonly entityKind?: string;
  readonly entityId?: number | bigint;
  readonly requested?: number | bigint;
  readonly remaining?: number | bigint;
}

const KIND_TO_CODE = new Map<RoutingErrorKind, RoutingErrorCode>([
  ["InvalidParameter", "INVALID_PARAMETER"],
  ["ZeroDivision", "ZERO_DIVISION"],
  ["ArithmeticOverflow", "ARITHMETIC_OVERFLOW"],
  ["LimitExceeded", "LIMIT_EXCEEDED"],
  ["OutOfBounds", "OUT_OF_BOUNDS"],
  ["CycleDetected", "CYCLE_DETECTED"],
  ["DuplicateEdge", "DUPLICATE_EDGE"],
  ["PortMismatch", "PORT_MISMATCH"],
  ["NotFound", "NOT_FOUND"],
  ["WorkBudgetExhausted", "WORK_BUDGET_EXHAUSTED"],
]);

/**
 * Safely format untrusted values in O(1) without invoking user-controlled
 * `.toString()` / `.valueOf()` traps or throwing on `Symbol` / null-prototype objects.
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
        const lenDesc = Object.getOwnPropertyDescriptor(value, "length");
        if (
          lenDesc !== undefined &&
          hasOwn.call(lenDesc, "value") &&
          typeof lenDesc.value === "number"
        ) {
          return `[Array(${lenDesc.value})]`;
        }
      }
      return "[Array]";
    }
  } catch {
    return "[Array]";
  }
  try {
    if (ArrayBuffer.isView(value)) {
      if (hasOwnTypedArrayOverride(value) || hasOwn.call(value, "byteLength")) {
        return "[ArrayBufferView]";
      }
      const tag = typedArrayTagGetter?.call(value);
      if (typeof tag === "string") {
        const byteLen = typedArrayByteLengthGetter?.call(value);
        if (typeof byteLen === "number") {
          return `[${tag}(${byteLen})]`;
        }
      } else if (Object.getPrototypeOf(value) === DataView.prototype) {
        void dataViewByteLengthGetter?.call(value);
      }
      return "[ArrayBufferView]";
    }
  } catch {
    return "[ArrayBufferView]";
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
 * Fail-closed error class for `@coding-adventures/audio-routing-graph` (`AUD08`).
 */
export class RoutingError extends Error {
  readonly kind: RoutingErrorKind;
  readonly code: RoutingErrorCode;
  readonly field?: string;
  readonly reason?: string;
  readonly context?: string;
  readonly limit?: string;
  readonly actual?: number | bigint;
  readonly max?: number | bigint;
  readonly source?: number | bigint;
  readonly sourcePort?: number;
  readonly target?: number | bigint;
  readonly targetPort?: number;
  readonly entityKind?: string;
  readonly entityId?: number | bigint;
  readonly requested?: number | bigint;
  readonly remaining?: number | bigint;

  constructor(
    kind: RoutingErrorKind,
    message: string,
    details: RoutingErrorDetails = {},
  ) {
    super(safeText(message, kind));
    this.name = "RoutingError";
    this.kind = kind;
    this.code = KIND_TO_CODE.get(kind) ?? "INVALID_PARAMETER";
    this.field = details.field;
    this.reason = details.reason;
    this.context = details.context;
    this.limit = details.limit;
    this.actual = details.actual;
    this.max = details.max;
    this.source = details.source;
    this.sourcePort = details.sourcePort;
    this.target = details.target;
    this.targetPort = details.targetPort;
    this.entityKind = details.entityKind;
    this.entityId = details.entityId;
    this.requested = details.requested;
    this.remaining = details.remaining;
  }

  /** Construct an `InvalidParameter` error (**CWE-20**). */
  static invalidParameter(field: string, reason: string): RoutingError {
    const sf = safeText(field);
    const sr = safeText(reason, "invalid");
    return new RoutingError(
      "InvalidParameter",
      `invalid parameter '${sf}': ${sr}`,
      { field: sf, reason: sr },
    );
  }

  /** Construct a `ZeroDivision` error (**CWE-369**). */
  static zeroDivision(field: string): RoutingError {
    const sf = safeText(field);
    return new RoutingError("ZeroDivision", `zero division in '${sf}'`, {
      field: sf,
    });
  }

  /** Construct an `ArithmeticOverflow` error (**CWE-190 / CWE-191**). */
  static arithmeticOverflow(context: string): RoutingError {
    const sc = safeText(context, "arithmetic");
    return new RoutingError(
      "ArithmeticOverflow",
      `checked arithmetic overflow in ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `LimitExceeded` error (**CWE-400 / CWE-789**). */
  static limitExceeded(
    limit: string,
    actual: number | bigint,
    maxValue: number | bigint,
  ): RoutingError {
    const sl = safeText(limit, "LIMIT");
    return new RoutingError(
      "LimitExceeded",
      `${sl} exceeded: ${safeFormatValue(actual)} > ${safeFormatValue(maxValue)}`,
      { limit: sl, actual, max: maxValue },
    );
  }

  /** Construct an `OutOfBounds` error. */
  static outOfBounds(context: string): RoutingError {
    const sc = safeText(context, "bounds");
    return new RoutingError(
      "OutOfBounds",
      `out-of-bounds value in ${sc}`,
      { context: sc },
    );
  }

  /** Construct a `CycleDetected` error (**CWE-674 / CWE-835**). */
  static cycleDetected(
    source: number | bigint,
    target: number | bigint,
  ): RoutingError {
    return new RoutingError(
      "CycleDetected",
      `routing cycle detected between node ${safeFormatValue(source)} and node ${safeFormatValue(target)}`,
      { source, target },
    );
  }

  /** Construct a `DuplicateEdge` error. */
  static duplicateEdge(
    source: number | bigint,
    sourcePort: number,
    target: number | bigint,
    targetPort: number,
  ): RoutingError {
    return new RoutingError(
      "DuplicateEdge",
      `duplicate edge ${safeFormatValue(source)}:${sourcePort} -> ${safeFormatValue(target)}:${targetPort}`,
      { source, sourcePort, target, targetPort },
    );
  }

  /** Construct a `PortMismatch` error. */
  static portMismatch(reason: string): RoutingError {
    const sr = safeText(reason, "port mismatch");
    return new RoutingError("PortMismatch", `port mismatch: ${sr}`, {
      reason: sr,
    });
  }

  /** Construct a `NotFound` error. */
  static notFound(kind: string, id: number | bigint): RoutingError {
    const sk = safeText(kind, "entity");
    return new RoutingError(
      "NotFound",
      `${sk} ${safeFormatValue(id)} not found`,
      { entityKind: sk, entityId: id },
    );
  }

  /** Construct a `WorkBudgetExhausted` error (**CWE-400 / CWE-407**). */
  static workBudgetExhausted(
    requested: number | bigint,
    remaining: number | bigint,
  ): RoutingError {
    return new RoutingError(
      "WorkBudgetExhausted",
      `work budget exhausted: requested ${safeFormatValue(requested)} units with ${safeFormatValue(remaining)} remaining`,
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
    throw RoutingError.invalidParameter(
      sf,
      `must be a plain object, got ${safeFormatValue(value)}`,
    );
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) {
    throw RoutingError.invalidParameter(
      sf,
      "must have Object.prototype or null prototype",
    );
  }
  for (const key of FORBIDDEN_KEYS) {
    if (hasOwn.call(value, key)) {
      throw RoutingError.invalidParameter(
        sf,
        `forbidden prototype-pollution key '${key}'`,
      );
    }
  }
  return value as Record<string, unknown>;
}

/** Read an own property from `obj`, rejecting prototype-chain & forbidden keys (**CWE-1321**). */
export function readOwnProp(obj: object, key: string): unknown {
  if (
    obj === null ||
    obj === undefined ||
    (typeof obj !== "object" && typeof obj !== "function") ||
    typeof key !== "string" ||
    FORBIDDEN_KEYS.has(key)
  ) {
    return undefined;
  }
  return hasOwn.call(obj, key)
    ? (obj as Record<string, unknown>)[key]
    : undefined;
}

function readPlainArrayLength(
  value: unknown,
  field: string,
  notArrayReason?: string,
): number {
  const sf = safeText(field);
  try {
    if (
      !Array.isArray(value) ||
      Object.getPrototypeOf(value) !== Array.prototype
    ) {
      throw RoutingError.invalidParameter(
        sf,
        notArrayReason ??
          `must be a plain Array, got ${safeFormatValue(value)}`,
      );
    }
    const lenDesc = Object.getOwnPropertyDescriptor(value, "length");
    if (
      lenDesc === undefined ||
      !hasOwn.call(lenDesc, "value") ||
      typeof lenDesc.value !== "number"
    ) {
      throw RoutingError.invalidParameter(sf, "invalid array length");
    }
    const len = lenDesc.value;
    if (!Number.isSafeInteger(len) || len < 0) {
      throw RoutingError.invalidParameter(sf, "invalid array length");
    }
    return len;
  } catch (err) {
    if (err instanceof RoutingError) {
      throw err;
    }
    throw RoutingError.invalidParameter(sf, "invalid array length");
  }
}

/**
 * Validate a plain `Array` prototype and `0 <= length <= maxLen` in O(1)
 * without reading element `[i]` getters (**CWE-400 / CWE-1321**).
 */
export function validateDenseArrayHeader(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): number {
  const len = readPlainArrayLength(value, field);
  if (len > maxLen) {
    throw RoutingError.limitExceeded(limitName, len, maxLen);
  }
  return len;
}

/**
 * Validate a dense plain `Array` within `maxLen` upfront (preventing
 * sparse-array allocation bombs) and return a shallow single-snapshot copy
 * (**CWE-400 / CWE-1321**).
 */
export function copyDenseArray(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] {
  const sf = safeText(field);
  const len = validateDenseArrayHeader(value, sf, maxLen, limitName);
  const arr = value as unknown[];
  const out: unknown[] = new Array(len);
  for (let i = 0; i < len; i++) {
    if (!hasOwn.call(arr, i)) {
      throw RoutingError.invalidParameter(
        sf,
        `sparse array hole at index ${i}`,
      );
    }
    out[i] = arr[i];
  }
  return out;
}

/** Validate a non-negative JavaScript safe integer (`0 <= x <= Number.MAX_SAFE_INTEGER`). */
export function validateNonNegSafeInt(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw RoutingError.invalidParameter(
      sf,
      `must be a non-negative safe integer, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate an unsigned 32-bit safe integer (`0 <= x <= U32_MAX`). */
export function validateU32(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw RoutingError.invalidParameter(
      sf,
      `must be an unsigned 32-bit integer, got ${safeFormatValue(value)}`,
    );
  }
  if (value > U32_MAX) {
    throw RoutingError.arithmeticOverflow(sf);
  }
  return value === 0 ? 0 : value;
}

/** Validate an unsigned 64-bit `bigint` (`0n <= x <= U64_MAX`). */
export function validateU64(field: string, value: unknown): bigint {
  const sf = safeText(field);
  if (typeof value !== "bigint") {
    throw RoutingError.invalidParameter(
      sf,
      `must be a bigint u64, got ${safeFormatValue(value)}`,
    );
  }
  if (value < 0n || value > U64_MAX) {
    throw RoutingError.arithmeticOverflow(sf);
  }
  return value;
}

/**
 * Validate a non-negative integer sample index provided as either a safe
 * `number` or an unsigned 64-bit `bigint`, returning exact `bigint`.
 */
export function validateU64OrSafeInt(field: string, value: unknown): bigint {
  if (typeof value === "bigint") {
    return validateU64(field, value);
  }
  return BigInt(validateNonNegSafeInt(field, value));
}

/** Validate a finite IEEE-754 `number` while rejecting `NaN`, `±Inf`, and non-numbers. */
export function validateFiniteF64(field: string, value: unknown): number {
  const sf = safeText(field);
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw RoutingError.invalidParameter(
      sf,
      `must be finite, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Flush `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`,
 * rejecting `NaN`, `±Inf`, and non-numbers (**CWE-20**).
 */
export function flushFtzF64(value: unknown, field = "value"): number {
  const fx = validateFiniteF64(field, value);
  if (fx === 0.0 || Math.abs(fx) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return fx;
}

/**
 * Validate a finite `number` against `|value| <= maxAbs` and apply FTZ
 * canonicalization (**CWE-20**).
 */
export function canonicalizeF64(
  field: string,
  value: unknown,
  maxAbs: number,
): number {
  const sf = safeText(field);
  const fx = validateFiniteF64(sf, value);
  if (Math.abs(fx) > maxAbs) {
    throw RoutingError.invalidParameter(
      sf,
      `magnitude |${fx}| exceeds limit ${maxAbs}`,
    );
  }
  if (fx === 0.0 || Math.abs(fx) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return fx;
}

/**
 * Validate a UTF-8 node or port label with byte length in `1..=MAX_LABEL_BYTES`,
 * rejecting unpaired UTF-16 surrogates without regular expressions (**CWE-20 / CWE-1333**).
 */
export function validateLabel(field: string, label: unknown): string {
  const sf = safeText(field);
  if (typeof label !== "string") {
    throw RoutingError.invalidParameter(
      sf,
      `must be a string, got ${safeFormatValue(label)}`,
    );
  }
  const len = label.length;
  for (let i = 0; i < len; i++) {
    const code = label.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= len) {
        throw RoutingError.invalidParameter(
          sf,
          "label contains unpaired high UTF-16 surrogate",
        );
      }
      const lo = label.charCodeAt(i + 1);
      if (lo < 0xdc00 || lo > 0xdfff) {
        throw RoutingError.invalidParameter(
          sf,
          "label contains unpaired high UTF-16 surrogate",
        );
      }
      i++;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      throw RoutingError.invalidParameter(
        sf,
        "label contains unpaired low UTF-16 surrogate",
      );
    }
  }
  const encoded = utf8Encoder.encode(label);
  if (encoded.byteLength === 0 || encoded.byteLength > MAX_LABEL_BYTES) {
    throw RoutingError.invalidParameter(
      sf,
      `label length must be in 1..=${MAX_LABEL_BYTES} UTF-8 bytes`,
    );
  }
  return label;
}

/** Validate channel count within `[MIN_CHANNELS, MAX_CHANNELS]` (`1..=16`). */
export function validateChannelCount(channels: unknown): number {
  if (typeof channels !== "number" || !Number.isSafeInteger(channels)) {
    throw RoutingError.invalidParameter(
      "channels",
      `must be an integer, got ${safeFormatValue(channels)}`,
    );
  }
  if (channels < MIN_CHANNELS) {
    throw RoutingError.invalidParameter(
      "channels",
      "channel count must be >= 1",
    );
  }
  if (channels > MAX_CHANNELS) {
    throw RoutingError.limitExceeded("MAX_CHANNELS", channels, MAX_CHANNELS);
  }
  return channels;
}

/**
 * Compute `count * elemSize` with checked arithmetic and enforce
 * `<= MAX_ALLOC_BYTES` (**CWE-190 / CWE-789**).
 */
export function checkedAllocBytes(
  count: unknown,
  elemSize: unknown,
  context = "allocation",
): number {
  const sc = safeText(context, "allocation");
  const c = validateNonNegSafeInt("count", count);
  const es = validateNonNegSafeInt("elem_size", elemSize);
  const totalBig = BigInt(c) * BigInt(es);
  if (totalBig > BigInt(Number.MAX_SAFE_INTEGER) || totalBig > U64_MAX) {
    throw RoutingError.arithmeticOverflow(sc);
  }
  const total = Number(totalBig);
  if (total > MAX_ALLOC_BYTES) {
    throw RoutingError.limitExceeded("MAX_ALLOC_BYTES", total, MAX_ALLOC_BYTES);
  }
  return total;
}

/**
 * Validate a read-only sample sequence (`number[]` or genuine `Float64Array`)
 * prototype and `0 <= length <= maxLen` in O(1) without reading or copying
 * elements (**CWE-20 / CWE-400 / CWE-1321**).
 */
export function validateSampleSequenceHeader(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): number {
  const sf = safeText(field);
  if (isRealFloat64Array(value)) {
    if (value.length > maxLen) {
      throw RoutingError.limitExceeded(limitName, value.length, maxLen);
    }
    return value.length;
  }
  return validateDenseArrayHeader(value, sf, maxLen, limitName);
}

/**
 * Snapshot a read-only sample sequence (`number[]` or genuine `Float64Array`)
 * bounded by `maxLen` upfront (**CWE-20 / CWE-400 / CWE-1321**).
 */
export function snapshotSampleSequence(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): unknown[] | Float64Array {
  const sf = safeText(field);
  if (isRealFloat64Array(value)) {
    const clean = new Float64Array(
      value.buffer,
      value.byteOffset,
      value.length,
    );
    if (clean.length > maxLen) {
      throw RoutingError.limitExceeded(limitName, clean.length, maxLen);
    }
    return new Float64Array(clean);
  }
  return copyDenseArray(value, sf, maxLen, limitName);
}

/**
 * Validate a mutable target buffer (`number[]` or genuine `Float64Array`)
 * prototype, mutability, and `0 <= length <= maxLen` in O(1) without iterating
 * elements (**CWE-20 / CWE-400 / CWE-1321**).
 */
export function validateMutableSampleBufferHeader(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): number {
  const sf = safeText(field);
  if (isRealFloat64Array(value)) {
    if (value.length > maxLen) {
      throw RoutingError.limitExceeded(limitName, value.length, maxLen);
    }
    return value.length;
  }
  const len = readPlainArrayLength(
    value,
    sf,
    `must be a mutable Array or Float64Array, got ${safeFormatValue(value)}`,
  );
  if (Object.isFrozen(value)) {
    throw RoutingError.invalidParameter(
      sf,
      "output buffer must not be frozen",
    );
  }
  if (len > maxLen) {
    throw RoutingError.limitExceeded(limitName, len, maxLen);
  }
  return len;
}

/**
 * Validate a mutable target buffer (`number[]` or genuine `Float64Array`)
 * bounded by `maxLen` without mutating it (**CWE-20 / CWE-400 / CWE-1321**).
 */
export function validateMutableSampleBuffer(
  value: unknown,
  field: string,
  maxLen: number,
  limitName: string,
): number[] | Float64Array {
  const sf = safeText(field);
  const len = validateMutableSampleBufferHeader(value, sf, maxLen, limitName);
  if (isRealFloat64Array(value)) {
    return value;
  }
  const arr = value as number[];
  for (let i = 0; i < len; i++) {
    if (!hasOwn.call(arr, i)) {
      throw RoutingError.invalidParameter(
        sf,
        `sparse output array hole at index ${i}`,
      );
    }
  }
  return arr;
}

/**
 * Reject aliased or overlapping channel buffers across `outputChannels`
 * (**CWE-20 / CWE-843**).
 */
export function assertDisjointOutputBuffers(
  outputChannels: readonly (number[] | Float64Array)[],
  field = "output_blocks",
): void {
  const sf = safeText(field);
  const seen = new Set<object>();
  for (let i = 0; i < outputChannels.length; i++) {
    const buf = outputChannels[i];
    if (seen.has(buf)) {
      throw RoutingError.invalidParameter(
        sf,
        "output channel buffers must not alias",
      );
    }
    seen.add(buf);
    if (isRealFloat64Array(buf)) {
      const startA = buf.byteOffset;
      const endA = startA + buf.byteLength;
      for (let j = 0; j < i; j++) {
        const prev = outputChannels[j];
        if (isRealFloat64Array(prev) && prev.buffer === buf.buffer) {
          const startB = prev.byteOffset;
          const endB = startB + prev.byteLength;
          if (startA < endB && startB < endA) {
            throw RoutingError.invalidParameter(
              sf,
              "output Float64Array buffers must not overlap",
            );
          }
        }
      }
    }
  }
}

const validAllocTrackers = new WeakSet<AllocTracker>();

/**
 * Cumulative heap allocation byte counter bounded by `MAX_ALLOC_BYTES` (`128 MiB`).
 *
 * `WeakSet`-authenticated to reject prototype-spoofed objects.
 */
export class AllocTracker {
  #allocatedBytes = 0;

  constructor() {
    validAllocTrackers.add(this);
  }

  /** Total bytes currently reserved under this tracker. */
  allocatedBytes(): number {
    return this.#allocatedBytes;
  }

  /** Remaining bytes available before `MAX_ALLOC_BYTES`. */
  remainingBytes(): number {
    return Math.max(0, MAX_ALLOC_BYTES - this.#allocatedBytes);
  }

  /** Verify upfront that `byteCount` can be reserved without exceeding `MAX_ALLOC_BYTES`. */
  checkReserve(byteCount: number): number {
    const b = validateNonNegSafeInt("bytes", byteCount);
    if (b > Number.MAX_SAFE_INTEGER - this.#allocatedBytes) {
      throw RoutingError.arithmeticOverflow("cumulative allocation bytes");
    }
    const next = this.#allocatedBytes + b;
    if (next > MAX_ALLOC_BYTES) {
      throw RoutingError.limitExceeded("MAX_ALLOC_BYTES", next, MAX_ALLOC_BYTES);
    }
    return next;
  }

  /** Reserve `byteCount` bytes atomically, failing closed on cap without mutating state. */
  reserve(byteCount: number): void {
    const next = this.checkReserve(byteCount);
    this.#allocatedBytes = next;
  }

  /** Release previously reserved bytes (saturating at zero). */
  release(byteCount: number): void {
    const b = validateNonNegSafeInt("bytes", byteCount);
    this.#allocatedBytes = Math.max(0, this.#allocatedBytes - b);
  }
}

/** Validate that `value` is a genuine `AllocTracker` via `instanceof` + `WeakSet`. */
export function assertAllocTracker(value: unknown): AllocTracker {
  if (!(value instanceof AllocTracker) || !validAllocTrackers.has(value)) {
    throw RoutingError.invalidParameter(
      "alloc",
      `expected AllocTracker, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
