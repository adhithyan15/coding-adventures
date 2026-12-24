/**
 * Strict canonical relative path containment (`CWE-22`) for `AUD10`.
 *
 * Pure string validation with zero filesystem access (`capabilities: []`):
 * - Rejects empty paths and paths exceeding `MAX_PATH_BYTES` (512),
 *   `MAX_PATH_SEGMENTS` (32), or `MAX_SEGMENT_BYTES` (128).
 * - Rejects `.`, `..`, leading/trailing `/`, `//`, and any `\` (UNC paths).
 * - Rejects `:` anywhere (Windows drive prefixes & NTFS Alternate Data Streams).
 * - Rejects `*`, `?`, `"`, `<`, `>`, `|`, NUL, control chars, unpaired
 *   surrogates, and Unicode BIDI/format spoofing characters (**CWE-451**).
 * - Rejects leading/trailing spaces, trailing `.`, non-space whitespace, and
 *   Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`,
 *   `CONOUT$``, `CLOCK$`, `COM1..9`, `LPT1..9`, and superscript `COM¹..³` /
 *   `LPT¹..³`) bare or with any extension.
 * - Rejects symlink/junction/hardlink/reparse/device metadata markers.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  BundleError,
  MAX_PATH_BYTES,
  MAX_PATH_SEGMENTS,
  MAX_SEGMENT_BYTES,
  isForbiddenCodePoint,
  safeFormatValue,
  validateStrUtf8Bounded,
} from "./error.js";

const WINDOWS_INVALID_CHARS = new Set<string>([
  "*",
  "?",
  '"',
  "<",
  ">",
  "|",
]);

const WINDOWS_RESERVED_DEVICES = new Set<string>([
  "CON",
  "PRN",
  "AUX",
  "NUL",
  "CONIN$",
  "CONOUT$",
  "CLOCK$",
  "COM1",
  "COM2",
  "COM3",
  "COM4",
  "COM5",
  "COM6",
  "COM7",
  "COM8",
  "COM9",
  "COM\u00B9",
  "COM\u00B2",
  "COM\u00B3",
  "LPT1",
  "LPT2",
  "LPT3",
  "LPT4",
  "LPT5",
  "LPT6",
  "LPT7",
  "LPT8",
  "LPT9",
  "LPT\u00B9",
  "LPT\u00B2",
  "LPT\u00B3",
]);

const FORBIDDEN_ENTRY_KINDS = new Set<string>([
  "symlink",
  "junction",
  "hardlink",
  "reparse",
  "device",
  "fifo",
  "socket",
]);

const utf8Encoder = new TextEncoder();

function asciiUpper(s: string): string {
  let out = "";
  for (let i = 0; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (code >= 0x61 && code <= 0x7a) {
      out += String.fromCharCode(code - 32);
    } else {
      out += s[i];
    }
  }
  return out;
}

function asciiLower(s: string): string {
  let out = "";
  for (let i = 0; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (code >= 0x41 && code <= 0x5a) {
      out += String.fromCharCode(code + 32);
    } else {
      out += s[i];
    }
  }
  return out;
}

function rstripSpaceAndDot(s: string): string {
  let end = s.length;
  while (end > 0) {
    const ch = s[end - 1];
    if (ch === " " || ch === ".") {
      end--;
    } else {
      break;
    }
  }
  return s.slice(0, end);
}

function isNonSpaceWhitespace(code: number): boolean {
  if (code === 0x20) return false;
  if (code >= 0x09 && code <= 0x0d) return true;
  return (
    code === 0x0085 ||
    code === 0x00a0 ||
    code === 0x1680 ||
    (code >= 0x2000 && code <= 0x200a) ||
    code === 0x2028 ||
    code === 0x2029 ||
    code === 0x202f ||
    code === 0x205f ||
    code === 0x3000
  );
}

/**
 * Return `true` if `segment` matches a Windows reserved device name (bare or
 * with any extension, e.g. `CON`, `con.wav`, `NUL.tar.gz`, `COM¹.wav`).
 */
export function isWindowsReservedDeviceName(segment: string): boolean {
  if (typeof segment !== "string") {
    throw BundleError.invalidInput(
      "segment",
      `expected string, got ${safeFormatValue(segment)}`,
    );
  }
  const trimmed = rstripSpaceAndDot(segment);
  const dot = trimmed.indexOf(".");
  const rawStem = dot < 0 ? trimmed : trimmed.slice(0, dot);
  const stem = rstripSpaceAndDot(rawStem);
  return WINDOWS_RESERVED_DEVICES.has(asciiUpper(stem));
}

/**
 * Reject symlink, junction, hardlink, reparse, or device metadata markers (**CWE-22**).
 */
export function validateNonSymlinkMetadata(
  entryKind: unknown,
  isSymlink: unknown = undefined,
  hasSymlinkTarget: unknown = false,
): void {
  if (typeof entryKind !== "string") {
    throw BundleError.invalidInput(
      "entry_kind",
      `expected string, got ${safeFormatValue(entryKind)}`,
    );
  }
  if (
    isSymlink !== undefined &&
    isSymlink !== null &&
    typeof isSymlink !== "boolean"
  ) {
    throw BundleError.invalidInput(
      "is_symlink",
      `expected boolean or undefined, got ${safeFormatValue(isSymlink)}`,
    );
  }
  if (typeof hasSymlinkTarget !== "boolean") {
    throw BundleError.invalidInput(
      "has_symlink_target",
      `expected boolean, got ${safeFormatValue(hasSymlinkTarget)}`,
    );
  }
  if (isSymlink === true || hasSymlinkTarget) {
    throw BundleError.pathViolation(
      "symlink/junction metadata is forbidden in project bundle",
    );
  }
  if (FORBIDDEN_ENTRY_KINDS.has(asciiLower(entryKind))) {
    throw BundleError.pathViolation(
      "non-regular entry kind (symlink/junction/device) is forbidden",
    );
  }
}

