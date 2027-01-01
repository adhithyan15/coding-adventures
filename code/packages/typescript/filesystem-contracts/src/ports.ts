/**
 * Full ports (`FileSystem`, `FileSystemFactory`), capability-projected partial
 * interface views (`FileSystemReadView`, `FileSystemWriteSeedView`,
 * `FileSystemSeedView`), and runtime-sealed null-prototype attenuators
 * (`VER37` §4 + `VER39` §2.3 `W3905`).
 *
 * Security & Hyrum's Law properties of every projected view facade:
 *   1. Created via `Object.create(null)` and sealed with `Object.freeze(...)`:
 *      `Object.getPrototypeOf(view) === null`, `Object.isFrozen(view) === true`.
 *   2. Ungranted operations are completely absent (`undefined`) both on the
 *      static TypeScript view type and at runtime (`Object.keys(view)` holds
 *      only the declared `ops`), so a caller holding `FileSystemReadView`
 *      cannot invoke or discover `writeFile`, `makeDir`, `removeFile`, or `stat`.
 *   3. Every projected operation re-validates refinement boundaries on entry and
 *      defensively copies inputs/outputs (`promise result: fresh`,
 *      `promise input data: copied_at_call`).
 */

import {
  type FileSystemError,
  FileSystemErrorCode,
  type Result,
  err,
  makeFileSystemError,
  ok,
} from "./errors.js";
import {
  MAX_QUOTA_BYTES,
  type EntryName,
  type Limits,
  type QuotaBytes,
  type RawLimits,
  isQuotaBytes,
  parsePortablePath,
  validateLimits,
} from "./refinements.js";

/** Variant `EntryKind = file | directory`. */
export type EntryKind = "file" | "directory";

/** Frozen `EntryStat` record returned by `FileSystem.stat`. */
export interface EntryStat {
  readonly kind: EntryKind;
  readonly size: QuotaBytes;
}

const typedArrayPrototype = Object.getPrototypeOf(Uint8Array.prototype) as object;
const byteArrayTag = Object.getOwnPropertyDescriptor(typedArrayPrototype, Symbol.toStringTag)!.get!;
const byteArrayLength = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteLength")!.get!;
const byteArrayBuffer = Object.getOwnPropertyDescriptor(typedArrayPrototype, "buffer")!.get!;
const byteArrayOffset = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteOffset")!.get!;

/**
 * Copy at most the allowed file bytes using intrinsic typed-array metadata.
 * An explicit-length view keeps the copy bounded even if a shared buffer grows.
 */
export function snapshotFileBytes(
  data: unknown,
  maxFileBytes: number = MAX_QUOTA_BYTES,
): Result<Uint8Array, FileSystemError> {
  if (!isQuotaBytes(maxFileBytes)) {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_LIMITS));
  }
  if (byteArrayTag.call(data) !== "Uint8Array") {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
  }
  const byteLength = byteArrayLength.call(data) as number;
  if (byteLength > maxFileBytes) {
    return err(makeFileSystemError(FileSystemErrorCode.FILE_TOO_LARGE));
  }
  try {
    // Native iteration validates the source without consulting subclass hooks.
    // In particular an out-of-bounds view can otherwise report a zero length.
    Uint8Array.prototype.values.call(data);
    const view = new Uint8Array(
      byteArrayBuffer.call(data) as ArrayBufferLike,
      byteArrayOffset.call(data) as number,
      byteLength,
    );
    return ok(new Uint8Array(view));
  } catch {
    return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
  }
}

/**
 * Full `FileSystem` port declared in `filesystem.warrant`.
 *
 * Note: string parameters are accepted at the TypeScript boundary and validated
 * against `PortablePath` before execution so untrusted callers cannot bypass
 * refinement checks via `as unknown as PortablePath` casts.
 */
export interface FileSystem {
  readFile(path: string): Promise<Result<Uint8Array, FileSystemError>>;
  writeFile(path: string, data: Uint8Array): Promise<Result< undefined, FileSystemError>>;
  readDir(path: string): Promise<Result<readonly EntryName[], FileSystemError>>;
  makeDir(path: string): Promise<Result<undefined, FileSystemError>>;
  removeFile(path: string): Promise<Result<undefined, FileSystemError>>;
  stat(path: string): Promise<Result<EntryStat, FileSystemError>>;
}

/** Factory port `FileSystemFactory` (`VER37` D4, R7). */
export interface FileSystemFactory {
  create(limits: RawLimits | Limits): Result<FileSystem, FileSystemError>;
}

