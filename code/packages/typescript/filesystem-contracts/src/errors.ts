/**
 * CWE-209-safe Result and numbered error definitions for the `filesystem` contract
 * (`code/specs/contracts/filesystem/filesystem.warrant`, VER37 §4.3 / VER39).
 *
 * Every error is constructed solely from its append-only numeric code (`1..10`).
 * No constructor accepts caller-supplied paths, filenames, byte lengths, or raw
 * messages, making sensitive-input leakage through error text impossible by
 * construction (CWE-209).
 */

/** Explicit discriminated union representing a typed contract outcome. */
export type Result<T, E> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: E };

/** Wrap a value in a frozen successful `Result`. */
export function ok<T>(value: T): Result<T, never> {
  return Object.freeze({ ok: true as const, value });
}

/** Wrap an error in a frozen failed `Result`. */
export function err<E>(error: E): Result<never, E> {
  return Object.freeze({ ok: false as const, error });
}

/** Append-only numeric error codes declared in `filesystem.warrant`. */
export const FileSystemErrorCode = Object.freeze({
  NOT_FOUND: 1,
  ALREADY_EXISTS: 2,
  NOT_A_DIRECTORY: 3,
  IS_A_DIRECTORY: 4,
  NOT_EMPTY: 5,
  INVALID_PATH: 6,
  INVALID_LIMITS: 7,
  FILE_TOO_LARGE: 8,
  QUOTA_EXCEEDED: 9,
  ENTRY_LIMIT_EXCEEDED: 10,
} as const);

/** Numeric union of valid `FileSystemError` codes. */
export type FileSystemErrorCodeValue =
  (typeof FileSystemErrorCode)[keyof typeof FileSystemErrorCode];

/** Symbolic union of valid `FileSystemError` names. */
export type FileSystemErrorName = keyof typeof FileSystemErrorCode;

/** Frozen error record returned by every `FileSystem` and `FileSystemFactory` operation. */
export interface FileSystemError {
  readonly kind: "FileSystemError";
  readonly code: FileSystemErrorCodeValue;
  readonly name: FileSystemErrorName;
  readonly message: string;
}

const FIXED_ERROR_TABLE: Readonly<
  Record<FileSystemErrorCodeValue, { readonly name: FileSystemErrorName; readonly message: string }>
> = Object.freeze({
  1: Object.freeze({
    name: "NOT_FOUND",
    message: "FS-001: target entry or parent directory does not exist",
  }),
  2: Object.freeze({
    name: "ALREADY_EXISTS",
    message: "FS-002: target entry already exists",
  }),
  3: Object.freeze({
    name: "NOT_A_DIRECTORY",
    message: "FS-003: path component or directory target is not a directory",
  }),
  4: Object.freeze({
    name: "IS_A_DIRECTORY",
    message: "FS-004: file operation target is a directory",
  }),
  5: Object.freeze({
    name: "NOT_EMPTY",
    message: "FS-005: directory target is not empty",
  }),
  6: Object.freeze({
    name: "INVALID_PATH",
    message: "FS-006: path failed PortablePath or EntryName refinement guard",
  }),
  7: Object.freeze({
    name: "INVALID_LIMITS",
    message: "FS-007: capacity limits failed QuotaBytes or QuotaEntries refinement guard",
  }),
  8: Object.freeze({
    name: "FILE_TOO_LARGE",
    message: "FS-008: payload exceeds max_file_bytes limit",
  }),
  9: Object.freeze({
    name: "QUOTA_EXCEEDED",
    message: "FS-009: operation would exceed max_total_bytes quota",
  }),
  10: Object.freeze({
    name: "ENTRY_LIMIT_EXCEEDED",
    message: "FS-010: operation would exceed max_entries limit",
  }),
});

const PREBUILT_ERRORS: Readonly<Record<FileSystemErrorCodeValue, FileSystemError>> = Object.freeze({
  1: Object.freeze({ kind: "FileSystemError", code: 1, ...FIXED_ERROR_TABLE[1] }),
  2: Object.freeze({ kind: "FileSystemError", code: 2, ...FIXED_ERROR_TABLE[2] }),
  3: Object.freeze({ kind: "FileSystemError", code: 3, ...FIXED_ERROR_TABLE[3] }),
  4: Object.freeze({ kind: "FileSystemError", code: 4, ...FIXED_ERROR_TABLE[4] }),
  5: Object.freeze({ kind: "FileSystemError", code: 5, ...FIXED_ERROR_TABLE[5] }),
  6: Object.freeze({ kind: "FileSystemError", code: 6, ...FIXED_ERROR_TABLE[6] }),
  7: Object.freeze({ kind: "FileSystemError", code: 7, ...FIXED_ERROR_TABLE[7] }),
  8: Object.freeze({ kind: "FileSystemError", code: 8, ...FIXED_ERROR_TABLE[8] }),
  9: Object.freeze({ kind: "FileSystemError", code: 9, ...FIXED_ERROR_TABLE[9] }),
  10: Object.freeze({ kind: "FileSystemError", code: 10, ...FIXED_ERROR_TABLE[10] }),
});

/** Return the canonical frozen `FileSystemError` for `code`. */
export function makeFileSystemError(code: FileSystemErrorCodeValue): FileSystemError {
  return PREBUILT_ERRORS[code];
}

/** Runtime type guard for `FileSystemError`. */
export function isFileSystemError(value: unknown): value is FileSystemError {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (candidate["kind"] !== "FileSystemError") return false;
  const code = candidate["code"];
  if (typeof code !== "number" || !Number.isInteger(code) || code < 1 || code > 10) {
    return false;
  }
  const canonical = PREBUILT_ERRORS[code as FileSystemErrorCodeValue];
  return (
    candidate["name"] === canonical.name &&
    candidate["message"] === canonical.message
  );
}
