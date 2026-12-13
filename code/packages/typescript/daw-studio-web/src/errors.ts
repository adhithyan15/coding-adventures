/**
 * Error taxonomy, Warrant v1 contract operations, and fail-closed validators
 * for `@coding-adventures/daw-studio-web` (`DAW07` / `VER04h`).
 *
 * All validators run raw domain bounds checks BEFORE Flush-to-Zero (FTZ)
 * canonicalization so negative subnormals like `-5e-324` never silently pass
 * non-negativity checks. Zero regular expressions are used anywhere.
 */

import {
  BANNED_KEYS,
  MAX_BLOCK_FRAMES,
  MAX_BOL_STRING_BYTES,
  MAX_BOUNCE_SECONDS,
  MAX_ID_LEN,
  MAX_JSON_DEPTH,
  MAX_PROJECT_BYTES,
  MAX_SAMPLE_RATE_HZ,
  MAX_WAV_SAMPLE_RATE_HZ,
  MAX_WAV_TOTAL_SAMPLES,
  MIN_SAMPLE_RATE_HZ,
  SUBNORMAL_THRESHOLD,
} from "./constants.js";

/** Error codes defined by `daw-studio-web.warrant`. */
export type WebHostErrorCode =
  | "INVALID_PARAMETER"
  | "LIMIT_EXCEEDED"
  | "JSON_SYNTAX"
  | "JSON_DEPTH"
  | "PROTOTYPE_KEY"
  | "INVALID_FORMAT";

/** Typed fail-closed error emitted by `daw-studio-web` boundary checks. */
export class WebHostError extends Error {
  readonly code: WebHostErrorCode;

  constructor(code: WebHostErrorCode, message: string) {
    super(message);
    this.name = "WebHostError";
    this.code = code;
  }
}

const UTF8_ENCODER = new TextEncoder();

/** Format an arbitrary untrusted value safely with bounded length for diagnostics. */
export function safeFormatValue(value: unknown): string {
  if (typeof value === "symbol") {
    return value.toString().slice(0, 128);
  }
  if (typeof value === "string") {
    return value.slice(0, 128);
  }
  try {
    return String(value).slice(0, 128);
  } catch {
    return Object.prototype.toString.call(value).slice(0, 128);
  }
}

/** Exact UTF-8 byte length of a JS string without allocating Node Buffers. */
export function utf8ByteLength(text: string): number {
  return UTF8_ENCODER.encode(text).byteLength;
}

/**
 * Flush subnormal magnitudes (`|x| < 1e-30`) and `-0.0` to `+0.0`.
 * Throws `WebHostError("INVALID_PARAMETER")` if `x` is non-finite.
 */
export function flushDenormal(x: number): number {
  if (typeof x !== "number" || !Number.isFinite(x)) {
    throw new WebHostError("INVALID_PARAMETER", `non-finite float: ${safeFormatValue(x)}`);
  }
  if (x === 0.0 || Math.abs(x) < SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Clamp `x` to `[-1.0, 1.0]` and canonicalize subnormals/`-0.0` to `+0.0`.
 */
export function clampUnitOutput(x: number): number {
  const finite = flushDenormal(x);
  if (finite > 1.0) {
    return 1.0;
  }
  if (finite < -1.0) {
    return -1.0;
  }
  return finite;
}

/**
 * Warrant operation `validate_worklet_frames(frames: U64) -> Result<U64, WebHostError>`.
 * Rejects `frames === 0` or `frames > MAX_BLOCK_FRAMES` (`65536`) with `LIMIT_EXCEEDED`.
 */
export function validateWorkletFrames(frames: number): number {
  if (typeof frames !== "number" || !Number.isSafeInteger(frames) || frames < 0) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `frames must be a non-negative safe integer, got ${safeFormatValue(frames)}`,
    );
  }
  if (frames === 0 || frames > MAX_BLOCK_FRAMES) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `worklet frames ${frames} must be in [1, ${MAX_BLOCK_FRAMES}]`,
    );
  }
  return frames;
}

/**
 * Warrant operation `validate_wav_bounce_params(sr: U64, secs: U64) -> Result<U64, WebHostError>`.
 * Enforces `8000 <= sr <= 192000`, `0 < secs <= 600`, and total samples `<= 16777216`.
 */
