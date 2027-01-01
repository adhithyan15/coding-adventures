/**
 * Twig-style branded refinement types and runtime boundary validators generated
 * from `filesystem.warrant` (`VER37` §3.4 / `VER39`).
 *
 * Closures enforced at the refinement boundary:
 *   - CWE-22  (Path Traversal): rejects `.`, `..`, relative paths, trailing `/`,
 *             and empty segments (`//`).
 *   - CWE-176 (Special/Null Elements): rejects NUL (`\u0000`), `\`, and unpaired
 *             UTF-16 surrogates.
 *   - CWE-400 (Resource Exhaustion): caps `EntryName` at 255 UTF-8 bytes,
 *             `PortablePath` at 1,024 UTF-8 bytes, `QuotaBytes` at 16 MiB, and
 *             `QuotaEntries` at 4,096 entries.
 *   - CWE-1321 (Prototype Pollution / Protocol Hijack, `W3705`): rejects
 *             `__proto__`, `constructor`, `prototype`, `toString`, `valueOf`,
 *             and `then` as entry names or path segments.
 */

import {
  type FileSystemError,
  FileSystemErrorCode,
  type Result,
  err,
  makeFileSystemError,
  ok,
} from "./errors.js";
import { utf8ByteLength } from "./sha256.js";

declare const ENTRY_NAME_BRAND: unique symbol;
declare const PORTABLE_PATH_BRAND: unique symbol;
declare const QUOTA_BYTES_BRAND: unique symbol;
declare const QUOTA_ENTRIES_BRAND: unique symbol;

/** Branded single path segment (`1..255` UTF-8 bytes, no `/`, `\`, NUL, `.`, `..`, or JS protocol names). */
export type EntryName = string & { readonly [ENTRY_NAME_BRAND]: "EntryName" };

/** Branded canonical absolute portable path (`1..1024` UTF-8 bytes, `"/"` or `"/seg1/seg2..."`). */
export type PortablePath = string & { readonly [PORTABLE_PATH_BRAND]: "PortablePath" };

/** Branded byte quota (`0 <= n <= 16_777_216`). */
export type QuotaBytes = number & { readonly [QUOTA_BYTES_BRAND]: "QuotaBytes" };

/** Branded entry-count quota (`1 <= n <= 4_096`). */
export type QuotaEntries = number & { readonly [QUOTA_ENTRIES_BRAND]: "QuotaEntries" };

/** Maximum UTF-8 byte length of a single `EntryName`. */
export const MAX_ENTRY_NAME_BYTES = 255;

/** Maximum UTF-8 byte length of a `PortablePath`. */
export const MAX_PORTABLE_PATH_BYTES = 1024;

/** Maximum byte budget (`16 MiB`). */
export const MAX_QUOTA_BYTES = 16_777_216;

/** Maximum directory+file entry count (`4,096`). */
export const MAX_QUOTA_ENTRIES = 4_096;

const FORBIDDEN_PROTOCOL_NAMES: ReadonlySet<string> = new Set([
  ".",
  "..",
  "__proto__",
  "constructor",
  "prototype",
  "toString",
  "valueOf",
  "then",
]);

/** Frozen capacity-limit record passed to `FileSystemFactory.create`. */
export interface Limits {
  readonly max_file_bytes: QuotaBytes;
  readonly max_total_bytes: QuotaBytes;
  readonly max_entries: QuotaEntries;
}

/** Input shape accepted by `validateLimits` before branding. */
export interface RawLimits {
  readonly max_file_bytes: number;
  readonly max_total_bytes: number;
  readonly max_entries: number;
}

/** Runtime refinement predicate for `EntryName`. */
export function isEntryName(value: unknown): value is EntryName {
  if (typeof value !== "string") return false;
  if (FORBIDDEN_PROTOCOL_NAMES.has(value)) return false;
  if (value.includes("/") || value.includes("\\") || value.includes("\u0000")) {
    return false;
  }
  const byteLen = utf8ByteLength(value);
  return byteLen >= 1 && byteLen <= MAX_ENTRY_NAME_BYTES;
}

/** Validate and brand an `EntryName`, returning `INVALID_PATH` on failure. */
export function parseEntryName(value: unknown): Result<EntryName, FileSystemError> {
  if (!isEntryName(value)) {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
  }
  return ok(value);
}

/** Runtime refinement predicate for `PortablePath`. */
export function isPortablePath(value: unknown): value is PortablePath {
  if (typeof value !== "string") return false;
  const byteLen = utf8ByteLength(value);
  if (byteLen < 1 || byteLen > MAX_PORTABLE_PATH_BYTES) return false;
  if (!value.startsWith("/")) return false;
  if (value === "/") return true;
  if (value.endsWith("/")) return false;
  const segments = value.slice(1).split("/");
  for (const seg of segments) {
    if (!isEntryName(seg)) return false;
  }
  return true;
}

/** Validate and brand a `PortablePath`, returning `INVALID_PATH` on failure. */
export function parsePortablePath(value: unknown): Result<PortablePath, FileSystemError> {
  if (!isPortablePath(value)) {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
  }
  return ok(value);
}

/** Runtime refinement predicate for `QuotaBytes` (`0..=16_777_216`). */
export function isQuotaBytes(value: unknown): value is QuotaBytes {
  return (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= MAX_QUOTA_BYTES
  );
}

/** Runtime refinement predicate for `QuotaEntries` (`1..=4_096`). */
export function isQuotaEntries(value: unknown): value is QuotaEntries {
  return (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 1 &&
    value <= MAX_QUOTA_ENTRIES
  );
}

/** Validate and freeze a `Limits` record, enforcing `max_file_bytes <= max_total_bytes`. */
export function validateLimits(raw: unknown): Result<Limits, FileSystemError> {
  if (typeof raw !== "object" || raw === null) {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_LIMITS));
  }
  const rec = raw as Record<string, unknown>;
  const maxFile = rec["max_file_bytes"];
  const maxTotal = rec["max_total_bytes"];
  const maxEntries = rec["max_entries"];
  if (!isQuotaBytes(maxFile) || !isQuotaBytes(maxTotal) || !isQuotaEntries(maxEntries)) {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_LIMITS));
  }
  if (maxFile > maxTotal) {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_LIMITS));
  }
  return ok(
    Object.freeze({
      max_file_bytes: maxFile,
      max_total_bytes: maxTotal,
      max_entries: maxEntries,
    }),
  );
}