// ---------------------------------------------------------------------------
// Capability-Projected Partial Interface Views (VER39 §2.3 W3905)
// ---------------------------------------------------------------------------

/**
 * Narrowed read-only partial view projected from `note-index/warrant.capabilities`:
 * `ops: readDir, readFile`.
 *
 * `writeFile`, `makeDir`, `removeFile`, and `stat` do not exist on this type.
 */
export interface FileSystemReadView {
  readDir(path: string): Promise<Result<readonly EntryName[], FileSystemError>>;
  readFile(path: string): Promise<Result<Uint8Array, FileSystemError>>;
}

/**
 * Narrowed write-seeding partial view projected from
 * `note-index-composition/warrant.capabilities`: `ops: makeDir, writeFile`.
 */
export interface FileSystemWriteSeedView {
  makeDir(path: string): Promise<Result<undefined, FileSystemError>>;
  writeFile(path: string, data: Uint8Array): Promise<Result<undefined, FileSystemError>>;
}

/**
 * Narrowed factory partial view projected from
 * `note-index-composition/warrant.capabilities`: `ops: create`.
 */
export interface FileSystemSeedView {
  create(limits: RawLimits | Limits): Result<FileSystem, FileSystemError>;
}

/** Canonical null-prototype map of contract port names to their valid operation sets. */
export const FILESYSTEM_CONTRACT_PORTS: Readonly<Record<string, ReadonlySet<string>>> =
  Object.freeze(
    Object.assign(Object.create(null) as Record<string, ReadonlySet<string>>, {
      FileSystem: new Set(["readFile", "writeFile", "readDir", "makeDir", "removeFile", "stat"]),
      FileSystemFactory: new Set(["create"]),
    }),
  );

/**
 * Attenuate a full `FileSystem` handle into a runtime-frozen, null-prototype
 * `FileSystemReadView` exposing **only** `readDir` and `readFile`.
 */
export function attenuateToReadView(full: FileSystem): FileSystemReadView {
  const facade = Object.create(null) as {
    readDir: FileSystemReadView["readDir"];
    readFile: FileSystemReadView["readFile"];
  };

  facade.readDir = async (path: string): Promise<Result<readonly EntryName[], FileSystemError>> => {
    const checked = parsePortablePath(path);
    if (!checked.ok) return checked;
    const res = await full.readDir(checked.value);
    if (!res.ok) return res;
    return ok(Object.freeze([...res.value]));
  };

  facade.readFile = async (path: string): Promise<Result<Uint8Array, FileSystemError>> => {
    const checked = parsePortablePath(path);
    if (!checked.ok) return checked;
    const res = await full.readFile(checked.value);
    if (!res.ok) return res;
    return ok(new Uint8Array(res.value));
  };

  return Object.freeze(facade);
}

/**
 * Attenuate a full `FileSystem` handle into a runtime-frozen, null-prototype
 * `FileSystemWriteSeedView` exposing **only** `makeDir` and `writeFile`.
 */
export function attenuateToWriteSeedView(
  full: FileSystem,
  maxFileBytes: number = MAX_QUOTA_BYTES,
): FileSystemWriteSeedView {
  const facade = Object.create(null) as {
    makeDir: FileSystemWriteSeedView["makeDir"];
    writeFile: FileSystemWriteSeedView["writeFile"];
  };

  facade.makeDir = async (path: string): Promise<Result<undefined, FileSystemError>> => {
    const checked = parsePortablePath(path);
    if (!checked.ok) return checked;
    return full.makeDir(checked.value);
  };

  facade.writeFile = async (
    path: string,
    data: Uint8Array,
  ): Promise<Result<undefined, FileSystemError>> => {
    const checked = parsePortablePath(path);
    if (!checked.ok) return checked;
    const snapshot = snapshotFileBytes(data, maxFileBytes);
    if (!snapshot.ok) return snapshot;
    return full.writeFile(checked.value, snapshot.value);
  };

  return Object.freeze(facade);
}

/**
 * Attenuate a `FileSystemFactory` handle into a runtime-frozen, null-prototype
 * `FileSystemSeedView` exposing **only** `create`.
 */
export function attenuateToSeedView(factory: FileSystemFactory): FileSystemSeedView {
  const facade = Object.create(null) as {
    create: FileSystemSeedView["create"];
  };

  facade.create = (limits: RawLimits | Limits): Result<FileSystem, FileSystemError> => {
    const checked = validateLimits(limits);
    if (!checked.ok) return checked;
    return factory.create(checked.value);
  };

  return Object.freeze(facade);
}