export function validateWavBounceParams(sampleRateHz: number, durationSeconds: number): number {
  if (typeof sampleRateHz !== "number" || !Number.isFinite(sampleRateHz)) {
    throw new WebHostError(
      "INVALID_FORMAT",
      `sampleRateHz must be finite, got ${safeFormatValue(sampleRateHz)}`,
    );
  }
  if (!Number.isSafeInteger(sampleRateHz)) {
    throw new WebHostError(
      "INVALID_FORMAT",
      `WAV sampleRateHz must be an integer, got ${sampleRateHz}`,
    );
  }
  if (sampleRateHz < MIN_SAMPLE_RATE_HZ || sampleRateHz > MAX_WAV_SAMPLE_RATE_HZ) {
    throw new WebHostError(
      "INVALID_FORMAT",
      `WAV sampleRateHz ${sampleRateHz} must be in [${MIN_SAMPLE_RATE_HZ}, ${MAX_WAV_SAMPLE_RATE_HZ}]`,
    );
  }
  if (typeof durationSeconds !== "number" || !Number.isFinite(durationSeconds)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `durationSeconds must be finite, got ${safeFormatValue(durationSeconds)}`,
    );
  }
  if (durationSeconds <= 0.0) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `durationSeconds must be > 0, got ${durationSeconds}`,
    );
  }
  if (durationSeconds > MAX_BOUNCE_SECONDS) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `durationSeconds ${durationSeconds} exceeds MAX_BOUNCE_SECONDS=${MAX_BOUNCE_SECONDS}`,
    );
  }
  const totalFrames = Math.round(sampleRateHz * durationSeconds);
  if (!Number.isSafeInteger(totalFrames) || totalFrames <= 0) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `computed WAV frame count is invalid: ${totalFrames}`,
    );
  }
  if (totalFrames > MAX_WAV_TOTAL_SAMPLES) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `WAV sample count ${totalFrames} exceeds MAX_WAV_TOTAL_SAMPLES=${MAX_WAV_TOTAL_SAMPLES}`,
    );
  }
  return totalFrames;
}

/**
 * Warrant operation `validate_project_bytes(byte_len: U64) -> Result<U64, WebHostError>`.
 * Rejects `byte_len < 2` or `byte_len > MAX_PROJECT_BYTES` (`4194304`) with `LIMIT_EXCEEDED`.
 */
export function validateProjectBytes(byteLen: number): number {
  if (typeof byteLen !== "number" || !Number.isSafeInteger(byteLen) || byteLen < 0) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `byteLen must be a non-negative safe integer, got ${safeFormatValue(byteLen)}`,
    );
  }
  if (byteLen < 2 || byteLen > MAX_PROJECT_BYTES) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `project byte length ${byteLen} must be in [2, ${MAX_PROJECT_BYTES}]`,
    );
  }
  return byteLen;
}

/**
 * Warrant operation `validate_json_depth(depth: U64) -> Result<U64, WebHostError>`.
 * Rejects `depth === 0` or `depth > MAX_JSON_DEPTH` (`32`) with `JSON_DEPTH`.
 */
export function validateJsonDepth(depth: number): number {
  if (typeof depth !== "number" || !Number.isSafeInteger(depth) || depth < 0) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `depth must be a non-negative safe integer, got ${safeFormatValue(depth)}`,
    );
  }
  if (depth === 0 || depth > MAX_JSON_DEPTH) {
    throw new WebHostError(
      "JSON_DEPTH",
      `JSON depth ${depth} must be in [1, ${MAX_JSON_DEPTH}]`,
    );
  }
  return depth;
}

/**
 * Warrant operation `validate_ident_byte(b: Nat | b <= 255) -> Result<Bool, WebHostError>`.
 * Matches `[0-9A-Za-z_-]` (`48..57 | 65..90 | 97..122 | 45 | 95`) without regexes.
 */
export function validateIdentByte(b: number): boolean {
  if (typeof b !== "number" || !Number.isSafeInteger(b) || b < 0 || b > 255) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `byte must be in [0, 255], got ${safeFormatValue(b)}`,
    );
  }
  return (
    (b >= 48 && b <= 57) ||
    (b >= 65 && b <= 90) ||
    (b >= 97 && b <= 122) ||
    b === 45 ||
    b === 95
  );
}

