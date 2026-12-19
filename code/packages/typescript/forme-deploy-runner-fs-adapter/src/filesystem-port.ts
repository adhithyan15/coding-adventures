/**
 * filesystem-port.ts -- the narrow filesystem contract the publisher consumes
 * =========================================================================
 *
 * Atomic publication needs a small, very specific set of filesystem powers:
 * look at a path WITHOUT following links, canonicalise a path, enumerate a
 * directory, create private directories and exclusive files, rename, and
 * delete trees the publisher itself created. It does NOT need globbing,
 * recursive copy, chmod, watching, or arbitrary reads and writes. This file
 * names exactly those powers and nothing else.
 *
 * Why an interface at all?
 * ------------------------
 * CLAUDE.md rules 16-19 say reusable code must receive host services through
 * narrow, consumer-shaped interfaces. That buys three things here:
 *
 *   1. Authority is explicit. A caller that hands this library a port that can
 *      only touch `/srv/site` has granted exactly that and no more.
 *   2. Tests can inject faults (EBUSY on a rename, a directory swapped between
 *      two stat calls) by WRAPPING a port instead of monkey-patching
 *      `node:fs/promises`.
 *   3. Other backends (an in-memory tree, a virtual disk, a remote store)
 *      can be dropped in without native paths or file descriptors leaking
 *      through the contract.
 *
 * The real `node:fs` binding lives in `node-fs-port.ts`, a separate boundary
 * module that library code never imports.
 *
 * INTERIM BRIDGE -- generation gap (CLAUDE.md rule 17)
 * -----------------------------------------------------
 * The intended end state is a port AUTO-GENERATED from
 * `required_capabilities.json` (VER00 §6/§8.6.4, D21 capability cage, TypeScript
 * lane spec D21a) with a simulated host plus generated failure and fuzz tests.
 * That generator does not exist for TypeScript yet, so this interface is a
 * HAND-WRITTEN BRIDGE: replace it with the D21a generated `fs` capability when
 * available. It is shaped after the D21 `fs` actions (read, write, create,
 * delete, list); each method below is tagged with the action it maps to.
 * Methods tagged `GAP` have no D21 action yet and are recorded taxonomy gaps:
 * `rename`, `lstat` (no-follow metadata), `realpath`, `exists`, `resolvePath`,
 * `sync` and handle-level `stat`, recursive delete, and the no-follow /
 * exclusive-create open semantics.
 *
 * Contract notes every implementation must honour
 * -----------------------------------------------
 * - Errors carry a string `code` property using POSIX spellings. The
 *   publisher inspects exactly two of them: `"ENOENT"` (path missing) and
 *   `"EEXIST"` (path already present). Everything else is treated as an
 *   opaque failure and wrapped.
 * - Paths are host-flavoured strings. The publisher composes them with the
 *   pure string helpers from `node:path`, so a backend must accept the
 *   separator style that `node:path` produces on the host that runs it.
 * - "Private" means owner-only (mode 0700 / 0600) wherever the backend has
 *   a notion of permissions, and is a no-op where it has none.
 * - Interfaces alone are not a sandbox (VER00 §8.6.4): the application that
 *   constructs the port is responsible for attenuating it to the publication
 *   root's parent directory.
 */

/** What a path is, as reported WITHOUT following a final symbolic link. */
export type FilesystemEntryKind = "file" | "directory" | "symlink" | "other";

/**
 * Identity and change-detection metadata for one directory entry.
 *
 * `dev` + `ino` identify the object; `size`, `mtimeNs` and `ctimeNs` detect
 * modification; `nlink` exposes hard-link aliasing. All values are `bigint`
 * so 64-bit inode numbers and nanosecond timestamps never lose precision.
 */
export interface FilesystemEntryInfo {
  readonly kind: FilesystemEntryKind;
  readonly dev: bigint;
  readonly ino: bigint;
  readonly nlink: bigint;
  readonly size: bigint;
  readonly mtimeNs: bigint;
  readonly ctimeNs: bigint;
}

/** An open regular file, read-only, never opened through a final symlink. */
export interface FilesystemReadHandle {
  /** Metadata of the object this handle actually refers to. */
  stat(): Promise<FilesystemEntryInfo>;
  /** Reads the whole file. */
  readAll(): Promise<Uint8Array>;
  close(): Promise<void>;
}

/** A newly created, exclusively owned file opened for writing. */
export interface FilesystemWriteHandle {
  write(content: Uint8Array): Promise<void>;
  /** Flushes written bytes to stable storage. */
  sync(): Promise<void>;
  close(): Promise<void>;
}

/** Every filesystem operation `forme-deploy-runner-fs-adapter` performs. */
export interface FilesystemPort {
  /** Absolute lexical form of `path` (the host's `path.resolve`). Capability: GAP: path resolution (no D21 action). */
  resolvePath(path: string): string;
  /** Metadata of `path` itself; a final symlink is reported, not followed. Capability: GAP: no-follow metadata (D21 has no stat action). */
  lstat(path: string): Promise<FilesystemEntryInfo>;
  /** Canonical path with every link resolved. Rejects with `ENOENT` if absent. Capability: GAP: canonicalisation. */
  realpath(path: string): Promise<string>;
  /** True if `path` resolves (following links) to something; false on `ENOENT`. Capability: GAP: existence probe (follows links). */
  exists(path: string): Promise<boolean>;
  /** Streams the child names (not paths) of a directory, in any order. Capability: D21 fs:list. */
  listDirectory(path: string): AsyncIterable<string>;
  /** Creates one private directory; rejects with `EEXIST` if it exists. Capability: D21 fs:create (directory form). */
  createPrivateDirectory(path: string): Promise<void>;
  /** Creates a uniquely named private directory `prefix + random`; returns its path. Capability: D21 fs:create (unique directory form). */
  createPrivateTempDirectory(prefix: string): Promise<string>;
  /** Removes one EMPTY directory. Capability: D21 fs:delete. */
  removeEmptyDirectory(path: string): Promise<void>;
  /** Recursively removes a tree; a missing path is not an error. May retry transient failures. Capability: D21 fs:delete (recursive form is a GAP). */
  removeTree(path: string): Promise<void>;
  /** Renames `from` to `to` within one filesystem. Capability: GAP: atomic rename (no D21 action). */
  rename(from: string, to: string): Promise<void>;
  /** Opens an existing regular file for reading without following a final symlink. Capability: D21 fs:read (handle form; no-follow and handle stat are GAPs). */
  openForRead(path: string): Promise<FilesystemReadHandle>;
  /** Creates a NEW private file (fails with `EEXIST` if present; no final-symlink follow). Capability: D21 fs:create + fs:write (exclusive create, sync are GAPs). */
  createExclusiveFile(path: string): Promise<FilesystemWriteHandle>;
}