function validateRawRelativePath(raw: unknown, budget?: WorkBudget): string {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  if (typeof raw !== "string") {
    throw BundleError.invalidInput(
      "rel_path",
      `expected string, got ${safeFormatValue(raw)}`,
    );
  }
  if (raw.length === 0) {
    throw BundleError.pathViolation("path must not be empty");
  }
  let encoded: Uint8Array;
  try {
    encoded = validateStrUtf8Bounded(
      "rel_path",
      raw,
      MAX_PATH_BYTES,
      "MAX_PATH_BYTES",
    );
  } catch (err) {
    if (err instanceof BundleError && err.kind === "InvalidInput") {
      throw BundleError.pathViolation(err.message);
    }
    throw err;
  }

  const scanWork = Math.max(1, Math.ceil(encoded.byteLength / 8));
  b.chargeBoth(scanWork, encoded.byteLength);

  if (raw.startsWith("/") || raw.endsWith("/")) {
    throw BundleError.pathViolation("leading or trailing '/' is forbidden");
  }

  for (let i = 0; i < raw.length; i++) {
    const code = raw.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      i++;
      continue;
    }
    if (code === 0 || isForbiddenCodePoint(code)) {
      throw BundleError.pathViolation(
        "NUL, control, or Unicode BIDI/format character is forbidden",
      );
    }
    const ch = raw[i];
    if (ch === "\\") {
      throw BundleError.pathViolation(
        "backslash '\\' and UNC paths are forbidden",
      );
    }
    if (ch === ":") {
      throw BundleError.pathViolation(
        "colon ':' (Windows drive prefix or NTFS ADS) is forbidden",
      );
    }
    if (WINDOWS_INVALID_CHARS.has(ch)) {
      throw BundleError.pathViolation(
        "Windows reserved filename character is forbidden",
      );
    }
  }

  let segCount = 0;
  let pos = 0;
  const n = raw.length;
  while (pos <= n) {
    const slash = raw.indexOf("/", pos);
    const segEnd = slash < 0 ? n : slash;
    const seg = raw.slice(pos, segEnd);
    segCount++;
    if (segCount > MAX_PATH_SEGMENTS) {
      throw BundleError.limitExceeded(
        "MAX_PATH_SEGMENTS",
        segCount,
        MAX_PATH_SEGMENTS,
      );
    }
    if (seg.length === 0) {
      throw BundleError.pathViolation("empty path segment ('//') is forbidden");
    }
    const segBytes = utf8Encoder.encode(seg).byteLength;
    if (segBytes > MAX_SEGMENT_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_SEGMENT_BYTES",
        segBytes,
        MAX_SEGMENT_BYTES,
      );
    }
    if (seg === "." || seg === "..") {
      throw BundleError.pathViolation(
        "'.' and '..' traversal segments are forbidden",
      );
    }
    if (seg.startsWith(" ") || seg.endsWith(" ") || seg.endsWith(".")) {
      throw BundleError.pathViolation(
        "leading/trailing space or trailing dot in segment is forbidden",
      );
    }
    for (let j = 0; j < seg.length; j++) {
      if (isNonSpaceWhitespace(seg.charCodeAt(j))) {
        throw BundleError.pathViolation(
          "non-ASCII or non-space whitespace in path segment is forbidden",
        );
      }
    }
    if (isWindowsReservedDeviceName(seg)) {
      throw BundleError.pathViolation(
        "Windows reserved device name is forbidden",
      );
    }
    if (slash < 0) {
      break;
    }
    pos = slash + 1;
  }

  return raw;
}

const validRelPaths = new WeakSet<CanonicalRelPath>();

/** Validated canonical relative POSIX-style bundle path (`a/b/c.wav`). */
export class CanonicalRelPath {
  readonly path: string;

  constructor(path: string) {
    const validated = validateRawRelativePath(path);
    this.path = validated;
    validRelPaths.add(this);
    Object.freeze(this);
  }

  /** Validate and construct a `CanonicalRelPath` under `budget`. */
  static parse(raw: string, budget?: WorkBudget): CanonicalRelPath {
    return validateRelativePath(raw, budget);
  }

  /** Return the validated canonical relative path string. */
  asStr(): string {
    return this.path;
  }

  /** Return a frozen list of `/` path segments. */
  segments(): readonly string[] {
    return Object.freeze(this.path.split("/"));
  }

  /** Return the validated canonical relative path string. */
  toString(): string {
    return this.path;
  }
}

/** Validate `value` is a genuine `CanonicalRelPath` via `WeakSet` brand. */
export function assertCanonicalRelPath(value: unknown): CanonicalRelPath {
  if (!(value instanceof CanonicalRelPath) || !validRelPaths.has(value)) {
    throw BundleError.invalidInput(
      "rel_path",
      `expected CanonicalRelPath, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Validate a strict canonical relative bundle path (**CWE-22**). */
export function validateRelativePath(
  raw: string,
  budget?: WorkBudget,
): CanonicalRelPath {
  const validated = validateRawRelativePath(raw, budget);
  return new CanonicalRelPath(validated);
}