/** Validate a finite number in `[min, max]` before FTZ canonicalization. */
export function validateFiniteInRange(
  name: string,
  value: unknown,
  min: number,
  max: number,
): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be a finite number, got ${safeFormatValue(value)}`,
    );
  }
  if (value < min || value > max) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be in [${min}, ${max}], got ${value}`,
    );
  }
  return flushDenormal(value);
}

/** Validate a safe integer in `[min, max]`. */
export function validateSafeIntInRange(
  name: string,
  value: unknown,
  min: number,
  max: number,
): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be a safe integer, got ${safeFormatValue(value)}`,
    );
  }
  if (value < min || value > max) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be in [${min}, ${max}], got ${value}`,
    );
  }
  return value === 0 ? 0 : value;
}

/** Validate a boolean field. */
export function validateBoolean(name: string, value: unknown): boolean {
  if (typeof value !== "boolean") {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be a boolean, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validate session sample rate in `[8000, 384000]` Hz. */
export function validateSessionSampleRate(sampleRateHz: unknown): number {
  return validateFiniteInRange(
    "sampleRateHz",
    sampleRateHz,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
  );
}

/** Return `true` if `code` is a C0 (`0x00..=0x1F`), DEL (`0x7F`), or Unicode C1 (`0x80..=0x9F`) control code point. */
export function isControlCodeUnit(code: number): boolean {
  return code <= 0x1f || code === 0x7f || (code >= 0x80 && code <= 0x9f);
}

/** Return `true` if `text` contains any unpaired UTF-16 high or low surrogate code unit (`0xD800..=0xDFFF`). */
export function hasLoneSurrogate(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= text.length) {
        return true;
      }
      const next = text.charCodeAt(i + 1);
      if (next < 0xdc00 || next > 0xdfff) {
        return true;
      }
      i += 1;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
}

/** Check whether `text` contains any disallowed control characters (`0x00..=0x1F`, `0x7F`, `0x80..=0x9F`). */
export function hasControlChars(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    if (isControlCodeUnit(text.charCodeAt(i))) {
      return true;
    }
  }
  return false;
}

/** Check whether `text` contains path traversal sequences (`..`, `/`, `\`). */
function hasPathTraversal(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const ch = text.charCodeAt(i);
    if (ch === 0x2f || ch === 0x5c) {
      return true;
    }
    if (ch === 0x2e && i + 1 < text.length && text.charCodeAt(i + 1) === 0x2e) {
      return true;
    }
  }
  return false;
}

/**
 * Validate a track or clip identifier (`1..=128` UTF-8 bytes, no prototype keys,
 * no path traversal `..`/`/`/`\`, no lone UTF-16 surrogates, no C0/DEL/C1 control chars).
 */
export function validateIdentifier(name: string, value: unknown): string {
  if (typeof value !== "string") {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be a string, got ${safeFormatValue(value)}`,
    );
  }
  if (BANNED_KEYS.has(value)) {
    throw new WebHostError(
      "PROTOTYPE_KEY",
      `${name} cannot use reserved prototype key '${value}'`,
    );
  }
  if (hasLoneSurrogate(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} contains unpaired UTF-16 surrogate`,
    );
  }
  if (hasControlChars(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} contains forbidden control characters`,
    );
  }
  if (hasPathTraversal(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} contains forbidden path traversal characters`,
    );
  }
  const byteLen = utf8ByteLength(value);
  if (byteLen === 0) {
    throw new WebHostError("INVALID_PARAMETER", `${name} must not be empty`);
  }
  if (byteLen > MAX_ID_LEN) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `${name} UTF-8 byte length ${byteLen} exceeds MAX_ID_LEN=${MAX_ID_LEN}`,
    );
  }
  return value;
}

/**
 * Validate a display label (`1..=128` UTF-8 bytes, no lone UTF-16 surrogates,
 * no C0/DEL/C1 control chars, no prototype keys).
 */
export function validateDisplayName(name: string, value: unknown): string {
  if (typeof value !== "string") {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} must be a string, got ${safeFormatValue(value)}`,
    );
  }
  if (BANNED_KEYS.has(value)) {
    throw new WebHostError(
      "PROTOTYPE_KEY",
      `${name} cannot use reserved prototype key '${value}'`,
    );
  }
  if (hasLoneSurrogate(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} contains unpaired UTF-16 surrogate`,
    );
  }
  if (hasControlChars(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `${name} contains forbidden control characters`,
    );
  }
  const byteLen = utf8ByteLength(value);
  if (byteLen === 0) {
    throw new WebHostError("INVALID_PARAMETER", `${name} must not be empty`);
  }
  if (byteLen > MAX_ID_LEN) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `${name} UTF-8 byte length ${byteLen} exceeds MAX_ID_LEN=${MAX_ID_LEN}`,
    );
  }
  return value;
}

/**
 * Validate a percussion *Bol* pattern string (`<= 1024` UTF-8 bytes, no lone surrogates,
 * no C0/DEL/C1 control chars).
 */
export function validateBolString(value: unknown): string {
  if (typeof value !== "string") {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `bols must be a string, got ${safeFormatValue(value)}`,
    );
  }
  if (hasLoneSurrogate(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      "bols contains unpaired UTF-16 surrogate",
    );
  }
  if (hasControlChars(value)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      "bols contains forbidden control characters",
    );
  }
  const byteLen = utf8ByteLength(value);
  if (byteLen > MAX_BOL_STRING_BYTES) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `bols byte length ${byteLen} exceeds MAX_BOL_STRING_BYTES=${MAX_BOL_STRING_BYTES}`,
    );
  }
  return value;
}

const TYPED_ARRAY_TAG_GETTER = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag,
)?.get;

function isGenuineFloat64Array(buf: unknown): buf is Float64Array {
  if (!(ArrayBuffer.isView(buf) && buf instanceof Float64Array)) {
    return false;
  }
  return TYPED_ARRAY_TAG_GETTER === undefined || TYPED_ARRAY_TAG_GETTER.call(buf) === "Float64Array";
}

function isGenuineFloat32Array(buf: unknown): buf is Float32Array {
  if (!(ArrayBuffer.isView(buf) && buf instanceof Float32Array)) {
    return false;
  }
  return TYPED_ARRAY_TAG_GETTER === undefined || TYPED_ARRAY_TAG_GETTER.call(buf) === "Float32Array";
}

function viewsAlias(a: ArrayBufferView, b: ArrayBufferView): boolean {
  if (a.buffer !== b.buffer) {
    return false;
  }
  const aStart = a.byteOffset;
  const aEnd = aStart + a.byteLength;
  const bStart = b.byteOffset;
  const bEnd = bStart + b.byteLength;
  return aStart < bEnd && bStart < aEnd;
}

/**
 * Validate a stereo `Float64Array` buffer pair for `renderBlock(left, right)`.
 * Rejects non-Float64Array, mismatched lengths, aliasing/overlapping slices, and
 * lengths outside `[1, MAX_BLOCK_FRAMES]`.
 */
export function validateStereoRenderBuffers(left: unknown, right: unknown): number {
  if (!isGenuineFloat64Array(left)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `left must be a Float64Array, got ${safeFormatValue(left)}`,
    );
  }
  if (!isGenuineFloat64Array(right)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `right must be a Float64Array, got ${safeFormatValue(right)}`,
    );
  }
  if (left.length !== right.length) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `left.length (${left.length}) must equal right.length (${right.length})`,
    );
  }
  const frames = validateWorkletFrames(left.length);
  if (viewsAlias(left, right)) {
    throw new WebHostError("INVALID_PARAMETER", "left and right buffers must not alias");
  }
  return frames;
}

/**
 * Validate a stereo `Float32Array` buffer pair for `AudioWorklet` host output.
 */
export function validateStereoFloat32Buffers(left: unknown, right: unknown): number {
  if (!isGenuineFloat32Array(left)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `left Float32Array is invalid: ${safeFormatValue(left)}`,
    );
  }
  if (!isGenuineFloat32Array(right)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `right Float32Array is invalid: ${safeFormatValue(right)}`,
    );
  }
  if (left.length !== right.length) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `left.length (${left.length}) must equal right.length (${right.length})`,
    );
  }
  const frames = validateWorkletFrames(left.length);
  if (viewsAlias(left, right)) {
    throw new WebHostError("INVALID_PARAMETER", "left and right worklet buffers must not alias");
  }
  return frames;
}
